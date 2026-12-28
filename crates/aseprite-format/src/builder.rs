//! Constructor sintético de binarios `.aseprite` (`0xA5E0`) en memoria.
//!
//! Facilita pruebas unitarias y de integración deterministas sin requerir un ejecutable
//! externo de Aseprite instalado en el entorno de CI.

use std::io::Write;

use flate2::Compression;
use flate2::write::ZlibEncoder;

use crate::types::{BlendMode, ColorMode, Rgba, TagDirection};

fn write_string(buf: &mut Vec<u8>, s: &str) {
    let bytes = s.as_bytes();
    buf.extend_from_slice(&(bytes.len() as u16).to_le_bytes());
    buf.extend_from_slice(bytes);
}

fn wrap_chunk(chunk_type: u16, payload: &[u8]) -> Vec<u8> {
    let total = (6 + payload.len()) as u32;
    let mut out = Vec::with_capacity(total as usize);
    out.extend_from_slice(&total.to_le_bytes());
    out.extend_from_slice(&chunk_type.to_le_bytes());
    out.extend_from_slice(payload);
    out
}

fn compress_zlib(raw: &[u8]) -> Vec<u8> {
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::fast());
    enc.write_all(raw).expect("compresión zlib en memoria");
    enc.finish().expect("finalizar zlib en memoria")
}

/// Especificación de capa para [`SpriteBuilder`].
#[derive(Debug, Clone)]
pub struct LayerSpec {
    pub name: String,
    pub flags: u16,
    pub layer_type: u16,
    pub child_level: u16,
    pub blend_mode: u16,
    pub opacity: u8,
    pub tileset_index: Option<u32>,
}

impl LayerSpec {
    pub fn image(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            flags: 1 | 2, // visible + editable
            layer_type: 0,
            child_level: 0,
            blend_mode: 0,
            opacity: 255,
            tileset_index: None,
        }
    }

    pub fn group(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            flags: 1 | 2,
            layer_type: 1,
            child_level: 0,
            blend_mode: 0,
            opacity: 255,
            tileset_index: None,
        }
    }

    pub fn tilemap(name: impl Into<String>, tileset_index: u32) -> Self {
        Self {
            name: name.into(),
            flags: 1 | 2,
            layer_type: 2,
            child_level: 0,
            blend_mode: 0,
            opacity: 255,
            tileset_index: Some(tileset_index),
        }
    }

    pub fn with_child_level(mut self, level: u16) -> Self {
        self.child_level = level;
        self
    }

    pub fn with_visible(mut self, visible: bool) -> Self {
        if visible {
            self.flags |= 1;
        } else {
            self.flags &= !1;
        }
        self
    }

    pub fn with_background(mut self, bg: bool) -> Self {
        if bg {
            self.flags |= 8;
        } else {
            self.flags &= !8;
        }
        self
    }

    pub fn with_opacity(mut self, opacity: u8) -> Self {
        self.opacity = opacity;
        self
    }

    pub fn with_blend_mode(mut self, mode: BlendMode) -> Self {
        self.blend_mode = match mode {
            BlendMode::Normal => 0,
            BlendMode::Multiply => 1,
            BlendMode::Screen => 2,
            BlendMode::Overlay => 3,
            BlendMode::Darken => 4,
            BlendMode::Lighten => 5,
            BlendMode::ColorDodge => 6,
            BlendMode::ColorBurn => 7,
            BlendMode::HardLight => 8,
            BlendMode::SoftLight => 9,
            BlendMode::Difference => 10,
            BlendMode::Exclusion => 11,
            BlendMode::Hue => 12,
            BlendMode::Saturation => 13,
            BlendMode::Color => 14,
            BlendMode::Luminosity => 15,
            BlendMode::Addition => 16,
            BlendMode::Subtract => 17,
            BlendMode::Divide => 18,
            BlendMode::Unknown(raw) => raw,
        };
        self
    }
}

/// Especificación de *slice* para [`SpriteBuilder`].
#[derive(Debug, Clone)]
struct SliceSpec {
    name: String,
    frame_zero: u32,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    pivot: Option<(i32, i32)>,
}

/// Constructor de binarios `.aseprite` válidos para pruebas y fixtures.
#[derive(Debug, Clone)]
pub struct SpriteBuilder {
    width: u16,
    height: u16,
    color_mode: ColorMode,
    transparent_index: u8,
    palette: Vec<Rgba>,
    layers: Vec<LayerSpec>,
    tags: Vec<(String, u16, u16, TagDirection)>,
    slices: Vec<SliceSpec>,
    tilesets: Vec<(u32, String, u16, u16, u32, Vec<u8>)>,
    frames: Vec<(u16, Vec<Vec<u8>>)>,
}

impl SpriteBuilder {
    pub fn new(width: u16, height: u16, color_mode: ColorMode) -> Self {
        Self {
            width,
            height,
            color_mode,
            transparent_index: 0,
            palette: Vec::new(),
            layers: Vec::new(),
            tags: Vec::new(),
            slices: Vec::new(),
            tilesets: Vec::new(),
            frames: Vec::new(),
        }
    }

    pub fn transparent_index(mut self, idx: u8) -> Self {
        self.transparent_index = idx;
        self
    }

    pub fn set_palette(&mut self, colors: Vec<Rgba>) {
        self.palette = colors;
    }

    pub fn add_layer(&mut self, spec: LayerSpec) -> u16 {
        let idx = self.layers.len() as u16;
        self.layers.push(spec);
        idx
    }

    pub fn add_tag(&mut self, name: impl Into<String>, from_1: u16, to_1: u16, dir: TagDirection) {
        self.tags.push((
            name.into(),
            from_1.saturating_sub(1),
            to_1.saturating_sub(1),
            dir,
        ));
    }

    #[allow(clippy::too_many_arguments)]
    pub fn add_slice(
        &mut self,
        name: impl Into<String>,
        frame_1: u32,
        x: i32,
        y: i32,
        w: u32,
        h: u32,
        pivot: Option<(i32, i32)>,
    ) {
        self.slices.push(SliceSpec {
            name: name.into(),
            frame_zero: frame_1.saturating_sub(1),
            x,
            y,
            w,
            h,
            pivot,
        });
    }

    pub fn add_tileset(
        &mut self,
        id: u32,
        name: impl Into<String>,
        tile_w: u16,
        tile_h: u16,
        tile_count: u32,
        pixels_raw: Vec<u8>,
    ) {
        self.tilesets
            .push((id, name.into(), tile_w, tile_h, tile_count, pixels_raw));
    }

    pub fn add_frame(&mut self, duration_ms: u16) -> usize {
        let idx = self.frames.len();
        self.frames.push((duration_ms, Vec::new()));
        idx
    }

    /// Añade un *cel* comprimido con zlib al frame `frame_idx` (base 0).
    #[allow(clippy::too_many_arguments)]
    pub fn add_compressed_cel(
        &mut self,
        frame_idx: usize,
        layer_index: u16,
        x: i16,
        y: i16,
        width: u16,
        height: u16,
        opacity: u8,
        z_index: i16,
        pixels_raw: &[u8],
    ) {
        let mut p = Vec::new();
        p.extend_from_slice(&layer_index.to_le_bytes());
        p.extend_from_slice(&x.to_le_bytes());
        p.extend_from_slice(&y.to_le_bytes());
        p.push(opacity);
        p.extend_from_slice(&2u16.to_le_bytes()); // Compressed Image
        p.extend_from_slice(&z_index.to_le_bytes());
        p.extend_from_slice(&[0u8; 5]);
        p.extend_from_slice(&width.to_le_bytes());
        p.extend_from_slice(&height.to_le_bytes());
        p.extend_from_slice(&compress_zlib(pixels_raw));
        self.frames[frame_idx].1.push(wrap_chunk(0x2005, &p));
    }

    /// Añade un *cel* enlazado (*linked cel*) apuntando a `target_frame_idx` (base 0).
    pub fn add_linked_cel(
        &mut self,
        frame_idx: usize,
        layer_index: u16,
        x: i16,
        y: i16,
        opacity: u8,
        target_frame_idx: u16,
    ) {
        let mut p = Vec::new();
        p.extend_from_slice(&layer_index.to_le_bytes());
        p.extend_from_slice(&x.to_le_bytes());
        p.extend_from_slice(&y.to_le_bytes());
        p.push(opacity);
        p.extend_from_slice(&1u16.to_le_bytes()); // Linked Cel
        p.extend_from_slice(&0i16.to_le_bytes());
        p.extend_from_slice(&[0u8; 5]);
        p.extend_from_slice(&target_frame_idx.to_le_bytes());
        self.frames[frame_idx].1.push(wrap_chunk(0x2005, &p));
    }

    /// Añade un *cel* de tipo *tilemap* comprimido (32 bits por tile).
    #[allow(clippy::too_many_arguments)]
    pub fn add_tilemap_cel(
        &mut self,
        frame_idx: usize,
        layer_index: u16,
        x: i16,
        y: i16,
        width_tiles: u16,
        height_tiles: u16,
        tiles: &[u32],
    ) {
        let mut p = Vec::new();
        p.extend_from_slice(&layer_index.to_le_bytes());
        p.extend_from_slice(&x.to_le_bytes());
        p.extend_from_slice(&y.to_le_bytes());
        p.push(255);
        p.extend_from_slice(&3u16.to_le_bytes()); // Compressed Tilemap
        p.extend_from_slice(&0i16.to_le_bytes());
        p.extend_from_slice(&[0u8; 5]);
        p.extend_from_slice(&width_tiles.to_le_bytes());
        p.extend_from_slice(&height_tiles.to_le_bytes());
        p.extend_from_slice(&32u16.to_le_bytes());
        p.extend_from_slice(&0x1FFF_FFFFu32.to_le_bytes()); // id mask
        p.extend_from_slice(&0x8000_0000u32.to_le_bytes()); // x flip
        p.extend_from_slice(&0x4000_0000u32.to_le_bytes()); // y flip
        p.extend_from_slice(&0x2000_0000u32.to_le_bytes()); // diag flip
        p.extend_from_slice(&[0u8; 10]);
        let mut raw_tiles = Vec::with_capacity(tiles.len() * 4);
        for &t in tiles {
            raw_tiles.extend_from_slice(&t.to_le_bytes());
        }
        p.extend_from_slice(&compress_zlib(&raw_tiles));
        self.frames[frame_idx].1.push(wrap_chunk(0x2005, &p));
    }

    /// Serializa el documento completo a bytes binarios `.aseprite`.
    pub fn build(&self) -> Vec<u8> {
        let mut frames_data = Vec::new();
        let num_frames = self.frames.len().max(1);

        for f_idx in 0..num_frames {
            let (duration_ms, cel_chunks) = self
                .frames
                .get(f_idx)
                .cloned()
                .unwrap_or_else(|| (100, Vec::new()));

            let mut chunks: Vec<Vec<u8>> = Vec::new();

            if f_idx == 0 {
                if !self.palette.is_empty() {
                    let mut p = Vec::new();
                    let count = self.palette.len() as u32;
                    p.extend_from_slice(&count.to_le_bytes());
                    p.extend_from_slice(&0u32.to_le_bytes());
                    p.extend_from_slice(&(count - 1).to_le_bytes());
                    p.extend_from_slice(&[0u8; 8]);
                    for c in &self.palette {
                        p.extend_from_slice(&0u16.to_le_bytes());
                        p.extend_from_slice(&[c.r, c.g, c.b, c.a]);
                    }
                    chunks.push(wrap_chunk(0x2019, &p));
                }

                for (id, name, tw, th, tcount, raw) in &self.tilesets {
                    let mut p = Vec::new();
                    p.extend_from_slice(&id.to_le_bytes());
                    p.extend_from_slice(&(2u32 | 4u32).to_le_bytes()); // embedded + empty_zero
                    p.extend_from_slice(&tcount.to_le_bytes());
                    p.extend_from_slice(&tw.to_le_bytes());
                    p.extend_from_slice(&th.to_le_bytes());
                    p.extend_from_slice(&1i16.to_le_bytes());
                    p.extend_from_slice(&[0u8; 14]);
                    write_string(&mut p, name);
                    let comp = compress_zlib(raw);
                    p.extend_from_slice(&(comp.len() as u32).to_le_bytes());
                    p.extend_from_slice(&comp);
                    chunks.push(wrap_chunk(0x2023, &p));
                }

                for l in &self.layers {
                    let mut p = Vec::new();
                    p.extend_from_slice(&l.flags.to_le_bytes());
                    p.extend_from_slice(&l.layer_type.to_le_bytes());
                    p.extend_from_slice(&l.child_level.to_le_bytes());
                    p.extend_from_slice(&0u16.to_le_bytes());
                    p.extend_from_slice(&0u16.to_le_bytes());
                    p.extend_from_slice(&l.blend_mode.to_le_bytes());
                    p.push(l.opacity);
                    p.extend_from_slice(&[0u8; 3]);
                    write_string(&mut p, &l.name);
                    if let Some(ts_idx) = l.tileset_index {
                        p.extend_from_slice(&ts_idx.to_le_bytes());
                    }
                    chunks.push(wrap_chunk(0x2004, &p));
                }

                if !self.tags.is_empty() {
                    let mut p = Vec::new();
                    p.extend_from_slice(&(self.tags.len() as u16).to_le_bytes());
                    p.extend_from_slice(&[0u8; 8]);
                    for (name, from_z, to_z, dir) in &self.tags {
                        p.extend_from_slice(&from_z.to_le_bytes());
                        p.extend_from_slice(&to_z.to_le_bytes());
                        let d_byte = match dir {
                            TagDirection::Forward => 0u8,
                            TagDirection::Reverse => 1u8,
                            TagDirection::PingPong => 2u8,
                            TagDirection::PingPongReverse => 3u8,
                        };
                        p.push(d_byte);
                        p.extend_from_slice(&0u16.to_le_bytes());
                        p.extend_from_slice(&[0u8; 6]);
                        p.extend_from_slice(&[255, 128, 0, 0]);
                        write_string(&mut p, name);
                    }
                    chunks.push(wrap_chunk(0x2018, &p));
                }

                for sl in &self.slices {
                    let mut p = Vec::new();
                    p.extend_from_slice(&1u32.to_le_bytes());
                    let flags = if sl.pivot.is_some() { 2u32 } else { 0u32 };
                    p.extend_from_slice(&flags.to_le_bytes());
                    p.extend_from_slice(&0u32.to_le_bytes());
                    write_string(&mut p, &sl.name);
                    p.extend_from_slice(&sl.frame_zero.to_le_bytes());
                    p.extend_from_slice(&sl.x.to_le_bytes());
                    p.extend_from_slice(&sl.y.to_le_bytes());
                    p.extend_from_slice(&sl.w.to_le_bytes());
                    p.extend_from_slice(&sl.h.to_le_bytes());
                    if let Some((px, py)) = sl.pivot {
                        p.extend_from_slice(&px.to_le_bytes());
                        p.extend_from_slice(&py.to_le_bytes());
                    }
                    chunks.push(wrap_chunk(0x2022, &p));
                }
            }

            chunks.extend(cel_chunks);

            let body_bytes: usize = chunks.iter().map(Vec::len).sum();
            let frame_size = (16 + body_bytes) as u32;
            let chunk_count = chunks.len();

            frames_data.extend_from_slice(&frame_size.to_le_bytes());
            frames_data.extend_from_slice(&0xF1FAu16.to_le_bytes());
            let old_c = if chunk_count < 0xFFFF {
                chunk_count as u16
            } else {
                0xFFFF
            };
            frames_data.extend_from_slice(&old_c.to_le_bytes());
            frames_data.extend_from_slice(&duration_ms.to_le_bytes());
            frames_data.extend_from_slice(&[0u8; 2]);
            frames_data.extend_from_slice(&(chunk_count as u32).to_le_bytes());
            for ch in chunks {
                frames_data.extend_from_slice(&ch);
            }
        }

        let bpp: u16 = match self.color_mode {
            ColorMode::Rgba => 32,
            ColorMode::Grayscale => 16,
            ColorMode::Indexed => 8,
        };
        let total_size = (128 + frames_data.len()) as u32;
        let mut out = Vec::with_capacity(total_size as usize);

        out.extend_from_slice(&total_size.to_le_bytes());
        out.extend_from_slice(&0xA5E0u16.to_le_bytes());
        out.extend_from_slice(&(num_frames as u16).to_le_bytes());
        out.extend_from_slice(&self.width.to_le_bytes());
        out.extend_from_slice(&self.height.to_le_bytes());
        out.extend_from_slice(&bpp.to_le_bytes());
        out.extend_from_slice(&1u32.to_le_bytes()); // layer opacity valid
        out.extend_from_slice(&100u16.to_le_bytes()); // default speed
        out.extend_from_slice(&[0u8; 8]);
        out.push(self.transparent_index);
        out.extend_from_slice(&[0u8; 3]);
        out.extend_from_slice(&(self.palette.len() as u16).to_le_bytes());
        out.push(1); // pixel width
        out.push(1); // pixel height
        out.extend_from_slice(&0i16.to_le_bytes());
        out.extend_from_slice(&0i16.to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        out.extend_from_slice(&[0u8; 84]);
        debug_assert_eq!(out.len(), 128);

        out.extend_from_slice(&frames_data);
        out
    }
}
