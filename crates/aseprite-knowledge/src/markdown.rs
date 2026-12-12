//! Frontmatter mínimo, `[[wiki-links]]` y serialización del Markdown.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::error::{Result, io_error};
use crate::model::{KnowledgeDoc, MediaKind};
use crate::path::{dedupe, normalize_skill_ref, parse_csv, path_key};

#[derive(Debug, Clone)]
enum MetaValue {
    Text(String),
    List(Vec<String>),
}

const ASEPRITE_EXT: &[&str] = &["aseprite", "ase"];
const IMAGE_EXT: &[&str] = &["gif", "png", "webp", "apng", "jpg", "jpeg", "bmp"];
const VIDEO_EXT: &[&str] = &["mp4", "webm", "mov", "avi", "mkv", "m4v"];

/// Clasifica un archivo por su extensión.
pub fn media_kind(path: &Path) -> MediaKind {
    match extension_of(path).as_deref() {
        Some(ext) if ASEPRITE_EXT.contains(&ext) => MediaKind::Aseprite,
        Some(ext) if VIDEO_EXT.contains(&ext) => MediaKind::Video,
        Some(ext) if IMAGE_EXT.contains(&ext) => MediaKind::Image,
        _ => MediaKind::Other,
    }
}

pub(crate) fn is_media_file(path: &Path) -> bool {
    !matches!(media_kind(path), MediaKind::Other)
}

fn extension_of(path: &Path) -> Option<String> {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_ascii_lowercase)
}

/// Lee un Markdown y resuelve sus referencias contra el disco.
pub(crate) fn parse_file(
    path: &Path,
    base: &Path,
    root: &Path,
    discover_all: bool,
) -> Result<KnowledgeDoc> {
    let raw = std::fs::read_to_string(path).map_err(|source| io_error("leer", path, source))?;
    parse_raw(&raw, path, base, root, discover_all)
}

fn parse_raw(
    raw: &str,
    path: &Path,
    base: &Path,
    root: &Path,
    discover_all: bool,
) -> Result<KnowledgeDoc> {
    let (meta, body) = split_frontmatter(raw);
    let body = body.trim().to_string();
    let slug = slug_of(path, base);
    let title = meta_text(&meta, "title")
        .filter(|title| !title.is_empty())
        .or_else(|| first_heading(&body))
        .unwrap_or_else(|| {
            path.file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_else(|| slug.clone())
        });
    let tags = meta_list(&meta, &["tags"]);
    let front_skills = dedupe(
        meta_list(&meta, &["skills", "related", "relacionadas", "links"])
            .into_iter()
            .map(|item| normalize_skill_ref(&item)),
    );
    let front_refs = meta_list(
        &meta,
        &["refs", "references", "referencias", "examples", "ejemplos"],
    );
    let (inline_skills, inline_refs) = extract_inline_links(&body);
    let linked_skills = dedupe(
        front_skills
            .into_iter()
            .chain(inline_skills)
            .filter(|skill| !skill.is_empty() && skill != &slug),
    );
    let refs = dedupe(front_refs.into_iter().chain(inline_refs));
    let resolved_refs = resolve_refs(path, root, &refs, discover_all);
    Ok(KnowledgeDoc {
        slug,
        path: path.to_path_buf(),
        title,
        tags,
        linked_skills,
        refs,
        resolved_refs,
        body,
    })
}

pub(crate) fn format_markdown(
    body: &str,
    title: &str,
    tags: &[String],
    skills: &[String],
    refs: &[String],
) -> String {
    let (existing, clean_body) = split_frontmatter(body);
    let final_title = {
        let given = title.trim();
        if given.is_empty() {
            meta_text(&existing, "title").unwrap_or_default()
        } else {
            given.to_string()
        }
    };
    let final_tags = dedupe(
        meta_list(&existing, &["tags"])
            .into_iter()
            .chain(tags.iter().cloned()),
    );
    let final_skills = dedupe(
        meta_list(&existing, &["skills", "related", "relacionadas"])
            .into_iter()
            .chain(skills.iter().cloned())
            .map(|item| normalize_skill_ref(&item)),
    );
    let final_refs = dedupe(
        meta_list(&existing, &["refs", "references", "referencias"])
            .into_iter()
            .chain(refs.iter().cloned()),
    );
    let clean_body = clean_body.trim();
    if final_title.is_empty()
        && final_tags.is_empty()
        && final_skills.is_empty()
        && final_refs.is_empty()
    {
        return if clean_body.is_empty() {
            String::new()
        } else {
            format!("{clean_body}\n")
        };
    }
    let mut lines = vec!["---".to_string()];
    if !final_title.is_empty() {
        lines.push(format!("title: \"{}\"", final_title.replace('"', "\\\"")));
    }
    if !final_tags.is_empty() {
        lines.push(format!("tags: [{}]", final_tags.join(", ")));
    }
    if !final_skills.is_empty() {
        lines.push(format!("skills: [{}]", final_skills.join(", ")));
    }
    if !final_refs.is_empty() {
        lines.push(format!("refs: [{}]", final_refs.join(", ")));
    }
    lines.push("---".to_string());
    if clean_body.is_empty() {
        format!("{}\n", lines.join("\n"))
    } else {
        format!("{}\n\n{clean_body}\n", lines.join("\n"))
    }
}

fn split_frontmatter(raw: &str) -> (HashMap<String, MetaValue>, String) {
    let normalized = raw.replace("\r\n", "\n");
    if !normalized.starts_with("---\n") {
        return (HashMap::new(), normalized);
    }
    let (header, mut body) = match normalized[4..].find("\n---\n") {
        Some(relative) => {
            let end = 4 + relative;
            let header = normalized[4..end].to_string();
            let body = if end + 5 <= normalized.len() {
                normalized[end + 5..].to_string()
            } else {
                String::new()
            };
            (header, body)
        }
        None if normalized.ends_with("\n---") => {
            let end = normalized.len() - 4;
            (normalized[4..end].to_string(), String::new())
        }
        None => return (HashMap::new(), normalized),
    };
    if body.starts_with('\n') {
        body = body.trim_start_matches('\n').to_string();
    }
    (parse_header(&header), body)
}

fn parse_header(header: &str) -> HashMap<String, MetaValue> {
    let mut meta = HashMap::new();
    let mut current_list: Option<String> = None;
    for line in header.lines() {
        let stripped = line.trim();
        if stripped.is_empty() || stripped.starts_with('#') {
            continue;
        }
        if let Some(item) = stripped.strip_prefix("- ") {
            if let Some(key) = &current_list {
                let item = item.trim().trim_matches(['"', '\'']).to_string();
                if !item.is_empty() {
                    push_list(&mut meta, key, item);
                }
            }
            continue;
        }
        let Some(first) = line.chars().next() else {
            continue;
        };
        if first.is_whitespace() {
            continue;
        }
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let key = key.trim().to_lowercase();
        let value = value.trim();
        current_list = None;
        if value.is_empty() {
            meta.insert(key.clone(), MetaValue::List(Vec::new()));
            current_list = Some(key);
        } else if value.starts_with('[') && value.ends_with(']') && value.len() >= 2 {
            meta.insert(key, MetaValue::List(parse_csv(&value[1..value.len() - 1])));
        } else {
            meta.insert(
                key,
                MetaValue::Text(value.trim_matches(['"', '\'']).to_string()),
            );
        }
    }
    meta
}

fn push_list(meta: &mut HashMap<String, MetaValue>, key: &str, item: String) {
    match meta.get_mut(key) {
        Some(MetaValue::List(items)) => items.push(item),
        _ => {
            meta.insert(key.to_string(), MetaValue::List(vec![item]));
        }
    }
}

fn meta_text(meta: &HashMap<String, MetaValue>, key: &str) -> Option<String> {
    match meta.get(key) {
        Some(MetaValue::Text(text)) => Some(text.clone()),
        _ => None,
    }
}

fn meta_list(meta: &HashMap<String, MetaValue>, keys: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    for key in keys {
        match meta.get(*key) {
            Some(MetaValue::List(items)) => out.extend(items.iter().cloned()),
            Some(MetaValue::Text(text)) => out.extend(parse_csv(text)),
            None => {}
        }
    }
    dedupe(out)
}

fn first_heading(body: &str) -> Option<String> {
    for line in body.lines() {
        let trimmed = line.trim();
        let Some(rest) = trimmed.strip_prefix('#') else {
            continue;
        };
        if rest.starts_with('#') || !rest.starts_with(char::is_whitespace) {
            continue;
        }
        let heading = rest.trim();
        if !heading.is_empty() {
            return Some(heading.to_string());
        }
    }
    None
}

pub(crate) fn slug_of(path: &Path, base: &Path) -> String {
    let relative = path.strip_prefix(base).unwrap_or(path);
    let mut slug = relative.to_string_lossy().replace('\\', "/");
    if slug.to_ascii_lowercase().ends_with(".md") {
        slug.truncate(slug.len() - 3);
    }
    slug
}

fn extract_inline_links(body: &str) -> (Vec<String>, Vec<String>) {
    let stripped = strip_fences(body);
    let mut skills = Vec::new();
    let mut refs = Vec::new();
    for target in wiki_targets(&stripped) {
        classify_target(&target, false, &mut skills, &mut refs);
    }
    for target in markdown_targets(&stripped) {
        if target.contains("://") || target.starts_with('#') {
            continue;
        }
        classify_target(&target, true, &mut skills, &mut refs);
    }
    (dedupe(skills), dedupe(refs))
}

fn classify_target(
    target: &str,
    markdown_link: bool,
    skills: &mut Vec<String>,
    refs: &mut Vec<String>,
) {
    let normalized = target.trim().replace('\\', "/");
    if normalized.is_empty() {
        return;
    }
    let as_path = Path::new(&normalized);
    if is_media_file(as_path) {
        refs.push(normalized);
        return;
    }
    if markdown_link {
        if !normalized.to_ascii_lowercase().ends_with(".md") {
            return;
        }
        let stem = Path::new(&normalized)
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default();
        let skill = normalize_skill_ref(&stem);
        if !skill.is_empty() {
            skills.push(skill);
        }
        return;
    }
    let skill = normalize_skill_ref(&normalized);
    if !skill.is_empty() {
        skills.push(skill);
    }
}

fn strip_fences(input: &str) -> String {
    let mut out = String::new();
    let mut rest = input;
    while let Some(start) = rest.find("```") {
        out.push_str(&rest[..start]);
        rest = &rest[start + 3..];
        if let Some(end) = rest.find("```") {
            rest = &rest[end + 3..];
        } else {
            return out;
        }
    }
    out.push_str(rest);
    out
}

fn wiki_targets(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("[[") {
        rest = &rest[start + 2..];
        let Some(end) = rest.find("]]") else {
            break;
        };
        let inner = &rest[..end];
        rest = &rest[end + 2..];
        let target = inner.split(['#', '|']).next().unwrap_or("").trim();
        if !target.is_empty() {
            out.push(target.to_string());
        }
    }
    out
}

fn markdown_targets(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        rest = &rest[open + 1..];
        let Some(close) = rest.find(']') else {
            break;
        };
        let after = &rest[close + 1..];
        if let Some(url_part) = after.strip_prefix('(') {
            let url_len = url_part
                .find(|ch: char| ch == ')' || ch.is_whitespace())
                .unwrap_or(url_part.len());
            let url = url_part[..url_len].trim();
            if !url.is_empty() {
                out.push(url.to_string());
            }
            rest = if url_len < url_part.len() {
                &url_part[url_len..]
            } else {
                ""
            };
        } else {
            rest = after;
        }
    }
    out
}

fn resolve_refs(
    doc_path: &Path,
    root: &Path,
    declared: &[String],
    discover_all: bool,
) -> Vec<PathBuf> {
    let doc_dir = doc_path.parent().unwrap_or(Path::new(""));
    let doc_stem = doc_path
        .file_stem()
        .map(|stem| stem.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let mut resolved = Vec::new();
    for reference in declared {
        let clean = reference.trim();
        if clean.is_empty() {
            continue;
        }
        let raw = PathBuf::from(clean);
        let candidates = if raw.is_absolute() {
            vec![raw]
        } else {
            vec![
                doc_dir.join(clean),
                doc_dir.join("refs").join(clean),
                root.join(clean),
            ]
        };
        if let Some(found) = candidates.into_iter().find(|candidate| candidate.is_file()) {
            resolved.push(found);
        }
    }
    let refs_dir = doc_dir.join("refs");
    if refs_dir.is_dir()
        && let Ok(entries) = std::fs::read_dir(&refs_dir)
    {
        let mut names = entries.filter_map(|entry| entry.ok()).collect::<Vec<_>>();
        names.sort_by_key(|entry| entry.file_name());
        for entry in names {
            let full = entry.path();
            if !full.is_file() || !is_media_file(&full) {
                continue;
            }
            let stem = full
                .file_stem()
                .map(|stem| stem.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            let matches = discover_all
                || stem == doc_stem
                || stem.starts_with(&format!("{doc_stem}_"))
                || stem.starts_with(&format!("{doc_stem}-"));
            if matches {
                resolved.push(full);
            }
        }
    }
    let mut seen = std::collections::HashSet::new();
    resolved
        .into_iter()
        .filter(|path| seen.insert(path_key(path)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_frontmatter_se_mezcla_y_las_vallas_no_cuentan() {
        let body = "\
---
title: \"Viejo\"
tags: [base]
skills:
  - idle
---

Ver [[general]] y ![pose](refs/pose.png).

```
[[no_contar]]
```

[otra](notas/extra.md)
";
        let written = format_markdown(body, "Nuevo", &["salto".into()], &["character".into()], &[]);
        assert!(written.starts_with("---\n"));
        assert!(written.contains("title: \"Nuevo\""));
        assert!(written.contains("tags: [base, salto]"));
        assert!(written.contains("skills: [idle, character]"));
        assert!(!written.contains("Viejo"));
        let (meta, clean) = split_frontmatter(&written);
        assert_eq!(meta_text(&meta, "title").as_deref(), Some("Nuevo"));
        assert!(clean.contains("[[general]]"));
        assert!(clean.contains("no_contar"));

        let doc = parse_raw(
            &written,
            Path::new("skills/corte.md"),
            Path::new("skills"),
            Path::new("root"),
            false,
        )
        .unwrap();
        assert_eq!(doc.slug, "corte");
        assert_eq!(doc.title, "Nuevo");
        assert!(doc.linked_skills.contains(&"general".to_string()));
        assert!(doc.linked_skills.contains(&"extra".to_string()));
        assert!(!doc.linked_skills.iter().any(|skill| skill == "no_contar"));
        assert!(
            doc.refs
                .iter()
                .any(|reference| reference.ends_with("pose.png"))
        );
    }

    #[test]
    fn un_wiki_de_imagen_no_es_una_skill() {
        let doc = parse_raw(
            "Mira [[pose.gif]] y [[idle]].\n",
            Path::new("skills/a.md"),
            Path::new("skills"),
            Path::new("root"),
            false,
        )
        .unwrap();
        assert_eq!(doc.linked_skills, vec!["idle".to_string()]);
        assert_eq!(doc.refs, vec!["pose.gif".to_string()]);
        assert_eq!(media_kind(Path::new("pose.gif")), MediaKind::Image);
        assert_eq!(media_kind(Path::new("toma.mp4")), MediaKind::Video);
        assert_eq!(
            media_kind(Path::new("sprite.aseprite")),
            MediaKind::Aseprite
        );
    }
}
