use crate::Result;
use aseprite_format::{CanvasRgba, Rect, SpriteFile, compare_canvases};

pub(crate) fn diff_sprites(
    before: Option<&SpriteFile>,
    after: Option<&SpriteFile>,
) -> Result<(usize, Option<Rect>)> {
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

pub(crate) fn frame_canvas(
    sprite: Option<&SpriteFile>,
    other: Option<&SpriteFile>,
    frame: usize,
) -> Result<CanvasRgba> {
    if let Some(sprite) = sprite.filter(|sprite| frame <= sprite.frames.len()) {
        return Ok(sprite.render_frame(frame, None)?);
    }
    let (width, height) = other
        .map(|sprite| (u32::from(sprite.width), u32::from(sprite.height)))
        .unwrap_or((0, 0));
    Ok(CanvasRgba::new_transparent(width, height))
}

pub(crate) fn diff_canvases(
    left: &CanvasRgba,
    right: &CanvasRgba,
) -> Result<(usize, Option<Rect>)> {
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
