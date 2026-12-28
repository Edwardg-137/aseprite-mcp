use super::{Result, single};
use aseprite_format::SpriteFile;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Bone {
    pub name: String,
    pub parent: Option<String>,
    pub pivot: [i32; 2],
    pub end: [i32; 2],
    pub layer: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Structure {
    #[schemars(range(min = 1))]
    pub frame: usize,
    pub guide: Option<String>,
    pub support: Option<String>,
    #[schemars(length(min = 1))]
    pub bones: Vec<Bone>,
}

fn point(s: &str) -> Result<[i32; 2]> {
    let invalid = || format!("Coordenada inválida '{s}'");
    let (x, y) = s
        .strip_prefix('(')
        .and_then(|s| s.strip_suffix(')'))
        .and_then(|s| s.split_once(','))
        .ok_or_else(invalid)?;
    Ok([
        x.trim().parse().map_err(|_| invalid())?,
        y.trim().parse().map_err(|_| invalid())?,
    ])
}

impl Bone {
    pub(crate) fn parse(row: &[&str]) -> Result<Self> {
        let [name, parent, pivot, end, layer] = row else {
            return Err("Se esperaban cinco columnas en Estructura".into());
        };
        let optional = |s: &str| (!matches!(s, "" | "—" | "-")).then(|| s.to_string());
        Ok(Self {
            name: name.to_string(),
            parent: optional(parent),
            pivot: point(pivot)?,
            end: point(end)?,
            layer: optional(layer),
        })
    }
}

impl Structure {
    pub fn validate(&self, sprite: Option<&SpriteFile>) -> Result<()> {
        if self.frame == 0 || sprite.is_some_and(|s| self.frame > s.frames.len()) {
            return Err("Fotograma de referencia fuera de rango".into());
        }
        let mut parents = HashMap::new();
        let mut layers = HashSet::new();
        for b in &self.bones {
            for text in [Some(&b.name), b.parent.as_ref(), b.layer.as_ref()]
                .into_iter()
                .flatten()
            {
                if single(text)? != text || text.contains('|') || matches!(text.as_str(), "-" | "—")
                {
                    return Err(format!("Nombre inválido '{text}'"));
                }
            }
            if parents.insert(&b.name, b.parent.as_ref()).is_some() {
                return Err(format!("Hueso repetido '{}'", b.name));
            }
            if let Some(layer) = &b.layer
                && let Some(sprite) = sprite
            {
                let index = sprite.find_layer(layer).map_err(|e| e.to_string())?;
                if !layers.insert(index) {
                    return Err(format!("La capa '{layer}' tiene más de un vínculo"));
                }
            }
        }
        if parents.values().filter(|p| p.is_none()).count() != 1 {
            return Err("La estructura necesita una raíz única".into());
        }
        let mut done = HashSet::new();
        for &name in parents.keys() {
            let mut chain = HashSet::new();
            let mut next = Some(name);
            while let Some(n) = next {
                if done.contains(n) {
                    break;
                }
                if !chain.insert(n) {
                    return Err(format!("Ciclo en el hueso '{n}'"));
                }
                next = *parents
                    .get(n)
                    .ok_or_else(|| format!("Padre inexistente '{n}'"))?;
            }
            done.extend(chain);
        }
        Ok(())
    }

    pub(crate) fn lines(&self) -> Result<Vec<String>> {
        let mut lines = vec![format!("- fotograma de referencia: {}", self.frame)];
        for (label, value) in [("guía", &self.guide), ("apoyo fijo", &self.support)] {
            if let Some(s) = value {
                lines.push(format!("- {label}: {}", single(s)?));
            }
        }
        lines.push(String::new());
        lines.push("| Hueso | Padre | Pivote | Extremo | Capa |".into());
        lines.push("| --- | --- | --- | --- | --- |".into());
        for b in &self.bones {
            lines.push(format!(
                "| {} | {} | ({}, {}) | ({}, {}) | {} |",
                b.name,
                b.parent.as_deref().unwrap_or("—"),
                b.pivot[0],
                b.pivot[1],
                b.end[0],
                b.end[1],
                b.layer.as_deref().unwrap_or("—")
            ));
        }
        Ok(lines)
    }
}
