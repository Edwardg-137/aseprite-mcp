use crate::Result;
use fs2::FileExt;
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read};
use std::path::{Component, Path, PathBuf};

pub(crate) const BACKUPS: &str = ".aseprite-backups";
pub(crate) const MAX_TEXT: u64 = 8 * 1024 * 1024;
pub(crate) const OUTPUT_PREFIX: &str = ".salida-";

#[derive(Clone, Debug)]
pub(crate) struct Work {
    pub dir: PathBuf,
    pub stem: String,
    pub sprite: Option<String>,
    pub design: String,
    pub outputs: Option<Vec<String>>,
}

fn check_name(name: &str) -> Result<()> {
    if name.is_empty()
        || name.trim() != name
        || name.ends_with('.')
        || name.contains(['/', '\\', ':', '<', '>', '"', '|', '?', '*'])
        || name.chars().any(char::is_control)
        || name.eq_ignore_ascii_case(BACKUPS)
    {
        return Err(format!("Nombre de archivo no permitido: '{name}'").into());
    }
    Ok(())
}

pub(crate) fn check_path(path: &Path, directory: bool) -> Result<bool> {
    match path.symlink_metadata() {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
        Ok(m) => {
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if m.file_attributes() & 0x400 != 0 {
                    return Err(format!("Enlace no permitido: {}", path.display()).into());
                }
            }
            if m.is_symlink() || (directory && !m.is_dir()) || (!directory && !m.is_file()) {
                return Err(
                    format!("Tipo de archivo o enlace no permitido: {}", path.display()).into(),
                );
            }
            Ok(true)
        }
    }
}

pub(crate) fn read(path: &Path, max: u64) -> Result<Option<Vec<u8>>> {
    if !check_path(path, false)? {
        return Ok(None);
    }
    let mut bytes = Vec::new();
    File::open(path)?.take(max + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > max {
        return Err(format!(
            "El archivo supera el límite de {max} bytes: {}",
            path.display()
        )
        .into());
    }
    Ok(Some(bytes))
}

fn ensure_dir(path: &Path) -> Result<()> {
    if !check_path(path, true)?
        && let Err(e) = fs::create_dir(path)
        && e.kind() != ErrorKind::AlreadyExists
    {
        return Err(e.into());
    }
    if !check_path(path, true)? {
        return Err("No se pudo crear la carpeta de respaldos".into());
    }
    Ok(())
}

impl Work {
    fn parent_and_name(path: &Path) -> Result<(PathBuf, &str)> {
        if path.components().any(|c| matches!(c, Component::ParentDir)) {
            return Err("Ruta inválida o con segmentos '..'".into());
        }
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let dir = parent.canonicalize()?;
        if !dir.is_dir()
            || dir
                .components()
                .any(|c| c.as_os_str().eq_ignore_ascii_case(BACKUPS))
        {
            return Err("Carpeta de trabajo inválida o reservada".into());
        }
        let raw = path
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or("Falta el nombre de archivo")?;
        check_name(raw)?;
        Ok((dir, raw))
    }

    pub(crate) fn resolve(path: &Path) -> Result<(PathBuf, String)> {
        let (dir, raw) = Self::parent_and_name(path)?;
        let target = dir.join(raw);
        let canonical = if check_path(&target, false)? {
            target.canonicalize()?
        } else {
            target
        };
        let name = canonical
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or("Nombre inválido")?;
        Ok((dir, name.to_owned()))
    }

    pub fn new(path: &Path) -> Result<Self> {
        let (dir, name) = Self::resolve(path)?;
        let design_stem = name.strip_suffix(".design.md");
        let stem = if let Some(s) = design_stem {
            s
        } else {
            let (base, ext) = name.rsplit_once('.').ok_or("Falta la extensión")?;
            if !ext.eq_ignore_ascii_case("aseprite") && !ext.eq_ignore_ascii_case("ase") {
                return Err("Se esperaba .aseprite, .ase o .design.md".into());
            }
            base
        };
        check_name(stem)?;
        let master = stem.to_lowercase().starts_with("master-");
        let design = format!("{stem}.design.md");
        check_path(&dir.join(&design), false)?;
        let mut sprite = None;
        for ext in ["aseprite", "ase"] {
            let candidate = format!("{stem}.{ext}");
            if check_path(&dir.join(&candidate), false)? {
                if master
                    || sprite.is_some()
                    || design_stem.is_none() && !candidate.eq_ignore_ascii_case(&name)
                {
                    return Err("Colisión de nombres entre sprites, gemelo o maestro".into());
                }
                let actual = dir.join(&candidate).canonicalize()?;
                sprite = Some(
                    actual
                        .file_name()
                        .and_then(|s| s.to_str())
                        .ok_or("Nombre de sprite inválido")?
                        .to_owned(),
                );
            }
        }
        if master {
            if design_stem.is_none() || !stem.starts_with("master-") || stem.len() == 7 {
                return Err("Nombre reservado para master-<nombre>.design.md".into());
            }
        } else if design_stem.is_none() {
            sprite = Some(name.clone());
        }
        let mut work = Self {
            dir,
            stem: stem.into(),
            sprite,
            design,
            outputs: None,
        };
        if !master && work.sprite.is_none() {
            if let Some(name) = crate::journal::previous_sprite(&work)? {
                work.sprite = Some(name);
                return Ok(work);
            }
            let short = format!("{stem}.ase");
            let linked = read(&work.dir.join(&work.design), MAX_TEXT)?.and_then(|data| {
                aseprite_design::Document::parse(std::str::from_utf8(&data).ok()?, false)
                    .ok()?
                    .filename
            });
            work.sprite = Some(if linked.as_deref() == Some(short.as_str()) {
                short
            } else {
                format!("{stem}.aseprite")
            });
        }
        Ok(work)
    }

    pub fn output(path: &Path) -> Result<Self> {
        let (dir, name) = Self::parent_and_name(path)?;
        check_output_name(name)?;
        #[cfg(not(windows))]
        let name = name.to_owned();
        #[cfg(windows)]
        let name = name.to_lowercase();
        Ok(Self {
            dir,
            stem: name,
            sprite: None,
            design: String::new(),
            outputs: Some(Vec::new()),
        })
    }

    pub fn for_history(path: &Path) -> Result<Self> {
        if path
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(is_output_ext)
        {
            Self::output(path)
        } else {
            Self::new(path)
        }
    }

    pub fn with_outputs(&self, names: impl Iterator<Item = String>) -> Result<Self> {
        let mut work = self.clone();
        if self.outputs.is_some() {
            let names = names.collect::<Vec<_>>();
            if names.is_empty() || names.len() > 512 {
                return Err("Se requieren entre 1 y 512 archivos derivados".into());
            }
            for name in &names {
                check_output_name(name)?;
            }
            work.outputs = Some(names);
        }
        Ok(work)
    }

    pub fn master(&self, name: &str) -> Result<Work> {
        check_name(name)?;
        if self.sprite.is_none() || !name.starts_with("master-") || !name.ends_with(".design.md") {
            return Err("El maestro debe ser un archivo local master-<nombre>.design.md".into());
        }
        Work::new(&self.dir.join(name))
    }

    pub fn names(&self) -> impl Iterator<Item = &String> {
        self.sprite
            .iter()
            .chain((self.outputs.is_none()).then_some(&self.design))
            .chain(self.outputs.iter().flatten())
    }

    pub fn history(&self) -> Result<PathBuf> {
        let root = self.dir.join(BACKUPS);
        check_path(&root, true)?;
        let path = if self.outputs.is_some() {
            let root = root.join(".salidas");
            check_path(&root, true)?;
            root.join(format!("{OUTPUT_PREFIX}{}", self.stem))
        } else {
            root.join(&self.stem)
        };
        check_path(&path, true)?;
        Ok(path)
    }
}

fn is_output_ext(ext: &str) -> bool {
    ["png", "gif", "json"]
        .iter()
        .any(|allowed| ext.eq_ignore_ascii_case(allowed))
}

fn check_output_name(name: &str) -> Result<()> {
    check_name(name)?;
    let (stem, ext) = name
        .rsplit_once('.')
        .ok_or("Falta la extensión de salida")?;
    if !is_output_ext(ext) || stem.is_empty() || windows_device(stem) {
        return Err(format!("Nombre de salida no permitido: '{name}'").into());
    }
    Ok(())
}

fn windows_device(stem: &str) -> bool {
    let stem = stem
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || ["COM", "LPT"].iter().any(|prefix| {
        stem.strip_prefix(prefix).is_some_and(|n| {
            matches!(
                n,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    })
}

/// Un bloqueo por directorio protege también el maestro compartido y los alias.
pub(crate) fn lock(works: &[&Work]) -> Result<Vec<File>> {
    let mut dirs: Vec<_> = works.iter().map(|w| &w.dir).collect();
    dirs.sort();
    dirs.dedup();
    let mut locks = Vec::new();
    for dir in dirs {
        let root = dir.join(BACKUPS);
        ensure_dir(&root)?;
        let path = root.join(".lock");
        check_path(&path, false)?;
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)?;
        file.lock_exclusive()?;
        locks.push(file);
    }
    Ok(locks)
}

pub(crate) fn create_history(work: &Work) -> Result<PathBuf> {
    let path = work.history()?;
    if work.outputs.is_some() {
        ensure_dir(&work.dir.join(BACKUPS).join(".salidas"))?;
    }
    ensure_dir(&path)?;
    Ok(path)
}
