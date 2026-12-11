//! Compositor RGBA en memoria para documentos `.aseprite`.
//!
//! Resuelve *cels* enlazados (*linked cels*), modos de color (`RGBA`, `Grayscale`, `Indexed`
//! con tratamiento exacto de capa de fondo frente a índice transparente), *tilemaps* con
//! inversiones horizontal/vertical/diagonal, ordenación por `z_index`, jerarquía de grupos
//! con opacidad/modo de mezcla propios y aislamiento no destructivo de capas o grupos.

use std::collections::HashSet;

use crate::blend::blend_pixel;
use crate::error::{AsepriteError, Result};
use crate::types::{
    BlendMode, CanvasRgba, Cel, CelContent, ColorMode, LayerKind, Rgba, SpriteFile, TilemapData,
    Tileset,
};

const MAX_LINK_DEPTH: usize = 32;

#[inline]
fn mul_un8(a: u8, b: u8) -> u8 {
    let t = (a as u32) * (b as u32) + 0x80;
    (((t >> 8) + t) >> 8) as u8
}

impl SpriteFile {
    /// Compone un frame (índice en base 1) en un [`CanvasRgba`] del tamaño del sprite.
    ///
    /// Si `isolated_layer` es `Some(nombre_o_ruta)`, aísla de forma no destructiva esa capa
    /// o grupo (forzando visibles la capa/grupo objetivo y sus ancestros, pero conservando
    /// la visibilidad individual de los hijos si el objetivo es un grupo).
    pub fn render_frame(
        &self,
        frame_1_based: usize,
        isolated_layer: Option<&str>,
    ) -> Result<CanvasRgba> {
        let total = self.frames.len();
        if frame_1_based == 0 || frame_1_based > total {
            return Err(AsepriteError::FrameOutOfRange {
                requested: frame_1_based,
                total,
            });
        }
        let frame_idx = frame_1_based - 1;

        let visibility_mask = self.compute_visibility_mask(isolated_layer)?;
        let mut out = CanvasRgba::new_transparent(self.width as u32, self.height as u32);
        self.composite_group_children(frame_idx, None, &visibility_mask, &mut out);
        Ok(out)
    }

    /// Renderiza un frame con efecto *onion-skin* (fantasmas traslúcidos de frames anteriores
    /// y posteriores) sobre fondo blanco o transparente.
    pub fn render_onion_skin_frame(
        &self,
        frame_1_based: usize,
        before: usize,
        after: usize,
        ghost_opacity: u8,
        isolated_layer: Option<&str>,
        opaque_white_bg: bool,
    ) -> Result<CanvasRgba> {
        let total = self.frames.len();
        if frame_1_based == 0 || frame_1_based > total {
            return Err(AsepriteError::FrameOutOfRange {
                requested: frame_1_based,
                total,
            });
        }

        let mut comp = CanvasRgba::new_transparent(self.width as u32, self.height as u32);
        if opaque_white_bg {
            comp.pixels.fill(Rgba::new(255, 255, 255, 255));
        }

        for offset in (1..=before).rev() {
            if let Some(fi) = frame_1_based.checked_sub(offset)
                && fi >= 1
            {
                let ghost = self.render_frame(fi, isolated_layer)?;
                Self::blit_canvas(&mut comp, &ghost, ghost_opacity, BlendMode::Normal);
            }
        }

        for offset in (1..=after).rev() {
            let fi = frame_1_based + offset;
            if fi <= total {
                let ghost = self.render_frame(fi, isolated_layer)?;
                Self::blit_canvas(&mut comp, &ghost, ghost_opacity, BlendMode::Normal);
            }
        }

        let main = self.render_frame(frame_1_based, isolated_layer)?;
        Self::blit_canvas(&mut comp, &main, 255, BlendMode::Normal);
        Ok(comp)
    }

    /// Lee los píxeles crudos (sin mezclar con otras capas ni aplicar opacidad de capa)
    /// del *cel* de una capa concreta en `frame_1_based`, proyectados a coordenadas del lienzo.
    pub fn read_raw_layer_cel(
        &self,
        frame_1_based: usize,
        layer_query: &str,
    ) -> Result<CanvasRgba> {
        let total = self.frames.len();
        if frame_1_based == 0 || frame_1_based > total {
            return Err(AsepriteError::FrameOutOfRange {
                requested: frame_1_based,
                total,
            });
        }
        let layer_idx = self
            .find_layer(layer_query)
            .ok_or_else(|| AsepriteError::LayerNotFound(layer_query.to_string()))?;
        let layer = &self.layers[layer_idx];
        if layer.is_group() {
            return self.render_frame(frame_1_based, Some(layer_query));
        }

        let mut canvas = CanvasRgba::new_transparent(self.width as u32, self.height as u32);
        if let Some((pos_x, pos_y, _opacity, resolved)) =
            self.resolve_cel_for_layer(frame_1_based - 1, layer_idx, 0)
        {
            match resolved {
                ResolvedCelContent::Image {
                    width,
                    height,
                    pixels_raw,
                } => {
                    self.draw_raw_image_direct(
                        &mut canvas,
                        pos_x,
                        pos_y,
                        width,
                        height,
                        pixels_raw,
                        layer.flags.background,
                    );
                }
                ResolvedCelContent::Tilemap(tm) => {
                    if let LayerKind::Tilemap { tileset_index } = layer.kind
                        && let Some(ts) = self.find_tileset(tileset_index)
                    {
                        self.draw_tilemap_into(
                            &mut canvas,
                            pos_x,
                            pos_y,
                            tm,
                            ts,
                            255,
                            BlendMode::Normal,
                            layer.flags.background,
                        );
                    }
                }
            }
        }
        Ok(canvas)
    }

    /// Calcula el vector booleano de visibilidad efectiva de cada capa.
    fn compute_visibility_mask(&self, isolated_layer: Option<&str>) -> Result<Vec<bool>> {
        let Some(query) = isolated_layer.map(str::trim).filter(|s| !s.is_empty()) else {
            return Ok(self.layers.iter().map(|l| l.flags.visible).collect());
        };

        let target_idx = self
            .find_layer(query)
            .ok_or_else(|| AsepriteError::LayerNotFound(query.to_string()))?;

        let mut mask = vec![false; self.layers.len()];

        // Ancestros y el propio objetivo quedan visibles.
        let mut cursor = Some(target_idx);
        let mut ancestors = HashSet::new();
        while let Some(idx) = cursor {
            mask[idx] = true;
            ancestors.insert(idx);
            cursor = self.layers[idx].parent_index;
        }

        // Si el objetivo es un grupo, sus descendientes conservan su visibilidad propia
        // siempre que sus grupos padres intermedios también sean visibles.
        if self.layers[target_idx].is_group() {
            for idx in self.subtree_indices(target_idx) {
                if idx == target_idx {
                    continue;
                }
                let parent_vis = self.layers[idx]
                    .parent_index
                    .map(|p| mask[p])
                    .unwrap_or(false);
                mask[idx] = parent_vis && self.layers[idx].flags.visible;
            }
        }

        Ok(mask)
    }

    fn composite_group_children(
        &self,
        frame_idx: usize,
        parent_group: Option<usize>,
        visibility_mask: &[bool],
        target: &mut CanvasRgba,
    ) {
        let children = self.direct_children(parent_group);
        if children.is_empty() {
            return;
        }

        // Ordenar elementos del nivel actual respetando `z_index` de cels en capas hoja.
        // En Aseprite: order_key = layer_pos_in_group + cel.z_index, desempate por layer_index.
        struct DrawItem {
            order_key: i32,
            layer_idx: usize,
        }

        let mut items = Vec::with_capacity(children.len());
        for (pos, &layer_idx) in children.iter().enumerate() {
            if !visibility_mask.get(layer_idx).copied().unwrap_or(false) {
                continue;
            }
            let z = self.frames[frame_idx]
                .cels
                .iter()
                .find(|c| c.layer_index as usize == layer_idx)
                .map(|c| c.z_index as i32)
                .unwrap_or(0);
            items.push(DrawItem {
                order_key: (pos as i32) + z,
                layer_idx,
            });
        }
        items.sort_by_key(|item| (item.order_key, item.layer_idx));

        for item in items {
            let layer = &self.layers[item.layer_idx];
            if layer.opacity == 0 {
                continue;
            }

            if layer.is_group() {
                if layer.opacity == 255 && layer.blend_mode == BlendMode::Normal {
                    self.composite_group_children(
                        frame_idx,
                        Some(layer.index),
                        visibility_mask,
                        target,
                    );
                } else {
                    let mut group_canvas =
                        CanvasRgba::new_transparent(self.width as u32, self.height as u32);
                    self.composite_group_children(
                        frame_idx,
                        Some(layer.index),
                        visibility_mask,
                        &mut group_canvas,
                    );
                    Self::blit_canvas(target, &group_canvas, layer.opacity, layer.blend_mode);
                }
            } else {
                self.composite_leaf_layer(frame_idx, layer.index, target);
            }
        }
    }

    fn composite_leaf_layer(&self, frame_idx: usize, layer_idx: usize, target: &mut CanvasRgba) {
        let layer = &self.layers[layer_idx];
        let Some((pos_x, pos_y, cel_opacity, resolved)) =
            self.resolve_cel_for_layer(frame_idx, layer_idx, 0)
        else {
            return;
        };

        let effective_opacity = mul_un8(layer.opacity, cel_opacity);
        if effective_opacity == 0 {
            return;
        }

        match resolved {
            ResolvedCelContent::Image {
                width,
                height,
                pixels_raw,
            } => {
                self.blend_image_into(
                    target,
                    pos_x,
                    pos_y,
                    width,
                    height,
                    pixels_raw,
                    effective_opacity,
                    layer.blend_mode,
                    layer.flags.background,
                );
            }
            ResolvedCelContent::Tilemap(tm) => {
                if let LayerKind::Tilemap { tileset_index } = layer.kind
                    && let Some(ts) = self.find_tileset(tileset_index)
                {
                    self.draw_tilemap_into(
                        target,
                        pos_x,
                        pos_y,
                        tm,
                        ts,
                        effective_opacity,
                        layer.blend_mode,
                        layer.flags.background,
                    );
                }
            }
        }
    }

    fn resolve_cel_for_layer<'a>(
        &'a self,
        frame_idx: usize,
        layer_idx: usize,
        depth: usize,
    ) -> Option<(i32, i32, u8, ResolvedCelContent<'a>)> {
        if depth > MAX_LINK_DEPTH || frame_idx >= self.frames.len() {
            return None;
        }
        let cel: &Cel = self.frames[frame_idx]
            .cels
            .iter()
            .find(|c| c.layer_index as usize == layer_idx)?;

        match &cel.content {
            CelContent::Image {
                width,
                height,
                pixels_raw,
            } => Some((
                cel.x as i32,
                cel.y as i32,
                cel.opacity,
                ResolvedCelContent::Image {
                    width: *width,
                    height: *height,
                    pixels_raw,
                },
            )),
            CelContent::Tilemap(tm) => Some((
                cel.x as i32,
                cel.y as i32,
                cel.opacity,
                ResolvedCelContent::Tilemap(tm),
            )),
            CelContent::Linked { target_frame } => {
                // En Aseprite, un linked cel referencia la imagen y posición del cel destino,
                // salvo que su propia opacidad/posición estén definidas en el chunk actual.
                let (_, _, _, target_content) =
                    self.resolve_cel_for_layer(*target_frame as usize, layer_idx, depth + 1)?;
                Some((cel.x as i32, cel.y as i32, cel.opacity, target_content))
            }
        }
    }

    fn find_tileset(&self, tileset_index: u32) -> Option<&Tileset> {
        self.tilesets
            .get(tileset_index as usize)
            .or_else(|| self.tilesets.iter().find(|ts| ts.id == tileset_index))
    }

    #[inline]
    fn decode_native_pixel(&self, raw: &[u8], pixel_index: usize, is_background: bool) -> Rgba {
        match self.color_mode {
            ColorMode::Rgba => {
                let off = pixel_index * 4;
                if off + 4 <= raw.len() {
                    Rgba::new(raw[off], raw[off + 1], raw[off + 2], raw[off + 3])
                } else {
                    Rgba::TRANSPARENT
                }
            }
            ColorMode::Grayscale => {
                let off = pixel_index * 2;
                if off + 2 <= raw.len() {
                    let v = raw[off];
                    let a = if is_background { 255 } else { raw[off + 1] };
                    Rgba::new(v, v, v, a)
                } else {
                    Rgba::TRANSPARENT
                }
            }
            ColorMode::Indexed => {
                if pixel_index >= raw.len() {
                    return Rgba::TRANSPARENT;
                }
                let idx = raw[pixel_index];
                if !is_background && idx == self.transparent_index {
                    return Rgba::TRANSPARENT;
                }
                if let Some(entry) = self.palette.get(idx as usize) {
                    if is_background {
                        Rgba::new(entry.color.r, entry.color.g, entry.color.b, 255)
                    } else {
                        entry.color
                    }
                } else {
                    Rgba::TRANSPARENT
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn blend_image_into(
        &self,
        target: &mut CanvasRgba,
        pos_x: i32,
        pos_y: i32,
        width: u16,
        height: u16,
        pixels_raw: &[u8],
        opacity: u8,
        mode: BlendMode,
        is_background: bool,
    ) {
        let cw = width as i32;
        let ch = height as i32;
        let tw = target.width as i32;
        let th = target.height as i32;

        let start_y = 0.max(-pos_y);
        let end_y = ch.min(th - pos_y);
        let start_x = 0.max(-pos_x);
        let end_x = cw.min(tw - pos_x);

        if start_x >= end_x || start_y >= end_y {
            return;
        }

        for cy in start_y..end_y {
            let ty = (pos_y + cy) as u32;
            let row_base = (cy * cw) as usize;
            for cx in start_x..end_x {
                let tx = (pos_x + cx) as u32;
                let src = self.decode_native_pixel(pixels_raw, row_base + cx as usize, is_background);
                if src.a == 0 {
                    continue;
                }
                let dst = target.get(tx, ty);
                target.set(tx, ty, blend_pixel(dst, src, opacity, mode));
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_raw_image_direct(
        &self,
        target: &mut CanvasRgba,
        pos_x: i32,
        pos_y: i32,
        width: u16,
        height: u16,
        pixels_raw: &[u8],
        is_background: bool,
    ) {
        let cw = width as i32;
        let ch = height as i32;
        let tw = target.width as i32;
        let th = target.height as i32;

        let start_y = 0.max(-pos_y);
        let end_y = ch.min(th - pos_y);
        let start_x = 0.max(-pos_x);
        let end_x = cw.min(tw - pos_x);

        for cy in start_y..end_y {
            let ty = (pos_y + cy) as u32;
            let row_base = (cy * cw) as usize;
            for cx in start_x..end_x {
                let tx = (pos_x + cx) as u32;
                let src = self.decode_native_pixel(pixels_raw, row_base + cx as usize, is_background);
                target.set(tx, ty, src);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_tilemap_into(
        &self,
        target: &mut CanvasRgba,
        pos_x: i32,
        pos_y: i32,
        tm: &TilemapData,
        ts: &Tileset,
        opacity: u8,
        mode: BlendMode,
        is_background: bool,
    ) {
        let Some(ts_pixels) = ts.pixels_raw.as_deref() else {
            return;
        };
        let tile_w = ts.tile_width as i32;
        let tile_h = ts.tile_height as i32;
        if tile_w <= 0 || tile_h <= 0 {
            return;
        }

        let tw = target.width as i32;
        let th = target.height as i32;

        for gy in 0..(tm.height_tiles as usize) {
            for gx in 0..(tm.width_tiles as usize) {
                let cell_idx = gy * (tm.width_tiles as usize) + gx;
                let Some(&raw_entry) = tm.tiles.get(cell_idx) else {
                    continue;
                };
                let tile_id = if tm.tile_id_mask != 0 {
                    raw_entry & tm.tile_id_mask
                } else {
                    raw_entry
                };
                if ts.empty_zero && tile_id == 0 {
                    continue;
                }
                if tile_id >= ts.tile_count {
                    continue;
                }

                let flip_x = (raw_entry & tm.x_flip_mask) != 0;
                let flip_y = (raw_entry & tm.y_flip_mask) != 0;
                let flip_diag = (raw_entry & tm.diag_flip_mask) != 0;

                let dst_origin_x = pos_x + (gx as i32) * tile_w;
                let dst_origin_y = pos_y + (gy as i32) * tile_h;

                for py in 0..tile_h {
                    let ty = dst_origin_y + py;
                    if ty < 0 || ty >= th {
                        continue;
                    }
                    for px in 0..tile_w {
                        let tx = dst_origin_x + px;
                        if tx < 0 || tx >= tw {
                            continue;
                        }

                        // Orden de transformación de tiles en Aseprite: diagonal (transposición), luego X/Y.
                        let (mut sx, mut sy) = if flip_diag {
                            (py.min(tile_w - 1), px.min(tile_h - 1))
                        } else {
                            (px, py)
                        };
                        if flip_x {
                            sx = tile_w - 1 - sx;
                        }
                        if flip_y {
                            sy = tile_h - 1 - sy;
                        }

                        let strip_y = (tile_id as i32) * tile_h + sy;
                        let strip_idx = (strip_y * tile_w + sx) as usize;
                        let src = self.decode_native_pixel(ts_pixels, strip_idx, is_background);
                        if src.a == 0 {
                            continue;
                        }
                        let dst = target.get(tx as u32, ty as u32);
                        target.set(
                            tx as u32,
                            ty as u32,
                            blend_pixel(dst, src, opacity, mode),
                        );
                    }
                }
            }
        }
    }

    fn blit_canvas(dst: &mut CanvasRgba, src: &CanvasRgba, opacity: u8, mode: BlendMode) {
        let w = dst.width.min(src.width);
        let h = dst.height.min(src.height);
        for y in 0..h {
            let row = (y * dst.width) as usize;
            let srow = (y * src.width) as usize;
            for x in 0..w {
                let sp = src.pixels[srow + x as usize];
                if sp.a == 0 {
                    continue;
                }
                let dp = dst.pixels[row + x as usize];
                dst.pixels[row + x as usize] = blend_pixel(dp, sp, opacity, mode);
            }
        }
    }
}

enum ResolvedCelContent<'a> {
    Image {
        width: u16,
        height: u16,
        pixels_raw: &'a [u8],
    },
    Tilemap(&'a TilemapData),
}
