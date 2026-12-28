//! Decodificador binario de archivos `.aseprite` / `.ase` (especificación `0xA5E0`)
//! y resolución jerárquica de capas por nombre o ruta `"grupo/subgrupo/capa"`.

use std::collections::VecDeque;
use std::io::Read;
use std::path::Path;

use flate2::read::ZlibDecoder;

use crate::error::{AsepriteError, Result};
use crate::types::{
    BlendMode, Cel, CelContent, ColorMode, Frame, Layer, LayerFlags, LayerKind, PaletteEntry, Rect,
    Rgba, Slice, SliceKey, SpriteFile, Tag, TagDirection, TilemapData, Tileset, UserData,
};

const FILE_MAGIC: u16 = 0xA5E0;
const FRAME_MAGIC: u16 = 0xF1FA;

const CHUNK_OLD_PALETTE_256: u16 = 0x0004;
const CHUNK_OLD_PALETTE_64: u16 = 0x0011;
const CHUNK_LAYER: u16 = 0x2004;
const CHUNK_CEL: u16 = 0x2005;
const CHUNK_TAGS: u16 = 0x2018;
const CHUNK_PALETTE: u16 = 0x2019;
const CHUNK_USER_DATA: u16 = 0x2020;
const CHUNK_SLICE: u16 = 0x2022;
const CHUNK_TILESET: u16 = 0x2023;

/// Lector seguro sobre un slice de bytes en orden *little-endian*.
struct ByteReader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> ByteReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.pos)
    }

    fn read_bytes(&mut self, len: usize, context: &'static str) -> Result<&'a [u8]> {
        let end = self
            .pos
            .checked_add(len)
            .ok_or(AsepriteError::UnexpectedEof { context })?;
        if end > self.data.len() {
            return Err(AsepriteError::UnexpectedEof { context });
        }
        let slice = &self.data[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    fn skip(&mut self, len: usize, context: &'static str) -> Result<()> {
        let _ = self.read_bytes(len, context)?;
        Ok(())
    }

    fn read_u8(&mut self, context: &'static str) -> Result<u8> {
        Ok(self.read_bytes(1, context)?[0])
    }

    fn read_u16(&mut self, context: &'static str) -> Result<u16> {
        let b = self.read_bytes(2, context)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    fn read_i16(&mut self, context: &'static str) -> Result<i16> {
        let b = self.read_bytes(2, context)?;
        Ok(i16::from_le_bytes([b[0], b[1]]))
    }

    fn read_u32(&mut self, context: &'static str) -> Result<u32> {
        let b = self.read_bytes(4, context)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn read_i32(&mut self, context: &'static str) -> Result<i32> {
        let b = self.read_bytes(4, context)?;
        Ok(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn read_string(&mut self, context: &'static str) -> Result<String> {
        let len = self.read_u16(context)? as usize;
        let bytes = self.read_bytes(len, context)?;
        std::str::from_utf8(bytes)
            .map(str::to_owned)
            .map_err(|e| AsepriteError::InvalidUtf8 {
                context,
                details: e.to_string(),
            })
    }
}

fn decompress_zlib(compressed: &[u8], context: &'static str) -> Result<Vec<u8>> {
    let mut decoder = ZlibDecoder::new(compressed);
    let mut out = Vec::new();
    decoder
        .read_to_end(&mut out)
        .map_err(|e| AsepriteError::Decompression {
            context,
            details: e.to_string(),
        })?;
    Ok(out)
}

/// Destino al que se adjunta el siguiente chunk `0x2020` (*User Data*).
#[derive(Debug, Clone, Copy)]
enum UserDataTarget {
    Sprite,
    Layer(usize),
    Cel { frame: usize, cel: usize },
    Tags,
    Slice(usize),
    Other,
}

impl SpriteFile {
    /// Lee y decodifica un archivo `.aseprite` desde una ruta en disco.
    pub fn from_path(path: impl AsRef<Path>) -> Result<Self> {
        let path_ref = path.as_ref();
        let bytes = std::fs::read(path_ref).map_err(|source| AsepriteError::Io {
            path: path_ref.to_path_buf(),
            source,
        })?;
        Self::from_bytes(&bytes)
    }

    /// Decodifica un documento `.aseprite` directamente desde un buffer en memoria.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        let mut r = ByteReader::new(bytes);

        // --- Cabecera de 128 bytes ---
        let _file_size = r.read_u32("cabecera file_size")?;
        let magic = r.read_u16("cabecera magic")?;
        if magic != FILE_MAGIC {
            return Err(AsepriteError::InvalidMagic { found: magic });
        }
        let num_frames = r.read_u16("cabecera num_frames")? as usize;
        let width = r.read_u16("cabecera width")?;
        let height = r.read_u16("cabecera height")?;
        if width == 0 || height == 0 {
            return Err(AsepriteError::InvalidDimensions { width, height });
        }
        let bpp = r.read_u16("cabecera color_depth")?;
        let color_mode = ColorMode::from_depth(bpp)?;
        let header_flags = r.read_u32("cabecera flags")?;
        let layer_opacity_valid = (header_flags & 1) != 0;
        let default_speed = r.read_u16("cabecera speed")?;
        r.skip(8, "cabecera reservado_0")?;
        let transparent_index = r.read_u8("cabecera transparent_index")?;
        r.skip(3, "cabecera ignore")?;
        let num_colors = r.read_u16("cabecera num_colors")?;
        let pixel_w = r.read_u8("cabecera pixel_width")?;
        let pixel_h = r.read_u8("cabecera pixel_height")?;
        let grid_x = r.read_i16("cabecera grid_x")? as i32;
        let grid_y = r.read_i16("cabecera grid_y")? as i32;
        let grid_w = r.read_u16("cabecera grid_width")? as u32;
        let grid_h = r.read_u16("cabecera grid_height")? as u32;
        r.skip(84, "cabecera reservado_final")?;

        let pixel_ratio = if pixel_w == 0 || pixel_h == 0 {
            (1, 1)
        } else {
            (pixel_w, pixel_h)
        };

        let initial_palette_len = if num_colors == 0 {
            256
        } else {
            num_colors as usize
        };
        let mut palette = vec![
            PaletteEntry {
                color: Rgba::new(0, 0, 0, 255),
                name: None,
            };
            initial_palette_len
        ];
        let mut saw_new_palette = false;

        let mut layers: Vec<Layer> = Vec::new();
        // Pila `(child_level, layer_index)` para resolver padres y rutas jerárquicas.
        let mut group_stack: Vec<(u16, usize)> = Vec::new();

        let mut frames: Vec<Frame> = Vec::with_capacity(num_frames);
        let mut tags: Vec<Tag> = Vec::new();
        let mut slices: Vec<Slice> = Vec::new();
        let mut tilesets: Vec<Tileset> = Vec::new();
        let mut sprite_user_data = UserData::default();
        let mut user_data_target = UserDataTarget::Sprite;
        let mut pending_tag_user_data_idx = 0usize;

        for frame_idx in 0..num_frames {
            let frame_bytes = r.read_u32("frame bytes")? as usize;
            let frame_magic = r.read_u16("frame magic")?;
            if frame_magic != FRAME_MAGIC {
                return Err(AsepriteError::InvalidFrameMagic {
                    frame: frame_idx + 1,
                    found: frame_magic,
                });
            }
            let old_chunks = r.read_u16("frame old_chunks")?;
            let duration_raw = r.read_u16("frame duration")?;
            r.skip(2, "frame reservado")?;
            let new_chunks = r.read_u32("frame new_chunks")?;

            let chunk_count = if new_chunks != 0 {
                new_chunks as usize
            } else if old_chunks == 0xFFFF {
                0
            } else {
                old_chunks as usize
            };

            let duration_ms = if duration_raw > 0 {
                duration_raw as u32
            } else if default_speed > 0 {
                default_speed as u32
            } else {
                100
            };

            let frame_body_len = frame_bytes.saturating_sub(16);
            let frame_slice = if frame_body_len <= r.remaining() {
                r.read_bytes(frame_body_len, "cuerpo de frame")?
            } else {
                r.read_bytes(r.remaining(), "cuerpo de frame truncado")?
            };

            let mut fr = ByteReader::new(frame_slice);
            let mut frame = Frame {
                duration_ms,
                cels: Vec::new(),
            };

            for _ in 0..chunk_count {
                if fr.remaining() < 6 {
                    break;
                }
                let chunk_size = fr.read_u32("chunk size")? as usize;
                let chunk_type = fr.read_u16("chunk type")?;
                let payload_len = chunk_size.saturating_sub(6).min(fr.remaining());
                let payload = fr.read_bytes(payload_len, "chunk payload")?;
                let mut cr = ByteReader::new(payload);

                match chunk_type {
                    CHUNK_LAYER => {
                        let flags_bits = cr.read_u16("layer flags")?;
                        let layer_type = cr.read_u16("layer type")?;
                        let child_level = cr.read_u16("layer child_level")?;
                        let _default_w = cr.read_u16("layer default_w")?;
                        let _default_h = cr.read_u16("layer default_h")?;
                        let blend_raw = cr.read_u16("layer blend_mode")?;
                        let raw_opacity = cr.read_u8("layer opacity")?;
                        cr.skip(3, "layer reservado")?;
                        let name = cr.read_string("layer name")?;
                        let kind = match layer_type {
                            1 => LayerKind::Group,
                            2 => {
                                let ts_idx = if cr.remaining() >= 4 {
                                    cr.read_u32("layer tileset_index")?
                                } else {
                                    0
                                };
                                LayerKind::Tilemap {
                                    tileset_index: ts_idx,
                                }
                            }
                            _ => LayerKind::Image,
                        };

                        while let Some(&(lvl, _)) = group_stack.last() {
                            if lvl >= child_level {
                                group_stack.pop();
                            } else {
                                break;
                            }
                        }

                        let parent_index = group_stack.last().map(|&(_, idx)| idx);
                        let full_path = if let Some(pidx) = parent_index {
                            format!("{}/{}", layers[pidx].full_path, name)
                        } else {
                            name.clone()
                        };

                        let idx = layers.len();
                        if matches!(kind, LayerKind::Group) {
                            group_stack.push((child_level, idx));
                        }

                        layers.push(Layer {
                            index: idx,
                            name,
                            full_path,
                            parent_index,
                            child_level,
                            flags: LayerFlags::from_bits(flags_bits),
                            kind,
                            blend_mode: BlendMode::from_raw(blend_raw),
                            opacity: if layer_opacity_valid {
                                raw_opacity
                            } else {
                                255
                            },
                            user_data: UserData::default(),
                        });
                        user_data_target = UserDataTarget::Layer(idx);
                    }
                    CHUNK_CEL => {
                        let layer_index = cr.read_u16("cel layer_index")?;
                        let x = cr.read_i16("cel x")?;
                        let y = cr.read_i16("cel y")?;
                        let opacity = cr.read_u8("cel opacity")?;
                        let cel_type = cr.read_u16("cel type")?;
                        let z_index = cr.read_i16("cel z_index")?;
                        cr.skip(5, "cel reservado")?;

                        let content = match cel_type {
                            0 => {
                                let cw = cr.read_u16("raw cel width")?;
                                let ch = cr.read_u16("raw cel height")?;
                                let expected =
                                    (cw as usize) * (ch as usize) * color_mode.bytes_per_pixel();
                                let raw = cr.read_bytes(expected, "raw cel pixels")?.to_vec();
                                CelContent::Image {
                                    width: cw,
                                    height: ch,
                                    pixels_raw: raw,
                                }
                            }
                            1 => {
                                let target_frame = cr.read_u16("linked cel frame")?;
                                CelContent::Linked { target_frame }
                            }
                            2 => {
                                let cw = cr.read_u16("compressed cel width")?;
                                let ch = cr.read_u16("compressed cel height")?;
                                let comp = cr.read_bytes(cr.remaining(), "compressed cel data")?;
                                let raw = decompress_zlib(comp, "cel comprimido")?;
                                CelContent::Image {
                                    width: cw,
                                    height: ch,
                                    pixels_raw: raw,
                                }
                            }
                            3 => {
                                let tw = cr.read_u16("tilemap width")?;
                                let th = cr.read_u16("tilemap height")?;
                                let bits_per_tile = cr.read_u16("tilemap bits_per_tile")?;
                                let tile_id_mask = cr.read_u32("tilemap id_mask")?;
                                let x_flip_mask = cr.read_u32("tilemap x_flip")?;
                                let y_flip_mask = cr.read_u32("tilemap y_flip")?;
                                let diag_flip_mask = cr.read_u32("tilemap diag_flip")?;
                                cr.skip(10, "tilemap reservado")?;
                                let comp = cr.read_bytes(cr.remaining(), "tilemap compressed")?;
                                let raw = decompress_zlib(comp, "tilemap comprimido")?;
                                let count = (tw as usize) * (th as usize);
                                let mut tiles = Vec::with_capacity(count);
                                let mut tr = ByteReader::new(&raw);
                                for _ in 0..count {
                                    let val = match bits_per_tile {
                                        8 => {
                                            if tr.remaining() >= 1 {
                                                tr.read_u8("tile u8")? as u32
                                            } else {
                                                0
                                            }
                                        }
                                        16 => {
                                            if tr.remaining() >= 2 {
                                                tr.read_u16("tile u16")? as u32
                                            } else {
                                                0
                                            }
                                        }
                                        _ => {
                                            if tr.remaining() >= 4 {
                                                tr.read_u32("tile u32")?
                                            } else {
                                                0
                                            }
                                        }
                                    };
                                    tiles.push(val);
                                }
                                CelContent::Tilemap(TilemapData {
                                    width_tiles: tw,
                                    height_tiles: th,
                                    bits_per_tile,
                                    tile_id_mask,
                                    x_flip_mask,
                                    y_flip_mask,
                                    diag_flip_mask,
                                    tiles,
                                })
                            }
                            _ => continue,
                        };

                        let cel_idx = frame.cels.len();
                        frame.cels.push(Cel {
                            layer_index,
                            x,
                            y,
                            opacity,
                            z_index,
                            content,
                            user_data: UserData::default(),
                        });
                        user_data_target = UserDataTarget::Cel {
                            frame: frame_idx,
                            cel: cel_idx,
                        };
                    }
                    CHUNK_PALETTE => {
                        saw_new_palette = true;
                        let new_size = cr.read_u32("palette size")? as usize;
                        let first = cr.read_u32("palette first")? as usize;
                        let last = cr.read_u32("palette last")? as usize;
                        cr.skip(8, "palette reservado")?;
                        if palette.len() < new_size {
                            palette.resize(
                                new_size,
                                PaletteEntry {
                                    color: Rgba::TRANSPARENT,
                                    name: None,
                                },
                            );
                        }
                        if first <= last {
                            for idx in first..=last {
                                let entry_flags = cr.read_u16("palette entry flags")?;
                                let pr = cr.read_u8("palette r")?;
                                let pg = cr.read_u8("palette g")?;
                                let pb = cr.read_u8("palette b")?;
                                let pa = cr.read_u8("palette a")?;
                                let name = if (entry_flags & 1) != 0 {
                                    Some(cr.read_string("palette color name")?)
                                } else {
                                    None
                                };
                                if idx >= palette.len() {
                                    palette.resize(
                                        idx + 1,
                                        PaletteEntry {
                                            color: Rgba::TRANSPARENT,
                                            name: None,
                                        },
                                    );
                                }
                                palette[idx] = PaletteEntry {
                                    color: Rgba::new(pr, pg, pb, pa),
                                    name,
                                };
                            }
                        }
                        user_data_target = UserDataTarget::Other;
                    }
                    CHUNK_OLD_PALETTE_256 | CHUNK_OLD_PALETTE_64 if !saw_new_palette => {
                        let scale_64 = chunk_type == CHUNK_OLD_PALETTE_64;
                        let packets = cr.read_u16("old palette packets")?;
                        let mut color_idx = 0usize;
                        for _ in 0..packets {
                            let skip_count = cr.read_u8("old palette skip")? as usize;
                            let count_raw = cr.read_u8("old palette count")? as usize;
                            let count = if count_raw == 0 { 256 } else { count_raw };
                            color_idx += skip_count;
                            for _ in 0..count {
                                let mut pr = cr.read_u8("old palette r")?;
                                let mut pg = cr.read_u8("old palette g")?;
                                let mut pb = cr.read_u8("old palette b")?;
                                if scale_64 {
                                    pr = ((pr.min(63) as u16 * 255) / 63) as u8;
                                    pg = ((pg.min(63) as u16 * 255) / 63) as u8;
                                    pb = ((pb.min(63) as u16 * 255) / 63) as u8;
                                }
                                if color_idx >= palette.len() {
                                    palette.resize(
                                        color_idx + 1,
                                        PaletteEntry {
                                            color: Rgba::new(0, 0, 0, 255),
                                            name: None,
                                        },
                                    );
                                }
                                palette[color_idx] = PaletteEntry {
                                    color: Rgba::new(pr, pg, pb, 255),
                                    name: None,
                                };
                                color_idx += 1;
                            }
                        }
                        user_data_target = UserDataTarget::Other;
                    }
                    CHUNK_TAGS => {
                        let tag_count = cr.read_u16("tags count")? as usize;
                        cr.skip(8, "tags reservado")?;
                        let start_idx = tags.len();
                        for _ in 0..tag_count {
                            let from_zero = cr.read_u16("tag from")? as usize;
                            let to_zero = cr.read_u16("tag to")? as usize;
                            let dir = cr.read_u8("tag direction")?;
                            let repeat = cr.read_u16("tag repeat")?;
                            cr.skip(6, "tag reservado")?;
                            let tr = cr.read_u8("tag r")?;
                            let tg = cr.read_u8("tag g")?;
                            let tb = cr.read_u8("tag b")?;
                            let _extra = cr.read_u8("tag extra")?;
                            let name = cr.read_string("tag name")?;
                            tags.push(Tag {
                                name,
                                from_frame: from_zero + 1,
                                to_frame: to_zero + 1,
                                direction: TagDirection::from_raw(dir),
                                repeat,
                                color: [tr, tg, tb],
                                user_data: UserData::default(),
                            });
                        }
                        pending_tag_user_data_idx = start_idx;
                        user_data_target = UserDataTarget::Tags;
                    }
                    CHUNK_SLICE => {
                        let key_count = cr.read_u32("slice keys")? as usize;
                        let flags = cr.read_u32("slice flags")?;
                        let _reserved = cr.read_u32("slice reservado")?;
                        let name = cr.read_string("slice name")?;
                        let has_9_patches = (flags & 1) != 0;
                        let has_pivot = (flags & 2) != 0;
                        let mut keys = Vec::with_capacity(key_count);
                        for _ in 0..key_count {
                            let kf = cr.read_u32("slice key frame")? as usize;
                            let kx = cr.read_i32("slice key x")?;
                            let ky = cr.read_i32("slice key y")?;
                            let kw = cr.read_u32("slice key w")?;
                            let kh = cr.read_u32("slice key h")?;
                            let center = if has_9_patches {
                                let cx = cr.read_i32("slice center x")?;
                                let cy = cr.read_i32("slice center y")?;
                                let cw = cr.read_u32("slice center w")?;
                                let ch = cr.read_u32("slice center h")?;
                                Some(Rect::new(cx, cy, cw, ch))
                            } else {
                                None
                            };
                            let pivot = if has_pivot {
                                let px = cr.read_i32("slice pivot x")?;
                                let py = cr.read_i32("slice pivot y")?;
                                Some((px, py))
                            } else {
                                None
                            };
                            keys.push(SliceKey {
                                frame: kf + 1,
                                bounds: Rect::new(kx, ky, kw, kh),
                                center,
                                pivot,
                            });
                        }
                        let slice_idx = slices.len();
                        slices.push(Slice {
                            name,
                            has_9_patches,
                            has_pivot,
                            keys,
                            user_data: UserData::default(),
                        });
                        user_data_target = UserDataTarget::Slice(slice_idx);
                    }
                    CHUNK_TILESET => {
                        let id = cr.read_u32("tileset id")?;
                        let flags = cr.read_u32("tileset flags")?;
                        let tile_count = cr.read_u32("tileset count")?;
                        let tile_width = cr.read_u16("tileset tile_w")?;
                        let tile_height = cr.read_u16("tileset tile_h")?;
                        let base_index = cr.read_i16("tileset base_index")?;
                        cr.skip(14, "tileset reservado")?;
                        let name = cr.read_string("tileset name")?;
                        if (flags & 1) != 0 && cr.remaining() >= 8 {
                            cr.skip(8, "tileset external link")?;
                        }
                        let pixels_raw = if (flags & 2) != 0 && cr.remaining() >= 4 {
                            let comp_len = (cr.read_u32("tileset compressed len")? as usize)
                                .min(cr.remaining());
                            let comp = cr.read_bytes(comp_len, "tileset compressed bytes")?;
                            Some(decompress_zlib(comp, "tileset embebido")?)
                        } else {
                            None
                        };
                        tilesets.push(Tileset {
                            id,
                            name,
                            tile_width,
                            tile_height,
                            tile_count,
                            base_index,
                            empty_zero: (flags & 4) != 0,
                            pixels_raw,
                        });
                        user_data_target = UserDataTarget::Other;
                    }
                    CHUNK_USER_DATA => {
                        let flags = cr.read_u32("user_data flags")?;
                        let text = if (flags & 1) != 0 {
                            Some(cr.read_string("user_data text")?)
                        } else {
                            None
                        };
                        let color = if (flags & 2) != 0 {
                            let ur = cr.read_u8("user_data r")?;
                            let ug = cr.read_u8("user_data g")?;
                            let ub = cr.read_u8("user_data b")?;
                            let ua = cr.read_u8("user_data a")?;
                            Some(Rgba::new(ur, ug, ub, ua))
                        } else {
                            None
                        };
                        let ud = UserData { text, color };
                        match user_data_target {
                            UserDataTarget::Sprite => sprite_user_data = ud,
                            UserDataTarget::Layer(idx) => {
                                if let Some(layer) = layers.get_mut(idx) {
                                    layer.user_data = ud;
                                }
                            }
                            UserDataTarget::Cel { frame: f, cel: c } => {
                                if f == frame_idx {
                                    if let Some(cel_ref) = frame.cels.get_mut(c) {
                                        cel_ref.user_data = ud;
                                    }
                                } else if let Some(cel_ref) =
                                    frames.get_mut(f).and_then(|fr_mut| fr_mut.cels.get_mut(c))
                                {
                                    cel_ref.user_data = ud;
                                }
                            }
                            UserDataTarget::Tags => {
                                if let Some(tag_ref) = tags.get_mut(pending_tag_user_data_idx) {
                                    tag_ref.user_data = ud;
                                    pending_tag_user_data_idx += 1;
                                }
                            }
                            UserDataTarget::Slice(idx) => {
                                if let Some(slice_ref) = slices.get_mut(idx) {
                                    slice_ref.user_data = ud;
                                }
                            }
                            UserDataTarget::Other => {}
                        }
                    }
                    _ => {
                        user_data_target = UserDataTarget::Other;
                    }
                }
            }

            frames.push(frame);
        }

        Ok(Self {
            width,
            height,
            color_mode,
            layer_opacity_valid,
            transparent_index,
            pixel_ratio,
            grid: Rect::new(grid_x, grid_y, grid_w, grid_h),
            palette,
            layers,
            frames,
            tags,
            slices,
            tilesets,
            user_data: sprite_user_data,
        })
    }

    /// Indica si alguna capa utiliza un modo de mezcla desconocido para esta versión.
    pub fn has_unknown_blend_mode(&self) -> bool {
        self.layers
            .iter()
            .any(|l| matches!(l.blend_mode, BlendMode::Unknown(_)))
    }

    /// Devuelve los índices de las capas hijas directas de `parent_index` (`None` = raíz).
    pub fn direct_children(&self, parent_index: Option<usize>) -> Vec<usize> {
        self.layers
            .iter()
            .filter(|l| l.parent_index == parent_index)
            .map(|l| l.index)
            .collect()
    }

    /// Busca una capa o grupo siguiendo exactamente las reglas de Aseprite MCP:
    /// 1. Coincidencia exacta por `name` en orden *breadth-first* (soporta nombres con `/`).
    /// 2. Resolución de ruta `"grupo/subgrupo/capa"` probando el prefijo más largo primero.
    pub fn find_layer(&self, query: &str) -> Option<usize> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return None;
        }

        // 1. Búsqueda en anchura (BFS) por nombre exacto.
        let mut queue: VecDeque<usize> = self.direct_children(None).into_iter().collect();
        while let Some(idx) = queue.pop_front() {
            let layer = &self.layers[idx];
            if layer.name == trimmed {
                return Some(idx);
            }
            if layer.is_group() {
                for child_idx in self.direct_children(Some(idx)) {
                    queue.push_back(child_idx);
                }
            }
        }

        // 2. Resolución de ruta por `/` con backtracking (prefijo más largo primero).
        if trimmed.contains('/') {
            return self.walk_layer_path(None, trimmed);
        }
        None
    }

    fn walk_layer_path(&self, parent: Option<usize>, rest: &str) -> Option<usize> {
        let children = self.direct_children(parent);
        for &idx in &children {
            if self.layers[idx].name == rest {
                return Some(idx);
            }
        }

        // Intentar prefijos de más largo a más corto.
        let slash_positions: Vec<usize> = rest
            .char_indices()
            .filter_map(|(pos, ch)| (ch == '/').then_some(pos))
            .collect();

        for &pos in slash_positions.iter().rev() {
            let head = &rest[..pos];
            let tail = &rest[pos + 1..];
            if head.is_empty() || tail.is_empty() {
                continue;
            }
            for &idx in &children {
                if self.layers[idx].is_group()
                    && self.layers[idx].name == head
                    && let Some(found) = self.walk_layer_path(Some(idx), tail)
                {
                    return Some(found);
                }
            }
        }
        None
    }

    /// Devuelve el conjunto de índices de capas dentro del subárbol de `root_idx` (incluyéndolo).
    pub fn subtree_indices(&self, root_idx: usize) -> Vec<usize> {
        let mut out = vec![root_idx];
        if self.layers.get(root_idx).is_some_and(Layer::is_group) {
            let base_level = self.layers[root_idx].child_level;
            for (idx, layer) in self.layers.iter().enumerate().skip(root_idx + 1) {
                if layer.child_level > base_level {
                    out.push(idx);
                } else {
                    break;
                }
            }
        }
        out
    }
}
