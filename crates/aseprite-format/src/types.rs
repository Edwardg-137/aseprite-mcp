//! Estructuras de datos en memoria que representan un documento `.aseprite`
//! y sus primitivas gráficas (color, regiones, capas, *cels*, etiquetas, *slices* y *tilesets*).

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::error::{AsepriteError, Result};

/// Modo de color nativo del sprite en disco.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ColorMode {
    /// 32 bits por píxel (R, G, B, A).
    Rgba,
    /// 16 bits por píxel (Valor, Alfa).
    Grayscale,
    /// 8 bits por píxel (índice en paleta de hasta 256+ entradas).
    Indexed,
}

impl ColorMode {
    /// Convierte el valor `bpp` de la cabecera `.aseprite` en [`ColorMode`].
    pub fn from_depth(bpp: u16) -> Result<Self> {
        match bpp {
            32 => Ok(Self::Rgba),
            16 => Ok(Self::Grayscale),
            8 => Ok(Self::Indexed),
            other => Err(AsepriteError::UnsupportedColorDepth(other)),
        }
    }

    /// Bytes por píxel en un *cel* crudo.
    pub const fn bytes_per_pixel(self) -> usize {
        match self {
            Self::Rgba => 4,
            Self::Grayscale => 2,
            Self::Indexed => 1,
        }
    }

    /// Nombre corto compatible con JSON (`"rgb"`, `"gray"`, `"indexed"` o `"rgba"`).
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Rgba => "rgba",
            Self::Grayscale => "grayscale",
            Self::Indexed => "indexed",
        }
    }
}

/// Color RGBA de 8 bits por canal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    pub const TRANSPARENT: Self = Self {
        r: 0,
        g: 0,
        b: 0,
        a: 0,
    };

    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub const fn to_array(self) -> [u8; 4] {
        [self.r, self.g, self.b, self.a]
    }

    /// Representación hexadecimal `#RRGGBB` en mayúsculas.
    pub fn to_hex_rgb(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }

    /// Representación `#RRGGBB` si `a == 255`, o `#RRGGBBAA` si tiene transparencia parcial.
    pub fn to_hex_compact(self) -> String {
        if self.a == 255 {
            self.to_hex_rgb()
        } else {
            format!("#{:02X}{:02X}{:02X}{:02X}", self.r, self.g, self.b, self.a)
        }
    }
}

/// Rectángulo en coordenadas globales de píxel del sprite.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, width: u32, height: u32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Interpreta una región en formato `"x,y,w,h"` (o `"x,y"` como región `1x1`).
    pub fn parse(spec: &str) -> Result<Option<Self>> {
        let trimmed = spec.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        let parts: Vec<&str> = trimmed.split(',').map(str::trim).collect();
        match parts.as_slice() {
            [xs, ys] => {
                let x = xs.parse::<i32>().map_err(|_| {
                    AsepriteError::InvalidParameter(format!(
                        "Región inválida '{spec}': usa \"x,y,w,h\" o \"x,y\""
                    ))
                })?;
                let y = ys.parse::<i32>().map_err(|_| {
                    AsepriteError::InvalidParameter(format!(
                        "Región inválida '{spec}': usa \"x,y,w,h\" o \"x,y\""
                    ))
                })?;
                Ok(Some(Self::new(x, y, 1, 1)))
            }
            [xs, ys, ws, hs] => {
                let x = xs.parse::<i32>().map_err(|_| {
                    AsepriteError::InvalidParameter(format!(
                        "Región inválida '{spec}': coordenada x no numérica"
                    ))
                })?;
                let y = ys.parse::<i32>().map_err(|_| {
                    AsepriteError::InvalidParameter(format!(
                        "Región inválida '{spec}': coordenada y no numérica"
                    ))
                })?;
                let w = ws.parse::<i32>().map_err(|_| {
                    AsepriteError::InvalidParameter(format!(
                        "Región inválida '{spec}': ancho no numérico"
                    ))
                })?;
                let h = hs.parse::<i32>().map_err(|_| {
                    AsepriteError::InvalidParameter(format!(
                        "Región inválida '{spec}': alto no numérico"
                    ))
                })?;
                if w <= 0 || h <= 0 {
                    return Err(AsepriteError::InvalidParameter(format!(
                        "Región inválida '{spec}': el ancho y el alto deben ser mayores que 0"
                    )));
                }
                Ok(Some(Self::new(x, y, w as u32, h as u32)))
            }
            _ => Err(AsepriteError::InvalidParameter(format!(
                "Región inválida '{spec}': usa \"x,y,w,h\" (ej. \"16,8,32,32\")"
            ))),
        }
    }

    /// Recorta este rectángulo contra los límites `[0..canvas_w, 0..canvas_h]`.
    pub fn clip_to_canvas(self, canvas_w: u32, canvas_h: u32) -> Option<(u32, u32, u32, u32)> {
        let x0 = self.x.max(0);
        let y0 = self.y.max(0);
        let x1 = (self.x.saturating_add(self.width as i32)).min(canvas_w as i32);
        let y1 = (self.y.saturating_add(self.height as i32)).min(canvas_h as i32);
        if x1 <= x0 || y1 <= y0 {
            None
        } else {
            Some((x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32))
        }
    }
}

/// Analiza una lista/rango de frames 1-based como `""`, `"3"`, `"1-4"` o `"1,3,6-8"`.
pub fn parse_frame_selection(spec: &str, total: usize, max_frames: usize) -> Result<Vec<usize>> {
    if total == 0 {
        return Err(AsepriteError::InvalidParameter(
            "El sprite no contiene frames".to_string(),
        ));
    }
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        let limit = total.min(max_frames);
        return Ok((1..=limit).collect());
    }

    let mut picked = Vec::new();
    let mut seen = HashSet::new();

    for raw_part in trimmed.split(',') {
        let part = raw_part.trim();
        if part.is_empty() {
            continue;
        }
        let (a, b) = if let Some((left, right)) = part.split_once('-') {
            let start = left.trim().parse::<usize>().map_err(|_| {
                AsepriteError::InvalidParameter(format!(
                    "Selección de frames inválida '{spec}': usa ej. \"3\", \"1-4\" o \"1,3,6-8\""
                ))
            })?;
            let end = right.trim().parse::<usize>().map_err(|_| {
                AsepriteError::InvalidParameter(format!(
                    "Selección de frames inválida '{spec}': usa ej. \"3\", \"1-4\" o \"1,3,6-8\""
                ))
            })?;
            (start, end)
        } else {
            let single = part.parse::<usize>().map_err(|_| {
                AsepriteError::InvalidParameter(format!(
                    "Selección de frames inválida '{spec}': usa ej. \"3\", \"1-4\" o \"1,3,6-8\""
                ))
            })?;
            (single, single)
        };

        if a == 0 || b == 0 {
            return Err(AsepriteError::FrameOutOfRange {
                requested: 0,
                total,
            });
        }
        if a > b {
            return Err(AsepriteError::InvalidParameter(format!(
                "Rango inválido '{part}': el frame inicial no puede ser mayor que el final"
            )));
        }
        if a > total {
            return Err(AsepriteError::FrameOutOfRange {
                requested: a,
                total,
            });
        }
        if b > total {
            return Err(AsepriteError::FrameOutOfRange {
                requested: b,
                total,
            });
        }

        for f in a..=b {
            if seen.insert(f) {
                if picked.len() >= max_frames {
                    return Err(AsepriteError::InvalidParameter(format!(
                        "Demasiados frames solicitados; el máximo permitido en esta operación es {max_frames}"
                    )));
                }
                picked.push(f);
            }
        }
    }

    if picked.is_empty() {
        return Err(AsepriteError::InvalidParameter(format!(
            "Selección de frames vacía: '{spec}'"
        )));
    }
    Ok(picked)
}

/// Modo de mezcla (*blend mode*) de una capa en Aseprite.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlendMode {
    Normal,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    ColorDodge,
    ColorBurn,
    HardLight,
    SoftLight,
    Difference,
    Exclusion,
    Hue,
    Saturation,
    Color,
    Luminosity,
    Addition,
    Subtract,
    Divide,
    Unknown(u16),
}

impl BlendMode {
    pub const fn from_raw(raw: u16) -> Self {
        match raw {
            0 => Self::Normal,
            1 => Self::Multiply,
            2 => Self::Screen,
            3 => Self::Overlay,
            4 => Self::Darken,
            5 => Self::Lighten,
            6 => Self::ColorDodge,
            7 => Self::ColorBurn,
            8 => Self::HardLight,
            9 => Self::SoftLight,
            10 => Self::Difference,
            11 => Self::Exclusion,
            12 => Self::Hue,
            13 => Self::Saturation,
            14 => Self::Color,
            15 => Self::Luminosity,
            16 => Self::Addition,
            17 => Self::Subtract,
            18 => Self::Divide,
            other => Self::Unknown(other),
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Multiply => "multiply",
            Self::Screen => "screen",
            Self::Overlay => "overlay",
            Self::Darken => "darken",
            Self::Lighten => "lighten",
            Self::ColorDodge => "color_dodge",
            Self::ColorBurn => "color_burn",
            Self::HardLight => "hard_light",
            Self::SoftLight => "soft_light",
            Self::Difference => "difference",
            Self::Exclusion => "exclusion",
            Self::Hue => "hue",
            Self::Saturation => "saturation",
            Self::Color => "color",
            Self::Luminosity => "luminosity",
            Self::Addition => "addition",
            Self::Subtract => "subtract",
            Self::Divide => "divide",
            Self::Unknown(_) => "unknown",
        }
    }
}

/// Banderas binarias de una capa en Aseprite.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LayerFlags {
    pub visible: bool,
    pub editable: bool,
    pub lock_movement: bool,
    pub background: bool,
    pub prefer_linked_cels: bool,
    pub collapsed: bool,
    pub reference: bool,
}

impl LayerFlags {
    pub const fn from_bits(bits: u16) -> Self {
        Self {
            visible: (bits & 1) != 0,
            editable: (bits & 2) != 0,
            lock_movement: (bits & 4) != 0,
            background: (bits & 8) != 0,
            prefer_linked_cels: (bits & 16) != 0,
            collapsed: (bits & 32) != 0,
            reference: (bits & 64) != 0,
        }
    }
}

/// Tipo de capa dentro del árbol de Aseprite.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum LayerKind {
    Image,
    Group,
    Tilemap { tileset_index: u32 },
}

/// Metadatos de usuario asociados a una capa, *cel*, etiqueta o *slice*.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserData {
    pub text: Option<String>,
    pub color: Option<Rgba>,
}

/// Capa decodificada del sprite.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Layer {
    pub index: usize,
    pub name: String,
    pub full_path: String,
    pub parent_index: Option<usize>,
    pub child_level: u16,
    pub flags: LayerFlags,
    pub kind: LayerKind,
    pub blend_mode: BlendMode,
    pub opacity: u8,
    pub user_data: UserData,
}

impl Layer {
    pub const fn is_group(&self) -> bool {
        matches!(self.kind, LayerKind::Group)
    }

    pub const fn is_tilemap(&self) -> bool {
        matches!(self.kind, LayerKind::Tilemap { .. })
    }
}

/// Entrada de paleta del sprite.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaletteEntry {
    pub color: Rgba,
    pub name: Option<String>,
}

/// Dirección de reproducción de una etiqueta de animación (*tag*).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TagDirection {
    Forward,
    Reverse,
    PingPong,
    PingPongReverse,
}

impl TagDirection {
    pub const fn from_raw(raw: u8) -> Self {
        match raw {
            1 => Self::Reverse,
            2 => Self::PingPong,
            3 => Self::PingPongReverse,
            _ => Self::Forward,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Forward => "forward",
            Self::Reverse => "reverse",
            Self::PingPong => "pingpong",
            Self::PingPongReverse => "pingpong_reverse",
        }
    }
}

/// Etiqueta de animación (*tag*), con frames en base 1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tag {
    pub name: String,
    pub from_frame: usize,
    pub to_frame: usize,
    pub direction: TagDirection,
    pub repeat: u16,
    pub color: [u8; 3],
    pub user_data: UserData,
}

/// Clave temporal de un *slice* a partir de un frame determinado.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SliceKey {
    /// Frame inicial (base 1) desde el que aplica esta clave.
    pub frame: usize,
    pub bounds: Rect,
    pub center: Option<Rect>,
    pub pivot: Option<(i32, i32)>,
}

/// Región nombrada (*slice*) con soporte opcional de *9-patch* y pivote.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Slice {
    pub name: String,
    pub has_9_patches: bool,
    pub has_pivot: bool,
    pub keys: Vec<SliceKey>,
    pub user_data: UserData,
}

/// Definición de *tileset* embebido en el sprite.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tileset {
    pub id: u32,
    pub name: String,
    pub tile_width: u16,
    pub tile_height: u16,
    pub tile_count: u32,
    pub base_index: i16,
    /// Si está activo, el tile con ID 0 siempre representa vacío/transparente.
    pub empty_zero: bool,
    /// Bytes crudos descomprimidos de la tira vertical `(tile_width) x (tile_height * tile_count)`.
    pub pixels_raw: Option<Vec<u8>>,
}

/// Contenido de un *cel* de tipo *tilemap*.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TilemapData {
    pub width_tiles: u16,
    pub height_tiles: u16,
    pub bits_per_tile: u16,
    pub tile_id_mask: u32,
    pub x_flip_mask: u32,
    pub y_flip_mask: u32,
    pub diag_flip_mask: u32,
    pub tiles: Vec<u32>,
}

/// Datos gráficos almacenados en un *cel*.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CelContent {
    /// Imagen cruda o descomprimida en el modo de color nativo del sprite.
    Image {
        width: u16,
        height: u16,
        pixels_raw: Vec<u8>,
    },
    /// Referencia a otro frame (índice en base 0) de la misma capa.
    Linked { target_frame: u16 },
    /// Rejilla de índices de *tiles*.
    Tilemap(TilemapData),
}

/// Celda individual (*cel*) asociada a una capa dentro de un frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cel {
    pub layer_index: u16,
    pub x: i16,
    pub y: i16,
    pub opacity: u8,
    pub z_index: i16,
    pub content: CelContent,
    pub user_data: UserData,
}

/// Frame individual del sprite con su duración en milisegundos y lista de *cels*.
#[derive(Debug, Clone)]
pub struct Frame {
    pub duration_ms: u32,
    pub cels: Vec<Cel>,
}

/// Lienzo RGBA compuesto en memoria (`width * height` píxeles en orden por filas).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CanvasRgba {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<Rgba>,
}

impl CanvasRgba {
    /// Crea un lienzo transparente de `width x height`.
    pub fn new_transparent(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            pixels: vec![Rgba::TRANSPARENT; (width as usize) * (height as usize)],
        }
    }

    #[inline]
    pub fn get(&self, x: u32, y: u32) -> Rgba {
        if x < self.width && y < self.height {
            self.pixels[(y * self.width + x) as usize]
        } else {
            Rgba::TRANSPARENT
        }
    }

    #[inline]
    pub fn set(&mut self, x: u32, y: u32, color: Rgba) {
        if x < self.width && y < self.height {
            self.pixels[(y * self.width + x) as usize] = color;
        }
    }

    /// Calcula la caja delimitadora (*bounding box*) de los píxeles con `a > 0`.
    pub fn shrink_bounds(&self) -> Option<Rect> {
        let mut min_x = u32::MAX;
        let mut min_y = u32::MAX;
        let mut max_x = 0u32;
        let mut max_y = 0u32;
        let mut any = false;

        for y in 0..self.height {
            let row_offset = (y * self.width) as usize;
            for x in 0..self.width {
                if self.pixels[row_offset + x as usize].a > 0 {
                    any = true;
                    min_x = min_x.min(x);
                    min_y = min_y.min(y);
                    max_x = max_x.max(x);
                    max_y = max_y.max(y);
                }
            }
        }

        if any {
            Some(Rect::new(
                min_x as i32,
                min_y as i32,
                max_x - min_x + 1,
                max_y - min_y + 1,
            ))
        } else {
            None
        }
    }

    /// Extrae una subregión de tamaño `rect.width x rect.height`.
    /// Los píxeles fuera del lienzo se leen como transparentes.
    pub fn extract_region(&self, rect: Rect) -> Self {
        let mut out = Self::new_transparent(rect.width, rect.height);
        for dy in 0..rect.height {
            let sy = rect.y + dy as i32;
            if sy < 0 || sy >= self.height as i32 {
                continue;
            }
            for dx in 0..rect.width {
                let sx = rect.x + dx as i32;
                if sx >= 0 && sx < self.width as i32 {
                    out.set(dx, dy, self.get(sx as u32, sy as u32));
                }
            }
        }
        out
    }
}

/// Documento `.aseprite` decodificado en memoria.
#[derive(Debug, Clone)]
pub struct SpriteFile {
    pub width: u16,
    pub height: u16,
    pub color_mode: ColorMode,
    pub layer_opacity_valid: bool,
    pub transparent_index: u8,
    pub pixel_ratio: (u8, u8),
    pub grid: Rect,
    pub palette: Vec<PaletteEntry>,
    pub layers: Vec<Layer>,
    pub frames: Vec<Frame>,
    pub tags: Vec<Tag>,
    pub slices: Vec<Slice>,
    pub tilesets: Vec<Tileset>,
    pub user_data: UserData,
}
