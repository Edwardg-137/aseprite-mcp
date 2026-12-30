//! Un manifiesto pendiente precede a cualquier modificación de los originales.
use crate::Result;
use crate::paths::{MAX_TEXT, Work, check_path, create_history, read};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;
use uuid::Uuid;

pub(crate) type Files = BTreeMap<String, Option<Vec<u8>>>;
type Versions = BTreeMap<String, Option<Version>>;

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
struct Version {
    size: usize,
    sha256: String,
}

fn digest(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(64);
    for byte in Sha256::digest(bytes) {
        write!(out, "{byte:02x}").unwrap();
    }
    out
}

fn version(bytes: Option<&[u8]>) -> Option<Version> {
    bytes.map(|data| Version {
        size: data.len(),
        sha256: digest(data),
    })
}

fn versions(files: &Files) -> Versions {
    files
        .iter()
        .map(|(k, v)| (k.clone(), version(v.as_deref())))
        .collect()
}

pub(crate) fn capture(work: &Work, dir: &Path) -> Result<Files> {
    let mut remaining = 256 * 1024 * 1024;
    work.names()
        .map(|name| {
            let max = if work.outputs.is_some() {
                remaining
            } else if name == &work.design {
                MAX_TEXT
            } else {
                256 * 1024 * 1024
            };
            let data = read(&dir.join(name), max)?;
            if work.outputs.is_some() {
                remaining -= data.as_ref().map_or(0, |bytes| bytes.len() as u64);
            }
            Ok((name.clone(), data))
        })
        .collect()
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Status {
    Pending,
    Committed,
    Cancelled,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Snapshot {
    pub id: String,
    work: String,
    pub created_at: String,
    tool: String,
    order: u64,
    status: Status,
    before: Versions,
    after: Versions,
    pub removes: Vec<String>,
    pub restored_id: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    snapshot: Snapshot,
    checksum: String,
}

fn sync_dir(dir: &Path) -> Result<()> {
    #[cfg(unix)]
    fs::File::open(dir)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = dir;
    Ok(())
}

fn stage(dir: &Path, bytes: &[u8]) -> Result<NamedTempFile> {
    let mut file = NamedTempFile::new_in(dir)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    if read(file.path(), bytes.len() as u64)?.as_deref() != Some(bytes) {
        return Err("No se pudo verificar la copia temporal".into());
    }
    Ok(file)
}

fn snapshot_data(work: &Work, dir: &Path) -> PathBuf {
    if work.outputs.is_some() {
        dir.join("archivos")
    } else {
        dir.to_owned()
    }
}

impl Snapshot {
    pub fn new(work: &Work, history: &[Self], tool: &str) -> Result<Self> {
        let order = history
            .last()
            .map_or(Some(1), |s| s.order.checked_add(1))
            .ok_or("Historial demasiado extenso")?;
        Ok(Self {
            id: Uuid::new_v4().to_string(),
            work: work.stem.clone(),
            created_at: jiff::Timestamp::now().to_string(),
            tool: tool.into(),
            order,
            status: Status::Pending,
            before: Versions::new(),
            after: Versions::new(),
            removes: vec![],
            restored_id: None,
        })
    }

    pub fn pending(&self) -> bool {
        self.status == Status::Pending
    }
    pub fn committed(&self) -> bool {
        self.status == Status::Committed
    }

    fn save(&self, dir: &Path) -> Result<()> {
        let path = dir.join("manifest.json");
        check_path(&path, false)?;
        let hash = digest(&serde_json::to_vec(self)?);
        let bytes =
            serde_json::to_vec_pretty(&serde_json::json!({"snapshot":self,"checksum":hash}))?;
        stage(dir, &bytes)?.persist(path)?;
        sync_dir(dir)
    }

    pub(crate) fn prior(&self, work: &Work) -> Result<Files> {
        let work = work.with_outputs(self.before.keys().cloned())?;
        let dir = work.history()?.join(&self.id);
        if !check_path(&dir, true)? {
            return Err("No se encontró el respaldo".into());
        }
        let data = snapshot_data(&work, &dir);
        if !check_path(&data, true)? {
            return Err("Faltan los archivos respaldados".into());
        }
        let files = capture(&work, &data)?;
        if versions(&files) != self.before {
            return Err(format!("Respaldo corrupto '{}'", self.id).into());
        }
        Ok(files)
    }

    pub fn changed(&self, files: &Files) -> bool {
        self.after != versions(files)
    }

    pub fn tracked(steps: &[Self], files: &Files) -> bool {
        files.iter().all(|(name, data)| {
            steps
                .iter()
                .rev()
                .filter(|s| s.committed())
                .find_map(|s| s.after.get(name))
                .is_some_and(|expected| *expected == version(data.as_deref()))
        })
    }

    pub fn outputs(&self) -> impl Iterator<Item = &String> {
        self.before.keys()
    }
}

// Cuando se revierte una creación pueden faltar a la vez el sprite y la ficha.
pub(crate) fn previous_sprite(work: &Work) -> Result<Option<String>> {
    let Some(step) = manifests(work)?.pop() else {
        return Ok(None);
    };
    Ok(step.before.into_keys().find(|name| {
        name.rsplit_once('.').is_some_and(|(stem, ext)| {
            stem == work.stem
                && (ext.eq_ignore_ascii_case("ase") || ext.eq_ignore_ascii_case("aseprite"))
        })
    }))
}

pub(crate) fn history(work: &Work, verify: bool) -> Result<Vec<Snapshot>> {
    let steps = manifests(work)?;
    for snapshot in &steps {
        let work = work.with_outputs(snapshot.before.keys().cloned())?;
        let valid = |v: &Versions| {
            v.len() == work.names().count() && work.names().all(|name| v.contains_key(name))
        };
        if !valid(&snapshot.before)
            || !(valid(&snapshot.after) || snapshot.pending() && snapshot.after.is_empty())
        {
            return Err("Destinos de respaldo incompatibles con este trabajo".into());
        }
        if verify {
            snapshot.prior(&work)?;
        }
    }
    Ok(steps)
}

fn manifests(work: &Work) -> Result<Vec<Snapshot>> {
    let dir = work.history()?;
    let mut steps = vec![];
    if !check_path(&dir, true)? {
        return Ok(steps);
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let id = entry
            .file_name()
            .into_string()
            .map_err(|_| "Nombre de respaldo inválido")?;
        if id.starts_with('.') {
            continue;
        }
        let path = entry.path();
        if Uuid::parse_str(&id).is_err() || !check_path(&path, true)? {
            return Err("Directorio de respaldo inválido".into());
        }
        let bytes = read(&path.join("manifest.json"), MAX_TEXT)?
            .ok_or("Falta el manifiesto del respaldo")?;
        let Manifest { snapshot, checksum } =
            serde_json::from_slice(&bytes).map_err(|e| format!("Manifiesto inválido: {e}"))?;
        if checksum != digest(&serde_json::to_vec(&snapshot)?)
            || snapshot.id != id
            || snapshot.work != work.stem
        {
            return Err("Manifiesto alterado o de otro trabajo".into());
        }
        if snapshot.status == Status::Cancelled {
            continue;
        }
        steps.push(snapshot);
    }
    steps.sort_by_key(|s| s.order);
    if steps
        .windows(2)
        .any(|w| w[0].pending() || w[0].order == w[1].order)
    {
        return Err("Orden del historial incoherente".into());
    }
    Ok(steps)
}

/// Comprueba todos los miembros antes de sustituir cualquiera de ellos.
fn publish(
    work: &Work,
    from: &Files,
    to: &Files,
    mut before_replace: impl FnMut(usize) -> Result<()>,
) -> Result<()> {
    let mut prepared = Vec::new();
    for name in work.names() {
        if from[name] != to[name] {
            let temp = to[name]
                .as_deref()
                .map(|data| stage(&work.dir, data))
                .transpose()?;
            prepared.push((name, temp));
        }
    }
    let mut expected = versions(from);
    for (i, (name, temp)) in prepared.into_iter().enumerate() {
        before_replace(i)?;
        if versions(&capture(work, &work.dir)?) != expected {
            return Err("Conflicto: los originales cambiaron durante la operación".into());
        }
        let path = work.dir.join(name);
        match temp {
            Some(file) if from[name].is_none() => {
                file.persist_noclobber(path)?;
            }
            Some(file) => {
                let permissions = fs::metadata(&path)?.permissions();
                if permissions.readonly() {
                    return Err(format!("Archivo de solo lectura: {name}").into());
                }
                file.as_file().set_permissions(permissions)?;
                file.persist(path)?;
            }
            None => fs::remove_file(path)?,
        }
        expected.insert(name.clone(), version(to[name].as_deref()));
    }
    sync_dir(&work.dir)?;
    if capture(work, &work.dir)? != *to {
        return Err("No se pudo verificar la pareja publicada".into());
    }
    Ok(())
}

fn rollback(work: &Work, step: &mut Snapshot) -> Result<()> {
    if step.after.is_empty() {
        return cancel(work, step);
    }
    let work = work.with_outputs(step.before.keys().cloned())?;
    let current = capture(&work, &work.dir)?;
    for (name, v) in versions(&current) {
        if v != step.before[&name] && v != step.after[&name] {
            return Err(format!(
                "Conflicto manual en '{name}' durante la recuperación. Se conserva el respaldo {}",
                step.id
            )
            .into());
        }
    }
    publish(&work, &current, &step.prior(&work)?, |_| Ok(()))?;
    cancel(&work, step)
}

pub(crate) fn recover_outputs(dir: &Path) -> Result<()> {
    let root = dir.join(crate::paths::BACKUPS).join(".salidas");
    if check_path(&root, true)? {
        for entry in fs::read_dir(root)? {
            let entry = entry?;
            let name = entry.file_name();
            let Some(anchor) = name
                .to_str()
                .and_then(|name| name.strip_prefix(crate::paths::OUTPUT_PREFIX))
            else {
                continue;
            };
            let work = Work::output(&dir.join(anchor))?;
            let mut steps = history(&work, false)?;
            if steps.last().is_some_and(Snapshot::pending) {
                rollback(&work, &mut steps.pop().unwrap())?;
            }
        }
    }
    Ok(())
}

pub(crate) fn cancel(work: &Work, step: &mut Snapshot) -> Result<()> {
    step.status = Status::Cancelled;
    step.save(&work.history()?.join(&step.id))
}

pub(crate) fn recover(work: &Work) -> Result<Vec<Snapshot>> {
    let mut steps = history(work, true)?;
    if steps.last().is_some_and(Snapshot::pending) {
        let mut step = steps.pop().unwrap();
        rollback(work, &mut step)?;
    }
    Ok(steps)
}

pub(crate) fn prepare(work: &Work, step: &mut Snapshot, before: &Files) -> Result<()> {
    let dir = create_history(work)?;
    let tmp = tempfile::tempdir_in(&dir)?;
    let data = snapshot_data(work, tmp.path());
    if work.outputs.is_some() {
        fs::create_dir(&data)?;
    }
    step.before = versions(before);
    for name in work.names() {
        if let Some(bytes) = &before[name] {
            stage(&data, bytes)?.persist_noclobber(data.join(name))?;
        }
    }
    if capture(work, &data)? != *before {
        return Err("Copia previa incompleta".into());
    }
    sync_dir(&data)?;
    step.save(tmp.path())?;
    fs::rename(tmp.path(), dir.join(&step.id))?;
    sync_dir(&dir)?;
    sync_dir(dir.parent().ok_or("Falta la carpeta de respaldos")?)?;
    sync_dir(&work.dir)?;
    if step.prior(work)? != *before {
        return Err("Respaldo inválido".into());
    }
    Ok(())
}

pub(crate) fn commit(
    work: &Work,
    mut step: Snapshot,
    before: &Files,
    after: &Files,
    previous: &[Snapshot],
    limit: usize,
) -> Result<Snapshot> {
    prepare(work, &mut step, before)?;
    finish(work, step, before, after, previous, limit)
}

fn record_result(work: &Work, step: &mut Snapshot, before: &Files, after: &Files) -> Result<()> {
    if before.keys().ne(after.keys()) || step.prior(work)? != *before {
        return Err("Destinos o respaldo incompatibles".into());
    }
    step.after = versions(after);
    step.removes = work
        .names()
        .filter(|&name| before[name].is_none() && after[name].is_some())
        .cloned()
        .collect();
    step.save(&work.history()?.join(&step.id))
}

pub(crate) fn finish(
    work: &Work,
    mut step: Snapshot,
    before: &Files,
    after: &Files,
    previous: &[Snapshot],
    limit: usize,
) -> Result<Snapshot> {
    if capture(work, &work.dir)? != *before {
        cancel(work, &mut step)?;
        return Err("Conflicto: los originales cambiaron durante la operación".into());
    }
    record_result(work, &mut step, before, after)?;
    let dir = work.history()?;
    let result = publish(work, before, after, |_| Ok(())).and_then(|()| {
        step.status = Status::Committed;
        step.save(&dir.join(&step.id))
    });
    if let Err(error) = result {
        rollback(work, &mut step)?;
        return Err(error);
    }
    for old in previous
        .iter()
        .take((previous.len() + 1).saturating_sub(limit.max(1)))
    {
        if let Err(e) = retire(work, old) {
            eprintln!("No se pudo retirar la copia {}: {e}", old.id);
        }
    }
    Ok(step)
}

fn retire(work: &Work, old: &Snapshot) -> Result<()> {
    old.prior(work)?;
    let work = work.with_outputs(old.before.keys().cloned())?;
    let root = work.history()?;
    let dir = root.join(&old.id);
    let retired = root.join(format!(".retired-{}", old.id));
    fs::rename(&dir, &retired)?;
    let data = snapshot_data(&work, &retired);
    for name in work.names() {
        if old.before[name].is_some() {
            fs::remove_file(data.join(name))?;
        }
    }
    if work.outputs.is_some() {
        fs::remove_dir(data)?;
    }
    fs::remove_file(retired.join("manifest.json"))?;
    fs::remove_dir(retired)?;
    Ok(())
}

pub(crate) fn revert(work: &Work, id: &str, allow_remove: bool, limit: usize) -> Result<Snapshot> {
    if work.outputs.is_some() {
        recover_outputs(&work.dir)?;
    }
    let steps = recover(work)?;
    let chosen = steps
        .iter()
        .find(|s| s.id == id)
        .ok_or("No existe ese respaldo para el trabajo")?;
    let work = work.with_outputs(chosen.before.keys().cloned())?;
    let current = capture(&work, &work.dir)?;
    let intact = if work.outputs.is_some() {
        Snapshot::tracked(&steps, &current)
    } else {
        !steps.last().unwrap().changed(&current)
    };
    if !intact {
        return Err(
            "Conflicto: hay cambios manuales posteriores. No se restauró ningún archivo".into(),
        );
    }
    let prior = chosen.prior(&work)?;
    let removed: Vec<_> = work
        .names()
        .filter(|&k| prior[k].is_none() && current[k].is_some())
        .collect();
    if !removed.is_empty() && !allow_remove {
        return Err(format!(
            "La restauración retiraría {removed:?}. Para autorizarla usa confirm_removal=true"
        )
        .into());
    }
    let mut step = Snapshot::new(&work, &steps, "revert_snapshot")?;
    step.restored_id = Some(id.into());
    commit(&work, step, &current, &prior, &steps, limit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::list_snapshots;
    use crate::paths::lock;
    use aseprite_format::{ColorMode, SpriteBuilder};
    use std::sync::{Arc, Barrier};
    use std::thread;

    fn pair(work: &Work, size: u16) -> Files {
        let sprite = SpriteBuilder::new(size, size, ColorMode::Rgba).build();
        let name = work.sprite.clone().unwrap();
        let design = format!("## Trabajo\n- archivo: {name}\n\n## Nota manual\nTamaño {size}");
        BTreeMap::from([
            (name, Some(sprite)),
            (work.design.clone(), Some(design.into_bytes())),
        ])
    }

    #[test]
    fn interrupted_replacement_and_conflict() -> Result<()> {
        for conflict in [false, true] {
            let dir = tempfile::tempdir()?;
            let path = dir.path().join("a.aseprite");
            let w = Work::new(&path)?;
            let before = pair(&w, 32);
            let after = pair(&w, 64);
            {
                let _guard = lock(&[&w])?;
                let absent = capture(&w, &w.dir)?;
                commit(
                    &w,
                    Snapshot::new(&w, &[], "create_canvas")?,
                    &absent,
                    &before,
                    &[],
                    30,
                )?;
                let mut step = Snapshot::new(&w, &history(&w, true)?, "prueba")?;
                prepare(&w, &mut step, &before)?;
                record_result(&w, &mut step, &before, &after)?;
                let result = publish(&w, &before, &after, |i| {
                    if i == 1 {
                        Err("Interrupción simulada".into())
                    } else {
                        Ok(())
                    }
                });
                assert!(result.is_err());
            }
            let mixed = capture(&w, &w.dir)?;
            assert_eq!(mixed["a.aseprite"], after["a.aseprite"]);
            assert_eq!(mixed[&w.design], before[&w.design]);
            assert!(crate::check_pending(&path).is_err());
            let report = list_snapshots(&path)?;
            assert_eq!(report["snapshots"].as_array().unwrap().len(), 1);
            assert!(report["pending"].is_string());
            assert_eq!(capture(&w, &w.dir)?, mixed);
            let _guard = lock(&[&w])?;
            if conflict {
                fs::write(w.dir.join(&w.design), "de otra aplicación")?;
                assert!(recover(&w).is_err());
                assert_eq!(
                    fs::read_to_string(w.dir.join(&w.design))?,
                    "de otra aplicación"
                );
                assert_eq!(capture(&w, &w.dir)?["a.aseprite"], after["a.aseprite"]);
            } else {
                let prior = recover(&w)?;
                assert_eq!(capture(&w, &w.dir)?, before);
                let restore = revert(&w, &prior[0].id, true, 30)?;
                assert!(capture(&w, &w.dir)?.values().all(Option::is_none));
                revert(&w, &restore.id, false, 30)?;
                assert_eq!(capture(&w, &w.dir)?, before);
            }
        }
        Ok(())
    }

    #[test]
    fn recupera_derivados_interrumpidos_antes_de_otra_publicacion() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let anchor = dir.path().join("hoja.png");
        let work = Work::output(&anchor)?
            .with_outputs(["hoja.png".into(), "hoja.json".into()].into_iter())?;
        let art = dir.path().join("hoja.aseprite");
        fs::write(&art, b"sprite")?;
        fs::write(&anchor, b"anterior")?;
        let before = capture(&work, dir.path())?;
        let after = Files::from([
            ("hoja.png".into(), Some(vec![1])),
            ("hoja.json".into(), Some(vec![2])),
        ]);
        {
            let _lock = lock(&[&work])?;
            let mut step = Snapshot::new(&work, &[], "publish_derivatives")?;
            prepare(&work, &mut step, &before)?;
            record_result(&work, &mut step, &before, &after)?;
            assert!(
                publish(&work, &before, &after, |i| {
                    if i == 1 {
                        Err("Interrupción simulada".into())
                    } else {
                        Ok(())
                    }
                })
                .is_err()
            );
        }
        assert!(list_snapshots(&anchor)?["pending"].is_string());
        assert_ne!(capture(&work, dir.path())?, before);
        let _lock = lock(&[&work])?;
        recover_outputs(dir.path())?;
        assert!(list_snapshots(&anchor)?["pending"].is_null());
        assert_eq!(capture(&work, dir.path())?, before);
        assert_eq!(fs::read(art)?, b"sprite");
        Ok(())
    }

    #[test]
    fn disk_full_before_publication() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let w = Work::new(&dir.path().join("a.aseprite"))?;
        let _guard = lock(&[&w])?;
        let before = pair(&w, 32);
        let after = pair(&w, 64);
        commit(
            &w,
            Snapshot::new(&w, &[], "create_canvas")?,
            &capture(&w, &w.dir)?,
            &before,
            &[],
            30,
        )?;
        let mut step = Snapshot::new(&w, &history(&w, true)?, "prueba")?;
        prepare(&w, &mut step, &before)?;
        record_result(&w, &mut step, &before, &after)?;
        assert!(
            publish(&w, &before, &after, |_| Err(std::io::Error::from(
                std::io::ErrorKind::StorageFull
            )
            .into()))
            .is_err()
        );
        assert_eq!(capture(&w, &w.dir)?, before);
        assert_eq!(recover(&w)?.len(), 1);
        assert_eq!(step.prior(&w)?, before);
        Ok(())
    }

    #[test]
    fn retention_limits() -> Result<()> {
        for limit in [0, 1, 30] {
            let tmp = tempfile::tempdir()?;
            let w = Work::new(&tmp.path().join("a.aseprite"))?;
            let _guard = lock(&[&w])?;
            for i in 1..=limit + 2 {
                let h = history(&w, false)?;
                commit(
                    &w,
                    Snapshot::new(&w, &h, "prueba")?,
                    &capture(&w, &w.dir)?,
                    &pair(&w, i as u16),
                    &h,
                    limit,
                )?;
            }
            let h = history(&w, true)?;
            assert_eq!(h.len(), limit.max(1));
            assert_eq!(h.last().unwrap().prior(&w)?, pair(&w, limit as u16 + 1));
        }
        Ok(())
    }

    #[test]
    fn opposite_copies_lock_in_the_same_order() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let paths = [tmp.path().join("A"), tmp.path().join("B")];
        for (i, path) in paths.iter().enumerate() {
            fs::create_dir(path)?;
            let work = Work::new(&path.join("arte.aseprite"))?;
            let _guard = lock(&[&work])?;
            commit(
                &work,
                Snapshot::new(&work, &[], "prueba")?,
                &capture(&work, &work.dir)?,
                &pair(&work, 32 + i as u16),
                &[],
                30,
            )?;
        }
        let barrier = Arc::new(Barrier::new(2));
        let handles = [0, 1].map(|i| {
            let start = barrier.clone();
            let paths = paths.clone();
            thread::spawn(move || -> Result<()> {
                let src = Work::new(&paths[i].join("./arte.aseprite"))?;
                let dst = Work::new(&paths[1 - i].join("arte.aseprite"))?;
                start.wait();
                let _guard = lock(&[&src, &dst])?;
                let h = recover(&dst)?;
                commit(
                    &dst,
                    Snapshot::new(&dst, &h, "copy_sprite")?,
                    &capture(&dst, &dst.dir)?,
                    &capture(&src, &src.dir)?,
                    &h,
                    30,
                )?;
                Ok(())
            })
        });
        for handle in handles {
            handle.join().unwrap()?;
        }
        let [a, b] = paths.map(|p| Work::new(&p.join("arte.aseprite")).unwrap());
        assert_eq!(capture(&a, &a.dir)?, capture(&b, &b.dir)?);
        for (i, w) in [&a, &b].iter().enumerate() {
            let h = history(w, true)?;
            assert_eq!(h.last().unwrap().prior(w)?, pair(w, 32 + i as u16));
        }
        Ok(())
    }
}
