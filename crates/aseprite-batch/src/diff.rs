//! Diferencia de píxeles entre dos documentos `.aseprite` ya cargados en memoria.

use std::time::Instant;

use aseprite_format::{CanvasRgba, Rect, SpriteFile, compare_canvases};

use crate::error::BatchError;

/// Resultado de comparar el compuesto de todos los frames.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PixelDiff {
    /// Píxeles distintos, sumados a lo largo de los frames.
    pub changed_pixels: usize,
    /// Unión de las cajas de cambio. `None` si no cambió ningún píxel.
    pub changed_bounds: Option<Rect>,
    /// Milisegundos que tardó el cálculo.
    pub diff_ms: u64,
}

/// Compara los bytes previos con los posteriores.
///
/// `None` significa que el archivo no existía. Un lienzo nuevo se compara
/// contra transparencia, así que solo cuentan los píxeles opacos. Si el
/// tamaño cambia, la franja que solo existe en uno de los dos lados cuenta
/// entera: el lienzo creció o se recortó.
pub fn diff_sprite_bytes(
    before: Option<&[u8]>,
    after: Option<&[u8]>,
) -> Result<PixelDiff, BatchError> {
    let started = Instant::now();
    let before = decode_optional(before)?;
    let after = decode_optional(after)?;
    let (changed_pixels, changed_bounds) = diff_sprites(before.as_ref(), after.as_ref())?;
    Ok(PixelDiff {
        changed_pixels,
        changed_bounds,
        diff_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
    })
}

fn decode_optional(bytes: Option<&[u8]>) -> Result<Option<SpriteFile>, BatchError> {
    match bytes {
        None => Ok(None),
        Some(bytes) => Ok(Some(SpriteFile::from_bytes(bytes)?)),
    }
}

fn diff_sprites(
    before: Option<&SpriteFile>,
    after: Option<&SpriteFile>,
) -> Result<(usize, Option<Rect>), BatchError> {
    let frames = before
        .map(|sprite| sprite.frames.len())
        .unwrap_or(0)
        .max(after.map(|sprite| sprite.frames.len()).unwrap_or(0));
    let mut changed = 0usize;
    let mut bounds = None;
    for frame in 1..=frames {
        let left = frame_canvas(before, after, frame)?;
        let right = frame_canvas(after, before, frame)?;
        let (frame_changed, frame_bounds) = diff_canvases(&left, &right)?;
        changed += frame_changed;
        bounds = union_rect(bounds, frame_bounds);
    }
    Ok((changed, bounds))
}

fn frame_canvas(
    sprite: Option<&SpriteFile>,
    other: Option<&SpriteFile>,
    frame: usize,
) -> Result<CanvasRgba, BatchError> {
    if let Some(sprite) = sprite.filter(|sprite| frame <= sprite.frames.len()) {
        return Ok(sprite.render_frame(frame, None)?);
    }
    let (width, height) = other
        .map(|sprite| (u32::from(sprite.width), u32::from(sprite.height)))
        .unwrap_or((0, 0));
    Ok(CanvasRgba::new_transparent(width, height))
}

fn diff_canvases(
    left: &CanvasRgba,
    right: &CanvasRgba,
) -> Result<(usize, Option<Rect>), BatchError> {
    let (overlap, _, mut bounds) = compare_canvases(left, right, None)?;
    let mut changed = overlap;
    changed += count_extra(left, right.width, right.height, &mut bounds);
    changed += count_extra(right, left.width, left.height, &mut bounds);
    Ok((changed, bounds))
}

fn count_extra(
    canvas: &CanvasRgba,
    other_w: u32,
    other_h: u32,
    bounds: &mut Option<Rect>,
) -> usize {
    let mut count = 0usize;
    for y in 0..canvas.height {
        for x in 0..canvas.width {
            if x < other_w && y < other_h {
                continue;
            }
            count += 1;
            include_point(bounds, x, y);
        }
    }
    count
}

fn include_point(bounds: &mut Option<Rect>, x: u32, y: u32) {
    let x = i32::try_from(x).unwrap_or(i32::MAX);
    let y = i32::try_from(y).unwrap_or(i32::MAX);
    *bounds = Some(match *bounds {
        None => Rect::new(x, y, 1, 1),
        Some(rect) => {
            let x0 = rect.x.min(x);
            let y0 = rect.y.min(y);
            let x1 = (rect.x + i32::try_from(rect.width).unwrap_or(i32::MAX)).max(x + 1);
            let y1 = (rect.y + i32::try_from(rect.height).unwrap_or(i32::MAX)).max(y + 1);
            Rect::new(
                x0,
                y0,
                u32::try_from(x1 - x0).unwrap_or(0),
                u32::try_from(y1 - y0).unwrap_or(0),
            )
        }
    });
}

fn union_rect(left: Option<Rect>, right: Option<Rect>) -> Option<Rect> {
    match (left, right) {
        (None, other) | (other, None) => other,
        (Some(left), Some(right)) => {
            let x0 = left.x.min(right.x);
            let y0 = left.y.min(right.y);
            let x1 = (left.x + i32::try_from(left.width).unwrap_or(i32::MAX))
                .max(right.x + i32::try_from(right.width).unwrap_or(i32::MAX));
            let y1 = (left.y + i32::try_from(left.height).unwrap_or(i32::MAX))
                .max(right.y + i32::try_from(right.height).unwrap_or(i32::MAX));
            Some(Rect::new(
                x0,
                y0,
                u32::try_from(x1 - x0).unwrap_or(0),
                u32::try_from(y1 - y0).unwrap_or(0),
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aseprite_format::{ColorMode, LayerSpec, SpriteBuilder};

    fn sprite_with_pixel(width: u16, height: u16, x: u32, y: u32) -> Vec<u8> {
        let mut builder = SpriteBuilder::new(width, height, ColorMode::Rgba);
        let layer = builder.add_layer(LayerSpec::image("Capa"));
        let frame = builder.add_frame(100);
        let mut pixels = vec![0u8; usize::from(width) * usize::from(height) * 4];
        let offset = ((y * u32::from(width) + x) * 4) as usize;
        pixels[offset..offset + 4].copy_from_slice(&[255, 0, 0, 255]);
        builder.add_compressed_cel(frame, layer, 0, 0, width, height, 255, 0, &pixels);
        builder.build()
    }

    fn empty_sprite(width: u16, height: u16) -> Vec<u8> {
        let mut builder = SpriteBuilder::new(width, height, ColorMode::Rgba);
        let _layer = builder.add_layer(LayerSpec::image("Capa"));
        builder.add_frame(100);
        builder.build()
    }

    #[test]
    fn un_pixel_movido_y_un_lienzo_nuevo() {
        let before = sprite_with_pixel(2, 2, 0, 0);
        let after = sprite_with_pixel(2, 2, 1, 0);
        let diff = diff_sprite_bytes(Some(&before), Some(&after)).expect("diff");
        assert_eq!(diff.changed_pixels, 2);
        assert_eq!(diff.changed_bounds, Some(Rect::new(0, 0, 2, 1)));

        let created = diff_sprite_bytes(None, Some(&before)).expect("alta");
        assert_eq!(created.changed_pixels, 1);
        assert_eq!(created.changed_bounds, Some(Rect::new(0, 0, 1, 1)));
        let same = diff_sprite_bytes(Some(&before), Some(&before)).expect("igual");
        assert_eq!(same.changed_pixels, 0);
        assert_eq!(same.changed_bounds, None);
    }

    #[test]
    fn cambiar_el_tamano_cuenta_la_franja_nueva() {
        let before = empty_sprite(2, 2);
        let after = empty_sprite(3, 2);
        let diff = diff_sprite_bytes(Some(&before), Some(&after)).expect("resize");
        assert_eq!(diff.changed_pixels, 2);
        assert_eq!(diff.changed_bounds, Some(Rect::new(2, 0, 1, 2)));
    }
}
