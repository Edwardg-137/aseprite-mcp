//! Decodificador binario nativo de archivos `.aseprite`, compositor RGBA de capas
//! en memoria, inspección de píxeles, auditoría de calidad y generación de hojas
//! de contacto (*contact sheets*) para Pixel Art.

pub mod analysis;
pub mod blend;
pub mod builder;
pub mod compositor;
pub mod contact_sheet;
pub mod error;
pub mod parser;
pub mod types;

pub use analysis::{
    AuditAnimationOptions, AuditAnimationReport, AuditSummary, ColorStatsReport, ColorUsageEntry,
    DetachedPiece, FrameBoundsEntry, FrameCelAuditEntry, FrameCelsReport, FrameDiffReport,
    LayerSummary, LintReport, MissingCelEntry, NearDuplicatePair, OutOfRangeEntry, OverlapEntry,
    PixelEntry, PixelReadFormat, PixelReadResult, SliceSummary, SpriteInfoReport, TagSummary,
    TilesetSummary, compare_canvases,
};
pub use builder::{LayerSpec, SpriteBuilder};
pub use contact_sheet::{
    ContactSheetOptions, ContactSheetOutput, MAX_SHEET_PX, choose_sheet_layout, fit_frame_size,
    render_frames_contact_sheet,
};
pub use error::{AsepriteError, Result};
pub use types::{
    BlendMode, CanvasRgba, Cel, CelContent, ColorMode, Frame, Layer, LayerFlags, LayerKind,
    PaletteEntry, Rect, Rgba, Slice, SliceKey, SpriteFile, Tag, TagDirection, TilemapData, Tileset,
    UserData, parse_frame_selection,
};

/// Versión del crate `aseprite-format`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodifica_sprite_rgba_grupos_mezcla_y_aislamiento() {
        let mut b = SpriteBuilder::new(4, 4, ColorMode::Rgba);
        let bg = b.add_layer(LayerSpec::image("Fondo"));
        let _grp = b.add_layer(LayerSpec::group("Personaje"));
        let body = b.add_layer(LayerSpec::image("Cuerpo").with_child_level(1));
        let shadow = b.add_layer(
            LayerSpec::image("Sombra")
                .with_child_level(1)
                .with_blend_mode(BlendMode::Multiply),
        );
        let hidden = b.add_layer(LayerSpec::image("Boceto/Oculto").with_visible(false));

        b.add_tag("idle", 1, 2, TagDirection::PingPong);
        b.add_slice("hitbox", 1, 1, 1, 2, 2, Some((1, 2)));

        let f0 = b.add_frame(120);
        // Fondo azul sólido en (0,0..4,4)
        let mut bg_px = Vec::with_capacity(4 * 4 * 4);
        for _ in 0..16 {
            bg_px.extend_from_slice(&[40, 80, 200, 255]);
        }
        b.add_compressed_cel(f0, bg, 0, 0, 4, 4, 255, 0, &bg_px);

        // Cuerpo blanco 2x2 en (1, 1)
        let white_2x2 = [255u8; 2 * 2 * 4];
        b.add_compressed_cel(f0, body, 1, 1, 2, 2, 255, 0, &white_2x2);

        // Sombra al 50% gris (128, 128, 128, 255) con Multiply en (2, 2) 1x1
        b.add_compressed_cel(f0, shadow, 2, 2, 1, 1, 255, 0, &[128, 128, 128, 255]);

        // Capa oculta roja en (0, 0) (con `/` en su propio nombre)
        b.add_compressed_cel(f0, hidden, 0, 0, 1, 1, 255, 0, &[255, 0, 0, 255]);

        // Frame 2 con linked cel para Fondo y Cuerpo desplazado
        let f1 = b.add_frame(80);
        b.add_linked_cel(f1, bg, 0, 0, 255, 0);
        b.add_compressed_cel(f1, body, 1, 0, 2, 2, 255, 0, &white_2x2);

        let bytes = b.build();
        let spr = SpriteFile::from_bytes(&bytes).expect("parseo .aseprite exitoso");

        assert_eq!(spr.width, 4);
        assert_eq!(spr.height, 4);
        assert_eq!(spr.frames.len(), 2);
        assert_eq!(spr.frames[0].duration_ms, 120);
        assert_eq!(spr.frames[1].duration_ms, 80);
        assert_eq!(spr.tags.len(), 1);
        assert_eq!(spr.tags[0].name, "idle");
        assert_eq!(spr.tags[0].direction, TagDirection::PingPong);
        assert_eq!(spr.slices.len(), 1);
        assert_eq!(spr.slices[0].keys[0].pivot, Some((1, 2)));

        // Resolución de rutas y nombres con '/'
        assert_eq!(spr.find_layer("Personaje/Cuerpo").unwrap(), body as usize);
        assert_eq!(spr.find_layer("Boceto/Oculto").unwrap(), hidden as usize);

        // Composición del frame 1: la capa oculta no aparece; Multiply oscurece (2,2)
        let c1 = spr.render_frame(1, None).expect("render frame 1");
        assert_eq!(c1.get(0, 0), Rgba::new(40, 80, 200, 255));
        assert_eq!(c1.get(1, 1), Rgba::new(255, 255, 255, 255));
        assert_eq!(c1.get(2, 2), Rgba::new(128, 128, 128, 255));

        // Aislamiento de capa oculta con '/' en su nombre
        let c_hidden = spr
            .render_frame(1, Some("Boceto/Oculto"))
            .expect("aislar capa oculta");
        assert_eq!(c_hidden.get(0, 0), Rgba::new(255, 0, 0, 255));
        assert_eq!(c_hidden.get(1, 1), Rgba::TRANSPARENT);

        // Aislamiento de grupo completo ("Personaje") excluye el Fondo
        let c_group = spr
            .render_frame(1, Some("Personaje"))
            .expect("aislar grupo");
        assert_eq!(c_group.get(0, 0), Rgba::TRANSPARENT);
        assert_eq!(c_group.get(1, 1), Rgba::new(255, 255, 255, 255));
        assert_eq!(c_group.get(2, 2), Rgba::new(128, 128, 128, 255));

        // Linked cel en frame 2 conserva el Fondo
        let c2 = spr.render_frame(2, None).expect("render frame 2");
        assert_eq!(c2.get(0, 3), Rgba::new(40, 80, 200, 255));
        assert_eq!(c2.get(1, 0), Rgba::new(255, 255, 255, 255));
    }

    #[test]
    fn modo_indexado_respeta_indice_transparente_y_capa_fondo() {
        let mut b = SpriteBuilder::new(2, 1, ColorMode::Indexed).transparent_index(0);
        b.set_palette(vec![
            Rgba::new(10, 20, 30, 255), // índice 0 (transparente en capas normales, opaco en background)
            Rgba::new(250, 100, 50, 255), // índice 1
        ]);
        let bg = b.add_layer(LayerSpec::image("Background").with_background(true));
        let fg = b.add_layer(LayerSpec::image("Foreground"));
        let f0 = b.add_frame(100);
        b.add_compressed_cel(f0, bg, 0, 0, 2, 1, 255, 0, &[0, 0]);
        b.add_compressed_cel(f0, fg, 0, 0, 2, 1, 255, 0, &[0, 1]);

        let spr = SpriteFile::from_bytes(&b.build()).expect("parseo indexado");
        let comp = spr.render_frame(1, None).expect("compuesto indexado");
        // En x=0, fg tiene índice 0 (transparente), por lo que se ve bg (que sí pinta el índice 0 opaco).
        assert_eq!(comp.get(0, 0), Rgba::new(10, 20, 30, 255));
        assert_eq!(comp.get(1, 0), Rgba::new(250, 100, 50, 255));

        let fg_only = spr.render_frame(1, Some("Foreground")).expect("fg aislado");
        assert_eq!(fg_only.get(0, 0), Rgba::TRANSPARENT);
        assert_eq!(fg_only.get(1, 0), Rgba::new(250, 100, 50, 255));
    }

    #[test]
    fn renderiza_tilemap_con_flips() {
        let mut b = SpriteBuilder::new(4, 2, ColorMode::Rgba);
        // Tileset con 2 tiles de 2x2 (tile 0 vacío, tile 1 con esquina superior-izquierda roja)
        let mut strip = vec![0u8; 2 * 4 * 4];
        // Tile 1 empieza en y=2 -> píxel (0, 2) = offset (2 * 2 + 0) * 4 = 16
        strip[16..20].copy_from_slice(&[255, 0, 0, 255]);
        b.add_tileset(0, " Terreno ", 2, 2, 2, strip);
        let tm_layer = b.add_layer(LayerSpec::tilemap("Mapa", 0));
        let f0 = b.add_frame(100);
        // Celda (0,0) = tile 1 normal; celda (1,0) = tile 1 con flip X + flip Y (0xC000_0001)
        b.add_tilemap_cel(f0, tm_layer, 0, 0, 2, 1, &[1, 0xC000_0001]);

        let spr = SpriteFile::from_bytes(&b.build()).expect("parseo tilemap");
        let comp = spr.render_frame(1, None).expect("render tilemap");
        assert_eq!(comp.get(0, 0), Rgba::new(255, 0, 0, 255));
        assert_eq!(comp.get(1, 1), Rgba::TRANSPARENT);
        // En el segundo tile (origen x=2, y=0), la esquina (0,0) invertida en X e Y pasa a (3, 1)
        assert_eq!(comp.get(3, 1), Rgba::new(255, 0, 0, 255));
    }

    #[test]
    fn analisis_lint_diff_auditoria_y_contact_sheet_en_memoria() {
        let mut b = SpriteBuilder::new(8, 8, ColorMode::Rgba);
        let main_layer = b.add_layer(LayerSpec::image("Heroe"));
        let fx_layer = b.add_layer(LayerSpec::image("Chispa"));

        // Frame 1: bloque principal 3x3 rojo en (1,1..=3,3) con un píxel huérfano amarillo en (2,2)
        // y un píxel solitario verde en (7,7).
        let f0 = b.add_frame(100);
        let mut hero_f0 = vec![0u8; 8 * 8 * 4];
        for y in 1..=3 {
            for x in 1..=3 {
                let off = (y * 8 + x) * 4;
                hero_f0[off..off + 4].copy_from_slice(&[200, 30, 30, 255]);
            }
        }
        // Huérfano amarillo en el centro (2,2)
        let center = (2 * 8 + 2) * 4;
        hero_f0[center..center + 4].copy_from_slice(&[250, 240, 20, 255]);
        // Píxel solitario verde en (7,7)
        let corner = (7 * 8 + 7) * 4;
        hero_f0[corner..corner + 4].copy_from_slice(&[20, 220, 40, 255]);
        b.add_compressed_cel(f0, main_layer, 0, 0, 8, 8, 255, 0, &hero_f0);

        // Frame 2: Chispa activa en (2,2) (solapa con Heroe y fuera de rango si solo se permite en frame 1)
        let f1 = b.add_frame(100);
        b.add_linked_cel(f1, main_layer, 0, 0, 255, 0);
        b.add_compressed_cel(f1, fx_layer, 2, 2, 1, 1, 255, 0, &[255, 255, 255, 255]);

        let spr = SpriteFile::from_bytes(&b.build()).expect("parseo sprite");

        // 1. Info + bounds
        let info = spr
            .info_report(true, "1-2", Some("Heroe"))
            .expect("info_report");
        assert_eq!(info.frames, 2);
        let bounds = info.bounds.expect("bounds incluidos");
        assert_eq!(bounds[0].x, Some(1));
        assert_eq!(bounds[0].width, Some(7)); // desde 1 hasta 7

        // 2. read_pixels (Rows y Rgba)
        let rows_res = spr
            .read_pixels(
                1,
                Some("Heroe"),
                false,
                Some(Rect::new(1, 1, 3, 3)),
                PixelReadFormat::Rows,
            )
            .expect("read_pixels rows");
        match rows_res {
            PixelReadResult::Rows { rows, legend, .. } => {
                assert_eq!(rows, vec!["AAA", "ABA", "AAA"]);
                assert_eq!(legend.get("A").map(String::as_str), Some("#C81E1E"));
                assert_eq!(legend.get("B").map(String::as_str), Some("#FAF014"));
            }
            _ => panic!("formato inesperado"),
        }

        // 3. color_stats
        let stats = spr.color_stats("1", Some("Heroe"), 8).expect("color_stats");
        assert_eq!(stats.unique_colors, 3);
        assert_eq!(stats.opaque_pixels, 10);

        // 4. lint_frame
        let lint = spr.lint_frame(1, Some("Heroe")).expect("lint_frame");
        assert_eq!(lint.lone_pixel_count, 1);
        assert_eq!(lint.lone_pixels[0].x, 7);
        assert_eq!(lint.orphan_pixel_count, 1);
        assert_eq!(lint.orphan_pixels[0].x, 2);
        assert_eq!(lint.orphan_pixels[0].y, 2);

        // 5. compare_frames
        let diff = spr
            .compare_frames(1, 2, None, None)
            .expect("compare_frames");
        assert_eq!(diff.changed_pixels, 1);
        assert_eq!(diff.changed_bounds, Some(Rect::new(2, 2, 1, 1)));

        // 6. audit_animation
        let audit = spr
            .audit_animation(&AuditAnimationOptions {
                start_frame: 1,
                end_frame: Some(2),
                required_layers: vec!["Heroe".to_string(), "Faltante".to_string()],
                overlap_pairs: vec!["Heroe,Chispa".to_string()],
                layer_frame_ranges: vec!["Chispa:1-1".to_string()],
                report_bounds: true,
                ..Default::default()
            })
            .expect("audit_animation");
        assert_eq!(audit.missing_layers, vec!["Faltante".to_string()]);
        assert_eq!(audit.overlaps.len(), 1);
        assert_eq!(audit.overlaps[0].frame, 2);
        assert_eq!(audit.overlaps[0].overlapping_pixels, 1);
        assert_eq!(audit.out_of_range.len(), 1);
        assert_eq!(audit.out_of_range[0].frame, 2);

        // 7. render_contact_sheet (con onion-skin y reglas)
        let sheet = spr
            .render_contact_sheet(&ContactSheetOptions {
                frames: "1-2".to_string(),
                onion_before: 1,
                ..Default::default()
            })
            .expect("contact sheet PNG");
        assert!(sheet.png_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert!(sheet.sheet_width <= MAX_SHEET_PX);
        assert!(sheet.sheet_height <= MAX_SHEET_PX);
        assert_eq!(sheet.shown_frames, vec![1, 2]);
    }
}
