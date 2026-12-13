//! Rutas del knowledge: raíz, nombres relativos y rechazos de seguridad.

use std::path::{Path, PathBuf};

use crate::error::{KnowledgeError, Result, io_error};

/// Resuelve la carpeta de knowledge.
///
/// `ASEPRITE_KNOWLEDGE_DIR` gana. Si falta o está vacía, se usa
/// `.aseprite-mcp/knowledge` del repositorio git que contiene el directorio
/// actual, y si ese no existe, `~/.aseprite-mcp/knowledge`. No crea la carpeta.
pub fn resolve_root(env_value: Option<&str>) -> Result<PathBuf> {
    let raw = env_value.unwrap_or("").trim();
    if !raw.is_empty() {
        return absolutize(expand_tilde(raw)?);
    }
    let start = std::env::current_dir().map_err(|source| {
        KnowledgeError::message(format!(
            "No se pudo resolver el directorio actual: {source}"
        ))
    })?;
    resolve_unspecified(&start)
}

fn resolve_unspecified(start: &Path) -> Result<PathBuf> {
    // shortcut: la carpeta del repo sustituye a la de casa, mezclarlas si una skill personal tiene que verse junto a la del proyecto.
    if let Some(project) = project_knowledge(start) {
        return Ok(project);
    }
    Ok(home_dir()?.join(".aseprite-mcp").join("knowledge"))
}

/// Carpeta del repositorio más cercano. Se detiene en su `.git`: un repo anidado sin esa carpeta no hereda la del padre.
fn project_knowledge(start: &Path) -> Option<PathBuf> {
    let mut current = start.to_path_buf();
    loop {
        if current.join(".git").exists() {
            let knowledge = current.join(".aseprite-mcp").join("knowledge");
            return knowledge.is_dir().then_some(knowledge);
        }
        if !current.pop() {
            return None;
        }
    }
}

/// Junta `rel` dentro de `base`.
///
/// Rechaza la cadena vacía, una ruta absoluta y cualquier segmento `..`.
pub fn resolve_inside(base: &Path, rel: &str) -> Result<PathBuf> {
    let cleaned = rel.trim();
    if cleaned.is_empty() {
        return Err(KnowledgeError::message("La ruta no puede estar vacía"));
    }
    if cleaned.contains('\0') {
        return Err(KnowledgeError::message("La ruta contiene un byte nulo"));
    }
    let norm = cleaned.replace('\\', "/");
    if is_absolute_text(&norm) {
        return Err(KnowledgeError::message(format!(
            "La ruta '{cleaned}' es absoluta"
        )));
    }
    let mut parts = Vec::new();
    for part in norm.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            return Err(KnowledgeError::message(format!(
                "La ruta '{cleaned}' no puede contener '..'"
            )));
        }
        parts.push(part);
    }
    if parts.is_empty() {
        return Err(KnowledgeError::message(format!(
            "La ruta '{cleaned}' queda fuera del directorio"
        )));
    }
    let mut target = base.to_path_buf();
    for part in parts {
        target.push(part);
    }
    Ok(target)
}

pub(crate) fn absolutize(path: PathBuf) -> Result<PathBuf> {
    if path.is_absolute() {
        return Ok(path);
    }
    let cwd = std::env::current_dir().map_err(|source| {
        KnowledgeError::message(format!(
            "No se pudo resolver el directorio actual: {source}"
        ))
    })?;
    Ok(cwd.join(path))
}

pub(crate) fn expand_tilde(raw: &str) -> Result<PathBuf> {
    if raw == "~" || raw.starts_with("~/") || raw.starts_with("~\\") {
        let rest = raw[1..].trim_start_matches(['/', '\\']);
        return Ok(home_dir()?.join(rest));
    }
    Ok(PathBuf::from(raw))
}

fn home_dir() -> Result<PathBuf> {
    let keys: &[&str] = if cfg!(windows) {
        &["USERPROFILE", "HOME"]
    } else {
        &["HOME", "USERPROFILE"]
    };
    for key in keys {
        if let Ok(value) = std::env::var(key) {
            let trimmed = value.trim();
            if !trimmed.is_empty() {
                return Ok(PathBuf::from(trimmed));
            }
        }
    }
    Err(KnowledgeError::message(
        "No se pudo resolver la carpeta de knowledge. Define ASEPRITE_KNOWLEDGE_DIR",
    ))
}

pub(crate) fn is_absolute_text(norm: &str) -> bool {
    if norm.starts_with('/') || norm.starts_with('\\') {
        return true;
    }
    let bytes = norm.as_bytes();
    bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic()
}

pub(crate) fn contains_parent_segment(raw: &str) -> bool {
    raw.replace('\\', "/").split('/').any(|part| part == "..")
}

pub(crate) fn clean_md_name(name: &str) -> String {
    let mut clean = name.trim().replace('\\', "/");
    if clean.to_ascii_lowercase().ends_with(".md") {
        clean.truncate(clean.len() - 3);
    }
    clean.trim_matches('/').to_string()
}

pub(crate) fn normalize_skill_ref(raw: &str) -> String {
    clean_md_name(raw)
}

pub(crate) fn title_from_slug(slug: &str) -> String {
    let leaf = slug.rsplit('/').next().unwrap_or(slug);
    leaf.split(['_', '-'])
        .filter(|word| !word.is_empty())
        .map(capitalize_word)
        .collect::<Vec<_>>()
        .join(" ")
}

fn capitalize_word(word: &str) -> String {
    let mut chars = word.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

pub(crate) fn leaf_name(path: &str) -> String {
    path.rsplit('/').next().unwrap_or(path).trim().to_string()
}

/// Lista separada por comas o saltos de línea. Acepta un bloque `[a, b]`.
pub(crate) fn parse_csv(value: &str) -> Vec<String> {
    let mut text = value.trim();
    if text.starts_with('[') && text.ends_with(']') && text.len() >= 2 {
        text = text[1..text.len() - 1].trim();
    }
    dedupe(
        text.split([',', '\n'])
            .map(|part| part.trim().trim_matches(['"', '\'']).to_string()),
    )
}

pub(crate) fn dedupe<I>(items: I) -> Vec<String>
where
    I: IntoIterator<Item = String>,
{
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for item in items {
        let value = item.trim().to_string();
        if value.is_empty() {
            continue;
        }
        if seen.insert(value.clone()) {
            out.push(value);
        }
    }
    out
}

pub(crate) fn forward_relative(path: &Path, base: &Path) -> String {
    path.strip_prefix(base)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

pub(crate) fn path_key(path: &Path) -> String {
    let canon = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let text = canon.to_string_lossy().replace('\\', "/");
    if cfg!(windows) {
        text.to_lowercase()
    } else {
        text
    }
}

pub(crate) fn is_inside(root: &Path, path: &Path) -> bool {
    let root_key = path_key(root);
    let path_key = path_key(path);
    let Some(rest) = path_key.strip_prefix(&root_key) else {
        return false;
    };
    rest.starts_with('/')
}

pub(crate) fn same_path(left: &Path, right: &Path) -> bool {
    path_key(left) == path_key(right)
}

pub(crate) fn read_sorted(dir: &Path) -> Result<Vec<std::fs::DirEntry>> {
    let mut entries = std::fs::read_dir(dir)
        .map_err(|source| io_error("leer", dir, source))?
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|source| io_error("leer", dir, source))?;
    entries.sort_by_key(|entry| entry.file_name());
    Ok(entries)
}

/// `true` si, tras resolver `.` y `..`, todavía queda un `..`.
///
/// Una ruta absoluta que sube y se queda en su raíz no cuenta.
pub(crate) fn keeps_parent_dir(raw: &str) -> bool {
    let norm = raw.trim().replace('\\', "/");
    let absolute = is_absolute_text(&norm);
    let mut stack: Vec<&str> = Vec::new();
    for part in norm.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            if absolute {
                let at_root = stack.is_empty() || (stack.len() == 1 && is_drive(stack[0]));
                if !at_root {
                    stack.pop();
                }
                continue;
            }
            if stack.is_empty() || stack.last() == Some(&"..") {
                stack.push("..");
            } else {
                stack.pop();
            }
        } else {
            stack.push(part);
        }
    }
    stack.contains(&"..")
}

fn is_drive(part: &str) -> bool {
    let bytes = part.as_bytes();
    bytes.len() == 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic()
}

pub(crate) fn append_md(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".md");
    PathBuf::from(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rechaza_vacio_absoluto_y_puntos() {
        let base = Path::new("knowledge");
        assert!(resolve_inside(base, "").is_err());
        assert!(resolve_inside(base, "   ").is_err());
        assert!(resolve_inside(base, ".").is_err());
        assert!(
            resolve_inside(base, "/etc/passwd")
                .unwrap_err()
                .to_string()
                .contains("absoluta")
        );
        assert!(resolve_inside(base, r"C:\Windows\system32").is_err());
        assert!(resolve_inside(base, r"\\servidor\secreto").is_err());
        assert!(resolve_inside(base, "C:relativo").is_err());
        assert!(
            resolve_inside(base, "..")
                .unwrap_err()
                .to_string()
                .contains("..")
        );
        assert!(resolve_inside(base, "foo/../../etc").is_err());
        assert!(resolve_inside(base, r"foo\..\bar").is_err());
        let ok = resolve_inside(base, "proyectos/juego/project.md").unwrap();
        assert_eq!(
            ok,
            PathBuf::from("knowledge")
                .join("proyectos")
                .join("juego")
                .join("project.md")
        );
    }

    #[test]
    fn la_carpeta_del_repositorio_sustituye_a_la_de_casa_y_el_entorno_la_gana() {
        let scratch =
            std::env::temp_dir().join(format!("aseprite-mcp-raiz-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&scratch);
        let repo = scratch.join("repo");
        let knowledge = repo.join(".aseprite-mcp").join("knowledge");
        std::fs::create_dir_all(repo.join("nested")).unwrap();
        std::fs::create_dir_all(&knowledge).unwrap();
        std::fs::create_dir_all(repo.join(".git")).unwrap();

        assert_eq!(
            resolve_unspecified(&repo.join("nested")).unwrap(),
            knowledge
        );

        let explicita = scratch.join("otra");
        assert_eq!(
            resolve_root(Some(explicita.to_str().unwrap())).unwrap(),
            explicita
        );

        let interno = repo.join("interno");
        std::fs::create_dir_all(interno.join("src")).unwrap();
        std::fs::write(interno.join(".git"), "gitdir: ../.git").unwrap();
        let casa = home_dir().unwrap().join(".aseprite-mcp").join("knowledge");
        assert_eq!(resolve_unspecified(&interno.join("src")).unwrap(), casa);

        let falso = scratch.join("falso");
        std::fs::create_dir_all(falso.join(".git")).unwrap();
        std::fs::create_dir_all(falso.join(".aseprite-mcp")).unwrap();
        std::fs::write(falso.join(".aseprite-mcp").join("knowledge"), b"x").unwrap();
        assert_eq!(resolve_unspecified(&falso).unwrap(), casa);

        let _ = std::fs::remove_dir_all(&scratch);
    }

    #[test]
    fn la_raiz_por_defecto_termina_en_knowledge() {
        let root = resolve_root(None).unwrap();
        assert!(root.ends_with(Path::new(".aseprite-mcp").join("knowledge")));
        assert!(root.is_absolute());
        let tilde = resolve_root(Some("~/aseprite-mcp-no-crear")).unwrap();
        assert!(tilde.ends_with("aseprite-mcp-no-crear"));
        assert!(!tilde.exists());
    }

    #[test]
    fn el_csv_recorta_comillas_y_corchetes() {
        assert_eq!(
            parse_csv(" [combate, \"salto\", 'idle'] "),
            vec!["combate", "salto", "idle"]
        );
        assert!(parse_csv("").is_empty());
        assert_eq!(parse_csv("a\nb, a"), vec!["a", "b"]);
    }

    #[test]
    fn el_padre_que_sigue_fuera_se_rechaza() {
        assert!(keeps_parent_dir("../secreto.png"));
        assert!(keeps_parent_dir("foo/../../secreto.png"));
        assert!(!keeps_parent_dir("foo/../pose.png"));
        assert!(!keeps_parent_dir("foo..bar.png"));
        assert!(!keeps_parent_dir("C:/temp/../pose.png"));
        assert!(!keeps_parent_dir("/../pose.png"));
    }
}
