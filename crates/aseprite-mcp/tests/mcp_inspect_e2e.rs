//! Prueba de integración del servidor MCP: las herramientas de inspección siguen
//! operando en memoria, y el catálogo también anuncia las de lienzo y capas.

use std::collections::HashSet;

use aseprite_format::{ColorMode, LayerSpec, SpriteBuilder, TagDirection};
use aseprite_mcp::AsepriteMcpServer;
use rmcp::{
    ClientHandler, ServiceExt,
    model::{CallToolRequestParams, ClientCapabilities, ClientConfig, Implementation},
};
use serde_json::{Value, json};

#[derive(Debug, Clone, Default)]
struct TestMcpClient;

impl ClientHandler for TestMcpClient {
    fn get_info(&self) -> ClientConfig {
        ClientConfig::new(
            ClientCapabilities::default(),
            Implementation::new("test-client", "0.1.0"),
        )
    }
}

fn build_fixture_sprite() -> Vec<u8> {
    let mut b = SpriteBuilder::new(8, 8, ColorMode::Rgba);
    let bg = b.add_layer(LayerSpec::image("Fondo"));
    let _grp = b.add_layer(LayerSpec::group("Actor"));
    let hero = b.add_layer(LayerSpec::image("Cuerpo").with_child_level(1));
    let fx = b.add_layer(LayerSpec::image("Brillo").with_child_level(1));

    b.add_tag("idle", 1, 2, TagDirection::Forward);

    // Frame 1: fondo transparente, cuerpo 2x2 azul en (2,2) y un píxel solitario rojo en (6,6)
    let f0 = b.add_frame(110);
    b.add_compressed_cel(f0, bg, 0, 0, 8, 8, 255, 0, &[0u8; 8 * 8 * 4]);
    let mut hero_f0 = vec![0u8; 8 * 8 * 4];
    for y in 2..=3 {
        for x in 2..=3 {
            let off = (y * 8 + x) * 4;
            hero_f0[off..off + 4].copy_from_slice(&[30, 120, 240, 255]);
        }
    }
    let lone = (6 * 8 + 6) * 4;
    hero_f0[lone..lone + 4].copy_from_slice(&[240, 40, 40, 255]);
    b.add_compressed_cel(f0, hero, 0, 0, 8, 8, 255, 0, &hero_f0);

    // Frame 2: Brillo solapado en (2,2)
    let f1 = b.add_frame(90);
    b.add_linked_cel(f1, hero, 0, 0, 255, 0);
    b.add_compressed_cel(f1, fx, 2, 2, 1, 1, 255, 0, &[255, 255, 180, 255]);

    b.build()
}

#[tokio::test]
async fn servidor_mcp_lista_y_ejecuta_las_siete_herramientas_de_inspeccion() {
    let tmp_dir = std::env::temp_dir().join(format!("aseprite_mcp_e2e_{}", std::process::id()));
    std::fs::create_dir_all(&tmp_dir).expect("crear carpeta temporal de test");
    let sprite_path = tmp_dir.join("prueba.aseprite");
    std::fs::write(&sprite_path, build_fixture_sprite()).expect("escribir fixture .aseprite");
    let sprite_str = sprite_path.to_string_lossy().to_string();

    let (server_io, client_io) = tokio::io::duplex(64 * 1024);
    let server = AsepriteMcpServer::new();
    let server_task = tokio::spawn(async move {
        let running = server.serve(server_io).await.expect("iniciar servidor MCP");
        let _ = running.waiting().await;
    });

    let client = TestMcpClient
        .serve(client_io)
        .await
        .expect("conectar cliente MCP");

    // 1. Verificar el catálogo exacto de herramientas registradas
    let tools = client.list_all_tools().await.expect("listar herramientas");
    let names: HashSet<String> = tools.iter().map(|t| t.name.to_string()).collect();
    let expected: HashSet<String> = [
        "view_sprite",
        "read_pixels",
        "get_sprite_info",
        "color_stats",
        "lint_sprite",
        "compare_frames",
        "audit_animation",
        "create_canvas",
        "copy_sprite",
        "add_layer",
        "add_group",
        "delete_layer",
        "rename_layer",
        "duplicate_layer",
        "reorder_layer",
        "set_layer_props",
        "merge_layers",
        "draw_pixels",
        "draw_rows",
        "draw_line",
        "draw_path",
        "draw_rect",
        "draw_ellipse",
        "draw_polygon",
        "fill_area",
        "draw_gradient",
        "draw_iso_box",
        "draw_text",
        "move_region",
        "copy_region",
        "erase_region",
        "flip",
        "rotate",
        "resize_canvas",
        "crop_canvas",
        "get_palette",
        "set_palette",
        "generate_color_ramp",
        "quantize_palette",
        "replace_color",
        "outline",
        "dither",
        "adjust_color",
        "apply_convolution",
        "add_frames",
        "delete_frames",
        "set_frame_duration",
        "duplicate_frames",
        "copy_frames",
        "set_tag",
        "place_cel",
        "offset_cels",
        "tween_cels",
        "oscillate_cels",
        "create_tilemap",
        "edit_tiles",
        "get_tilemap",
        "set_slice",
        "list_slices",
        "export_sprite",
        "export_sheet",
        "import_layer",
        "list_knowledge",
        "get_knowledge",
        "save_skill",
        "save_project_guide",
        "animation_workflow_guide",
        "view_reference",
        "run_lua_script",
        "list_snapshots",
        "revert_snapshot",
        "studio_control",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    assert_eq!(names, expected);

    // 2. get_sprite_info con include_bounds
    let info_res = client
        .call_tool(
            CallToolRequestParams::new("get_sprite_info").with_arguments(
                json!({
                    "filename": sprite_str,
                    "include_bounds": true,
                    "layer": "Actor/Cuerpo"
                })
                .as_object()
                .cloned()
                .unwrap(),
            ),
        )
        .await
        .expect("llamar get_sprite_info");
    assert_ne!(info_res.is_error, Some(true));
    let info_json: Value =
        serde_json::from_str(&info_res.content[0].as_text().unwrap().text).unwrap();
    assert_eq!(info_json["width"], 8);
    assert_eq!(info_json["frames"], 2);
    assert_eq!(info_json["tags"][0]["name"], "idle");
    assert_eq!(info_json["bounds"][0]["x"], 2);

    // 3. view_sprite devuelve texto en español + imagen PNG codificada en base64
    let view_res = client
        .call_tool(
            CallToolRequestParams::new("view_sprite").with_arguments(
                json!({
                    "filename": sprite_str,
                    "frames": "1-2",
                    "onion_before": 1
                })
                .as_object()
                .cloned()
                .unwrap(),
            ),
        )
        .await
        .expect("llamar view_sprite");
    assert_ne!(view_res.is_error, Some(true));
    assert_eq!(view_res.content.len(), 2);
    assert!(
        view_res.content[0]
            .as_text()
            .unwrap()
            .text
            .contains("mostrando frame(s) 1, 2")
    );
    let img = view_res.content[1].as_image().expect("bloque ImageContent");
    assert_eq!(img.mime_type, "image/png");
    assert!(!img.data.is_empty());

    // 4. read_pixels en modo rows
    let px_res = client
        .call_tool(
            CallToolRequestParams::new("read_pixels").with_arguments(
                json!({
                    "filename": sprite_str,
                    "frame": 1,
                    "layer": "Actor/Cuerpo",
                    "region": "2,2,2,2",
                    "format": "rows"
                })
                .as_object()
                .cloned()
                .unwrap(),
            ),
        )
        .await
        .expect("llamar read_pixels");
    let px_json: Value = serde_json::from_str(&px_res.content[0].as_text().unwrap().text).unwrap();
    assert_eq!(px_json["rows"], json!(["AA", "AA"]));

    // 5. color_stats
    let stats_res = client
        .call_tool(
            CallToolRequestParams::new("color_stats").with_arguments(
                json!({
                    "filename": sprite_str,
                    "frames": "1-2"
                })
                .as_object()
                .cloned()
                .unwrap(),
            ),
        )
        .await
        .expect("llamar color_stats");
    let stats_json: Value =
        serde_json::from_str(&stats_res.content[0].as_text().unwrap().text).unwrap();
    assert_eq!(stats_json["unique_colors"], 3);

    // 6. lint_sprite
    let lint_res = client
        .call_tool(
            CallToolRequestParams::new("lint_sprite").with_arguments(
                json!({
                    "filename": sprite_str,
                    "frame": 1,
                    "layer": "Actor/Cuerpo"
                })
                .as_object()
                .cloned()
                .unwrap(),
            ),
        )
        .await
        .expect("llamar lint_sprite");
    let lint_json: Value =
        serde_json::from_str(&lint_res.content[0].as_text().unwrap().text).unwrap();
    assert_eq!(lint_json["lone_pixel_count"], 1);

    // 7. compare_frames
    let cmp_res = client
        .call_tool(
            CallToolRequestParams::new("compare_frames").with_arguments(
                json!({
                    "filename": sprite_str,
                    "frame_a": 1,
                    "frame_b": 2
                })
                .as_object()
                .cloned()
                .unwrap(),
            ),
        )
        .await
        .expect("llamar compare_frames");
    let cmp_json: Value =
        serde_json::from_str(&cmp_res.content[0].as_text().unwrap().text).unwrap();
    assert_eq!(cmp_json["changed_pixels"], 1);

    // 8. audit_animation
    let audit_res = client
        .call_tool(
            CallToolRequestParams::new("audit_animation").with_arguments(
                json!({
                    "filename": sprite_str,
                    "required_layers": ["Actor/Cuerpo"],
                    "overlap_pairs": ["Actor/Cuerpo,Actor/Brillo"],
                    "layer_frame_ranges": ["Actor/Brillo:1-1"]
                })
                .as_object()
                .cloned()
                .unwrap(),
            ),
        )
        .await
        .expect("llamar audit_animation");
    let audit_json: Value =
        serde_json::from_str(&audit_res.content[0].as_text().unwrap().text).unwrap();
    assert_eq!(audit_json["summary"]["overlaps_total"], 1);
    assert_eq!(audit_json["summary"]["out_of_range"], 1);

    client.cancel().await.expect("cerrar cliente MCP");
    server_task.abort();
    let _ = std::fs::remove_dir_all(&tmp_dir);
}
