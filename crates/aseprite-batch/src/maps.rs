use crate::Result;
use aseprite_design::Document;
use aseprite_format::{
    Cel, CelContent, ColorMode, LayerKind, Rect, Rgba, Slice, SliceKey, SpriteFile, TilemapData,
    Tileset,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashSet;

const MAX_EDITS: usize = 8192;
const TILE_ID_MASK: u32 = 0x1fff_ffff;

pub(super) enum Maps {
    Create {
        name: String,
        grid: Rect,
    },
    Place {
        layer: usize,
        frame: usize,
        cel: Cel,
    },
    Paint {
        set: usize,
        tile: usize,
        bytes: Vec<u8>,
    },
    Slices(Vec<Slice>),
}

#[derive(Deserialize)]
struct Pixel {
    x: usize,
    y: usize,
    color: String,
}

#[derive(Deserialize)]
struct Placement {
    col: i32,
    row: i32,
    tile_index: u32,
}

pub(super) fn plan(
    s: &SpriteFile,
    _doc: &Document<'_>,
    tool: &str,
    p: &mut Value,
) -> Result<Option<Maps>> {
    let edit = match tool {
        "create_tilemap" => {
            let name = name(&p["layer"])?;
            if name.contains('/') || s.layers.iter().any(|l| l.name == name) {
                return Err("El nombre de la capa debe ser único y no puede incluir '/'".into());
            }
            let width = p["tile_width"]
                .as_u64()
                .filter(|n| (1..=1024).contains(n))
                .ok_or("tile_width debe estar entre 1 y 1024")? as u32;
            let height = p["tile_height"]
                .as_u64()
                .filter(|n| (1..=1024).contains(n))
                .ok_or("tile_height debe estar entre 1 y 1024")? as u32;
            p["layer"] = json!(name);
            Maps::Create {
                name,
                grid: Rect::new(0, 0, width, height),
            }
        }
        "edit_tiles" => {
            let layer = s.find_layer(p["layer"].as_str().ok_or("Falta la capa del mapa")?)?;
            let set = set_index(s, layer).ok_or("La capa no tiene un tileset")?;
            let ts = &s.tilesets[set];
            if !ts.empty_zero
                || ts.tile_count == 0
                || ts.pixels_raw.is_none()
                || ts.tile_width == 0
                || ts.tile_height == 0
            {
                return Err(
                    "Se requiere un tileset incrustado con mosaico vacío en el índice 0".into(),
                );
            }
            let mut cursor = Some(layer);
            while let Some(i) = cursor {
                let l = &s.layers[i];
                if !l.flags.editable || l.flags.reference || l.flags.lock_movement {
                    return Err(format!("Capa protegida: {}", l.full_path).into());
                }
                cursor = l.parent_index;
            }
            let first = frame(s, &p["frame"], 1)?;
            p["layer"] = json!(s.layers[layer].full_path);
            p["layer_index"] = json!(layer + 1);
            p["frame"] = json!(first);
            match p["kind"]
                .as_str()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase()
                .as_str()
            {
                "place" | "colocar" | "poner"
                    if p["tile_index"].is_null()
                        && p["pixels"].is_null()
                        && p["end_frame"].is_null() =>
                {
                    p["kind"] = json!("place");
                    place(s, layer, first, ts, p)?
                }
                "paint" | "pintar" | "dibujar" if p["tiles"].is_null() => {
                    p["kind"] = json!("paint");
                    let last = frame(s, &p["end_frame"], first)?;
                    if last < first {
                        return Err("end_frame debe ser mayor o igual que frame".into());
                    }
                    paint(s, layer, set, first..=last, p)?
                }
                _ => {
                    return Err(
                        "Usa paint con tile_index y pixels, o place con tiles y un solo fotograma"
                            .into(),
                    );
                }
            }
        }
        "set_slice" => slice(s, p)?,
        _ => return Ok(None),
    };
    Ok(Some(edit))
}

fn name(value: &Value) -> Result<String> {
    let text = value.as_str().unwrap_or("").trim();
    if text.is_empty() || text.len() > u16::MAX as usize || text.chars().any(char::is_control) {
        return Err("Se requiere un nombre válido".into());
    }
    Ok(text.to_owned())
}

fn frame(s: &SpriteFile, value: &Value, default: usize) -> Result<usize> {
    if value.is_null() {
        return Ok(default);
    }
    Ok(value
        .as_u64()
        .filter(|f| (1..=s.frames.len() as u64).contains(f))
        .ok_or("Fotograma fuera de rango")? as usize)
}

fn set_index(s: &SpriteFile, layer: usize) -> Option<usize> {
    let LayerKind::Tilemap { tileset_index } = s.layers[layer].kind else {
        return None;
    };
    s.tilesets
        .get(tileset_index as usize)
        .map(|_| tileset_index as usize)
        .or_else(|| s.tilesets.iter().position(|ts| ts.id == tileset_index))
}

fn cel(s: &SpriteFile, layer: usize, frame: usize) -> Option<&Cel> {
    s.frames[frame - 1]
        .cels
        .iter()
        .find(|c| c.layer_index as usize == layer)
}

fn entries<T: for<'de> Deserialize<'de>>(value: &Value) -> Result<Vec<T>> {
    if !value
        .as_array()
        .is_some_and(|v| (1..=MAX_EDITS).contains(&v.len()))
    {
        return Err(format!("Indica de 1 a {MAX_EDITS} elementos").into());
    }
    Ok(serde_json::from_value(value.clone())?)
}

fn place(s: &SpriteFile, layer: usize, frame: usize, ts: &Tileset, p: &mut Value) -> Result<Maps> {
    for (i, f) in s.frames.iter().enumerate() {
        if f.cels.iter().any(|c| c.layer_index as usize == layer
            && matches!(c.content, CelContent::Linked { target_frame } if i + 1 == frame || target_frame as usize + 1 == frame)) {
            return Err(format!("Celda vinculada en el fotograma {}", i + 1).into());
        }
    }
    let tw = i32::from(ts.tile_width);
    let th = i32::from(ts.tile_height);
    let cols = u32::from(s.width).div_ceil(tw as u32) as i32;
    let rows = u32::from(s.height).div_ceil(th as u32) as i32;
    let placements: Vec<Placement> = entries(&p["tiles"])?;
    let mut data = TilemapData {
        width_tiles: 0,
        height_tiles: 0,
        bits_per_tile: 32,
        tile_id_mask: TILE_ID_MASK,
        x_flip_mask: 0x8000_0000,
        y_flip_mask: 0x4000_0000,
        diag_flip_mask: 0x2000_0000,
        tiles: Vec::new(),
    };
    let prior = cel(s, layer, frame);
    let (ox, oy, old) = match prior {
        Some(c) => {
            let CelContent::Tilemap(old) = &c.content else {
                return Err("La celda no es un mapa".into());
            };
            if i32::from(c.x) % tw != 0 || i32::from(c.y) % th != 0 {
                return Err("El origen de la celda no está alineado con la rejilla".into());
            }
            if (
                old.bits_per_tile,
                old.tile_id_mask,
                old.x_flip_mask,
                old.y_flip_mask,
                old.diag_flip_mask,
            ) != (
                data.bits_per_tile,
                data.tile_id_mask,
                data.x_flip_mask,
                data.y_flip_mask,
                data.diag_flip_mask,
            ) {
                return Err(
                    "El mapa usa una codificación de mosaicos distinta de la admitida por Aseprite"
                        .into(),
                );
            }
            (i32::from(c.x) / tw, i32::from(c.y) / th, Some(old))
        }
        None => (0, 0, None),
    };
    let (mut x, mut y) = (ox, oy);
    let (mut right, mut bottom) = old.map_or((cols, rows), |o| {
        (
            ox + i32::from(o.width_tiles),
            oy + i32::from(o.height_tiles),
        )
    });
    for t in &placements {
        if !(0..cols).contains(&t.col)
            || !(0..rows).contains(&t.row)
            || t.tile_index >= ts.tile_count
            || t.tile_index > TILE_ID_MASK
        {
            return Err(format!(
                "Coordenadas o tile_index fuera de rango en ({},{})",
                t.col, t.row
            )
            .into());
        }
        x = x.min(t.col);
        y = y.min(t.row);
        right = right.max(t.col + 1);
        bottom = bottom.max(t.row + 1);
    }
    data.width_tiles = u16::try_from(right - x)?;
    data.height_tiles = u16::try_from(bottom - y)?;
    let width = usize::from(data.width_tiles);
    let len = width * usize::from(data.height_tiles);
    if len > 16_777_216 {
        return Err("El mapa excede 16 777 216 mosaicos".into());
    }
    data.tiles.resize(len, 0);
    let shift = ((ox - x) as usize, (oy - y) as usize);
    if let Some(old) = old {
        let old_width = usize::from(old.width_tiles);
        if old_width == 0 || old.height_tiles == 0 {
            return Err("La celda del mapa tiene dimensiones vacías".into());
        }
        for (row, tiles) in old.tiles.chunks_exact(old_width).enumerate() {
            let offset = (row + shift.1) * width + shift.0;
            data.tiles[offset..offset + old_width].copy_from_slice(tiles);
        }
    }
    let mut edits = Vec::with_capacity(placements.len());
    for t in placements {
        let (cx, cy) = ((t.col - x) as usize, (t.row - y) as usize);
        data.tiles[cy * width + cx] = t.tile_index;
        edits.push((cx, cy, t.tile_index));
    }
    let cel = Cel {
        layer_index: u16::try_from(layer)?,
        x: i16::try_from(x * tw)?,
        y: i16::try_from(y * th)?,
        opacity: prior.map_or(255, |c| c.opacity),
        z_index: prior.map_or(0, |c| c.z_index),
        user_data: prior.map_or_else(Default::default, |c| c.user_data.clone()),
        content: CelContent::Tilemap(data),
    };
    p["map"] = json!([cel.x, cel.y, right - x, bottom - y, shift.0, shift.1]);
    p["tiles"] = json!(edits);
    Ok(Maps::Place { layer, frame, cel })
}

fn paint(
    s: &SpriteFile,
    layer: usize,
    set: usize,
    frames: std::ops::RangeInclusive<usize>,
    p: &mut Value,
) -> Result<Maps> {
    let ts = &s.tilesets[set];
    let tile = p["tile_index"]
        .as_u64()
        .filter(|i| (1..=u64::from(ts.tile_count)).contains(i) && *i <= u64::from(TILE_ID_MASK))
        .ok_or("tile_index debe identificar un mosaico o el siguiente índice libre")?
        as usize;
    let width = usize::from(ts.tile_width);
    let height = usize::from(ts.tile_height);
    let bpp = s.color_mode.bytes_per_pixel();
    let len = width * height * bpp;
    let append = tile == ts.tile_count as usize;
    let clear = if s.color_mode == ColorMode::Indexed {
        s.transparent_index
    } else {
        0
    };
    let raw = ts.pixels_raw.as_deref().unwrap();
    if append && raw.len().saturating_add(len) > 256 * 1024 * 1024 {
        return Err("El nuevo mosaico haría que el tileset supere 256 MiB".into());
    }
    let mut bytes = if append {
        vec![clear; len]
    } else {
        raw[tile * len..(tile + 1) * len].to_vec()
    };
    let mut edits = Vec::new();
    for pixel in entries::<Pixel>(&p["pixels"])? {
        if pixel.x >= width || pixel.y >= height {
            return Err(format!("Píxel ({},{}) fuera del mosaico", pixel.x, pixel.y).into());
        }
        let packed = pack(s, &pixel.color)?;
        let offset = (pixel.y * width + pixel.x) * bpp;
        bytes[offset..offset + bpp].copy_from_slice(&packed.to_le_bytes()[..bpp]);
        edits.push((pixel.x, pixel.y, packed));
    }
    if append || raw[tile * len..(tile + 1) * len] != bytes {
        let mut affected = Vec::new();
        let mut count = 0usize;
        let shared: Vec<_> = (0..s.layers.len())
            .map(|i| set_index(s, i) == Some(set))
            .collect();
        let mut uses = HashSet::new();
        for (f, frame) in s.frames.iter().enumerate() {
            for c in &frame.cels {
                let i = usize::from(c.layer_index);
                if !shared[i] {
                    continue;
                }
                let references = match &c.content {
                    CelContent::Tilemap(m) => m.tiles.iter().any(|raw| {
                        let id = if m.tile_id_mask == 0 {
                            *raw
                        } else {
                            raw & m.tile_id_mask
                        };
                        id == tile as u32
                    }),
                    CelContent::Linked { target_frame } => {
                        uses.contains(&(i, usize::from(*target_frame)))
                    }
                    _ => {
                        return Err(
                            "Hay una celda inválida en una capa que comparte el tileset".into()
                        );
                    }
                };
                if !references {
                    continue;
                }
                uses.insert((i, f));
                if i != layer || !frames.contains(&(f + 1)) {
                    count += 1;
                    if affected.len() < 16 {
                        affected.push(format!("{} (fotograma {})", s.layers[i].full_path, f + 1));
                    }
                }
            }
        }
        if count > 0 {
            return Err(format!(
                "El mosaico afectaría {count} destinos fuera del alcance: {}",
                affected.join(", ")
            )
            .into());
        }
    }
    p["pixels"] = json!(edits);
    p["append"] = json!(append);
    p["tile_clear"] = json!(clear);
    Ok(Maps::Paint { set, tile, bytes })
}

fn pack(s: &SpriteFile, text: &str) -> Result<u32> {
    let text = text
        .strip_prefix('#')
        .ok_or("Usa #RGB, #RRGGBB o #RRGGBBAA")?;
    if !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Color hexadecimal inválido".into());
    }
    let bits = u32::from_str_radix(text, 16)?;
    let [r, g, b, a] = match text.len() {
        3 => [
            ((bits >> 8) as u8) * 17,
            ((bits >> 4) & 15) as u8 * 17,
            (bits & 15) as u8 * 17,
            255,
        ],
        6 => ((bits << 8) | 255).to_be_bytes(),
        8 => bits.to_be_bytes(),
        _ => return Err("Usa #RGB, #RRGGBB o #RRGGBBAA".into()),
    };
    if a == 0 {
        return Ok(if s.color_mode == ColorMode::Indexed {
            s.transparent_index.into()
        } else {
            0
        });
    }
    match s.color_mode {
        ColorMode::Rgba => Ok(u32::from_le_bytes([r, g, b, a])),
        ColorMode::Grayscale if r == g && g == b => Ok(u16::from_le_bytes([r, a]).into()),
        ColorMode::Grayscale => Err("Se requiere un gris".into()),
        ColorMode::Indexed => Ok(s
            .palette
            .iter()
            .take(256)
            .enumerate()
            .find(|(i, c)| {
                *i != usize::from(s.transparent_index) && c.color == Rgba::new(r, g, b, a)
            })
            .ok_or("El color no existe en la paleta compartida")?
            .0 as u32),
    }
}

fn slice(s: &SpriteFile, p: &mut Value) -> Result<Maps> {
    let name = name(&p["name"])?;
    let mut matches = s
        .slices
        .iter()
        .enumerate()
        .filter(|(_, entry)| entry.name == name);
    let index = matches.next().map(|(i, _)| i);
    if matches.next().is_some() {
        return Err(format!("Slice ambiguo: {name}").into());
    }
    let mut expected = s.slices.clone();
    let quad = |keys: [&str; 4]| -> Result<Option<Rect>> {
        if keys.iter().all(|k| p[*k].is_null()) {
            return Ok(None);
        }
        let [x, y, width, height] = keys.map(|k| p[k].as_i64());
        let limit = |v: Option<i64>, k: &str| {
            v.filter(|n| (1..=65535).contains(n))
                .map(|n| n as u32)
                .ok_or_else(|| format!("{k} debe estar entre 1 y 65535"))
        };
        let coordinate = |v: Option<i64>, k: &str| {
            v.and_then(|n| i32::try_from(n).ok())
                .ok_or_else(|| format!("Coordenada inválida: {k}"))
        };
        let (x, y) = (coordinate(x, keys[0])?, coordinate(y, keys[1])?);
        let (width, height) = (limit(width, keys[2])?, limit(height, keys[3])?);
        if x.checked_add(width as i32).is_none() || y.checked_add(height as i32).is_none() {
            return Err("Rectángulo fuera del rango de coordenadas".into());
        }
        Ok(Some(Rect::new(x, y, width, height)))
    };
    let bounds = quad(["x", "y", "width", "height"])?;
    let center = quad(["center_x", "center_y", "center_width", "center_height"])?;
    let pivot = if p["pivot_x"].is_null() && p["pivot_y"].is_null() {
        None
    } else {
        let coord = |k: &str| p[k].as_i64().and_then(|n| i32::try_from(n).ok());
        Some((
            coord("pivot_x").ok_or("Falta pivot_x válido")?,
            coord("pivot_y").ok_or("Falta pivot_y válido")?,
        ))
    };
    if pivot == Some((i32::MIN, i32::MIN)) {
        return Err("Aseprite reserva ese par de coordenadas para un pivote ausente".into());
    }
    let delete = p["delete"].as_bool().unwrap_or(false);
    p["name"] = json!(name);
    let has_args = bounds.is_some() || center.is_some() || pivot.is_some();
    if delete {
        if has_args {
            return Err("Para borrar el slice no indiques límites, centro ni pivote".into());
        }
        expected.remove(index.ok_or("No existe el slice")?);
        return Ok(Maps::Slices(expected));
    }
    if !has_args {
        return Err("Indica los límites, el centro 9-patch o el pivote".into());
    }
    let entry = if let Some(i) = index {
        &mut expected[i]
    } else {
        expected.push(Slice {
            name,
            keys: Vec::new(),
            has_9_patches: false,
            has_pivot: false,
            user_data: Default::default(),
        });
        expected.last_mut().unwrap()
    };
    let mut first = entry
        .keys
        .first()
        .filter(|key| key.frame == 1)
        .cloned()
        .unwrap_or(SliceKey {
            frame: 1,
            bounds: Rect::new(0, 0, 0, 0),
            center: None,
            pivot: None,
        });
    if let Some(bounds) = bounds {
        first.bounds = bounds;
    }
    if first.bounds.width == 0 || first.bounds.height == 0 {
        return Err("Indica los límites de la clave del primer fotograma".into());
    }
    first.center = center.or(first.center);
    first.pivot = pivot.or(first.pivot);
    if let Some(center) = first.center.filter(|c| c.width > 0 && c.height > 0)
        && (center.x < 0
            || center.y < 0
            || center.x as u64 + u64::from(center.width) > u64::from(first.bounds.width)
            || center.y as u64 + u64::from(center.height) > u64::from(first.bounds.height))
    {
        return Err("El centro 9-patch debe caber dentro del slice".into());
    }
    let later = usize::from(entry.keys.first().is_some_and(|key| key.frame == 1));
    if entry.keys.len() > later
        && (center.is_some() && !entry.has_9_patches || pivot.is_some() && !entry.has_pivot)
    {
        return Err(
            "Añadir el centro o el pivote activaría ese campo en otras claves del slice".into(),
        );
    }
    entry.has_9_patches |= first.center.is_some();
    entry.has_pivot |= first.pivot.is_some();
    if entry.has_9_patches && first.center.is_none() {
        first.center = Some(Rect::new(0, 0, 0, 0));
    }
    if entry.has_pivot && first.pivot.is_none() {
        first.pivot = Some((0, 0));
    }
    entry.keys.splice(0..later, [first]);
    p["slice_bounds"] = json!(bounds.map(|r| (r.x, r.y, r.width as i64, r.height as i64)));
    p["slice_center"] = json!(center.map(|r| (r.x, r.y, r.width as i64, r.height as i64)));
    p["slice_pivot"] = json!(pivot);
    Ok(Maps::Slices(expected))
}

fn tile_def(a: &Tileset, b: &Tileset) -> bool {
    a.id == b.id
        && a.name == b.name
        && a.tile_width == b.tile_width
        && a.tile_height == b.tile_height
        && a.base_index == b.base_index
        && a.empty_zero == b.empty_zero
}

impl Maps {
    pub(super) fn verify(&self, old: &SpriteFile, new: &SpriteFile) -> Result<()> {
        let grid = match self {
            Self::Create { grid, .. } => *grid,
            _ => old.grid,
        };
        if (
            old.width,
            old.height,
            old.color_mode,
            old.transparent_index,
            old.pixel_ratio,
        ) != (
            new.width,
            new.height,
            new.color_mode,
            new.transparent_index,
            new.pixel_ratio,
        ) || old.palette != new.palette
            || old.layer_opacity_valid != new.layer_opacity_valid
            || old.tags != new.tags
            || old.user_data != new.user_data
            || old.frames.len() != new.frames.len()
            || new.grid != grid
        {
            return Err(
                "El resultado altera la estructura, la rejilla o la paleta fuera del alcance"
                    .into(),
            );
        }
        let slices = match self {
            Self::Slices(slices) => slices,
            _ => &old.slices,
        };
        if new.slices != *slices {
            return Err("Los slices guardados difieren de las claves solicitadas".into());
        }
        if let Self::Create { name, grid } = self {
            let set = old.tilesets.len();
            let layer = new.layers.last().ok_or("No se creó la capa de mapa")?;
            let ts = new.tilesets.last().ok_or("No se creó el tileset")?;
            if new.layers.len() != old.layers.len() + 1
                || new.layers[..old.layers.len()] != old.layers
                || layer.name != *name
                || layer.parent_index.is_some()
                || !layer.flags.editable
                || layer.kind
                    != (LayerKind::Tilemap {
                        tileset_index: set as u32,
                    })
                || new.tilesets.len() != set + 1
                || ts.id as usize != set
                || ts.tile_count != 1
                || !ts.empty_zero
                || ts.pixels_raw.is_none()
                || (u32::from(ts.tile_width), u32::from(ts.tile_height))
                    != (grid.width, grid.height)
            {
                return Err(
                    "La capa nueva o su tileset no corresponden a la rejilla solicitada".into(),
                );
            }
        } else if old.layers != new.layers || old.tilesets.len() != new.tilesets.len() {
            return Err("El resultado altera las capas o el número de tilesets".into());
        }
        for (i, (a, b)) in old.tilesets.iter().zip(&new.tilesets).enumerate() {
            let matches = if let Self::Paint { set, tile, bytes } = self
                && *set == i
            {
                let len = bytes.len();
                let offset = tile * len;
                let before = a.pixels_raw.as_deref().unwrap_or_default();
                let after = b.pixels_raw.as_deref().unwrap_or_default();
                let append = offset == before.len();
                tile_def(a, b)
                    && b.tile_count == a.tile_count + u32::from(append)
                    && before.get(..offset) == after.get(..offset)
                    && after.get(offset..offset + len) == Some(bytes.as_slice())
                    && before.get(if append { offset } else { offset + len }..)
                        == after.get(offset + len..)
            } else {
                a == b
            };
            if !matches {
                return Err(
                    format!("El tileset {} no corresponde al cambio solicitado", a.name).into(),
                );
            }
        }
        for (idx, (a, b)) in old.frames.iter().zip(&new.frames).enumerate() {
            let matches = if let Self::Place { layer, frame, cel } = self
                && *frame == idx + 1
            {
                let affected = |c: &&Cel| c.layer_index as usize == *layer;
                b.cels.iter().filter(affected).eq(std::iter::once(cel))
                    && a.cels
                        .iter()
                        .filter(|c| !affected(c))
                        .eq(b.cels.iter().filter(|c| !affected(c)))
            } else {
                a.cels == b.cels
            };
            if !matches || a.duration_ms != b.duration_ms {
                return Err(format!(
                    "El resultado altera una celda o la duración del fotograma {}",
                    idx + 1
                )
                .into());
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aseprite_format::{LayerSpec, SpriteBuilder};

    fn sample(shared: bool) -> SpriteFile {
        let mut b = SpriteBuilder::new(16, 16, ColorMode::Rgba);
        let map = b.add_layer(LayerSpec::tilemap("Mapa", 0));
        let second = b.add_layer(LayerSpec::tilemap("Reflejo", 0));
        b.add_tileset(0, "Terreno", 2, 2, 2, vec![0; 32]);
        let first = b.add_frame(100);
        b.add_tilemap_cel(first, map, 2, 4, 1, 1, &[0x8000_0001]);
        let next = b.add_frame(110);
        if shared {
            b.add_tilemap_cel(next, second, 0, 0, 1, 1, &[1]);
        }
        b.add_linked_cel(next, map, 2, 4, 255, 0);
        b.add_slice("Botón", 1, 0, 0, 8, 8, Some((2, 2)));
        SpriteFile::from_bytes(&b.build()).unwrap()
    }

    #[test]
    fn paint_includes_linked_references_and_shared_tilesets() -> Result<()> {
        let doc = Document::parse("", false)?;
        let mut p = json!({
            "layer":"Mapa","kind":"paint","tile_index":1,"pixels":[{"x":1,"y":1,"color":"#f12"}]
        });
        let s = sample(false);
        let err = plan(&s, &doc, "edit_tiles", &mut p.clone()).err().unwrap();
        assert!(err.to_string().contains("Mapa (fotograma 2)"));
        p["end_frame"] = json!(2);
        let edit = plan(&s, &doc, "edit_tiles", &mut p.clone())?.unwrap();
        let mut output = sample(false);
        output.tilesets[0].pixels_raw.as_mut().unwrap()[28..32]
            .copy_from_slice(&[255, 17, 34, 255]);
        edit.verify(&s, &output)?;
        output.tilesets[0].pixels_raw.as_mut().unwrap()[0] = 255;
        assert!(edit.verify(&s, &output).is_err());
        let err = plan(&sample(true), &doc, "edit_tiles", &mut p)
            .err()
            .unwrap();
        assert!(err.to_string().contains("Reflejo (fotograma 2)"));
        Ok(())
    }

    #[test]
    fn placement_preserves_offset_tiles_and_rejects_linked_cels() -> Result<()> {
        let doc = Document::parse("", false)?;
        let mut s = sample(false);
        let p = json!({"layer":"Mapa","kind":"place","tiles":[{"col":0,"row":0,"tile_index":1}]});
        assert!(plan(&s, &doc, "edit_tiles", &mut p.clone()).is_err());
        s.frames[1].cels.clear();
        let edit = plan(&s, &doc, "edit_tiles", &mut p.clone())?.unwrap();
        let mut output = sample(false);
        output.frames[1].cels.clear();
        let changed = &mut output.frames[0].cels[0];
        changed.x = 0;
        changed.y = 0;
        let CelContent::Tilemap(map) = &mut changed.content else {
            unreachable!()
        };
        map.width_tiles = 2;
        map.height_tiles = 3;
        map.tiles = vec![1, 0, 0, 0, 0, 0x8000_0001];
        edit.verify(&s, &output)?;
        output.frames[1].duration_ms += 10;
        assert!(edit.verify(&s, &output).is_err());
        Ok(())
    }

    #[test]
    fn slice_update_keeps_other_keys_and_slices() -> Result<()> {
        let doc = Document::parse("", false)?;
        let mut s = sample(false);
        let second_key = SliceKey {
            frame: 2,
            ..s.slices[0].keys[0].clone()
        };
        s.slices[0].keys.push(second_key);
        s.slices.push(Slice {
            name: "Otro".into(),
            ..s.slices[0].clone()
        });
        let p = json!({"name":"Botón","pivot_x":0,"pivot_y":1});
        let edit = plan(&s, &doc, "set_slice", &mut p.clone())?.unwrap();
        let mut output = sample(false);
        output.slices.clone_from(&s.slices);
        output.slices[0].keys[0].pivot = Some((0, 1));
        edit.verify(&s, &output)?;
        output.slices[0].keys[1].pivot = Some((0, 1));
        assert!(edit.verify(&s, &output).is_err());
        let mut center =
            json!({"name":"Botón","center_x":1,"center_y":1,"center_width":2,"center_height":2});
        assert!(plan(&s, &doc, "set_slice", &mut center).is_err());
        Ok(())
    }
}
