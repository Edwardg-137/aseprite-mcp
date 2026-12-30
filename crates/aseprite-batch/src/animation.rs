//! Planificación y comprobación de toda la edición temporal.
mod reorder;
mod transfer;

use crate::Result;
use aseprite_design::Document;
use aseprite_format::{
    Cel, CelContent, ColorMode, LayerKind, Rgba, Slice, SpriteFile, Tag, TagDirection, UserData,
};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet, HashMap},
    ops::RangeInclusive,
};

const MAX_FRAME: usize = u16::MAX as usize;
const MAX_RASTER_PIXELS: u64 = 16_777_216;

struct Frame {
    base: Option<usize>,
    duration: u32,
}

#[derive(Clone, Copy, Serialize)]
struct Rotation {
    c: f64,
    s: f64,
    x: f64,
    y: f64,
}

impl Rotation {
    const IDENTITY: Self = Self {
        c: 1.0,
        s: 0.0,
        x: 0.0,
        y: 0.0,
    };

    fn apply(self, x: f64, y: f64) -> (f64, f64) {
        (
            self.c * x - self.s * y + self.x,
            self.s * x + self.c * y + self.y,
        )
    }

    fn compose(self, next: Self) -> Self {
        let (x, y) = self.apply(next.x, next.y);
        Self {
            c: self.c * next.c - self.s * next.s,
            s: self.s * next.c + self.c * next.s,
            x,
            y,
        }
    }

    fn around(pivot: [i32; 2], degrees: f64) -> Self {
        let (s, c) = degrees.rem_euclid(360.0).to_radians().sin_cos();
        let mut t = Self {
            c: snap(c),
            s: snap(s),
            ..Self::IDENTITY
        };
        let [x, y] = pivot.map(f64::from);
        let (rx, ry) = t.apply(x, y);
        t.x = x - rx;
        t.y = y - ry;
        t
    }

    fn inverse(self) -> Self {
        let mut t = Self {
            s: -self.s,
            c: self.c,
            ..Self::IDENTITY
        };
        (t.x, t.y) = t.apply(-self.x, -self.y);
        t
    }
}

#[derive(Serialize)]
struct Raster {
    width: u16,
    height: u16,
    /// Transformación inversa desde los píxeles del destino al origen, en coordenadas locales.
    rotation: Option<Rotation>,
}

#[derive(Serialize)]
struct Placement {
    source: Option<usize>,
    image_source: Option<usize>,
    x: i16,
    y: i16,
    opacity: u8,
    raster: Option<Raster>,
}

pub(super) struct Animation {
    frames: Vec<Frame>,
    old_to_new: Vec<Option<usize>>,
    edits: BTreeMap<(usize, usize), Option<Placement>>,
    tags: Vec<Tag>,
    slices: Vec<Slice>,
    slice_keys: Option<Vec<Vec<(usize, usize)>>>,
    reference_frame: Option<usize>,
    reorder: Option<Box<reorder::Reorder>>,
    transfer: Option<transfer::Transfer>,
}

fn unsigned(p: &Value, key: &str) -> Result<Option<usize>> {
    if p[key].is_null() {
        return Ok(None);
    }
    p[key]
        .as_u64()
        .and_then(|v| usize::try_from(v).ok())
        .map(Some)
        .ok_or_else(|| format!("'{key}' requiere un entero sin signo").into())
}

fn number(p: &Value, key: &str, default: f64) -> Result<f64> {
    if p[key].is_null() {
        return Ok(default);
    }
    p[key]
        .as_f64()
        .filter(|n| n.is_finite())
        .ok_or_else(|| format!("Valor inválido de '{key}'").into())
}

fn flag(p: &Value, key: &str) -> bool {
    p[key] == true
}

fn frame(s: &SpriteFile, n: usize) -> Result<usize> {
    if n == 0 || n > s.frames.len() {
        return Err(format!("Fotograma {n} fuera de rango").into());
    }
    Ok(n)
}

fn range(s: &SpriteFile, first: usize, last: Option<usize>) -> Result<RangeInclusive<usize>> {
    let first = frame(s, first)?;
    let last = match last {
        Some(0) => s.frames.len(),
        Some(n) => frame(s, n)?,
        None => first,
    };
    if last < first {
        return Err("El rango de fotogramas está invertido".into());
    }
    Ok(first..=last)
}

fn selected(s: &SpriteFile, p: &Value) -> Result<RangeInclusive<usize>> {
    range(
        s,
        unsigned(p, "start_frame")?.ok_or("Falta start_frame")?,
        unsigned(p, "end_frame")?,
    )
}

fn duration(ms: usize) -> Result<u32> {
    if !(1..=MAX_FRAME).contains(&ms) {
        return Err("La duración debe estar entre 1 y 65535 ms".into());
    }
    Ok(ms as u32)
}

fn coord(n: i64) -> Result<i16> {
    i16::try_from(n).map_err(|_| "Posición fuera del intervalo −32768 a 32767".into())
}

fn position(p: &Value, x: &str, y: &str) -> Result<Option<(i16, i16)>> {
    match (p[x].as_i64(), p[y].as_i64()) {
        (Some(x), Some(y)) => Ok(Some((coord(x)?, coord(y)?))),
        (None, None) if p[x].is_null() && p[y].is_null() => Ok(None),
        _ => Err(format!("Indica juntas las coordenadas '{x}' y '{y}'").into()),
    }
}

fn opacity(p: &Value, key: &str) -> Result<Option<u8>> {
    unsigned(p, key)?
        .map(|n| u8::try_from(n).map_err(|_| "La opacidad debe estar entre 0 y 255".into()))
        .transpose()
}

fn cel(s: &SpriteFile, fi: usize, li: usize) -> Option<&Cel> {
    s.frames
        .get(fi.checked_sub(1)?)?
        .cels
        .iter()
        .find(|c| c.layer_index as usize == li)
}

fn source(s: &SpriteFile, mut fi: usize, li: usize) -> Result<(usize, &Cel)> {
    for _ in &s.frames {
        let c = cel(s, fi, li).ok_or("Falta una celda de origen")?;
        match c.content {
            CelContent::Linked { target_frame } => fi = target_frame as usize + 1,
            _ => return Ok((fi, c)),
        }
    }
    Err("Ciclo entre celdas vinculadas".into())
}

fn editable(s: &SpriteFile, li: usize, movement: bool, image_only: bool) -> Result<()> {
    let l = &s.layers[li];
    if l.is_group() || image_only && l.kind != LayerKind::Image || l.flags.background {
        return Err(format!("Tipo de capa incompatible: {}", l.full_path).into());
    }
    let mut index = Some(li);
    while let Some(i) = index {
        let l = &s.layers[i];
        if !l.flags.editable || l.flags.reference || movement && l.flags.lock_movement {
            return Err(format!("Capa protegida: {}", l.full_path).into());
        }
        index = l.parent_index;
    }
    Ok(())
}

fn movement(p: &Value) -> Result<(i64, i64)> {
    let x = p["dx"].as_i64().ok_or("Falta dx")?;
    let y = p["dy"].as_i64().ok_or("Falta dy")?;
    if x == 0 && y == 0 {
        return Err("Indica un desplazamiento distinto de cero".into());
    }
    Ok((i32::try_from(x)?.into(), i32::try_from(y)?.into()))
}

fn snap(x: f64) -> f64 {
    if (x - x.round()).abs() < 1e-9 {
        x.round()
    } else {
        x
    }
}

fn pixel_round(n: f64) -> i64 {
    (snap(n) + 0.5).floor() as i64
}

impl Placement {
    fn copied(s: &SpriteFile, fi: usize, li: usize) -> Self {
        let c = cel(s, fi, li);
        Self {
            source: c.map(|_| fi),
            image_source: None,
            x: c.map_or(0, |c| c.x),
            y: c.map_or(0, |c| c.y),
            opacity: c.map_or(255, |c| c.opacity),
            raster: None,
        }
    }

    fn offset(&mut self, dx: i64, dy: i64) -> Result<()> {
        self.x = coord(i64::from(self.x) + dx)?;
        self.y = coord(i64::from(self.y) + dy)?;
        Ok(())
    }

    fn raster(&mut self, width: i64, height: i64, rotation: Option<Rotation>) -> Result<()> {
        if width <= 0
            || height <= 0
            || width > u16::MAX.into()
            || height > u16::MAX.into()
            || width as u64 * height as u64 > MAX_RASTER_PIXELS
        {
            return Err("La celda transformada supera los límites de tamaño".into());
        }
        self.raster = Some(Raster {
            width: width as u16,
            height: height as u16,
            rotation,
        });
        Ok(())
    }

    fn rotate(&mut self, (w, h): (u16, u16), t: Rotation) -> Result<()> {
        let x = f64::from(self.x);
        let y = f64::from(self.y);
        if t.c == 1.0 && t.s == 0.0 && t.x == t.x.round() && t.y == t.y.round() {
            return self.offset(t.x as i64, t.y as i64);
        }
        let corners = [
            (x - 0.5, y - 0.5),
            (x + f64::from(w) - 0.5, y - 0.5),
            (x - 0.5, y + f64::from(h) - 0.5),
            (x + f64::from(w) - 0.5, y + f64::from(h) - 0.5),
        ];
        let points = corners.map(|(x, y)| t.apply(x, y));
        let min_x = snap(points.iter().map(|p| p.0).fold(f64::INFINITY, f64::min)).ceil();
        let min_y = snap(points.iter().map(|p| p.1).fold(f64::INFINITY, f64::min)).ceil();
        let max_x = snap(points.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max)).floor();
        let max_y = snap(points.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max)).floor();
        self.x = coord(min_x as i64)?;
        self.y = coord(min_y as i64)?;
        let mut inverse = t.inverse();
        let (sx, sy) = inverse.apply(min_x, min_y);
        inverse.x = sx - x;
        inverse.y = sy - y;
        self.raster(
            (max_x - min_x) as i64 + 1,
            (max_y - min_y) as i64 + 1,
            Some(inverse),
        )
    }
}

fn image_size(c: &Cel) -> Result<(u16, u16)> {
    match c.content {
        CelContent::Image { width, height, .. } => Ok((width, height)),
        _ => Err("Se necesita una celda de imagen".into()),
    }
}

impl Animation {
    fn new(s: &SpriteFile) -> Self {
        Self {
            frames: s
                .frames
                .iter()
                .enumerate()
                .map(|(i, f)| Frame {
                    base: Some(i + 1),
                    duration: f.duration_ms,
                })
                .collect(),
            old_to_new: (1..=s.frames.len()).map(Some).collect(),
            edits: BTreeMap::new(),
            tags: s.tags.clone(),
            slices: s.slices.clone(),
            slice_keys: None,
            reference_frame: None,
            reorder: None,
            transfer: None,
        }
    }

    fn append(&mut self, n: usize, base: Option<usize>, ms: u32) -> Result<()> {
        if n > 512 || self.frames.len() + n > MAX_FRAME {
            return Err(
                "Se admiten hasta 512 fotogramas nuevos por operación y 65535 en total".into(),
            );
        }
        for tag in &mut self.tags {
            if tag.to_frame == self.frames.len() {
                tag.to_frame += n;
            }
        }
        self.frames
            .extend((0..n).map(|_| Frame { base, duration: ms }));
        Ok(())
    }

    fn delete(&mut self, doc: &Document, range: RangeInclusive<usize>) -> Result<()> {
        let first = *range.start();
        let last = *range.end();
        if range.clone().count() == self.frames.len() {
            return Err("Debe quedar al menos un fotograma".into());
        }
        let mut next = 0;
        for (i, f) in self.old_to_new.iter_mut().enumerate() {
            *f = if range.contains(&(i + 1)) {
                None
            } else {
                next += 1;
                Some(next)
            };
        }
        if let Some(structure) = &doc.structure {
            let new_frame = self
                .old_to_new
                .get(structure.frame.wrapping_sub(1))
                .copied()
                .flatten()
                .ok_or("No se puede borrar el fotograma de referencia de la estructura")?;
            self.reference_frame = (new_frame != structure.frame).then_some(new_frame);
        }
        self.frames.drain(first - 1..last);
        self.tags.retain_mut(|tag| {
            let new = self
                .old_to_new
                .get(tag.from_frame.saturating_sub(1)..tag.to_frame);
            let mut live = new.into_iter().flatten().flatten();
            if let Some(&start) = live.next() {
                tag.from_frame = start;
                tag.to_frame = live.next_back().copied().unwrap_or(start);
                return true;
            }
            false
        });
        if self
            .slices
            .iter()
            .flat_map(|s| &s.keys)
            .any(|k| k.frame >= first)
        {
            let mut remaps = Vec::new();
            for slice in &mut self.slices {
                let mut mapped = BTreeMap::new();
                for (i, key) in slice.keys.iter().enumerate() {
                    let frame = if range.contains(&key.frame) {
                        last + 1
                    } else {
                        key.frame
                    };
                    if let Some(Some(new)) = self.old_to_new.get(frame - 1) {
                        let mut k = key.clone();
                        k.frame = *new;
                        mapped.insert(*new, (i, k));
                    }
                }
                remaps.push(mapped.iter().map(|(&frame, (i, _))| (*i, frame)).collect());
                slice.keys = mapped.into_values().map(|(_, key)| key).collect();
            }
            self.slices.retain(|s| !s.keys.is_empty());
            self.slice_keys = Some(remaps);
        }
        Ok(())
    }

    pub(super) fn reference_frame(&self) -> Option<usize> {
        self.reference_frame
    }

    fn action(
        &mut self,
        s: &SpriteFile,
        fi: usize,
        li: usize,
        edit: Option<Placement>,
        overwrite: bool,
    ) -> Result<()> {
        if !overwrite && cel(s, fi, li).is_some() {
            return Err(format!(
                "La capa '{}' tiene una celda en {fi}. Se requiere overwrite=true",
                s.layers[li].full_path
            )
            .into());
        }
        self.edits.insert((fi, li), edit);
        Ok(())
    }

    fn protect_links(&self, s: &SpriteFile) -> Result<()> {
        for (i, f) in s.frames.iter().enumerate() {
            let fi = i + 1;
            for c in &f.cels {
                if let CelContent::Linked { target_frame } = c.content {
                    let from = target_frame as usize + 1;
                    let li = c.layer_index as usize;
                    if self.old_to_new[i].is_some() && self.old_to_new[from - 1].is_none()
                        || self.edits.contains_key(&(fi, li))
                        || self.edits.contains_key(&(from, li))
                        || self
                            .transfer
                            .as_ref()
                            .is_some_and(|t| t.get(fi, li).is_some() || t.get(from, li).is_some())
                    {
                        return Err(format!(
                            "Celda vinculada en '{}' entre los fotogramas {from} y {fi}",
                            s.layers[li].full_path
                        )
                        .into());
                    }
                }
            }
        }
        Ok(())
    }
}

pub(super) fn plan(
    s: &SpriteFile,
    doc: &Document,
    tool: &str,
    p: &mut Value,
) -> Result<Option<Animation>> {
    if !matches!(
        tool,
        "add_frames"
            | "delete_frames"
            | "set_frame_duration"
            | "duplicate_frames"
            | "copy_frames"
            | "reorder_frames"
            | "transfer_cels"
            | "set_tag"
            | "place_cel"
            | "offset_cels"
            | "tween_cels"
            | "oscillate_cels"
    ) {
        return Ok(None);
    }
    let args = p
        .as_object_mut()
        .ok_or("Se esperaban parámetros de animación")?;
    for key in ["timeline", "tag_edit", "cel_edits", "transfer"] {
        args.remove(key);
    }
    let mut plan = Animation::new(s);
    let n = s.frames.len();
    if n == 0 {
        return Err("El sprite no tiene fotogramas".into());
    }
    let last_ms = s.frames[n - 1].duration_ms;
    match tool {
        "add_frames" => {
            let count = unsigned(p, "count")?
                .filter(|&n| n > 0)
                .ok_or("Indica al menos un fotograma nuevo")?;
            let ms = unsigned(p, "duration_ms")?
                .map(duration)
                .transpose()?
                .unwrap_or(last_ms);
            plan.append(count, Some(n), ms)?;
            p["timeline"] = json!({"append": count, "duration": ms, "copy_last": true});
        }
        "delete_frames" => {
            let selection = selected(s, p)?;
            p["timeline"] =
                json!({"delete_first": selection.start(), "delete_last": selection.end()});
            plan.delete(doc, selection)?;
        }
        "set_frame_duration" => {
            let first = unsigned(p, "start_frame")?;
            let end = unsigned(p, "end_frame")?;
            let end = if first.is_none() && end.is_none() {
                Some(0)
            } else {
                end
            };
            let selection = range(s, first.unwrap_or(1), end)?;
            let ms = duration(unsigned(p, "duration_ms")?.ok_or("Falta duration_ms")?)?;
            p["timeline"] =
                json!({"first": selection.start(), "last": selection.end(), "duration": ms});
            for i in selection {
                plan.frames[i - 1].duration = ms;
            }
        }
        "duplicate_frames" => {
            let selection = selected(s, p)?;
            let times = unsigned(p, "times")?.unwrap_or(1);
            if !(1..=32).contains(&times) {
                return Err("times debe estar entre 1 y 32".into());
            }
            let count = selection.clone().count() * times;
            plan.append(count, None, last_ms)?;
            for (index, origin) in selection.cycle().take(count).enumerate() {
                let fi = n + index + 1;
                plan.frames[fi - 1].duration = s.frames[origin - 1].duration_ms;
                for c in &s.frames[origin - 1].cels {
                    let li = c.layer_index as usize;
                    plan.edits
                        .insert((fi, li), Some(Placement::copied(s, origin, li)));
                }
            }
            p["timeline"] = json!({"durations": plan.frames[n..].iter().map(|f| f.duration).collect::<Vec<_>>()});
        }
        "copy_frames" => copy_frames(s, p, &mut plan)?,
        "reorder_frames" => {
            plan.reorder = Some(Box::new(reorder::plan(s, doc, p, &mut plan)?));
        }
        "transfer_cels" => {
            plan.transfer = Some(transfer::plan(s, p)?);
        }
        "set_tag" => set_tag(s, p, &mut plan)?,
        "place_cel" if !p["bone_rotations"].is_null() => pose(s, doc, p, &mut plan)?,
        _ => edit_cels(s, tool, p, &mut plan)?,
    }
    plan.protect_links(s)?;
    let raster_pixels = plan
        .edits
        .values()
        .filter_map(|e| e.as_ref()?.raster.as_ref())
        .map(|r| u64::from(r.width) * u64::from(r.height))
        .sum::<u64>();
    if raster_pixels > MAX_RASTER_PIXELS {
        return Err("Las celdas transformadas superan 16 777 216 píxeles en total".into());
    }
    if !plan.edits.is_empty() {
        p["cel_edits"] = json!(
            plan.edits
                .iter()
                .map(|(&(f, l), e)| (f, l + 1, e))
                .collect::<Vec<_>>()
        );
    }
    Ok(Some(plan))
}

fn copy_frames(s: &SpriteFile, p: &mut Value, a: &mut Animation) -> Result<()> {
    let n = s.frames.len();
    let origin = frame(s, unsigned(p, "source_frame")?.ok_or("Falta source_frame")?)?;
    let end = unsigned(p, "end_frame")?;
    let targets = if let Some(first) = unsigned(p, "target_frame")? {
        range(s, first, end)?
    } else {
        if end.is_some() {
            return Err("Indica target_frame para copiar a un rango".into());
        }
        let ms = s.frames[origin - 1].duration_ms;
        a.append(1, Some(n), ms)?;
        p["timeline"] = json!({"append": 1, "duration": ms, "copy_last": true});
        n + 1..=n + 1
    };
    let mut layers = BTreeSet::new();
    let names = p["layers"].as_array().filter(|names| !names.is_empty());
    if let Some(names) = names {
        for name in names {
            let index = s.find_layer(name.as_str().ok_or("Nombre de capa inválido")?)?;
            for (li, l) in s.layers.iter().enumerate().skip(index) {
                if li != index && l.child_level <= s.layers[index].child_level {
                    break;
                }
                if !l.is_group() {
                    layers.insert(li);
                }
            }
        }
    } else {
        layers.extend(
            s.layers
                .iter()
                .enumerate()
                .filter_map(|(li, l)| (!l.is_group()).then_some(li)),
        );
    }
    if layers.is_empty() {
        return Err("No hay capas para copiar".into());
    }
    for fi in targets.filter(|&f| f != origin) {
        for &li in &layers {
            let c = cel(s, origin, li);
            if c.is_none() && cel(s, fi.min(n), li).is_none() {
                continue;
            }
            if fi <= n {
                editable(s, li, true, false)?;
            }
            a.action(
                s,
                fi,
                li,
                c.map(|_| Placement::copied(s, origin, li)),
                flag(p, "overwrite"),
            )?;
        }
    }
    Ok(())
}

fn set_tag(s: &SpriteFile, p: &mut Value, a: &mut Animation) -> Result<()> {
    let name = p["name"]
        .as_str()
        .map(str::trim)
        .filter(|s| {
            !s.is_empty() && s.len() <= u16::MAX as usize && !s.chars().any(char::is_control)
        })
        .ok_or("Nombre de etiqueta inválido")?
        .to_string();
    let mut found = a
        .tags
        .iter()
        .enumerate()
        .filter_map(|(i, t)| (t.name == name).then_some(i));
    let existing = found.next();
    if found.next().is_some() {
        return Err(format!("Etiqueta ambigua '{name}'").into());
    }
    if flag(p, "delete") {
        a.tags.remove(existing.ok_or("No se encontró la etiqueta")?);
        p["tag_edit"] = json!({"name": name, "delete": true});
        return Ok(());
    }
    let r = range(
        s,
        unsigned(p, "from_frame")?.ok_or("Falta from_frame")?,
        unsigned(p, "to_frame")?,
    )?;
    let (direction, value) = match p["direction"]
        .as_str()
        .unwrap_or("forward")
        .trim()
        .to_lowercase()
        .as_str()
    {
        "forward" | "adelante" | "normal" => (TagDirection::Forward, 0),
        "reverse" | "reversa" | "atras" | "atrás" => (TagDirection::Reverse, 1),
        "pingpong" | "ping-pong" | "ping_pong" => (TagDirection::PingPong, 2),
        "pingpong_reverse" | "ping-pong-reverse" | "pingpong inverso" | "inverso" => {
            (TagDirection::PingPongReverse, 3)
        }
        _ => return Err("Dirección de etiqueta desconocida".into()),
    };
    let index = existing.unwrap_or(a.tags.len());
    if index == a.tags.len() {
        a.tags.push(Tag {
            name: name.clone(),
            from_frame: *r.start(),
            to_frame: *r.end(),
            direction,
            repeat: 0,
            color: [0; 3],
            user_data: UserData {
                text: None,
                color: Some(Rgba::new(0, 0, 0, 255)),
            },
        });
    } else {
        let tag = &mut a.tags[index];
        tag.from_frame = *r.start();
        tag.to_frame = *r.end();
        tag.direction = direction;
    }
    p["tag_edit"] = json!({"name": name, "first": r.start(), "last": r.end(), "direction": value});
    Ok(())
}

enum Interpolation {
    Position((i16, i16), (i16, i16)),
    Opacity(u8, u8),
    Scale(f64, f64, bool),
}

fn tween_kind(
    s: &SpriteFile,
    li: usize,
    r: &RangeInclusive<usize>,
    p: &Value,
) -> Result<Interpolation> {
    let a = cel(s, *r.start(), li).ok_or("Falta la celda de la primera clave")?;
    let b = cel(s, *r.end(), li).ok_or("Falta la celda de la última clave")?;
    Ok(
        match p["kind"]
            .as_str()
            .unwrap_or_default()
            .trim()
            .to_lowercase()
            .as_str()
        {
            "position" | "posición" | "posicion" => Interpolation::Position(
                position(p, "start_x", "start_y")?.unwrap_or((a.x, a.y)),
                position(p, "end_x", "end_y")?.unwrap_or((b.x, b.y)),
            ),
            "opacity" | "opacidad" => Interpolation::Opacity(
                opacity(p, "start_opacity")?.unwrap_or(a.opacity),
                opacity(p, "end_opacity")?.unwrap_or(b.opacity),
            ),
            "scale" | "escala" => {
                let start = number(p, "start_scale", 0.0)?;
                let end = number(p, "end_scale", 0.0)?;
                if start <= 0.0 || start > 16.0 || end <= 0.0 || end > 16.0 {
                    return Err(
                        "start_scale y end_scale deben ser mayores que 0 y de hasta 16".into(),
                    );
                }
                let center = match p["anchor"]
                    .as_str()
                    .unwrap_or("center")
                    .trim()
                    .to_lowercase()
                    .as_str()
                {
                    "center" | "centro" => true,
                    "topleft" | "esquina" | "arriba-izquierda" => false,
                    _ => return Err("Ancla desconocida. Usa center o topleft".into()),
                };
                Interpolation::Scale(start, end, center)
            }
            _ => return Err("Tipo desconocido. Usa position, opacity o scale".into()),
        },
    )
}

fn easing(p: &Value) -> Result<fn(f64) -> f64> {
    Ok(
        match p["easing"]
            .as_str()
            .unwrap_or("smoothstep")
            .trim()
            .to_lowercase()
            .as_str()
        {
            "linear" | "lineal" => |t| t,
            "ease_in" | "ease-in" | "entrada" => |t| t * t,
            "ease_out" | "ease-out" | "salida" => |t| 1.0 - (1.0 - t).powi(2),
            "ease_in_out" | "ease-in-out" | "suave" => |t| {
                if t < 0.5 {
                    2.0 * t * t
                } else {
                    1.0 - (-2.0 * t + 2.0).powi(2) / 2.0
                }
            },
            "smoothstep" => |t| t * t * (3.0 - 2.0 * t),
            _ => return Err("Curva desconocida".into()),
        },
    )
}

fn edit_cels(s: &SpriteFile, tool: &str, p: &Value, a: &mut Animation) -> Result<()> {
    let li = s.find_layer(p["layer"].as_str().ok_or("Indica una capa")?)?;
    if tool == "place_cel" {
        let fi = frame(s, unsigned(p, "frame")?.ok_or("Falta frame")?)?;
        let pos = position(p, "x", "y")?;
        let opacity = opacity(p, "opacity")?;
        let clear = flag(p, "clear");
        let create = flag(p, "create");
        let origin = unsigned(p, "source_frame")?
            .map(|n| frame(s, n))
            .transpose()?;
        editable(s, li, pos.is_some() || clear || create, false)?;
        if clear {
            if pos.is_some() || opacity.is_some() || create || origin.is_some() {
                return Err("clear no admite posición, opacidad, create ni source_frame".into());
            }
            return a.action(s, fi, li, None, true);
        }
        if !create && (origin.is_some() || pos.is_none() && opacity.is_none()) {
            return Err(
                "Indica una posición, opacidad o create. source_frame requiere create".into(),
            );
        }
        let exists = cel(s, fi, li).is_some();
        if !exists && !create {
            return Err("No hay una celda en esa capa y fotograma".into());
        }
        let base = if exists { fi } else { origin.unwrap_or(fi) };
        let mut edit = Placement::copied(s, base, li);
        if edit.source.is_none() && (s.layers[li].is_tilemap() || origin.is_some()) {
            return Err("Falta una celda de origen para crear el destino".into());
        }
        if let Some((x, y)) = pos {
            (edit.x, edit.y) = (x, y);
        }
        if let Some(opacity) = opacity {
            edit.opacity = opacity;
        }
        return a.action(s, fi, li, Some(edit), true);
    }
    let r = selected(s, p)?;
    if tool == "offset_cels" {
        editable(s, li, true, false)?;
        let (dx, dy) = movement(p)?;
        for fi in r.filter(|&fi| cel(s, fi, li).is_some()) {
            let mut edit = Placement::copied(s, fi, li);
            edit.offset(dx, dy)?;
            a.action(s, fi, li, Some(edit), true)?;
        }
        return Ok(());
    }
    let first = *r.start();
    let last = *r.end();
    let origin = frame(s, unsigned(p, "source_frame")?.unwrap_or(first))?;
    let create = flag(p, "create");
    if tool == "oscillate_cels" {
        editable(s, li, true, false)?;
        let ax = number(p, "amplitude_x", 0.0)?;
        let ay = number(p, "amplitude_y", 0.0)?;
        let cycles = number(p, "cycles", 1.0)?;
        let phase = number(p, "phase_deg", 0.0)?.rem_euclid(360.0).to_radians();
        if ax == 0.0 && ay == 0.0
            || ax.abs().max(ay.abs()) > f64::from(i32::MAX) + 1.0
            || cycles == 0.0
            || cycles.abs() > 64.0
        {
            return Err("Indica alguna amplitud distinta de cero y una magnitud de cycles mayor que 0 y de hasta 64".into());
        }
        for fi in r {
            let exists = cel(s, fi, li).is_some();
            if !exists && !create {
                continue;
            }
            let mut edit = Placement::copied(s, if exists { fi } else { origin }, li);
            if edit.source.is_none() && s.layers[li].is_tilemap() {
                return Err("Falta una celda de origen del mapa".into());
            }
            let t = (fi - first) as f64 / (last - first).max(1) as f64;
            let angle = std::f64::consts::TAU * cycles * t + phase;
            edit.offset(pixel_round(ax * angle.sin()), pixel_round(ay * angle.cos()))?;
            a.action(s, fi, li, Some(edit), true)?;
        }
        return Ok(());
    }
    let kind = tween_kind(s, li, &r, p)?;
    editable(
        s,
        li,
        !matches!(kind, Interpolation::Opacity(_, _)),
        matches!(kind, Interpolation::Scale(..)),
    )?;
    let ease = easing(p)?;
    let interpolate = |a: f64, b: f64, t| a + (b - a) * t;
    for fi in first + 1..last {
        let exists = cel(s, fi, li).is_some();
        if !exists && !create {
            continue;
        }
        let mut edit = Placement::copied(s, if exists { fi } else { origin }, li);
        if edit.source.is_none() {
            return Err("Falta una celda de origen para la transición".into());
        }
        let t = ease((fi - first) as f64 / (last - first) as f64);
        match kind {
            Interpolation::Position((ax, ay), (bx, by)) => {
                edit.x = coord(pixel_round(interpolate(ax.into(), bx.into(), t)))?;
                edit.y = coord(pixel_round(interpolate(ay.into(), by.into(), t)))?;
            }
            Interpolation::Opacity(a, b) => {
                edit.opacity = pixel_round(interpolate(a.into(), b.into(), t)) as u8
            }
            Interpolation::Scale(a, b, center) => {
                let (w, h) = image_size(source(s, origin, li)?.1)?;
                let scale = interpolate(a, b, t);
                let nw = pixel_round(f64::from(w) * scale).max(1);
                let nh = pixel_round(f64::from(h) * scale).max(1);
                edit.image_source = Some(origin);
                if center {
                    let (w, h) = image_size(source(s, edit.source.unwrap_or(origin), li)?.1)?;
                    edit.offset(
                        pixel_round((f64::from(w) - nw as f64) / 2.0),
                        pixel_round((f64::from(h) - nh as f64) / 2.0),
                    )?;
                }
                edit.raster(nw, nh, None)?;
            }
        }
        a.action(s, fi, li, Some(edit), flag(p, "overwrite"))?;
    }
    Ok(())
}

fn pose(s: &SpriteFile, doc: &Document, p: &Value, a: &mut Animation) -> Result<()> {
    if [
        "layer",
        "x",
        "y",
        "opacity",
        "create",
        "clear",
        "source_frame",
    ]
    .iter()
    .any(|key| !p[*key].is_null())
    {
        return Err("bone_rotations se usa con frame y overwrite".into());
    }
    let structure = doc
        .structure
        .as_ref()
        .ok_or("El gemelo no contiene una estructura")?;
    structure.validate(Some(s))?;
    let destination = frame(s, unsigned(p, "frame")?.ok_or("Falta frame")?)?;
    if destination == structure.frame {
        return Err("La pose necesita un destino distinto del fotograma de referencia".into());
    }
    let rotations = p["bone_rotations"]
        .as_object()
        .ok_or("Indica los giros por nombre de hueso")?;
    let bones: HashMap<_, _> = structure
        .bones
        .iter()
        .map(|b| (b.name.as_str(), b))
        .collect();
    for (name, angle) in rotations {
        if !bones.contains_key(name.as_str()) || !angle.as_f64().is_some_and(f64::is_finite) {
            return Err(format!("Hueso o giro inválido '{name}'").into());
        }
    }
    if let Some(support) = structure.support.as_deref()
        && (!bones.contains_key(support)
            || rotations
                .get(support)
                .and_then(Value::as_f64)
                .is_some_and(|x| x.rem_euclid(360.0) != 0.0))
    {
        return Err(format!("Apoyo fijo inválido o con giro: '{support}'").into());
    }
    let guide = structure
        .guide
        .as_deref()
        .map(|name| s.find_layer(name))
        .transpose()?;
    let mut children = HashMap::<_, Vec<_>>::new();
    for b in &structure.bones {
        children.entry(b.parent.as_deref()).or_default().push(b);
    }
    let mut transforms = HashMap::new();
    let mut stack = children[&None].clone();
    while let Some(b) = stack.pop() {
        let parent = b
            .parent
            .as_deref()
            .map_or(Rotation::IDENTITY, |p| transforms[p]);
        let degrees = rotations
            .get(&b.name)
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        transforms.insert(
            b.name.as_str(),
            parent.compose(Rotation::around(b.pivot, degrees)),
        );
        if let Some(kids) = children.get(&Some(b.name.as_str())) {
            stack.extend(kids);
        }
    }
    let fixed = structure
        .support
        .as_deref()
        .map_or(Rotation::IDENTITY, |b| transforms[b].inverse());
    let mut count = 0;
    for b in &structure.bones {
        let Some(name) = &b.layer else {
            continue;
        };
        let li = s.find_layer(name)?;
        if guide == Some(li) {
            return Err(format!("El hueso '{}' está vinculado a la guía", b.name).into());
        }
        editable(s, li, true, true)?;
        let mut edit = Placement::copied(s, structure.frame, li);
        let (_, base) = source(s, structure.frame, li)
            .map_err(|_| format!("Falta la celda de referencia de '{name}'"))?;
        if structure.support.as_deref() != Some(b.name.as_str()) {
            edit.rotate(
                image_size(base)?,
                fixed.compose(transforms[b.name.as_str()]),
            )?;
        }
        a.action(s, destination, li, Some(edit), flag(p, "overwrite"))?;
        count += 1;
    }
    if count == 0 {
        return Err("Vincula al menos una capa de imagen a la estructura".into());
    }
    Ok(())
}

impl Animation {
    pub(super) fn verify(&self, old: &SpriteFile, new: &SpriteFile) -> Result<()> {
        if old.width != new.width
            || old.height != new.height
            || old.color_mode != new.color_mode
            || old.layer_opacity_valid != new.layer_opacity_valid
            || old.pixel_ratio != new.pixel_ratio
            || old.transparent_index != new.transparent_index
            || old.grid != new.grid
            || old.layers != new.layers
            || old.palette != new.palette
            || old.user_data != new.user_data
            || self.slices != new.slices
            || !same_tags(&self.tags, &new.tags)
            || old.tilesets != new.tilesets
            || self.frames.len() != new.frames.len()
        {
            return Err(
                "La animación altera metadatos o estructura fuera del alcance previsto".into(),
            );
        }
        for (index, (expected, actual)) in self.frames.iter().zip(&new.frames).enumerate() {
            let fi = index + 1;
            if expected.duration != actual.duration_ms {
                return Err(format!("Duración inesperada en el fotograma {fi}").into());
            }
            let layers: BTreeSet<_> = actual
                .cels
                .iter()
                .map(|c| c.layer_index as usize)
                .chain(expected.base.into_iter().flat_map(|i| {
                    old.frames[i - 1]
                        .cels
                        .iter()
                        .map(|c| c.layer_index as usize)
                }))
                .chain(
                    self.edits
                        .range((fi, 0)..=(fi, usize::MAX))
                        .map(|(&(_, li), _)| li),
                )
                .chain(self.transfer.iter().flat_map(|t| t.layers(fi)))
                .collect();
            if actual
                .cels
                .iter()
                .map(|c| c.layer_index)
                .collect::<BTreeSet<_>>()
                .len()
                != actual.cels.len()
            {
                return Err(format!("Celdas duplicadas en el fotograma {fi}").into());
            }
            for li in layers {
                let actual = cel(new, fi, li);
                let transferred = self.transfer.as_ref().and_then(|t| t.get(fi, li));
                let valid = match (self.edits.get(&(fi, li)), transferred) {
                    (Some(Some(e)), _) => match actual {
                        Some(c) => self.verify_placement(old, li, e, c)?,
                        None => false,
                    },
                    (Some(None), _) => actual.is_none(),
                    (None, Some(expected)) => actual == Some(expected),
                    (None, None) => {
                        let prior = expected.base.and_then(|i| cel(old, i, li).map(|c| (i, c)));
                        match (prior, actual) {
                            (None, None) => true,
                            (Some((i, c)), Some(new_c)) => {
                                self.verify_existing(old, i, fi, li, c, new_c)?
                            }
                            _ => false,
                        }
                    }
                };
                if !valid {
                    return Err(format!(
                        "Resultado inesperado para '{}' en el fotograma {fi}",
                        old.layers[li].full_path
                    )
                    .into());
                }
            }
        }
        Ok(())
    }

    fn verify_existing(
        &self,
        old: &SpriteFile,
        i: usize,
        fi: usize,
        li: usize,
        prior: &Cel,
        actual: &Cel,
    ) -> Result<bool> {
        if (prior.x, prior.y, prior.opacity, prior.z_index)
            != (actual.x, actual.y, actual.opacity, actual.z_index)
        {
            return Ok(false);
        }
        if let Some(reorder) = &self.reorder {
            return reorder.verify(old, i - 1, fi - 1, li, actual);
        }
        if fi > old.frames.len() {
            let (root, base) = source(old, i, li)?;
            return Ok(if old.layers[li].flags.prefer_linked_cels {
                actual.content
                    == (CelContent::Linked {
                        target_frame: (root - 1) as u16,
                    })
                    && actual.user_data == UserData::default()
            } else {
                actual.content == base.content && actual.user_data == base.user_data
            });
        }
        Ok(actual.user_data == prior.user_data
            && match prior.content {
                CelContent::Linked { target_frame } => self.old_to_new[target_frame as usize]
                    .is_some_and(|target| {
                        actual.content
                            == (CelContent::Linked {
                                target_frame: (target - 1) as u16,
                            })
                    }),
                _ => actual.content == prior.content,
            })
    }

    fn verify_placement(
        &self,
        old: &SpriteFile,
        li: usize,
        e: &Placement,
        c: &Cel,
    ) -> Result<bool> {
        if (e.x, e.y, e.opacity) != (c.x, c.y, c.opacity) {
            return Ok(false);
        }
        if let Some(fi) = e.source {
            let prior = cel(old, fi, li).ok_or("Falta la celda de origen prevista")?;
            let root = source(old, fi, li)?.1;
            if c.z_index != prior.z_index || c.user_data != root.user_data {
                return Ok(false);
            }
            let image = match e.image_source {
                Some(i) => source(old, i, li)?.1,
                None => root,
            };
            return match &e.raster {
                Some(r) => verify_raster(old, image, c, r),
                None => Ok(c.content == image.content),
            };
        }
        let size = (old.width, old.height);
        Ok(c.z_index == 0
            && c.user_data == UserData::default()
            && matches!(&c.content, CelContent::Image { width, height, pixels_raw }
                if (*width, *height) == size && pixels_raw.iter().all(|&b| b == transparent(old))))
    }

    pub(super) fn prepare_input<'a>(&self, bytes: &'a [u8]) -> Result<Cow<'a, [u8]>> {
        let Some(remaps) = &self.slice_keys else {
            return Ok(Cow::Borrowed(bytes));
        };
        let bad = "No se pudieron preparar las claves de slices";
        let mut out = bytes.get(..128).ok_or(bad)?.to_vec();
        let frame_count = u16_at(bytes, 6)? as usize;
        let mut offset = 128usize;
        let mut slices = remaps.iter();
        for _ in 0..frame_count {
            let size = u32_at(bytes, offset)? as usize;
            let frame = bytes
                .get(offset..offset.checked_add(size).ok_or(bad)?)
                .ok_or(bad)?;
            let start = out.len();
            out.extend_from_slice(frame.get(..16).ok_or(bad)?);
            let small_count = u16_at(frame, 6)?;
            let large_count = u32_at(frame, 12)?;
            let count = if large_count != 0 {
                large_count as usize
            } else if small_count == u16::MAX {
                0
            } else {
                small_count as usize
            };
            let mut pos = 16usize;
            for _ in 0..count {
                let len = u32_at(frame, pos)? as usize;
                let chunk = frame
                    .get(pos..pos.checked_add(len).ok_or(bad)?)
                    .ok_or(bad)?;
                let kind = u16_at(chunk, 4)?;
                if kind == 0x2022 {
                    // La API Lua de Aseprite solo ofrece los campos del primer fotograma del slice.
                    let keys = slices.next().ok_or(bad)?;
                    let flags = u32_at(chunk, 10)?;
                    let keys_start = 20 + u16_at(chunk, 18)? as usize;
                    let key_size = 20
                        + if flags & 1 != 0 { 16 } else { 0 }
                        + if flags & 2 != 0 { 8 } else { 0 };
                    let chunk_start = out.len();
                    out.extend_from_slice(chunk.get(..keys_start).ok_or(bad)?);
                    out[chunk_start + 6..chunk_start + 10]
                        .copy_from_slice(&(keys.len() as u32).to_le_bytes());
                    for &(i, new) in keys {
                        let key = keys_start + i * key_size;
                        out.extend_from_slice(&((new - 1) as u32).to_le_bytes());
                        out.extend_from_slice(chunk.get(key + 4..key + key_size).ok_or(bad)?);
                    }
                    write_size(&mut out, chunk_start)?;
                } else {
                    out.extend_from_slice(chunk);
                }
                pos += len;
            }
            out.extend_from_slice(&frame[pos..]);
            write_size(&mut out, start)?;
            offset += size;
        }
        if slices.next().is_some() {
            return Err(bad.into());
        }
        write_size(&mut out, 0)?;
        Ok(Cow::Owned(out))
    }

    pub(super) fn execute_native(&self, input: &[u8]) -> Result<Option<Vec<u8>>> {
        self.reorder
            .as_ref()
            .map(|reorder| reorder.execute(input, &self.tags))
            .transpose()
    }

    pub(super) fn asset(&self) -> Option<&[u8]> {
        self.transfer
            .as_ref()
            .map(|transfer| transfer.asset.as_slice())
    }
}

fn u16_at(bytes: &[u8], at: usize) -> Result<u16> {
    Ok(u16::from_le_bytes(
        bytes
            .get(at..at + 2)
            .ok_or("Dato de sprite incompleto")?
            .try_into()?,
    ))
}

fn u32_at(bytes: &[u8], at: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(
        bytes
            .get(at..at + 4)
            .ok_or("Dato de sprite incompleto")?
            .try_into()?,
    ))
}

fn write_size(out: &mut [u8], start: usize) -> Result<()> {
    let size = u32::try_from(out.len() - start)?;
    out[start..start + 4].copy_from_slice(&size.to_le_bytes());
    Ok(())
}

fn transparent(s: &SpriteFile) -> u8 {
    if s.color_mode == ColorMode::Indexed {
        s.transparent_index
    } else {
        0
    }
}

fn verify_raster(s: &SpriteFile, image: &Cel, actual: &Cel, r: &Raster) -> Result<bool> {
    let CelContent::Image {
        width: w,
        height: h,
        pixels_raw: source,
    } = &image.content
    else {
        return Err("Falta la imagen original de la transformación".into());
    };
    let CelContent::Image {
        width,
        height,
        pixels_raw,
    } = &actual.content
    else {
        return Ok(false);
    };
    if (*width, *height) != (r.width, r.height) {
        return Ok(false);
    }
    let bpp = s.color_mode.bytes_per_pixel();
    let transparent = [transparent(s); 4];
    for (i, pixel) in pixels_raw.chunks_exact(bpp).enumerate() {
        let x = (i % *width as usize) as f64;
        let y = (i / *width as usize) as f64;
        let (sx, sy) = if let Some(inv) = r.rotation {
            let (x, y) = inv.apply(x, y);
            (pixel_round(x), pixel_round(y))
        } else {
            (
                (x * f64::from(*w) / f64::from(*width)).floor() as i64,
                (y * f64::from(*h) / f64::from(*height)).floor() as i64,
            )
        };
        let expected = if sx >= 0 && sy >= 0 && sx < i64::from(*w) && sy < i64::from(*h) {
            let offset = (sy as usize * *w as usize + sx as usize) * bpp;
            &source[offset..offset + bpp]
        } else {
            &transparent[..bpp]
        };
        if pixel != expected {
            return Ok(false);
        }
    }
    Ok(true)
}

fn same_tags(a: &[Tag], b: &[Tag]) -> bool {
    let ordered = |tags: &[Tag]| {
        let mut tags = tags.to_vec();
        tags.sort_by(|a, b| {
            (
                a.from_frame,
                a.to_frame,
                &a.name,
                a.direction as u8,
                a.repeat,
                a.color,
            )
                .cmp(&(
                    b.from_frame,
                    b.to_frame,
                    &b.name,
                    b.direction as u8,
                    b.repeat,
                    b.color,
                ))
        });
        tags
    };
    a.len() == b.len() && ordered(a) == ordered(b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use aseprite_format::{LayerSpec, SpriteBuilder};
    use std::fs;

    fn sample() -> Result<SpriteFile> {
        let mut b = SpriteBuilder::new(12, 12, ColorMode::Rgba);
        let layer = b.add_layer(LayerSpec::image("Luz"));
        for _ in 0..4 {
            b.add_frame(100);
        }
        b.add_compressed_cel(0, layer, 2, 2, 1, 1, 255, 0, &[255, 0, 0, 255]);
        b.add_compressed_cel(2, layer, 8, 2, 1, 1, 255, 0, &[255, 0, 0, 255]);
        b.add_linked_cel(3, layer, 8, 2, 255, 2);
        Ok(SpriteFile::from_bytes(&b.build())?)
    }

    #[test]
    fn duration_verifies_all_other_timeline_state() -> Result<()> {
        let s = sample()?;
        let doc = Document::parse("", false)?;
        let a = plan(
            &s,
            &doc,
            "set_frame_duration",
            &mut json!({"start_frame":2,"duration_ms":123}),
        )?
        .unwrap();
        let mut out = s.clone();
        out.frames[1].duration_ms = 123;
        a.verify(&s, &out)?;
        out.frames[0].cels[0].x += 1;
        assert!(a.verify(&s, &out).is_err());
        Ok(())
    }

    #[test]
    fn edits_respect_link_dependencies_and_tween_keys() -> Result<()> {
        let s = sample()?;
        let doc = Document::parse("", false)?;
        let r = plan(&s, &doc, "delete_frames", &mut json!({"start_frame":3}));
        assert!(
            r.is_err(),
            "El cuarto fotograma comparte la imagen del tercero"
        );
        let r = plan(
            &s,
            &doc,
            "offset_cels",
            &mut json!({"start_frame":3,"layer":"Luz","dx":1,"dy":0}),
        );
        assert!(r.is_err());
        let a = plan(
            &s,
            &doc,
            "tween_cels",
            &mut json!({"start_frame":1,"end_frame":3,
            "layer":"Luz","kind":"position","create":true}),
        )?
        .unwrap();
        assert_eq!(a.edits.len(), 1);
        assert_eq!(a.edits[&(2, 0)].as_ref().unwrap().x, 5);
        let r = plan(
            &s,
            &doc,
            "copy_frames",
            &mut json!({"source_frame":1,"target_frame":4,"overwrite":true}),
        );
        assert!(r.is_err());
        Ok(())
    }

    #[test]
    fn delete_renumbers_slice_keys_without_changing_their_geometry() -> Result<()> {
        let mut b = SpriteBuilder::new(12, 12, ColorMode::Rgba);
        b.add_layer(LayerSpec::image("Luz"));
        for _ in 0..4 {
            b.add_frame(100);
        }
        b.add_slice("Inicio", 1, 0, 0, 4, 4, Some((0, 0)));
        b.add_slice("Ancla", 2, 1, 1, 4, 4, Some((1, 1)));
        b.add_slice("Final", 4, 2, 2, 4, 4, Some((2, 2)));
        let bytes = b.build();
        let s = SpriteFile::from_bytes(&bytes)?;
        let doc = Document::parse(
            "## Estructura\n- fotograma de referencia: 4\n\n| Hueso | Padre | Pivote | Extremo | Capa |\n| --- | --- | --- | --- | --- |\n| raíz | — | (0, 0) | (1, 0) | Luz |\n",
            false,
        )?;
        let a = plan(&s, &doc, "delete_frames", &mut json!({"start_frame":2}))?.unwrap();
        assert_eq!(a.reference_frame(), Some(3));
        let patched = SpriteFile::from_bytes(&a.prepare_input(&bytes)?)?;
        assert_eq!(patched.slices, a.slices);
        assert_eq!(
            patched
                .slices
                .iter()
                .map(|slice| slice.keys[0].frame)
                .collect::<Vec<_>>(),
            [1, 2, 3]
        );
        assert_eq!(patched.slices[1].keys[0].pivot, Some((1, 1)));
        Ok(())
    }

    #[test]
    #[ignore = "requiere ASEPRITE_PATH con el ejecutable real"]
    fn real_animation_operations() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("luz.aseprite");
        crate::edit(
            &path,
            "create_canvas",
            Some(false),
            "prueba de animación",
            r#"
            spr=Sprite(12,12,ColorMode.RGB)
            local layer=spr.layers[1]
            layer.name="Base"
            local arm=spr:newLayer()
            arm.name="Brazo"
            local shade=spr:newLayer()
            shade.name="Pantalla"
            local image=Image(2,2,ColorMode.RGB)
            image:clear(app.pixelColor.rgba(255,0,0,255))
            spr:newCel(layer,1,image,Point(1,6))
            spr:newCel(arm,1,image,Point(3,6))
            spr:newCel(shade,1,image,Point(6,6))
            spr:newEmptyFrame()
            spr:newSlice(Rectangle(1,1,2,2)).name="Ancla"
        "#,
        )?;
        let run = |name, p| crate::managed(&path, name, p);
        let before = fs::read(&path)?;
        let measured = run("set_frame_duration", json!({"duration_ms":251}))?;
        assert_eq!(measured["changed_pixels"], 0);
        assert_eq!(measured["structure_changed"], true);
        run("add_frames", json!({"count": 2}))?;
        run(
            "set_tag",
            json!({"name":"Ciclo","from_frame":1,"to_frame":0,"direction":"pingpong"}),
        )?;
        run("duplicate_frames", json!({"start_frame":1}))?;
        run(
            "copy_frames",
            json!({"source_frame":1,"target_frame":2,"layers":["Pantalla"]}),
        )?;
        assert!(
            run(
                "copy_frames",
                json!({"source_frame":1,"target_frame":2,"layers":["Pantalla"]})
            )
            .is_err()
        );
        run(
            "place_cel",
            json!({"layer":"Pantalla","frame":2,"opacity":90}),
        )?;
        run(
            "offset_cels",
            json!({"layer":"Pantalla","start_frame":2,"dx":1,"dy":1}),
        )?;
        run(
            "tween_cels",
            json!({"layer":"Pantalla","start_frame":1,"end_frame":5,
            "kind":"scale","start_scale":1.0,"end_scale":2.0,"create":true,"overwrite":true}),
        )?;
        run(
            "oscillate_cels",
            json!({"layer":"Pantalla","start_frame":2,"end_frame":5,"amplitude_y":1}),
        )?;
        crate::update_design(
            &path,
            &serde_json::from_value(json!({"structure":{"frame":1,"support":"base","bones":[
                {"name":"base","pivot":[1,6],"end":[3,6],"layer":"Base"},
                {"name":"brazo","parent":"base","pivot":[3,6],"end":[6,6],"layer":"Brazo"},
                {"name":"pantalla","parent":"brazo","pivot":[6,6],"end":[7,6],"layer":"Pantalla"}
            ]}}))?,
        )?;
        run(
            "place_cel",
            json!({"frame":2,"bone_rotations":{"brazo":-90},"overwrite":true}),
        )?;
        let posed = SpriteFile::from_path(&path)?;
        let base = cel(&posed, 2, 0).unwrap();
        let shade = cel(&posed, 2, 2).unwrap();
        assert_eq!((base.x, base.y), (1, 6));
        assert_eq!((shade.x, shade.y), (3, 2));
        run("delete_frames", json!({"start_frame":3,"end_frame":4}))?;
        let out = SpriteFile::from_path(&path)?;
        assert_eq!(out.frames.len(), 3);
        assert_eq!(out.tags[0].to_frame, 3);
        crate::revert_snapshot(&path, measured["snapshot_id"].as_str().unwrap(), false)?;
        assert_eq!(fs::read(path)?, before);

        let path = dir.path().join("referencia.aseprite");
        let mut builder = SpriteBuilder::new(12, 12, ColorMode::Rgba);
        let layer = builder.add_layer(LayerSpec::image("Luz"));
        for _ in 0..4 {
            builder.add_frame(100);
        }
        builder.add_compressed_cel(1, layer, 2, 2, 1, 1, 255, 0, &[255, 0, 0, 255]);
        builder.add_linked_cel(3, layer, 2, 2, 255, 1);
        builder.add_slice("Ancla", 4, 1, 1, 4, 4, Some((1, 1)));
        let (original, _) =
            crate::runner::execute(dir.path(), Some(&builder.build()), "assert(spr)")?;
        fs::write(&path, original)?;
        crate::update_design(
            &path,
            &serde_json::from_value(json!({"structure":{"frame":4,"bones":[
                {"name":"luz","pivot":[2,2],"end":[2,3],"layer":"Luz"}
            ]}}))?,
        )?;
        crate::managed(&path, "delete_frames", json!({"start_frame":1}))?;
        let shifted = SpriteFile::from_path(&path)?;
        assert_eq!(shifted.slices[0].keys[0].frame, 3);
        assert_eq!(shifted.slices[0].keys[0].pivot, Some((1, 1)));
        assert_eq!(
            cel(&shifted, 3, 0).unwrap().content,
            CelContent::Linked { target_frame: 0 }
        );
        let design = crate::read_design(&path, &Default::default())?;
        assert_eq!(design["structure"]["frame"], 3);
        assert!(crate::managed(&path, "delete_frames", json!({"start_frame":1})).is_err());
        Ok(())
    }
}
