//! Herramientas en memoria de inspección estructural, lectura de píxeles, estadísticas
//! de color, *linting* topológico, comparación de frames y auditoría de animación.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::error::{AsepriteError, Result};
use crate::types::{
    CanvasRgba, CelContent, LayerKind, Rect, Rgba, SliceKey, SpriteFile, parse_frame_selection,
};

/// Máximo de píxeles permitidos en `read_pixels` con formato `Rows` (`128 x 128`).
pub const READ_ROWS_MAX_PIXELS: u32 = 128 * 128;

/// Máximo de píxeles permitidos en `read_pixels` con formato `Rgba` (`64 x 64`).
pub const READ_RGBA_MAX_PIXELS: u32 = 64 * 64;

/// Máximo de elementos detallados por categoría en `lint_sprite`.
pub const LINT_MAX_LISTED: usize = 50;

/// Símbolos asignados en orden para `read_pixels` en modo `Rows` (`.` reservado a transparente).
pub const ROW_SYMBOLS: &[u8] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789#$%&*+-=@^~!?:;<>/|_()[]{}";

const NEIGHBOURS_8: [(i32, i32); 8] = [
    (-1, -1),
    (0, -1),
    (1, -1),
    (-1, 0),
    (1, 0),
    (-1, 1),
    (0, 1),
    (1, 1),
];

// ============================================================================
// 1. Información estructural del sprite + Bounding Boxes
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LayerSummary {
    pub index: usize,
    pub name: String,
    pub path: String,
    pub parent: Option<String>,
    pub visible: bool,
    pub editable: bool,
    pub lock_movement: bool,
    pub opacity: u8,
    pub blend_mode: String,
    pub is_group: bool,
    pub is_tilemap: bool,
    pub is_background: bool,
    pub active_cels: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TagSummary {
    pub name: String,
    pub from: usize,
    pub to: usize,
    pub direction: String,
    pub repeat: u16,
    pub color: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SliceSummary {
    pub name: String,
    pub has_9_patches: bool,
    pub has_pivot: bool,
    pub keys: Vec<SliceKey>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TilesetSummary {
    pub id: u32,
    pub name: String,
    pub tile_width: u16,
    pub tile_height: u16,
    pub tile_count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FrameBoundsEntry {
    pub frame: usize,
    pub empty: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpriteInfoReport {
    pub width: u16,
    pub height: u16,
    pub color_mode: String,
    pub transparent_index: u8,
    pub pixel_ratio: [u8; 2],
    pub frames: usize,
    pub durations_ms: Vec<u32>,
    pub palette_size: usize,
    pub layers: Vec<LayerSummary>,
    pub tags: Vec<TagSummary>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub slices: Vec<SliceSummary>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tilesets: Vec<TilesetSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bounds_layer: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bounds: Option<Vec<FrameBoundsEntry>>,
}

// ============================================================================
// 2. Lectura unificada de píxeles (Rows + RGBA)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PixelReadFormat {
    /// Matriz compacta de caracteres + leyenda hexadecimal (compatible con `draw_rows`).
    Rows,
    /// Arreglo detallado de píxeles `{ x, y, hex, r, g, b, a }`.
    Rgba,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PixelEntry {
    pub x: i32,
    pub y: i32,
    pub hex: String,
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "format", rename_all = "lowercase")]
pub enum PixelReadResult {
    Rows {
        frame: usize,
        #[serde(skip_serializing_if = "Option::is_none")]
        layer: Option<String>,
        raw_cel: bool,
        x: i32,
        y: i32,
        width: u32,
        height: u32,
        rows: Vec<String>,
        legend: HashMap<String, String>,
    },
    Rgba {
        frame: usize,
        #[serde(skip_serializing_if = "Option::is_none")]
        layer: Option<String>,
        raw_cel: bool,
        x: i32,
        y: i32,
        width: u32,
        height: u32,
        pixels: Vec<PixelEntry>,
    },
}

// ============================================================================
// 3. Estadísticas de color y paleta
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ColorUsageEntry {
    pub color: String,
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
    pub count: usize,
    pub percent: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NearDuplicatePair {
    pub color_a: String,
    pub color_b: String,
    pub distance_rgb: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ColorStatsReport {
    pub frames: Vec<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layer: Option<String>,
    pub unique_colors: usize,
    pub opaque_pixels: usize,
    pub transparent_pixels: usize,
    pub top_colors: Vec<ColorUsageEntry>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub near_duplicates: Vec<NearDuplicatePair>,
}

// ============================================================================
// 4. Linting topológico de Pixel Art
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DetachedPiece {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub pixels: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PointPixel {
    pub x: u32,
    pub y: u32,
    pub color: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LintReport {
    pub frame: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layer: Option<String>,
    pub opaque_pixels: usize,
    pub pieces: usize,
    pub main_piece_pixels: usize,
    pub detached_count: usize,
    pub detached: Vec<DetachedPiece>,
    pub lone_pixel_count: usize,
    pub lone_pixels: Vec<PointPixel>,
    pub orphan_pixel_count: usize,
    pub orphan_pixels: Vec<PointPixel>,
}

// ============================================================================
// 5. Comparación de frames y lienzos (Diffs)
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FrameDiffReport {
    pub frame_a: usize,
    pub frame_b: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layer: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub region: Option<Rect>,
    pub changed_pixels: usize,
    pub total_pixels: usize,
    pub percent_changed: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub changed_bounds: Option<Rect>,
}

/// Compara dos lienzos [`CanvasRgba`] píxel a píxel sobre una región opcional.
/// Dos píxeles completamente transparentes (`a == 0`) se consideran iguales.
pub fn compare_canvases(
    canvas_a: &CanvasRgba,
    canvas_b: &CanvasRgba,
    region: Option<Rect>,
) -> Result<(usize, usize, Option<Rect>)> {
    let w = canvas_a.width.min(canvas_b.width);
    let h = canvas_a.height.min(canvas_b.height);

    let (x0, y0, rw, rh) = if let Some(r) = region {
        r.clip_to_canvas(w, h)
            .ok_or_else(|| AsepriteError::RegionOutOfBounds {
                region: format!("{},{},{},{}", r.x, r.y, r.width, r.height),
                width: w,
                height: h,
            })?
    } else {
        (0, 0, w, h)
    };

    let mut changed = 0usize;
    let mut min_x = u32::MAX;
    let mut min_y = u32::MAX;
    let mut max_x = 0u32;
    let mut max_y = 0u32;

    for y in y0..(y0 + rh) {
        for x in x0..(x0 + rw) {
            let pa = canvas_a.get(x, y);
            let pb = canvas_b.get(x, y);
            let differs = if pa.a == 0 && pb.a == 0 {
                false
            } else {
                pa != pb
            };
            if differs {
                changed += 1;
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }

    let total = (rw as usize) * (rh as usize);
    let bounds = if changed > 0 {
        Some(Rect::new(
            min_x as i32,
            min_y as i32,
            max_x - min_x + 1,
            max_y - min_y + 1,
        ))
    } else {
        None
    };

    Ok((changed, total, bounds))
}

// ============================================================================
// 6. Auditoría de animación y validación de escena
// ============================================================================

#[derive(Debug, Clone, Default)]
pub struct AuditAnimationOptions {
    pub start_frame: usize,
    pub end_frame: Option<usize>,
    pub required_layers: Vec<String>,
    pub layer_names: Vec<String>,
    pub overlap_pairs: Vec<String>,
    pub layer_frame_ranges: Vec<String>,
    pub ignore_full_canvas_overlaps: bool,
    pub report_cels: bool,
    pub report_bounds: bool,
    pub max_overlaps: usize,
    pub max_out_of_range: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MissingCelEntry {
    pub layer: String,
    pub frame: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutOfRangeEntry {
    pub frame: usize,
    pub layer: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OverlapEntry {
    pub frame: usize,
    pub a: String,
    pub b: String,
    pub overlapping_pixels: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub a_bounds: Option<Rect>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub b_bounds: Option<Rect>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FrameCelAuditEntry {
    pub layer: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub linked_frame: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bounds: Option<Rect>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FrameCelsReport {
    pub frame: usize,
    pub cels: Vec<FrameCelAuditEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditSummary {
    pub total_layers: usize,
    pub layers_checked: usize,
    pub total_cels: usize,
    pub empty_frames: usize,
    pub missing_layers: usize,
    pub missing_cels: usize,
    pub overlaps_listed: usize,
    pub overlaps_total: usize,
    pub overlaps_truncated: bool,
    pub out_of_range: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditAnimationReport {
    pub start_frame: usize,
    pub end_frame: usize,
    pub summary: AuditSummary,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub missing_layers: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub missing_cels: Vec<MissingCelEntry>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub inactive_layers: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub overlaps: Vec<OverlapEntry>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub out_of_range: Vec<OutOfRangeEntry>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub cels: Vec<FrameCelsReport>,
}

fn parse_layer_ranges_map(specs: &[String]) -> Result<HashMap<String, Vec<(usize, usize)>>> {
    let mut map: HashMap<String, Vec<(usize, usize)>> = HashMap::new();
    for entry in specs {
        let trimmed = entry.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Some((layer_raw, ranges_raw)) = trimmed.split_once(':') else {
            return Err(AsepriteError::InvalidParameter(format!(
                "Formato inválido en layer_frame_ranges '{entry}': usa \"capa:1-8,17-24\""
            )));
        };
        let layer_name = layer_raw.trim();
        if layer_name.is_empty() {
            continue;
        }
        let mut spans = Vec::new();
        for part in ranges_raw.split(',') {
            let p = part.trim();
            if p.is_empty() {
                continue;
            }
            let (s, e) = if let Some((l, r)) = p.split_once('-') {
                let start = l.trim().parse::<usize>().map_err(|_| {
                    AsepriteError::InvalidParameter(format!("Rango inválido '{p}' en '{entry}'"))
                })?;
                let end = r.trim().parse::<usize>().map_err(|_| {
                    AsepriteError::InvalidParameter(format!("Rango inválido '{p}' en '{entry}'"))
                })?;
                (start, end)
            } else {
                let single = p.parse::<usize>().map_err(|_| {
                    AsepriteError::InvalidParameter(format!("Frame inválido '{p}' en '{entry}'"))
                })?;
                (single, single)
            };
            if s == 0 || e < s {
                return Err(AsepriteError::InvalidParameter(format!(
                    "Rango fuera de orden '{p}' en '{entry}'"
                )));
            }
            spans.push((s, e));
        }
        if !spans.is_empty() {
            map.entry(layer_name.to_string()).or_default().extend(spans);
        }
    }
    Ok(map)
}

fn parse_overlap_pairs_list(specs: &[String]) -> Result<Vec<(String, String)>> {
    let mut pairs = Vec::new();
    for entry in specs {
        let trimmed = entry.trim();
        if trimmed.is_empty() {
            continue;
        }
        let split = trimmed
            .split_once(',')
            .or_else(|| trimmed.split_once(':'))
            .ok_or_else(|| {
                AsepriteError::InvalidParameter(format!(
                    "Par de solapamiento inválido '{entry}': usa \"capaA,capaB\" o \"capaA:capaB\""
                ))
            })?;
        let left = split.0.trim();
        let right = split.1.trim();
        if left.is_empty() || right.is_empty() {
            return Err(AsepriteError::InvalidParameter(format!(
                "Par de solapamiento incompleto '{entry}'"
            )));
        }
        pairs.push((left.to_string(), right.to_string()));
    }
    Ok(pairs)
}

// ============================================================================
// Implementaciones sobre SpriteFile
// ============================================================================

impl SpriteFile {
    /// Calcula las cajas delimitadoras (*bounding boxes*) de los píxeles dibujados
    /// en los frames solicitados, opcionalmente aislando una capa o grupo.
    pub fn compute_bounds(
        &self,
        frames_spec: &str,
        isolated_layer: Option<&str>,
    ) -> Result<Vec<FrameBoundsEntry>> {
        let layer_opt = isolated_layer.map(str::trim).filter(|s| !s.is_empty());
        let picked = parse_frame_selection(frames_spec, self.frames.len(), 1000)?;
        let mut entries = Vec::with_capacity(picked.len());

        for f in picked {
            let canvas = self.render_frame(f, layer_opt)?;
            if let Some(rect) = canvas.shrink_bounds() {
                entries.push(FrameBoundsEntry {
                    frame: f,
                    empty: false,
                    x: Some(rect.x),
                    y: Some(rect.y),
                    width: Some(rect.width),
                    height: Some(rect.height),
                });
            } else {
                entries.push(FrameBoundsEntry {
                    frame: f,
                    empty: true,
                    x: None,
                    y: None,
                    width: None,
                    height: None,
                });
            }
        }
        Ok(entries)
    }

    /// Genera un informe estructural completo del documento `.aseprite`.
    pub fn info_report(
        &self,
        include_bounds: bool,
        bounds_frames: &str,
        bounds_layer: Option<&str>,
    ) -> Result<SpriteInfoReport> {
        let mut cel_counts = vec![0usize; self.layers.len()];
        for fr in &self.frames {
            for cel in &fr.cels {
                if let Some(slot) = cel_counts.get_mut(cel.layer_index as usize) {
                    *slot += 1;
                }
            }
        }

        let layers = self
            .layers
            .iter()
            .map(|l| LayerSummary {
                index: l.index,
                name: l.name.clone(),
                path: l.full_path.clone(),
                parent: l.parent_index.map(|p| self.layers[p].name.clone()),
                visible: l.flags.visible,
                editable: l.flags.editable,
                lock_movement: l.flags.lock_movement,
                opacity: l.opacity,
                blend_mode: l.blend_mode.as_str().to_string(),
                is_group: l.is_group(),
                is_tilemap: l.is_tilemap(),
                is_background: l.flags.background,
                active_cels: cel_counts[l.index],
            })
            .collect();

        let tags = self
            .tags
            .iter()
            .map(|t| TagSummary {
                name: t.name.clone(),
                from: t.from_frame,
                to: t.to_frame,
                direction: t.direction.as_str().to_string(),
                repeat: t.repeat,
                color: format!("#{:02X}{:02X}{:02X}", t.color[0], t.color[1], t.color[2]),
            })
            .collect();

        let slices = self
            .slices
            .iter()
            .map(|s| SliceSummary {
                name: s.name.clone(),
                has_9_patches: s.has_9_patches,
                has_pivot: s.has_pivot,
                keys: s.keys.clone(),
            })
            .collect();

        let tilesets = self
            .tilesets
            .iter()
            .map(|ts| TilesetSummary {
                id: ts.id,
                name: ts.name.clone(),
                tile_width: ts.tile_width,
                tile_height: ts.tile_height,
                tile_count: ts.tile_count,
            })
            .collect();

        let layer_clean = bounds_layer
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);

        let bounds = if include_bounds {
            Some(self.compute_bounds(bounds_frames, layer_clean.as_deref())?)
        } else {
            None
        };

        Ok(SpriteInfoReport {
            width: self.width,
            height: self.height,
            color_mode: self.color_mode.as_str().to_string(),
            transparent_index: self.transparent_index,
            pixel_ratio: [self.pixel_ratio.0, self.pixel_ratio.1],
            frames: self.frames.len(),
            durations_ms: self.frames.iter().map(|f| f.duration_ms).collect(),
            palette_size: self.palette.len(),
            layers,
            tags,
            slices,
            tilesets,
            bounds_layer: if include_bounds { layer_clean } else { None },
            bounds,
        })
    }

    /// Lee píxeles del frame indicado, compuestos o de una capa específica (compuesta o *cel* crudo),
    /// devolviendo ya sea una matriz compacta de caracteres + leyenda (`Rows`) o objetos RGBA (`Rgba`).
    pub fn read_pixels(
        &self,
        frame_1_based: usize,
        layer: Option<&str>,
        raw_cel: bool,
        region: Option<Rect>,
        format: PixelReadFormat,
    ) -> Result<PixelReadResult> {
        let layer_opt = layer.map(str::trim).filter(|s| !s.is_empty());
        let rect = region.unwrap_or_else(|| Rect::new(0, 0, self.width as u32, self.height as u32));

        let pixel_count = rect.width.checked_mul(rect.height).ok_or_else(|| {
            AsepriteError::InvalidParameter("Región demasiado grande".to_string())
        })?;

        let max_allowed = match format {
            PixelReadFormat::Rows => READ_ROWS_MAX_PIXELS,
            PixelReadFormat::Rgba => READ_RGBA_MAX_PIXELS,
        };
        if pixel_count == 0
            || rect.x.checked_add_unsigned(rect.width - 1).is_none()
            || rect.y.checked_add_unsigned(rect.height - 1).is_none()
        {
            return Err(AsepriteError::InvalidParameter(
                "Región vacía o fuera del rango de coordenadas".into(),
            ));
        }
        if pixel_count > max_allowed {
            return Err(AsepriteError::InvalidParameter(format!(
                "La región solicitada es de {}x{} = {} píxeles; el límite para este formato es {} píxeles por consulta",
                rect.width, rect.height, pixel_count, max_allowed
            )));
        }

        let source_canvas = if raw_cel {
            let Some(layer_name) = layer_opt else {
                return Err(AsepriteError::InvalidParameter(
                    "Para leer un cel crudo (raw_cel=true) debes especificar el parámetro 'layer'"
                        .to_string(),
                ));
            };
            self.read_raw_layer_cel(frame_1_based, layer_name)?
        } else {
            self.render_frame(frame_1_based, layer_opt)?
        };

        let sub = source_canvas.extract_region(rect);

        match format {
            PixelReadFormat::Rows => {
                let mut color_to_char: HashMap<Rgba, char> = HashMap::new();
                let mut legend: HashMap<String, String> = HashMap::new();
                let mut rows = Vec::with_capacity(rect.height as usize);

                for dy in 0..rect.height {
                    let mut row_str = String::with_capacity(rect.width as usize);
                    for dx in 0..rect.width {
                        let c = sub.get(dx, dy);
                        if c.a == 0 {
                            row_str.push('.');
                            continue;
                        }
                        let ch = if let Some(&existing) = color_to_char.get(&c) {
                            existing
                        } else {
                            if color_to_char.len() >= ROW_SYMBOLS.len() {
                                return Err(AsepriteError::InvalidParameter(format!(
                                    "La región contiene más de {} colores distintos; consulta una subregión más pequeña o usa format=\"rgba\"",
                                    ROW_SYMBOLS.len()
                                )));
                            }
                            let sym = ROW_SYMBOLS[color_to_char.len()] as char;
                            color_to_char.insert(c, sym);
                            legend.insert(sym.to_string(), c.to_hex_compact());
                            sym
                        };
                        row_str.push(ch);
                    }
                    rows.push(row_str);
                }

                Ok(PixelReadResult::Rows {
                    frame: frame_1_based,
                    layer: layer_opt.map(str::to_owned),
                    raw_cel,
                    x: rect.x,
                    y: rect.y,
                    width: rect.width,
                    height: rect.height,
                    rows,
                    legend,
                })
            }
            PixelReadFormat::Rgba => {
                let mut pixels = Vec::with_capacity(pixel_count as usize);
                for dy in 0..rect.height {
                    for dx in 0..rect.width {
                        let c = sub.get(dx, dy);
                        pixels.push(PixelEntry {
                            x: rect.x + dx as i32,
                            y: rect.y + dy as i32,
                            hex: c.to_hex_compact(),
                            r: c.r,
                            g: c.g,
                            b: c.b,
                            a: c.a,
                        });
                    }
                }
                Ok(PixelReadResult::Rgba {
                    frame: frame_1_based,
                    layer: layer_opt.map(str::to_owned),
                    raw_cel,
                    x: rect.x,
                    y: rect.y,
                    width: rect.width,
                    height: rect.height,
                    pixels,
                })
            }
        }
    }

    /// Calcula el histograma de uso de colores y detecta posibles colores casi duplicados.
    pub fn color_stats(
        &self,
        frames_spec: &str,
        isolated_layer: Option<&str>,
        top: usize,
    ) -> Result<ColorStatsReport> {
        if top == 0 {
            return Err(AsepriteError::InvalidParameter(
                "El parámetro 'top' debe ser al menos 1".to_string(),
            ));
        }
        let layer_opt = isolated_layer.map(str::trim).filter(|s| !s.is_empty());
        let spec = if frames_spec.trim().is_empty() {
            "1"
        } else {
            frames_spec.trim()
        };
        let picked = parse_frame_selection(spec, self.frames.len(), 1000)?;

        let mut counts: HashMap<Rgba, usize> = HashMap::new();
        let mut opaque_pixels = 0usize;
        let mut transparent_pixels = 0usize;

        for &f in &picked {
            let canvas = self.render_frame(f, layer_opt)?;
            for &px in &canvas.pixels {
                if px.a == 0 {
                    transparent_pixels += 1;
                } else {
                    opaque_pixels += 1;
                    *counts.entry(px).or_insert(0) += 1;
                }
            }
        }

        let mut sorted: Vec<(Rgba, usize)> = counts.into_iter().collect();
        sorted.sort_by(|a, b| {
            b.1.cmp(&a.1)
                .then_with(|| a.0.to_array().cmp(&b.0.to_array()))
        });

        let unique_colors = sorted.len();
        let top_colors: Vec<ColorUsageEntry> = sorted
            .iter()
            .take(top)
            .map(|&(c, count)| {
                let pct = if opaque_pixels > 0 {
                    ((count as f64 / opaque_pixels as f64) * 10000.0).round() / 100.0
                } else {
                    0.0
                };
                ColorUsageEntry {
                    color: c.to_hex_compact(),
                    r: c.r,
                    g: c.g,
                    b: c.b,
                    a: c.a,
                    count,
                    percent: pct,
                }
            })
            .collect();

        // Detectar colores sospechosamente cercanos (distancia Manhattan RGB <= 12) entre los primeros 64.
        let mut near_duplicates = Vec::new();
        let inspect_slice = &sorted[..sorted.len().min(64)];
        for i in 0..inspect_slice.len() {
            for j in (i + 1)..inspect_slice.len() {
                let ca = inspect_slice[i].0;
                let cb = inspect_slice[j].0;
                let dist = (ca.r.abs_diff(cb.r) as u16)
                    + (ca.g.abs_diff(cb.g) as u16)
                    + (ca.b.abs_diff(cb.b) as u16);
                if dist > 0 && dist <= 12 && ca.a == cb.a {
                    near_duplicates.push(NearDuplicatePair {
                        color_a: ca.to_hex_compact(),
                        color_b: cb.to_hex_compact(),
                        distance_rgb: dist,
                    });
                    if near_duplicates.len() >= 20 {
                        break;
                    }
                }
            }
            if near_duplicates.len() >= 20 {
                break;
            }
        }

        Ok(ColorStatsReport {
            frames: picked,
            layer: layer_opt.map(str::to_owned),
            unique_colors,
            opaque_pixels,
            transparent_pixels,
            top_colors,
            near_duplicates,
        })
    }

    /// Analiza un frame en busca de defectos habituales en Pixel Art:
    /// islas desconectadas (`detached`), píxeles solitarios (`lone_pixels`)
    /// y píxeles huérfanos cuyo color no coincide con ningún vecino (`orphan_pixels`).
    pub fn lint_frame(
        &self,
        frame_1_based: usize,
        isolated_layer: Option<&str>,
    ) -> Result<LintReport> {
        let layer_opt = isolated_layer.map(str::trim).filter(|s| !s.is_empty());
        let canvas = self.render_frame(frame_1_based, layer_opt)?;
        let w = canvas.width as usize;
        let h = canvas.height as usize;

        let mut seen = vec![false; w * h];
        let mut pieces: Vec<Vec<(u32, u32)>> = Vec::new();

        for sy in 0..h {
            for sx in 0..w {
                let idx = sy * w + sx;
                if seen[idx] || canvas.pixels[idx].a == 0 {
                    continue;
                }
                seen[idx] = true;
                let mut stack = vec![(sx as i32, sy as i32)];
                let mut piece = Vec::new();
                while let Some((x, y)) = stack.pop() {
                    piece.push((x as u32, y as u32));
                    for (dx, dy) in NEIGHBOURS_8 {
                        let nx = x + dx;
                        let ny = y + dy;
                        if nx >= 0 && ny >= 0 && (nx as usize) < w && (ny as usize) < h {
                            let nidx = (ny as usize) * w + (nx as usize);
                            if !seen[nidx] && canvas.pixels[nidx].a > 0 {
                                seen[nidx] = true;
                                stack.push((nx, ny));
                            }
                        }
                    }
                }
                pieces.push(piece);
            }
        }

        pieces.sort_by_key(|p| std::cmp::Reverse(p.len()));

        let opaque_pixels: usize = pieces.iter().map(Vec::len).sum();
        let main_piece_pixels = pieces.first().map_or(0, Vec::len);

        let mut detached = Vec::new();
        let mut lone = Vec::new();

        if pieces.len() > 1 {
            for piece in pieces[1..].iter().rev() {
                if piece.len() == 1 {
                    let (px, py) = piece[0];
                    lone.push(PointPixel {
                        x: px,
                        y: py,
                        color: canvas.get(px, py).to_hex_compact(),
                    });
                } else {
                    let min_x = piece.iter().map(|p| p.0).min().unwrap_or(0);
                    let max_x = piece.iter().map(|p| p.0).max().unwrap_or(0);
                    let min_y = piece.iter().map(|p| p.1).min().unwrap_or(0);
                    let max_y = piece.iter().map(|p| p.1).max().unwrap_or(0);
                    detached.push(DetachedPiece {
                        x: min_x,
                        y: min_y,
                        width: max_x - min_x + 1,
                        height: max_y - min_y + 1,
                        pixels: piece.len(),
                    });
                }
            }
        }

        let mut orphans = Vec::new();
        for y in 0..(h as i32) {
            for x in 0..(w as i32) {
                let c = canvas.get(x as u32, y as u32);
                if c.a == 0 {
                    continue;
                }
                let mut has_opaque_neighbour = false;
                let mut matches_any = false;
                for (dx, dy) in NEIGHBOURS_8 {
                    let nx = x + dx;
                    let ny = y + dy;
                    if nx >= 0 && ny >= 0 && nx < (w as i32) && ny < (h as i32) {
                        let nc = canvas.get(nx as u32, ny as u32);
                        if nc.a > 0 {
                            has_opaque_neighbour = true;
                            if nc == c {
                                matches_any = true;
                                break;
                            }
                        }
                    }
                }
                if has_opaque_neighbour && !matches_any {
                    orphans.push(PointPixel {
                        x: x as u32,
                        y: y as u32,
                        color: c.to_hex_compact(),
                    });
                }
            }
        }

        let detached_count = detached.len();
        let lone_pixel_count = lone.len();
        let orphan_pixel_count = orphans.len();
        detached.truncate(LINT_MAX_LISTED);
        lone.truncate(LINT_MAX_LISTED);
        orphans.truncate(LINT_MAX_LISTED);

        Ok(LintReport {
            frame: frame_1_based,
            layer: layer_opt.map(str::to_owned),
            opaque_pixels,
            pieces: pieces.len(),
            main_piece_pixels,
            detached_count,
            detached,
            lone_pixel_count,
            lone_pixels: lone,
            orphan_pixel_count,
            orphan_pixels: orphans,
        })
    }

    /// Compara dos frames del sprite (opcionalmente sobre una capa/grupo y subregión).
    pub fn compare_frames(
        &self,
        frame_a: usize,
        frame_b: usize,
        isolated_layer: Option<&str>,
        region: Option<Rect>,
    ) -> Result<FrameDiffReport> {
        let layer_opt = isolated_layer.map(str::trim).filter(|s| !s.is_empty());
        let ca = self.render_frame(frame_a, layer_opt)?;
        let cb = self.render_frame(frame_b, layer_opt)?;
        let (changed, total, bounds) = compare_canvases(&ca, &cb, region)?;
        let pct = if total > 0 {
            ((changed as f64 / total as f64) * 10000.0).round() / 100.0
        } else {
            0.0
        };

        Ok(FrameDiffReport {
            frame_a,
            frame_b,
            layer: layer_opt.map(str::to_owned),
            region,
            changed_pixels: changed,
            total_pixels: total,
            percent_changed: pct,
            changed_bounds: bounds,
        })
    }

    /// Audita consistencia de capas, *cels* requeridos, actividad fuera de rango y
    /// solapamientos reales entre pares de capas a lo largo de una secuencia de frames.
    pub fn audit_animation(&self, opts: &AuditAnimationOptions) -> Result<AuditAnimationReport> {
        let total_frames = self.frames.len();
        let start = if opts.start_frame == 0 {
            1
        } else {
            opts.start_frame
        };
        let end = opts.end_frame.unwrap_or(total_frames);

        if start == 0 || start > total_frames {
            return Err(AsepriteError::FrameOutOfRange {
                requested: start,
                total: total_frames,
            });
        }
        if end == 0 || end > total_frames {
            return Err(AsepriteError::FrameOutOfRange {
                requested: end,
                total: total_frames,
            });
        }
        if start > end {
            return Err(AsepriteError::InvalidParameter(
                "start_frame no puede ser mayor que end_frame".to_string(),
            ));
        }

        let ranges_by_layer = parse_layer_ranges_map(&opts.layer_frame_ranges)?;
        let pairs = parse_overlap_pairs_list(&opts.overlap_pairs)?;
        for name in ranges_by_layer.keys() {
            self.find_layer(name)?;
        }

        // Validar capas requeridas y cels faltantes (`validate_scene`).
        let mut missing_layers = Vec::new();
        let mut missing_cels = Vec::new();
        for req_name in &opts.required_layers {
            let clean = req_name.trim();
            if clean.is_empty() {
                continue;
            }
            let layer_idx = match self.find_layer(clean) {
                Ok(idx) => idx,
                Err(AsepriteError::LayerNotFound(_)) => {
                    missing_layers.push(clean.to_string());
                    continue;
                }
                Err(error) => return Err(error),
            };
            for fi in start..=end {
                let has_cel = self.frames[fi - 1]
                    .cels
                    .iter()
                    .any(|c| c.layer_index as usize == layer_idx);
                if !has_cel {
                    missing_cels.push(MissingCelEntry {
                        layer: clean.to_string(),
                        frame: fi,
                    });
                }
            }
        }

        // Seleccionar capas objetivo a auditar.
        let target_layer_indices: Vec<usize> = if opts.layer_names.is_empty() {
            self.layers
                .iter()
                .filter(|l| !matches!(l.kind, LayerKind::Group))
                .map(|l| l.index)
                .collect()
        } else {
            let mut indices = Vec::new();
            for name in &opts.layer_names {
                let idx = self.find_layer(name)?;
                if !self.layers[idx].is_group() && !indices.contains(&idx) {
                    indices.push(idx);
                }
            }
            indices
        };

        let mut layer_activity: HashMap<usize, usize> = target_layer_indices
            .iter()
            .map(|&idx| (idx, 0usize))
            .collect();

        let mut total_cels = 0usize;
        let mut empty_frames = 0usize;
        let mut out_of_range = Vec::new();
        let mut overlaps = Vec::new();
        let mut overlaps_total = 0usize;
        let mut overlaps_truncated = false;
        let mut cels_report = Vec::new();

        let max_overlaps = if opts.max_overlaps == 0 {
            200
        } else {
            opts.max_overlaps
        };
        let max_out_of_range = if opts.max_out_of_range == 0 {
            200
        } else {
            opts.max_out_of_range
        };

        for fi in start..=end {
            let frame_ref = &self.frames[fi - 1];
            let mut frame_has_active_cel = false;
            let mut frame_cel_entries = Vec::new();

            for &lidx in &target_layer_indices {
                let layer = &self.layers[lidx];
                let Some(cel) = frame_ref
                    .cels
                    .iter()
                    .find(|c| c.layer_index as usize == lidx)
                else {
                    continue;
                };

                let canvas = self.render_frame(fi, Some(&layer.full_path))?;
                let drawn_bounds = canvas.shrink_bounds();
                if opts.report_cels {
                    frame_cel_entries.push(FrameCelAuditEntry {
                        layer: layer.full_path.clone(),
                        linked_frame: match cel.content {
                            CelContent::Linked { target_frame } => Some(target_frame as usize + 1),
                            _ => None,
                        },
                        bounds: if opts.report_bounds {
                            drawn_bounds
                        } else {
                            None
                        },
                    });
                }
                if drawn_bounds.is_some() {
                    frame_has_active_cel = true;
                    total_cels += 1;
                    if let Some(act) = layer_activity.get_mut(&lidx) {
                        *act += 1;
                    }

                    // Verificar si está fuera del rango permitido por nombre o ruta completa.
                    let allowed_spans = ranges_by_layer
                        .get(&layer.name)
                        .or_else(|| ranges_by_layer.get(&layer.full_path));
                    if let Some(spans) = allowed_spans {
                        let in_range = spans.iter().any(|&(s, e)| fi >= s && fi <= e);
                        if !in_range && out_of_range.len() < max_out_of_range {
                            out_of_range.push(OutOfRangeEntry {
                                frame: fi,
                                layer: layer.full_path.clone(),
                            });
                        }
                    }
                }
            }

            if !frame_has_active_cel {
                empty_frames += 1;
            }
            if opts.report_cels {
                cels_report.push(FrameCelsReport {
                    frame: fi,
                    cels: frame_cel_entries,
                });
            }

            // Verificar solapamiento real de píxeles entre pares configurados.
            for (name_a, name_b) in &pairs {
                let idx_a = self.find_layer(name_a)?;
                let idx_b = self.find_layer(name_b)?;
                let ca = self.render_frame(fi, Some(&self.layers[idx_a].full_path))?;
                let cb = self.render_frame(fi, Some(&self.layers[idx_b].full_path))?;
                let (Some(ba), Some(bb)) = (ca.shrink_bounds(), cb.shrink_bounds()) else {
                    continue;
                };

                if opts.ignore_full_canvas_overlaps {
                    let full_w = self.width as u32;
                    let full_h = self.height as u32;
                    if (ba.width == full_w && ba.height == full_h)
                        || (bb.width == full_w && bb.height == full_h)
                    {
                        continue;
                    }
                }

                // Intersección rápida de cajas delimitadoras antes de contar píxeles.
                let ix0 = ba.x.max(bb.x).max(0) as u32;
                let iy0 = ba.y.max(bb.y).max(0) as u32;
                let ix1 = (ba.x + ba.width as i32)
                    .min(bb.x + bb.width as i32)
                    .min(self.width as i32);
                let iy1 = (ba.y + ba.height as i32)
                    .min(bb.y + bb.height as i32)
                    .min(self.height as i32);

                if ix1 <= (ix0 as i32) || iy1 <= (iy0 as i32) {
                    continue;
                }

                let mut overlapping_pixels = 0usize;
                for y in iy0..(iy1 as u32) {
                    for x in ix0..(ix1 as u32) {
                        if ca.get(x, y).a > 0 && cb.get(x, y).a > 0 {
                            overlapping_pixels += 1;
                        }
                    }
                }

                if overlapping_pixels > 0 {
                    overlaps_total += 1;
                    if overlaps.len() < max_overlaps {
                        overlaps.push(OverlapEntry {
                            frame: fi,
                            a: self.layers[idx_a].full_path.clone(),
                            b: self.layers[idx_b].full_path.clone(),
                            overlapping_pixels,
                            a_bounds: if opts.report_bounds { Some(ba) } else { None },
                            b_bounds: if opts.report_bounds { Some(bb) } else { None },
                        });
                    } else {
                        overlaps_truncated = true;
                    }
                }
            }
        }

        let inactive_layers: Vec<String> = target_layer_indices
            .iter()
            .filter(|&&idx| layer_activity.get(&idx).copied().unwrap_or(0) == 0)
            .map(|&idx| self.layers[idx].full_path.clone())
            .collect();

        let summary = AuditSummary {
            total_layers: self.layers.len(),
            layers_checked: target_layer_indices.len(),
            total_cels,
            empty_frames,
            missing_layers: missing_layers.len(),
            missing_cels: missing_cels.len(),
            overlaps_listed: overlaps.len(),
            overlaps_total,
            overlaps_truncated,
            out_of_range: out_of_range.len(),
        };

        Ok(AuditAnimationReport {
            start_frame: start,
            end_frame: end,
            summary,
            missing_layers,
            missing_cels,
            inactive_layers,
            overlaps,
            out_of_range,
            cels: cels_report,
        })
    }
}
