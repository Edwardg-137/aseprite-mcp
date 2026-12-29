//! Interpretación y edición selectiva de diseños en memoria.
mod markdown;
mod structure;

use aseprite_format::SpriteFile;
pub use markdown::Document;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
pub use structure::{Bone, Structure};

type Result<T> = std::result::Result<T, String>;

#[derive(Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Fields {
    pub subject: Option<String>,
    pub proportions: Option<String>,
    pub animation: Option<String>,
    /// Custom style traits. Each value is a string, number, or boolean.
    pub style: BTreeMap<String, Value>,
    /// Colors keyed by their intended use.
    pub palette: BTreeMap<String, String>,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Changes {
    /// Local filename of the master. An empty string removes the link.
    pub master: Option<String>,
    #[serde(flatten)]
    pub fields: Fields,
    /// Decision and rationale to append to the history.
    pub decision: Option<String>,
    pub reference: Option<String>,
    pub pending: Option<String>,
    pub structure: Option<Structure>,
}

fn single(text: &str) -> Result<&str> {
    let text = text.trim();
    if text.is_empty()
        || text.contains(['\n', '\r', '\0'])
        || text.contains("<!--")
        || text.contains("-->")
    {
        return Err("Se esperaba una sola línea de texto sin comentarios HTML".into());
    }
    Ok(text)
}

fn key(text: &str) -> Result<&str> {
    let text = single(text)?;
    if text.contains(['|', ':']) {
        return Err(format!("Clave inválida '{text}'"));
    }
    Ok(text)
}

impl Fields {
    fn values(&self) -> Result<BTreeMap<String, Value>> {
        let mut values = BTreeMap::new();
        for (k, v) in [
            ("subject", &self.subject),
            ("proportions", &self.proportions),
            ("animation", &self.animation),
        ] {
            if let Some(text) = v
                && !text.trim().is_empty()
            {
                values.insert(k.to_string(), json!(text));
            }
        }
        for (name, v) in &self.style {
            if v.is_array() || v.is_object() || v.is_null() {
                return Err(format!("Rasgo inválido '{name}'"));
            }
            if !v.as_str().is_some_and(|s| s.trim().is_empty()) {
                values.insert(format!("style.{}", key(name)?), v.clone());
            }
        }
        for (name, v) in &self.palette {
            if !v.trim().is_empty() {
                values.insert(format!("palette.{}", key(name)?), json!(v));
            }
        }
        Ok(values)
    }
}

/// Las excepciones de la solicitud existen solo en este resultado.
pub fn resolve(
    request: &Fields,
    twin: Option<&Fields>,
    master: Option<&Fields>,
) -> Result<BTreeMap<String, Value>> {
    let mut effective = BTreeMap::new();
    for (source, fields) in [
        ("master", master),
        ("twin", twin),
        ("request", Some(request)),
    ] {
        if let Some(fields) = fields {
            for (name, value) in fields.values()? {
                effective.insert(name, json!({"value":value,"source":source}));
            }
        }
    }
    Ok(effective)
}

/// Información técnica independiente de las reglas artísticas.
pub fn sprite_state(sprite: &SpriteFile) -> String {
    let layers = sprite
        .layers
        .iter()
        .map(|l| l.full_path.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let times = sprite
        .frames
        .iter()
        .map(|f| f.duration_ms.to_string())
        .collect::<Vec<_>>()
        .join(", ");
    let tags = sprite
        .tags
        .iter()
        .map(|t| {
            format!(
                "{} {}–{} ({})",
                t.name,
                t.from_frame,
                t.to_frame,
                t.direction.as_str()
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "{} × {} px · {} · capas [{}] · fotogramas [{}] · duración (ms) [{}] · etiquetas [{}]",
        sprite.width,
        sprite.height,
        sprite.color_mode.as_str(),
        layers,
        sprite.frames.len(),
        times,
        tags
    )
    .replace(['\n', '\r', '\0'], " ")
    .replace('<', "&lt;")
    .replace('>', "&gt;")
}
