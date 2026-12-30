use super::*;

const CEL: u16 = 0x2005;
const TAGS: u16 = 0x2018;
const USER_DATA: u16 = 0x2020;
const CEL_HEADER: usize = 22;

pub(super) struct Reorder {
    order: Vec<usize>,
    positions: Vec<usize>,
    roots: HashMap<(usize, usize), usize>,
    first: HashMap<(usize, usize), usize>,
    crossed: BTreeSet<(usize, usize)>,
}

pub(super) fn plan(
    sprite: &SpriteFile,
    doc: &Document,
    params: &Value,
    animation: &mut Animation,
) -> Result<Reorder> {
    let selected = selected(sprite, params)?;
    let start = *selected.start() - 1;
    let end = *selected.end();
    let count = sprite.frames.len();
    let target = unsigned(params, "target_frame")?
        .filter(|n| (1..=count - (end - start) + 1).contains(n))
        .ok_or("Posición final del rango fuera de la línea de tiempo")?
        - 1;
    if start == target {
        return Err("El rango ya empieza en la posición solicitada".into());
    }
    let mut order = (0..start).chain(end..count).collect::<Vec<_>>();
    order.splice(target..target, start..end);
    let mut positions = vec![0; count];
    for (new, &old) in order.iter().enumerate() {
        positions[old] = new;
    }
    for tag in &mut animation.tags {
        let members = positions
            .get(tag.from_frame.saturating_sub(1)..tag.to_frame)
            .filter(|members| !members.is_empty())
            .ok_or("Una etiqueta está fuera de rango")?;
        let first = *members.iter().min().unwrap();
        let last = *members.iter().max().unwrap();
        if last - first + 1 != members.len() {
            return Err(format!("El movimiento dividiría la etiqueta '{}'", tag.name).into());
        }
        tag.from_frame = first + 1;
        tag.to_frame = last + 1;
    }
    let mut remaps = Vec::new();
    for slice in &mut animation.slices {
        let active = slice
            .keys
            .iter()
            .enumerate()
            .map(|(index, key)| (key.frame - 1, index))
            .collect::<BTreeMap<_, _>>();
        let mut previous = None;
        let mut keys = Vec::new();
        let mut remap = Vec::new();
        for (new, &old) in order.iter().enumerate() {
            let key = active.range(..=old).next_back().map(|(_, &index)| index);
            if key == previous {
                continue;
            }
            let index = key.ok_or_else(|| {
                format!(
                    "El movimiento dejaría al slice '{}' sin clave después de su activación",
                    slice.name,
                )
            })?;
            let mut moved = slice.keys[index].clone();
            moved.frame = new + 1;
            keys.push(moved);
            remap.push((index, new + 1));
            previous = key;
        }
        slice.keys = keys;
        remaps.push(remap);
    }
    if animation.slices != sprite.slices {
        animation.slice_keys = Some(remaps);
    }
    if let Some(structure) = &doc.structure {
        let new = positions
            .get(structure.frame.wrapping_sub(1))
            .ok_or("El fotograma de referencia está fuera de rango")?
            + 1;
        animation.reference_frame = (new != structure.frame).then_some(new);
    }
    animation.frames = order
        .iter()
        .map(|&old| Frame {
            base: Some(old + 1),
            duration: sprite.frames[old].duration_ms,
        })
        .collect();
    animation.old_to_new = positions.iter().map(|&new| Some(new + 1)).collect();

    let mut roots = HashMap::new();
    let mut first = HashMap::new();
    let mut crossed = BTreeSet::new();
    for (old, frame) in sprite.frames.iter().enumerate() {
        for cel in &frame.cels {
            let layer = usize::from(cel.layer_index);
            let root = match cel.content {
                CelContent::Linked { target_frame } => {
                    let target = usize::from(target_frame);
                    let root = *roots
                        .get(&(target, layer))
                        .ok_or("Enlace de celda inválido")?;
                    if positions[target] > positions[old] {
                        crossed.insert((root, layer));
                    }
                    root
                }
                _ => old,
            };
            if roots.insert((old, layer), root).is_some() {
                return Err("Hay celdas duplicadas en un fotograma".into());
            }
            let pos = positions[old];
            let first_pos = first.entry((root, layer)).or_insert(pos);
            *first_pos = pos.min(*first_pos);
        }
    }
    Ok(Reorder {
        order,
        positions,
        roots,
        first,
        crossed,
    })
}

impl Reorder {
    fn source(&self, old: usize, layer: usize, link: Option<usize>) -> (usize, Option<usize>) {
        let root = self.roots[&(old, layer)];
        if self.crossed.contains(&(root, layer)) {
            let first = self.first[&(root, layer)];
            (root, (self.positions[old] != first).then_some(first))
        } else {
            (old, link.map(|target| self.positions[target]))
        }
    }

    pub(super) fn verify(
        &self,
        sprite: &SpriteFile,
        old: usize,
        new: usize,
        layer: usize,
        actual: &Cel,
    ) -> Result<bool> {
        let prior = cel(sprite, old + 1, layer).ok_or("Falta la celda reordenada")?;
        let link = match prior.content {
            CelContent::Linked { target_frame } => Some(usize::from(target_frame)),
            _ => None,
        };
        let (root, target) = self.source(old, layer, link);
        let image = cel(sprite, root + 1, layer).ok_or("Falta la imagen de la celda reordenada")?;
        let crossed = self.crossed.contains(&(self.roots[&(old, layer)], layer));
        let user_data = match (crossed, target) {
            (true, Some(_)) => &UserData::default(),
            (true, None) => &image.user_data,
            (false, _) => &prior.user_data,
        };
        Ok(self.positions[old] == new
            && &actual.user_data == user_data
            && match target {
                Some(target) => {
                    actual.content
                        == (CelContent::Linked {
                            target_frame: target as u16,
                        })
                }
                None => actual.content == image.content,
            })
    }

    pub(super) fn execute(&self, input: &[u8], tags: &[Tag]) -> Result<Vec<u8>> {
        let bad = "Estructura de fotogramas incoherente";
        let mut offset = 128;
        let mut frames = Vec::new();
        let mut globals = Vec::new();
        let mut raw_cels: HashMap<_, (_, Option<&[u8]>)> = HashMap::new();
        for old in 0..self.order.len() {
            let len = u32_at(input, offset)? as usize;
            let frame = input.get(offset..offset + len).ok_or(bad)?;
            let header = frame.get(..16).ok_or(bad)?;
            let mut chunks = Vec::new();
            let mut last_cel = None;
            let mut pos = 16;
            while pos < frame.len() {
                let len = u32_at(frame, pos)? as usize;
                let chunk = frame
                    .get(pos..pos + len)
                    .filter(|c| c.len() >= 6)
                    .ok_or(bad)?;
                let kind = u16_at(chunk, 4)?;
                if kind == CEL {
                    let key = (old, usize::from(u16_at(chunk, 6)?));
                    raw_cels.insert(key, (chunk, None));
                    last_cel = Some(key);
                    chunks.push(chunk);
                } else if let Some(key) = last_cel
                    && matches!(kind, 0x2006 | USER_DATA)
                {
                    if kind == 0x2006 {
                        chunks.push(chunk);
                    } else if raw_cels
                        .get_mut(&key)
                        .ok_or(bad)?
                        .1
                        .replace(chunk)
                        .is_some()
                    {
                        return Err("La celda tiene bloques de datos duplicados".into());
                    }
                } else if old == 0
                    && matches!(
                        kind,
                        0x0004
                            | 0x0011
                            | 0x2004
                            | 0x2007
                            | 0x2008
                            | TAGS
                            | 0x2019
                            | USER_DATA
                            | 0x2022
                            | 0x2023
                    )
                {
                    last_cel = None;
                    globals.push(chunk);
                } else {
                    return Err(format!(
                        "No se puede reordenar el bloque 0x{kind:04X} en el fotograma {}",
                        old + 1
                    )
                    .into());
                }
                pos += len;
            }
            frames.push((header, chunks));
            offset += len;
        }
        let mut out = Vec::with_capacity(input.len());
        out.extend_from_slice(&input[..128]);
        for (new, &old) in self.order.iter().enumerate() {
            let (header, chunks) = &frames[old];
            let start = out.len();
            out.extend_from_slice(header);
            let mut count = u32::try_from(chunks.len())?;
            if new == 0 {
                write_globals(&mut out, &globals, tags)?;
                count += u32::try_from(globals.len())?;
            }
            let mut chunks = chunks.iter().copied().peekable();
            while let Some(chunk) = chunks.next() {
                let layer = usize::from(u16_at(chunk, 6)?);
                let link = if u16_at(chunk, 13)? == 1 {
                    Some(usize::from(u16_at(chunk, CEL_HEADER)?))
                } else {
                    None
                };
                let (root, target) = self.source(old, layer, link);
                let crossed = self.crossed.contains(&(self.roots[&(old, layer)], layer));
                let prior_data = raw_cels[&(old, layer)].1;
                if crossed && link.is_some() && prior_data.is_some() {
                    return Err("El vínculo que cambiaría de origen contiene datos propios".into());
                }
                let (image, root_data) = raw_cels[&(root, layer)];
                let at = out.len();
                out.extend_from_slice(&chunk[..CEL_HEADER]);
                if let Some(target) = target {
                    out[at + 13..at + 15].copy_from_slice(&1u16.to_le_bytes());
                    out.extend_from_slice(&(target as u16).to_le_bytes());
                } else {
                    out[at + 13..at + 15].copy_from_slice(&image[13..15]);
                    out.extend_from_slice(&image[CEL_HEADER..]);
                }
                write_size(&mut out, at)?;
                while let Some(extra) = chunks.next_if(|next| next[4..6] == 0x2006u16.to_le_bytes())
                {
                    out.extend_from_slice(extra);
                }
                let user_data = if crossed {
                    target.is_none().then_some(root_data).flatten()
                } else {
                    prior_data
                };
                if let Some(data) = user_data {
                    out.extend_from_slice(data);
                    count += 1;
                }
            }
            out[start + 6..start + 8]
                .copy_from_slice(&(count.min(u32::from(u16::MAX)) as u16).to_le_bytes());
            out[start + 12..start + 16].copy_from_slice(&count.to_le_bytes());
            write_size(&mut out, start)?;
        }
        write_size(&mut out, 0)?;
        Ok(out)
    }
}

fn write_globals(out: &mut Vec<u8>, globals: &[&[u8]], tags: &[Tag]) -> Result<()> {
    let bad = "Estructura de etiquetas incoherente";
    let mut chunks = globals.iter().copied().peekable();
    let mut wrote_tags = false;
    while let Some(chunk) = chunks.next() {
        if u16_at(chunk, 4)? != TAGS {
            out.extend_from_slice(chunk);
            continue;
        }
        if wrote_tags || usize::from(u16_at(chunk, 6)?) != tags.len() {
            return Err(bad.into());
        }
        wrote_tags = true;
        let start = out.len();
        out.extend_from_slice(&chunk[..16]);
        let mut pos = 16;
        let mut entries = Vec::new();
        for tag in tags {
            let end = pos + 19 + usize::from(u16_at(chunk, pos + 17)?);
            let data = chunks.next_if(|next| next[4..6] == USER_DATA.to_le_bytes());
            entries.push((tag, chunk.get(pos..end).ok_or(bad)?, data));
            pos = end;
        }
        let with_data = entries.iter().filter(|(_, _, data)| data.is_some()).count();
        if with_data > 0 && with_data != entries.len() {
            return Err("El bloque de datos de las etiquetas está incompleto".into());
        }
        // Aseprite asigna estos bloques después de ordenar sus etiquetas por rango.
        entries.sort_by_key(|(tag, _, _)| (tag.from_frame, std::cmp::Reverse(tag.to_frame)));
        for (tag, bytes, _) in &entries {
            out.extend_from_slice(&((tag.from_frame - 1) as u16).to_le_bytes());
            out.extend_from_slice(&((tag.to_frame - 1) as u16).to_le_bytes());
            out.extend_from_slice(&bytes[4..]);
        }
        write_size(out, start)?;
        for (_, _, data) in entries {
            if let Some(data) = data {
                out.extend_from_slice(data);
            }
        }
    }
    Ok(())
}
