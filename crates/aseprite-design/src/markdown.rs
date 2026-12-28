use super::{Bone, Changes, Fields, Result, Structure, key, single, sprite_state};
use aseprite_format::SpriteFile;
use serde_json::Value;
use std::collections::BTreeMap;

const SECTIONS: [&str; 14] = [
    "Trabajo",
    "Sujeto",
    "Identidad y sujeto",
    "Estilo",
    "Proporciones",
    "Paleta",
    "Animación",
    "Estructura",
    "Estado del sprite",
    "Referencias",
    "Pendientes",
    "Decisiones",
    "Reglas y decisiones",
    "Registro",
];
const MEASURED: &str = "- Medición MCP: ";

#[derive(Default)]
struct Section<'a> {
    end: usize,
    lines: Vec<(usize, &'a str)>,
}

pub struct Document<'a> {
    text: &'a str,
    sections: BTreeMap<&'a str, Section<'a>>,
    pub master: Option<String>,
    pub filename: Option<String>,
    pub fields: Fields,
    pub structure: Option<Structure>,
    is_master: bool,
}

fn bullet(line: &str) -> Option<(&str, &str)> {
    let (k, v) = line.trim().strip_prefix("- ")?.split_once(':')?;
    Some((k.trim(), v.trim()))
}

fn row(line: &str) -> Option<Vec<&str>> {
    let body = line.trim().strip_prefix('|')?.strip_suffix('|')?;
    Some(body.split('|').map(str::trim).collect())
}

fn scalar(s: &str) -> Value {
    match serde_json::from_str(s) {
        Ok(v @ (Value::Bool(_) | Value::Number(_))) => v,
        _ => Value::String(s.to_string()),
    }
}

impl<'a> Document<'a> {
    pub fn parse(text: &'a str, is_master: bool) -> Result<Self> {
        if text.contains('\0') {
            return Err("El diseño contiene bytes nulos".into());
        }
        let mut sections = BTreeMap::new();
        let mut current = None;
        let mut fence = None;
        let mut comment = false;
        let mut end = 0;
        for (i, raw) in text.lines().enumerate() {
            end = i + 1;
            let line = raw.trim_start_matches('\u{feff}').trim();
            if let Some((ch, n)) = fence {
                if line.len() >= n && line.chars().all(|c| c == ch) {
                    fence = None;
                }
                continue;
            }
            if comment {
                comment = !line.contains("-->");
                continue;
            }
            if line.starts_with("```") || line.starts_with("~~~") {
                let ch = line.as_bytes()[0] as char;
                fence = Some((ch, line.chars().take_while(|&c| c == ch).count()));
                continue;
            }
            if let Some((_, tail)) = line.split_once("<!--") {
                comment = !tail.contains("-->");
            }
            let visible = line.split("<!--").next().unwrap_or("").trim_end();
            if let Some(title) = visible.strip_prefix("## ") {
                if let Some(name) = current.take() {
                    let section: &mut Section = sections.get_mut(name).unwrap();
                    section.end = i;
                }
                let name = title.trim();
                if SECTIONS.contains(&name) {
                    if sections.insert(name, Section::default()).is_some() {
                        return Err(format!("Sección '{name}' repetida en línea {}", i + 1));
                    }
                    current = Some(name);
                }
            } else if !visible.is_empty()
                && let Some(name) = current
            {
                sections.get_mut(name).unwrap().lines.push((i, visible));
            }
        }
        if comment || fence.is_some() {
            return Err("Comentario o bloque de código sin cerrar".into());
        }
        if let Some(name) = current {
            sections.get_mut(name).unwrap().end = end;
        }
        let mut doc = Self {
            text,
            sections,
            master: None,
            filename: None,
            fields: Fields::default(),
            structure: None,
            is_master,
        };
        let prose = |name: &str| {
            let lines = &doc.sections.get(name)?.lines;
            (!lines.is_empty())
                .then(|| lines.iter().map(|&(_, s)| s).collect::<Vec<_>>().join("\n"))
        };
        doc.fields.subject = prose(if is_master {
            "Identidad y sujeto"
        } else {
            "Sujeto"
        });
        doc.fields.proportions = prose("Proporciones");
        doc.fields.animation = prose("Animación");
        let mut bones = Vec::new();
        let mut meta = BTreeMap::new();
        for (name, section) in &doc.sections {
            for &(i, line) in &section.lines {
                let duplicate = || format!("Campo repetido en {name}, línea {}", i + 1);
                match *name {
                    "Trabajo" | "Estructura" => {
                        if let Some((k, v)) = bullet(line)
                            && meta.insert((*name, k.to_lowercase()), v).is_some()
                        {
                            return Err(duplicate());
                        }
                        if *name == "Estructura"
                            && let Some(cells) = row(line)
                            && !header(&cells, "Hueso")
                        {
                            bones.push(
                                Bone::parse(&cells)
                                    .map_err(|e| format!("{e} en línea {}", i + 1))?,
                            );
                        }
                    }
                    "Estilo" => {
                        if let Some((k, v)) = bullet(line)
                            && doc
                                .fields
                                .style
                                .insert(key(k)?.to_owned(), scalar(v))
                                .is_some()
                        {
                            return Err(duplicate());
                        }
                    }
                    "Paleta" => {
                        if let Some(cells) = row(line)
                            && !header(&cells, "Uso")
                        {
                            let [k, v] = cells.as_slice() else {
                                return Err(format!("Paleta inválida en línea {}", i + 1));
                            };
                            if doc
                                .fields
                                .palette
                                .insert(key(k)?.into(), v.to_string())
                                .is_some()
                            {
                                return Err(duplicate());
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        let field = |section: &str, k: &str| {
            meta.get(&(section, k.to_owned()))
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string())
        };
        doc.master = field("Trabajo", "master");
        doc.filename = field("Trabajo", "archivo");
        if is_master
            && (doc.master.is_some()
                || doc.filename.is_some()
                || doc.sections.contains_key("Estructura"))
        {
            return Err(
                "Un maestro no admite otro maestro, archivo de trabajo ni estructura".into(),
            );
        }
        if !bones.is_empty() || field("Estructura", "fotograma de referencia").is_some() {
            let frame = field("Estructura", "fotograma de referencia")
                .and_then(|v| v.parse().ok())
                .ok_or("Falta el fotograma de referencia")?;
            let structure = Structure {
                frame,
                guide: field("Estructura", "guía"),
                support: field("Estructura", "apoyo fijo"),
                bones,
            };
            structure.validate(None)?;
            doc.structure = Some(structure);
        }
        Ok(doc)
    }

    fn lines(&self, name: &str) -> &[(usize, &'a str)] {
        self.sections.get(name).map_or(&[], |s| s.lines.as_slice())
    }
}

fn header(cells: &[&str], first: &str) -> bool {
    cells.first() == Some(&first) && matches!(cells.get(1), Some(&"Color" | &"Padre"))
        || cells
            .iter()
            .all(|s| s.trim_matches(':').chars().all(|c| c == '-'))
}

impl Document<'_> {
    /// Solo se reemplazan los valores solicitados. El resto conserva sus bytes.
    pub fn update(
        &self,
        changes: &Changes,
        filename: Option<&str>,
        sprite: Option<&SpriteFile>,
        log: &str,
    ) -> Result<String> {
        self.update_fields(changes, filename, sprite, log, None)
    }

    pub fn update_reference_frame(
        &self,
        frame: usize,
        filename: &str,
        sprite: &SpriteFile,
        log: &str,
    ) -> Result<String> {
        self.update_fields(
            &Changes::default(),
            Some(filename),
            Some(sprite),
            log,
            Some(frame),
        )
    }

    fn update_fields(
        &self,
        changes: &Changes,
        filename: Option<&str>,
        sprite: Option<&SpriteFile>,
        log: &str,
        reference_frame: Option<usize>,
    ) -> Result<String> {
        if self.is_master
            && (changes.master.is_some()
                || changes.structure.is_some()
                || changes.fields.animation.is_some()
                || filename.is_some())
        {
            return Err("Estos campos son exclusivos de un trabajo".into());
        }
        let nl = if self.text.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        let mut lines: Vec<String> = self
            .text
            .split_inclusive('\n')
            .map(str::to_string)
            .collect();
        let mut additions: BTreeMap<usize, String> = BTreeMap::new();
        let mut new_sections = Vec::<&str>::new();
        let end = lines.len() + 1;
        let mut add = |section: &'static str, value: String| {
            let at = self.sections.get(section).map_or(end, |s| {
                if section == "Paleta"
                    && let Some((i, _)) = s.lines.iter().rev().find(|(_, line)| row(line).is_some())
                {
                    return i + 1;
                }
                s.end
            });
            let extra = additions.entry(at).or_default();
            if !self.sections.contains_key(section) && !new_sections.contains(&section) {
                new_sections.push(section);
                extra.push_str(&format!("{nl}## {section}{nl}"));
            }
            extra.push_str(&value);
            extra.push_str(nl);
        };
        let mut replace = |index: usize, old: &str, new: &str| {
            lines[index] = lines[index].replacen(old, new, 1);
        };
        let fields = &changes.fields;
        fields.values()?;
        for (name, value) in [
            (
                if self.is_master {
                    "Identidad y sujeto"
                } else {
                    "Sujeto"
                },
                &fields.subject,
            ),
            ("Proporciones", &fields.proportions),
            ("Animación", &fields.animation),
        ] {
            if let Some(v) = value {
                let v = single(v)?;
                if v.starts_with('#') || v.starts_with("~~~") || v.starts_with("```") {
                    return Err("El texto no debe crear encabezados ni bloques".into());
                }
                match self.lines(name) {
                    [] => add(name, v.into()),
                    &[(i, line)] => replace(i, line, v),
                    _ => {
                        return Err(format!(
                            "'{name}' contiene varias líneas manuales. Concreta el cambio en el documento."
                        ));
                    }
                }
            }
        }
        let mut set_field = |name: &'static str, k: &str, v: &str| {
            if let Some(&(i, line)) = self.lines(name).iter().find(|(_, line)| {
                bullet(line).is_some_and(|(old, _)| {
                    if name == "Trabajo" {
                        old.eq_ignore_ascii_case(k)
                    } else {
                        old == k
                    }
                })
            }) {
                let (prefix, old) = line.split_once(':').unwrap();
                let gap = if old.trim().is_empty() {
                    " "
                } else {
                    &old[..old.len() - old.trim_start().len()]
                };
                replace(i, line, &format!("{prefix}:{gap}{v}"));
            } else {
                add(name, format!("- {k}: {v}"));
            }
        };
        if let Some(file) = filename {
            set_field("Trabajo", "archivo", single(file)?);
        }
        if let Some(frame) = reference_frame {
            let mut structure = self
                .structure
                .clone()
                .ok_or("No hay estructura que renumerar")?;
            structure.frame = frame;
            structure.validate(sprite)?;
            set_field("Estructura", "fotograma de referencia", &frame.to_string());
        }
        if let Some(master) = &changes.master {
            if !master.is_empty() {
                single(master)?;
            }
            set_field("Trabajo", "master", master.trim());
        }
        for (name, value) in &fields.style {
            let v = value
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| value.to_string());
            if !v.is_empty() {
                single(&v)?;
            }
            set_field("Estilo", key(name)?, v.trim());
        }
        if !fields.palette.is_empty()
            && !self
                .lines("Paleta")
                .iter()
                .any(|(_, line)| row(line).is_some())
        {
            add("Paleta", format!("| Uso | Color |{nl}| --- | --- |"));
        }
        for (k, v) in &fields.palette {
            let k = key(k)?;
            let v = single(v)?;
            if v.contains('|') {
                return Err("Color de paleta inválido".into());
            }
            if let Some(&(i, line)) = self.lines("Paleta").iter().find(|(_, line)| {
                row(line).is_some_and(|r| r.first() == Some(&k) && !header(&r, "Uso"))
            }) {
                let (left, old) = line.strip_suffix('|').unwrap().rsplit_once('|').unwrap();
                let cell = if old.trim().is_empty() {
                    format!(" {v} ")
                } else {
                    old.replacen(old.trim(), v, 1)
                };
                replace(i, line, &format!("{left}|{cell}|"));
            } else {
                add("Paleta", format!("| {k} | {v} |"));
            }
        }
        if let Some(structure) = &changes.structure {
            structure.validate(sprite)?;
            for &(i, line) in self.lines("Estructura") {
                if row(line).is_some()
                    || bullet(line).is_some_and(|(k, _)| {
                        matches!(k, "guía" | "apoyo fijo" | "fotograma de referencia")
                    })
                {
                    replace(i, line, "");
                }
            }
            add("Estructura", structure.lines()?.join(nl));
        }
        for (section, value) in [
            ("Referencias", &changes.reference),
            ("Pendientes", &changes.pending),
            (
                if self.is_master {
                    "Reglas y decisiones"
                } else {
                    "Decisiones"
                },
                &changes.decision,
            ),
        ] {
            if let Some(v) = value {
                let v = single(v)?;
                let entry = match section {
                    "Pendientes" => format!("- [ ] {v}"),
                    "Referencias" => format!("- {v}"),
                    _ => format!("- {} — {v}", log.split('T').next().unwrap_or(log)),
                };
                add(section, entry);
            }
        }
        if let Some(sprite) = sprite {
            let line = format!("{MEASURED}{}", sprite_state(sprite));
            let mut measured = self
                .lines("Estado del sprite")
                .iter()
                .filter(|(_, l)| l.starts_with(MEASURED));
            if let Some(&(i, old)) = measured.next() {
                if measured.next().is_some() {
                    return Err("Mediciones MCP duplicadas".into());
                }
                replace(i, old, &line);
            } else {
                add("Estado del sprite", line);
            }
        }
        add("Registro", format!("- {}", single(log)?));
        let mut out = String::new();
        for i in 0..=end {
            if let Some(extra) = additions.get(&i) {
                if !out.is_empty() && !out.ends_with('\n') {
                    out.push_str(nl);
                }
                out.push_str(if out.is_empty() {
                    extra.trim_start_matches(nl)
                } else {
                    extra
                });
            }
            if let Some(line) = lines.get(i) {
                out.push_str(line);
            }
        }
        Document::parse(&out, self.is_master)?;
        Ok(out)
    }
}
