use super::*;
use crate::{
    check_pending,
    paths::{Work, read},
};
use std::path::Path;

pub(super) struct Transfer {
    pub(super) asset: Vec<u8>,
    cels: BTreeMap<(usize, usize), Cel>,
}

impl Transfer {
    pub(super) fn get(&self, frame: usize, layer: usize) -> Option<&Cel> {
        self.cels.get(&(frame, layer))
    }

    pub(super) fn layers(&self, frame: usize) -> impl Iterator<Item = usize> + '_ {
        self.cels
            .range((frame, 0)..=(frame, usize::MAX))
            .map(|(&(_, layer), _)| layer)
    }
}

pub(super) fn plan(destination: &SpriteFile, p: &mut Value) -> Result<Transfer> {
    let name = p["source_filename"]
        .as_str()
        .ok_or("Falta source_filename")?;
    let work = Work::new(Path::new(name))?;
    let path = work
        .dir
        .join(work.sprite.ok_or("Falta el sprite de origen")?);
    check_pending(&path)?;
    let asset = read(&path, 256 * 1024 * 1024)?.ok_or("Falta el sprite de origen")?;
    check_pending(&path)?;
    let origin = SpriteFile::from_bytes(&asset)?;
    if origin.color_mode != destination.color_mode
        || origin.color_mode == ColorMode::Indexed
            && (origin.palette != destination.palette
                || origin.transparent_index != destination.transparent_index)
    {
        return Err("Los sprites necesitan el mismo modo de color y, si son indexados, la misma paleta e índice transparente".into());
    }
    let from = origin.find_layer(p["source_layer"].as_str().ok_or("Falta source_layer")?)?;
    let layer = &origin.layers[from];
    if layer.kind != LayerKind::Image || layer.flags.background || layer.flags.reference {
        return Err("El origen debe ser una capa de imagen transparente".into());
    }
    let to = destination.find_layer(p["target_layer"].as_str().ok_or("Falta target_layer")?)?;
    editable(destination, to, true, true)?;
    let frames = selected(&origin, p)?;
    let first = frame(
        destination,
        unsigned(p, "target_frame")?.ok_or("Falta target_frame")?,
    )?;
    frame(destination, first + frames.clone().count() - 1)?;
    let mut cels = BTreeMap::new();
    let mut rows = Vec::new();
    let mut pixels = 0;
    for (fi, target) in frames.zip(first..) {
        let Some(original) = cel(&origin, fi, from) else {
            continue;
        };
        if cel(destination, target, to).is_some() && !flag(p, "overwrite") {
            return Err(format!(
                "Hay una celda en el fotograma {target}. Se requiere overwrite=true"
            )
            .into());
        }
        let (root_frame, root) = source(&origin, fi, from)?;
        let (width, height) = image_size(root)?;
        pixels += u64::from(width) * u64::from(height);
        if pixels > MAX_RASTER_PIXELS {
            return Err("La transferencia supera 16 777 216 píxeles en total".into());
        }
        cels.insert(
            (target, to),
            Cel {
                layer_index: to as u16,
                x: original.x,
                y: original.y,
                opacity: original.opacity,
                z_index: original.z_index,
                content: root.content.clone(),
                user_data: root.user_data.clone(),
            },
        );
        rows.push((fi, root_frame, target));
    }
    if cels.is_empty() {
        return Err("No hay celdas de origen en el rango elegido".into());
    }
    p["transfer"] = json!({"source_layer":from + 1, "target_layer":to + 1, "rows":rows});
    Ok(Transfer { asset, cels })
}
