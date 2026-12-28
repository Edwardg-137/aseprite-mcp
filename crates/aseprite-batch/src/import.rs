use super::*;
use aseprite_format::{CelContent, ColorMode, LayerKind, LayerSpec, Rgba, SpriteBuilder};
use image::{
    AnimationDecoder, ImageDecoder, RgbaImage,
    codecs::{gif::GifDecoder, png::PngDecoder},
};
use std::io::Cursor;

const MAX_PIXELS: u64 = 8_388_608;

pub(super) struct Import {
    pub asset: Vec<u8>,
    images: Vec<RgbaImage>,
    durations: Vec<Option<u16>>,
    layer: String,
    index: Option<usize>,
    first: usize,
    x: u32,
    y: u32,
}

pub(super) fn plan(s: &SpriteFile, p: &mut Value) -> Result<Import> {
    let path = Path::new(p["image"].as_str().ok_or("Falta la imagen de origen")?);
    let (directory, image_name) = Work::resolve(path)?;
    let path = directory.join(image_name);
    let name = p["layer"]
        .as_str()
        .ok_or("Falta la capa de destino")?
        .to_owned();
    let exact = s
        .layers
        .iter()
        .any(|l| l.full_path == name || l.name == name);
    let index = if exact {
        Some(s.find_layer(&name)?)
    } else {
        None
    };
    if let Some(index) = index {
        let layer = &s.layers[index];
        if layer.kind != LayerKind::Image || layer.flags.background {
            return Err("Se necesita una capa de imagen transparente".into());
        }
        let mut current = Some(index);
        while let Some(i) = current {
            let l = &s.layers[i];
            if !l.flags.editable || l.flags.reference {
                return Err(format!("Capa bloqueada o de referencia: {}", l.full_path).into());
            }
            current = l.parent_index;
        }
    } else if name.is_empty()
        || name.trim() != name
        || name.contains('/')
        || name.chars().any(char::is_control)
    {
        return Err("Indica un nombre de capa nueva o una ruta de capa existente".into());
    }
    let x = p["x"]
        .as_u64()
        .or_else(|| p["x"].is_null().then_some(0))
        .ok_or("Posición x inválida")?;
    let y = p["y"]
        .as_u64()
        .or_else(|| p["y"].is_null().then_some(0))
        .ok_or("Posición y inválida")?;
    let first = p["frame"].as_u64().unwrap_or(1) as usize;
    if first == 0 || first > s.frames.len() + 1 {
        return Err("Fotograma inicial fuera de rango".into());
    }
    let bytes = read(&path, 32 * 1024 * 1024)?.ok_or("No existe la imagen de origen")?;
    let mut images = Vec::new();
    let mut durations = Vec::new();
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(u32::from(s.width));
    limits.max_image_height = Some(u32::from(s.height));
    limits.max_alloc = Some(64 * 1024 * 1024);
    let format = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    if format.eq_ignore_ascii_case("png") {
        let decoder = PngDecoder::with_limits(Cursor::new(&bytes), limits)?;
        let (w, h) = decoder.dimensions();
        if u64::from(w) * u64::from(h) > MAX_PIXELS {
            return Err("La imagen supera el límite de píxeles".into());
        }
        images.push(image::DynamicImage::from_decoder(decoder)?.into_rgba8());
        durations.push(None);
    } else if format.eq_ignore_ascii_case("gif") {
        let mut decoder = GifDecoder::new(Cursor::new(&bytes))?;
        decoder.set_limits(limits)?;
        let (w, h) = decoder.dimensions();
        let area = u64::from(w) * u64::from(h);
        for frame in decoder.into_frames() {
            if images.len() == 512 || area * (images.len() as u64 + 1) > MAX_PIXELS {
                return Err("El GIF supera el límite de fotogramas o píxeles".into());
            }
            let frame = frame?;
            let (n, d) = frame.delay().numer_denom_ms();
            durations.push(Some(
                u16::try_from((n / d).max(1)).map_err(|_| "Duración GIF fuera de rango")?,
            ));
            images.push(frame.into_buffer());
        }
    } else {
        return Err("Indica una imagen PNG o GIF".into());
    }
    let image = images.first().ok_or("No hay fotogramas en la imagen")?;
    let (w, h) = image.dimensions();
    if x > i16::MAX as u64
        || y > i16::MAX as u64
        || x + u64::from(w) > u64::from(s.width)
        || y + u64::from(h) > u64::from(s.height)
    {
        return Err("La imagen queda fuera del lienzo".into());
    }
    let end = first + images.len() - 1;
    if end > usize::from(u16::MAX)
        || end > s.frames.len() && p["extend_frames"].as_bool() != Some(true)
    {
        return Err("La importación necesita fotogramas nuevos. Indica extend_frames=true".into());
    }
    if let Some(layer) = index {
        for (i, frame) in s.frames.iter().enumerate() {
            let active = (first..=end).contains(&(i + 1));
            for cel in frame
                .cels
                .iter()
                .filter(|c| usize::from(c.layer_index) == layer)
            {
                if let CelContent::Linked { target_frame } = cel.content
                    && (active || (first..=end).contains(&(usize::from(target_frame) + 1)))
                {
                    return Err(format!(
                        "La importación afectaría a una celda vinculada en {}",
                        i + 1
                    )
                    .into());
                }
                if active && p["overwrite"].as_bool() != Some(true) {
                    return Err(format!(
                        "La celda en {} está ocupada. Indica overwrite=true",
                        i + 1
                    )
                    .into());
                }
            }
        }
    }
    let mut asset = SpriteBuilder::new(w as u16, h as u16, ColorMode::Rgba);
    let source_layer = asset.add_layer(LayerSpec::image("Imagen"));
    let fallback = s.frames.last().unwrap().duration_ms as u16;
    for (image, duration) in images.iter().zip(&mut durations) {
        let duration = *duration.get_or_insert(fallback);
        let frame = asset.add_frame(duration);
        asset.add_compressed_cel(
            frame,
            source_layer,
            0,
            0,
            w as u16,
            h as u16,
            255,
            0,
            image.as_raw(),
        );
    }
    p["x"] = json!(x);
    p["y"] = json!(y);
    p["frame"] = json!(first);
    p["layer_index"] = json!(index.map(|i| i + 1));
    p["durations"] = json!(durations);
    Ok(Import {
        asset: asset.build(),
        images,
        durations,
        layer: name,
        index,
        first,
        x: x as u32,
        y: y as u32,
    })
}

impl Import {
    pub fn verify(&self, old: &SpriteFile, new: &SpriteFile) -> Result<()> {
        let end = self.first + self.images.len() - 1;
        let idx = self.index.unwrap_or(old.layers.len());
        if old.width != new.width
            || old.height != new.height
            || old.grid != new.grid
            || old.layer_opacity_valid != new.layer_opacity_valid
            || old.pixel_ratio != new.pixel_ratio
            || old.user_data != new.user_data
            || old.color_mode != new.color_mode
            || old.transparent_index != new.transparent_index
            || old.tags != new.tags
            || old.slices != new.slices
            || old.palette != new.palette
            || old.tilesets != new.tilesets
            || !new.layers.starts_with(&old.layers)
            || new.layers.len() != old.layers.len() + usize::from(self.index.is_none())
            || new.frames.len() != old.frames.len().max(end)
        {
            return Err("La importación modificó metadatos fuera del alcance".into());
        }
        let layer = &new.layers[idx];
        if self.index.is_none() && (layer.full_path != self.layer || layer.kind != LayerKind::Image)
        {
            return Err("La capa nueva difiere de la solicitada".into());
        }
        for (i, frame) in new.frames.iter().enumerate() {
            let active = (self.first..=end).contains(&(i + 1));
            let outside = |c: &&aseprite_format::Cel| !active || usize::from(c.layer_index) != idx;
            let old_frame = old.frames.get(i);
            if let Some(previous) = old_frame {
                if frame.duration_ms != previous.duration_ms
                    || frame
                        .cels
                        .iter()
                        .filter(outside)
                        .ne(previous.cels.iter().filter(outside))
                {
                    return Err(format!(
                        "La importación cambió celdas o tiempos ajenos en {}",
                        i + 1
                    )
                    .into());
                }
            } else if frame.cels.iter().any(|c| outside(&c))
                || Some(frame.duration_ms as u16) != self.durations[i + 1 - self.first]
            {
                return Err("El nuevo fotograma difiere de la importación solicitada".into());
            }
            if active {
                let canvas = new.read_raw_layer_cel(i + 1, &layer.full_path)?;
                let image = &self.images[i + 1 - self.first];
                for (pos, pixel) in canvas.pixels.iter().enumerate() {
                    let x = pos as u32 % canvas.width;
                    let y = pos as u32 / canvas.width;
                    let expected = if x >= self.x
                        && y >= self.y
                        && x - self.x < image.width()
                        && y - self.y < image.height()
                    {
                        let [r, g, b, a] = image.get_pixel(x - self.x, y - self.y).0;
                        Rgba::new(r, g, b, a)
                    } else {
                        Rgba::new(0, 0, 0, 0)
                    };
                    if *pixel != expected && !(pixel.a == 0 && expected.a == 0) {
                        return Err(format!(
                            "El píxel importado no coincide en ({x},{y}), fotograma {}",
                            i + 1
                        )
                        .into());
                    }
                }
            }
        }
        Ok(())
    }
}
