//! Decodificador binario nativo de archivos `.aseprite`, compositor RGBA de capas
//! en memoria, inspección de píxeles, auditoría de calidad y generación de hojas
//! de contacto (*contact sheets*) para Pixel Art.

pub mod blend;
pub mod builder;
pub mod compositor;
pub mod error;
pub mod parser;
pub mod types;

pub use builder::{LayerSpec, SpriteBuilder};
pub use error::{AsepriteError, Result};
pub use types::{
    BlendMode, CanvasRgba, Cel, CelContent, ColorMode, Frame, Layer, LayerFlags, LayerKind,
    PaletteEntry, Rect, Rgba, Slice, SliceKey, SpriteFile, Tag, TagDirection, TilemapData,
    Tileset, UserData, parse_frame_selection,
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
        assert_eq!(spr.find_layer("Personaje/Cuerpo"), Some(body as usize));
        assert_eq!(spr.find_layer("Boceto/Oculto"), Some(hidden as usize));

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
            Rgba::new(10, 20, 30, 255),  // índice 0 (transparente en capas normales, opaco en background)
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

        let fg_only = spr
            .render_frame(1, Some("Foreground"))
            .expect("fg aislado");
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
}
