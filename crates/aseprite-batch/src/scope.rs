use crate::Result;
use aseprite_format::{CelContent, Rect, SpriteFile};
use serde_json::Value;

pub(crate) struct Scope {
    layer: usize,
    first: usize,
    last: usize,
    regions: Vec<Rect>,
}

fn rect(s: &SpriteFile, x: i32, y: i32, width: u32, height: u32) -> Result<Rect> {
    if x < 0
        || y < 0
        || width == 0
        || height == 0
        || x as u64 + width as u64 > s.width as u64
        || y as u64 + height as u64 > s.height as u64
    {
        return Err("Región fuera del lienzo".into());
    }
    Ok(Rect::new(x, y, width, height))
}

impl Scope {
    pub fn from_params(s: &SpriteFile, tool: &str, p: &Value) -> Result<Option<Self>> {
        let Some(frame) = p["frame"].as_u64() else {
            return Ok(None);
        };
        let layer = p["target_layer_index"]
            .as_u64()
            .or(p["layer_index"].as_u64())
            .ok_or("Falta la capa")? as usize
            - 1;
        let first = p["target_frame"].as_u64().unwrap_or(frame) as usize;
        let last = match p["end_frame"].as_u64() {
            Some(0) => s.frames.len(),
            Some(n) => n as usize,
            None => first,
        };
        if frame == 0
            || frame as usize > s.frames.len()
            || first < 1
            || last < first
            || last > s.frames.len()
        {
            return Err("Fotograma fuera de rango".into());
        }
        for (i, f) in s.frames.iter().enumerate() {
            for c in &f.cels {
                if c.layer_index as usize == layer
                    && let CelContent::Linked { target_frame } = c.content
                    && ((first..=last).contains(&(i + 1))
                        || (first..=last).contains(&(target_frame as usize + 1)))
                {
                    return Err(format!(
                        "Celda vinculada entre los fotogramas {} y {}",
                        target_frame as usize + 1,
                        i + 1
                    )
                    .into());
                }
            }
        }
        let mut regions = Vec::new();
        if let Some(spec) = p["region"].as_str() {
            let r = Rect::parse(spec)?.ok_or("Región vacía")?;
            regions.push(rect(s, r.x, r.y, r.width, r.height)?);
        }
        if matches!(
            tool,
            "copy_region" | "move_region" | "erase_region" | "dither"
        ) && !p["width"].is_null()
        {
            let w = p["width"].as_u64().ok_or("Falta el ancho")? as u32;
            let h = p["height"].as_u64().ok_or("Falta el alto")? as u32;
            let xy = |k: &str| p[k].as_i64().map(|n| n as i32).ok_or("Faltan coordenadas");
            let source = rect(s, xy("x")?, xy("y")?, w, h)?;
            if tool != "copy_region" {
                regions.push(source);
            }
            if matches!(tool, "copy_region" | "move_region") {
                regions.push(rect(s, xy("dest_x")?, xy("dest_y")?, w, h)?);
            }
        }
        Ok(Some(Self {
            layer,
            first,
            last,
            regions,
        }))
    }

    pub fn verify(&self, old: &SpriteFile, new: &SpriteFile) -> Result<()> {
        if old.width != new.width
            || old.height != new.height
            || old.color_mode != new.color_mode
            || old.transparent_index != new.transparent_index
            || old.layers != new.layers
            || old.tags != new.tags
            || old.frames.len() != new.frames.len()
            || old.palette != new.palette
            || old.slices != new.slices
        {
            return Err("El resultado altera la estructura o la paleta fuera del alcance".into());
        }
        for (i, (a, b)) in old.frames.iter().zip(&new.frames).enumerate() {
            let active = (self.first..=self.last).contains(&(i + 1));
            let outside =
                |c: &&aseprite_format::Cel| !active || c.layer_index as usize != self.layer;
            if a.duration_ms != b.duration_ms
                || a.cels
                    .iter()
                    .filter(outside)
                    .ne(b.cels.iter().filter(outside))
            {
                return Err(format!(
                    "El resultado altera otra celda o el tiempo del fotograma {}",
                    i + 1
                )
                .into());
            }
            if active && !self.regions.is_empty() {
                let path = &old.layers[self.layer].full_path;
                let left = old.read_raw_layer_cel(i + 1, path)?;
                let right = new.read_raw_layer_cel(i + 1, path)?;
                for (pos, (l, r)) in left.pixels.iter().zip(&right.pixels).enumerate() {
                    if l == r {
                        continue;
                    }
                    let x = (pos % old.width as usize) as i32;
                    let y = (pos / old.width as usize) as i32;
                    if !self.regions.iter().any(|area| {
                        x >= area.x
                            && y >= area.y
                            && x < area.x + area.width as i32
                            && y < area.y + area.height as i32
                    }) {
                        return Err(format!("Cambio fuera del área autorizada en ({x},{y})").into());
                    }
                }
            }
        }
        Ok(())
    }
}
