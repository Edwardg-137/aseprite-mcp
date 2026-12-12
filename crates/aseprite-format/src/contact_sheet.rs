//! Generador en memoria de hojas de contacto (*contact sheets*) para Pixel Art
//! con fondo *checkerboard*, cuadrícula de píxeles (líneas mayores cada 8 px),
//! reglas de coordenadas globales, modo *onion-skin* opcional y fuente bitmap 5x7 embebida.

use image::codecs::png::PngEncoder;
use image::{ExtendedColorType, ImageEncoder};

use crate::blend::blend_pixel;
use crate::error::{AsepriteError, Result};
use crate::types::{BlendMode, CanvasRgba, Rect, Rgba, SpriteFile, parse_frame_selection};

pub const MAX_FRAMES: usize = 16;
pub const MAX_COLUMNS: usize = 4;
pub const TARGET_FRAME_PX: u32 = 384;
pub const MIN_AUTO_SCALE: u32 = 6;
pub const MAX_AUTO_FRAME_PX: u32 = 768;
pub const MAX_SHEET_PX: u32 = 1568;
pub const MAX_EXPLICIT_PX: u32 = 8192;

const RULER_W: u32 = 32;
const RULER_H: u32 = 18;
const TITLE_H: u32 = 18;
const GAP: u32 = 16;

const CHECKER_A: Rgba = Rgba::new(236, 236, 236, 255);
const CHECKER_B: Rgba = Rgba::new(250, 250, 250, 255);
const MINOR_LINE: Rgba = Rgba::new(0, 0, 0, 38);
const MAJOR_LINE: Rgba = Rgba::new(0, 0, 0, 110);
const LABEL_COLOR: Rgba = Rgba::new(90, 90, 90, 255);
const TITLE_COLOR: Rgba = Rgba::new(30, 30, 30, 255);
const BG_WHITE: [u8; 3] = [255, 255, 255];

/// Configuración de renderizado para [`SpriteFile::render_contact_sheet`].
#[derive(Debug, Clone)]
pub struct ContactSheetOptions {
    /// Selección de frames en base 1 (`""`, `"3"`, `"1-4"`, `"1,3,6-8"`).
    pub frames: String,
    /// Capa o grupo opcional a aislar (`None` muestra todas las capas visibles).
    pub layer: Option<String>,
    /// Factor de zoom entero (`0` = automático hasta `<= 1568 px`; `1..=64` explícito).
    pub scale: u32,
    /// Dibujar cuadrícula de píxeles cuando `scale >= 4`.
    pub grid: bool,
    /// Dibujar reglas de coordenadas `x` (arriba) e `y` (izquierda).
    pub rulers: bool,
    /// Subregión opcional `"x,y,w,h"` en coordenadas globales del sprite.
    pub region: Option<Rect>,
    /// Frames previos a superponer como fantasmas *onion-skin* (`0` = desactivado).
    pub onion_before: usize,
    /// Frames siguientes a superponer como fantasmas *onion-skin* (`0` = desactivado).
    pub onion_after: usize,
    /// Opacidad `0..=255` de los fantasmas *onion-skin* (por defecto `100`).
    pub onion_opacity: u8,
    /// Título de cada panel. Si falta o está vacío, se usa `frame N · Dms`.
    pub labels: Option<Vec<String>>,
}

impl Default for ContactSheetOptions {
    fn default() -> Self {
        Self {
            frames: String::new(),
            layer: None,
            scale: 0,
            grid: true,
            rulers: true,
            region: None,
            onion_before: 0,
            onion_after: 0,
            onion_opacity: 100,
            labels: None,
        }
    }
}

/// Resultado de renderizar una hoja de contacto en memoria.
#[derive(Debug, Clone)]
pub struct ContactSheetOutput {
    pub png_bytes: Vec<u8>,
    pub sheet_width: u32,
    pub sheet_height: u32,
    pub sprite_width: u32,
    pub sprite_height: u32,
    pub total_frames: usize,
    pub shown_frames: Vec<usize>,
    pub scale: u32,
    pub columns: usize,
    pub rows: usize,
    pub cropped_region: Option<(u32, u32, u32, u32)>,
}

/// Búfer RGB de 24 bits usado para ensamblar la hoja de contacto final.
struct RgbSheet {
    width: u32,
    height: u32,
    rgb: Vec<u8>,
}

impl RgbSheet {
    fn new_white(width: u32, height: u32) -> Self {
        let mut rgb = Vec::with_capacity((width as usize) * (height as usize) * 3);
        for _ in 0..((width as usize) * (height as usize)) {
            rgb.extend_from_slice(&BG_WHITE);
        }
        Self { width, height, rgb }
    }

    #[inline]
    fn put_rgb(&mut self, x: u32, y: u32, r: u8, g: u8, b: u8) {
        if x < self.width && y < self.height {
            let off = ((y * self.width + x) as usize) * 3;
            self.rgb[off] = r;
            self.rgb[off + 1] = g;
            self.rgb[off + 2] = b;
        }
    }

    #[inline]
    fn blend_rgba(&mut self, x: u32, y: u32, src: Rgba) {
        if x < self.width && y < self.height && src.a > 0 {
            let off = ((y * self.width + x) as usize) * 3;
            if src.a == 255 {
                self.rgb[off] = src.r;
                self.rgb[off + 1] = src.g;
                self.rgb[off + 2] = src.b;
            } else {
                let dst = Rgba::new(self.rgb[off], self.rgb[off + 1], self.rgb[off + 2], 255);
                let out = blend_pixel(dst, src, 255, BlendMode::Normal);
                self.rgb[off] = out.r;
                self.rgb[off + 1] = out.g;
                self.rgb[off + 2] = out.b;
            }
        }
    }

    fn encode_png(&self) -> Result<Vec<u8>> {
        let mut buf = Vec::new();
        let encoder = PngEncoder::new(&mut buf);
        encoder
            .write_image(&self.rgb, self.width, self.height, ExtendedColorType::Rgb8)
            .map_err(|e| AsepriteError::ImageEncoding(e.to_string()))?;
        Ok(buf)
    }
}

/// Fuente bitmap 5x7 embebida (7 filas de 5 bits, MSB a la izquierda: `0b10000`..`0b00001`).
fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        '0' => [
            0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110,
        ],
        '1' => [
            0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110,
        ],
        '2' => [
            0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111,
        ],
        '3' => [
            0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110,
        ],
        '4' => [
            0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010,
        ],
        '5' => [
            0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110,
        ],
        '6' => [
            0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110,
        ],
        '7' => [
            0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000,
        ],
        '8' => [
            0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110,
        ],
        '9' => [
            0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100,
        ],
        'A' => [
            0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001,
        ],
        'B' => [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110,
        ],
        'C' => [
            0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110,
        ],
        'D' => [
            0b11100, 0b10010, 0b10001, 0b10001, 0b10001, 0b10010, 0b11100,
        ],
        'E' => [
            0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111,
        ],
        'F' => [
            0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000,
        ],
        'G' => [
            0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110,
        ],
        'H' => [
            0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001,
        ],
        'I' => [
            0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110,
        ],
        'J' => [
            0b00111, 0b00010, 0b00010, 0b00010, 0b00010, 0b10010, 0b01100,
        ],
        'K' => [
            0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001,
        ],
        'L' => [
            0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111,
        ],
        'M' => [
            0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001,
        ],
        'N' => [
            0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001,
        ],
        'O' => [
            0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110,
        ],
        'P' => [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000,
        ],
        'Q' => [
            0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101,
        ],
        'R' => [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001,
        ],
        'S' => [
            0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110,
        ],
        'T' => [
            0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100,
        ],
        'U' => [
            0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110,
        ],
        'V' => [
            0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100,
        ],
        'W' => [
            0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001,
        ],
        'X' => [
            0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001,
        ],
        'Y' => [
            0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100,
        ],
        'Z' => [
            0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111,
        ],
        '-' => [
            0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000,
        ],
        '+' => [
            0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000,
        ],
        ':' => [
            0b00000, 0b00100, 0b00100, 0b00000, 0b00100, 0b00100, 0b00000,
        ],
        '.' => [
            0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00100, 0b00100,
        ],
        ',' => [
            0b00000, 0b00000, 0b00000, 0b00000, 0b00100, 0b00100, 0b01000,
        ],
        '/' => [
            0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000,
        ],
        '(' => [
            0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0b00100, 0b00010,
        ],
        ')' => [
            0b01000, 0b00100, 0b00010, 0b00010, 0b00010, 0b00100, 0b01000,
        ],
        '#' => [
            0b01010, 0b01010, 0b11111, 0b01010, 0b11111, 0b01010, 0b01010,
        ],
        '·' | '*' => [
            0b00000, 0b00000, 0b00100, 0b01110, 0b00100, 0b00000, 0b00000,
        ],
        _ => [0; 7],
    }
}

fn measure_text_5x7(text: &str) -> u32 {
    let chars = text.chars().count() as u32;
    if chars == 0 { 0 } else { chars * 6 - 1 }
}

fn draw_text_5x7(sheet: &mut RgbSheet, x: i32, y: i32, text: &str, color: Rgba) {
    let mut cursor_x = x;
    for ch in text.chars() {
        let rows = glyph_5x7(ch);
        for (ry, &bits) in rows.iter().enumerate() {
            let py = y + ry as i32;
            if py < 0 || py >= sheet.height as i32 {
                continue;
            }
            for rx in 0..5 {
                if (bits & (1 << (4 - rx))) != 0 {
                    let px = cursor_x + rx;
                    if px >= 0 && px < sheet.width as i32 {
                        sheet.put_rgb(px as u32, py as u32, color.r, color.g, color.b);
                    }
                }
            }
        }
        cursor_x += 6;
    }
}

fn label_step(scale: u32) -> u32 {
    for step in [1u32, 2, 4, 8, 16, 32, 64] {
        if step * scale >= 22 {
            return step;
        }
    }
    128
}

fn margins(rulers: bool) -> (u32, u32) {
    let left = if rulers { RULER_W } else { 0 };
    let top = TITLE_H + if rulers { RULER_H } else { 0 };
    (left, top)
}

fn sheet_size(fw: u32, fh: u32, scale: u32, cols: usize, rows: usize, rulers: bool) -> (u32, u32) {
    let (left, top) = margins(rulers);
    let pw = left + fw * scale;
    let ph = top + fh * scale;
    let c = cols as u32;
    let r = rows as u32;
    (c * pw + (c + 1) * GAP, r * ph + (r + 1) * GAP)
}

/// Calcula `(scale, cols, rows)` óptimos para `n` frames de tamaño `fw x fh`.
pub fn choose_sheet_layout(
    n: usize,
    fw: u32,
    fh: u32,
    requested_scale: u32,
    rulers: bool,
) -> (u32, usize, usize) {
    let longest = fw.max(fh).max(1);
    let auto_start = 1
        .max(TARGET_FRAME_PX / longest)
        .max(MIN_AUTO_SCALE.min(MAX_AUTO_FRAME_PX / longest));

    #[derive(Clone, Copy)]
    struct LayoutCandidate {
        rank: (bool, u32, isize),
        scale: u32,
        cols: usize,
        rows: usize,
    }

    let mut best: Option<LayoutCandidate> = None;

    for cols in (1..=n.min(MAX_COLUMNS)).rev() {
        let rows = n.div_ceil(cols);
        let mut s = if requested_scale == 0 {
            auto_start
        } else {
            requested_scale
        };

        if requested_scale == 0 {
            while s > 1 {
                let (sw, sh) = sheet_size(fw, fh, s, cols, rows, rulers);
                if sw.max(sh) <= MAX_SHEET_PX {
                    break;
                }
                s -= 1;
            }
        }

        let (sw, sh) = sheet_size(fw, fh, s, cols, rows, rulers);
        let fits = sw.max(sh) <= MAX_SHEET_PX;
        let empty_slots = (cols * rows) as isize - (n as isize);
        let rank = (fits, s, -empty_slots);

        if best.is_none_or(|b| rank > b.rank) {
            best = Some(LayoutCandidate {
                rank,
                scale: s,
                cols,
                rows,
            });
        }
    }

    best.map_or((requested_scale.max(1), 1, 1), |b| {
        (b.scale, b.cols, b.rows)
    })
}

/// Mayor tamaño que conserva la proporción de `fw`×`fh` y cabe en la hoja a escala 1.
///
/// Si el frame original ya cabe, se devuelve tal cual.
pub fn fit_frame_size(fw: u32, fh: u32, n: usize, rulers: bool) -> (u32, u32) {
    let n = n.max(1);
    let fw = fw.max(1);
    let fh = fh.max(1);
    if layouts_fit(fw, fh, n, rulers) {
        return (fw, fh);
    }

    let mut best = (1u32, 1u32);
    let mut best_area = 1u32;
    for cols in 1..=n.min(MAX_COLUMNS) {
        let rows = n.div_ceil(cols);
        let (left, top) = margins(rulers);
        let max_fw = axis_room(cols as u32, left);
        let max_fh = axis_room(rows as u32, top);
        let factor = (max_fw as f64 / fw as f64).min(max_fh as f64 / fh as f64);
        let mut dw = ((fw as f64 * factor).floor() as u32).clamp(1, max_fw);
        let mut dh = ((fh as f64 * factor).floor() as u32).clamp(1, max_fh);
        while dw > 1 && !layouts_fit(dw, dh, n, rulers) {
            dw -= 1;
            dh = ((fh as u64 * dw as u64) / fw as u64).max(1) as u32;
        }
        let area = dw.saturating_mul(dh);
        if layouts_fit(dw, dh, n, rulers) && area >= best_area {
            best = (dw, dh);
            best_area = area;
        }
    }
    best
}

fn layouts_fit(fw: u32, fh: u32, n: usize, rulers: bool) -> bool {
    (1..=n.min(MAX_COLUMNS)).any(|cols| {
        let rows = n.div_ceil(cols);
        let (sw, sh) = sheet_size(fw, fh, 1, cols, rows, rulers);
        sw.max(sh) <= MAX_SHEET_PX
    })
}

fn axis_room(count: u32, margin: u32) -> u32 {
    let gaps = count.saturating_add(1).saturating_mul(GAP);
    MAX_SHEET_PX
        .saturating_sub(gaps)
        .checked_div(count.max(1))
        .unwrap_or(1)
        .saturating_sub(margin)
        .max(1)
}

/// Renderiza una colección arbitraria de frames `(numero_frame_1_based, duracion_ms, lienzo_rgba)`
/// en una hoja de contacto PNG lista para inspección por modelos multimodales o el Live Studio.
pub fn render_frames_contact_sheet(
    frames: &[(usize, u32, CanvasRgba)],
    total_sprite_frames: usize,
    opts: &ContactSheetOptions,
) -> Result<ContactSheetOutput> {
    if frames.is_empty() {
        return Err(AsepriteError::InvalidParameter(
            "No hay frames para generar la hoja de contacto".to_string(),
        ));
    }
    if opts.scale > 64 {
        return Err(AsepriteError::InvalidParameter(
            "El parámetro 'scale' debe estar entre 0 (automático) y 64".to_string(),
        ));
    }

    let sw = frames[0].2.width;
    let sh = frames[0].2.height;

    let (ox, oy, fw, fh, cropped_region) = if let Some(rect) = opts.region {
        let (cx, cy, cw, ch) =
            rect.clip_to_canvas(sw, sh)
                .ok_or_else(|| AsepriteError::RegionOutOfBounds {
                    region: format!("{},{},{},{}", rect.x, rect.y, rect.width, rect.height),
                    width: sw,
                    height: sh,
                })?;
        (cx, cy, cw, ch, Some((cx, cy, cw, ch)))
    } else {
        (0, 0, sw, sh, None)
    };

    let (scale, cols, rows) = choose_sheet_layout(frames.len(), fw, fh, opts.scale, opts.rulers);
    let (total_w, total_h) = sheet_size(fw, fh, scale, cols, rows, opts.rulers);
    if total_w.max(total_h) > MAX_EXPLICIT_PX {
        return Err(AsepriteError::InvalidParameter(format!(
            "La imagen resultante superaría {MAX_EXPLICIT_PX} px a escala {scale}x ({total_w}x{total_h}); usa una escala menor, menos frames o scale=0"
        )));
    }

    let mut sheet = RgbSheet::new_white(total_w, total_h);
    let (left_margin, top_margin) = margins(opts.rulers);
    let panel_w = left_margin + fw * scale;
    let panel_h = top_margin + fh * scale;

    for (i, (frame_num, duration_ms, canvas)) in frames.iter().enumerate() {
        let col = i % cols;
        let row = i / cols;
        let panel_x = GAP + (col as u32) * (panel_w + GAP);
        let panel_y = GAP + (row as u32) * (panel_h + GAP);
        let body_x = panel_x + left_margin;
        let body_y = panel_y + top_margin;

        // 1. Pintar píxeles escalados por vecino más cercano sobre checkerboard de 1 px del sprite.
        for py in 0..fh {
            let sy = oy + py;
            for px in 0..fw {
                let sx = ox + px;
                let checker = if ((sx + sy) & 1) == 0 {
                    CHECKER_A
                } else {
                    CHECKER_B
                };
                let src = canvas.get(sx, sy);
                let comp = blend_pixel(checker, src, 255, BlendMode::Normal);

                let dst_x0 = body_x + px * scale;
                let dst_y0 = body_y + py * scale;
                for dy in 0..scale {
                    for dx in 0..scale {
                        sheet.put_rgb(dst_x0 + dx, dst_y0 + dy, comp.r, comp.g, comp.b);
                    }
                }
            }
        }

        // 2. Cuadrícula de píxeles (líneas mayores cada 8 px en coordenadas globales del sprite).
        if opts.grid && scale >= 4 {
            let body_w_px = fw * scale;
            let body_h_px = fh * scale;
            for gx in 1..fw {
                let line_color = if (ox + gx) % 8 == 0 {
                    MAJOR_LINE
                } else {
                    MINOR_LINE
                };
                let lx = body_x + gx * scale;
                for dy in 0..body_h_px {
                    sheet.blend_rgba(lx, body_y + dy, line_color);
                }
            }
            for gy in 1..fh {
                let line_color = if (oy + gy) % 8 == 0 {
                    MAJOR_LINE
                } else {
                    MINOR_LINE
                };
                let ly = body_y + gy * scale;
                for dx in 0..body_w_px {
                    sheet.blend_rgba(body_x + dx, ly, line_color);
                }
            }
        }

        // 3. Título del panel: "frame N · Dms", o el rótulo explícito de la referencia.
        let fallback = format!("frame {frame_num} · {duration_ms}ms");
        let title = opts
            .labels
            .as_ref()
            .and_then(|labels| labels.get(i))
            .map(String::as_str)
            .filter(|label| !label.is_empty())
            .unwrap_or(fallback.as_str());
        draw_text_5x7(
            &mut sheet,
            body_x as i32,
            (panel_y + 4) as i32,
            title,
            TITLE_COLOR,
        );

        // 4. Reglas de coordenadas globales (arriba X, izquierda Y).
        if opts.rulers {
            let step = label_step(scale);
            let first_x = ox.div_ceil(step) * step;
            let mut lx = first_x;
            while lx < ox + fw {
                let label = lx.to_string();
                let tw = measure_text_5x7(&label);
                let cx = body_x + (lx - ox) * scale + scale / 2;
                let tx = (cx as i32) - (tw as i32 / 2);
                let ty = (body_y as i32) - 10;
                draw_text_5x7(&mut sheet, tx, ty, &label, LABEL_COLOR);
                lx += step;
            }

            let first_y = oy.div_ceil(step) * step;
            let mut ly = first_y;
            while ly < oy + fh {
                let label = ly.to_string();
                let tw = measure_text_5x7(&label);
                let cy = body_y + (ly - oy) * scale + scale / 2;
                let tx = (body_x as i32) - 4 - (tw as i32);
                let ty = (cy as i32) - 3;
                draw_text_5x7(&mut sheet, tx, ty, &label, LABEL_COLOR);
                ly += step;
            }
        }
    }

    let png_bytes = sheet.encode_png()?;
    Ok(ContactSheetOutput {
        png_bytes,
        sheet_width: total_w,
        sheet_height: total_h,
        sprite_width: sw,
        sprite_height: sh,
        total_frames: total_sprite_frames,
        shown_frames: frames.iter().map(|f| f.0).collect(),
        scale,
        columns: cols,
        rows,
        cropped_region,
    })
}

impl SpriteFile {
    /// Genera una hoja de contacto PNG en memoria de los frames seleccionados.
    pub fn render_contact_sheet(&self, opts: &ContactSheetOptions) -> Result<ContactSheetOutput> {
        let picked = parse_frame_selection(&opts.frames, self.frames.len(), MAX_FRAMES)?;
        let layer_opt = opts
            .layer
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());

        // Validar explícitamente la existencia de la capa antes de iterar.
        if let Some(layer_name) = layer_opt
            && self.find_layer(layer_name).is_none()
        {
            return Err(AsepriteError::LayerNotFound(layer_name.to_string()));
        }

        let use_onion = opts.onion_before > 0 || opts.onion_after > 0;
        let mut rendered = Vec::with_capacity(picked.len());
        for &f in &picked {
            let canvas = if use_onion {
                self.render_onion_skin_frame(
                    f,
                    opts.onion_before,
                    opts.onion_after,
                    opts.onion_opacity,
                    layer_opt,
                    false,
                )?
            } else {
                self.render_frame(f, layer_opt)?
            };
            let dur = self.frames[f - 1].duration_ms;
            rendered.push((f, dur, canvas));
        }

        render_frames_contact_sheet(&rendered, self.frames.len(), opts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_frame_pequeno_no_se_reduce() {
        assert_eq!(fit_frame_size(8, 8, 1, true), (8, 8));
    }

    #[test]
    fn un_frame_ancho_cabe_en_la_hoja() {
        let (dw, dh) = fit_frame_size(1800, 20, 1, false);
        assert!(dw < 1800, "{dw}x{dh}");
        assert!(layouts_fit(dw, dh, 1, false), "{dw}x{dh}");
    }
}
