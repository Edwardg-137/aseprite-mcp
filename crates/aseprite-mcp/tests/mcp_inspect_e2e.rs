use std::collections::HashSet;

use aseprite_format::{ColorMode, LayerSpec, Rgba, SpriteBuilder, SpriteFile, TagDirection};
use aseprite_mcp::AsepriteMcpServer;
use rmcp::{
    ClientHandler, ServiceExt,
    model::{
        CallToolRequestParams, ClientCapabilities, ClientConfig, GetPromptRequestParams,
        Implementation, Role,
    },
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
    b.set_palette(vec![aseprite_format::Rgba::new(30, 120, 240, 255)]);
    b.add_slice("Botón", 1, 1, 2, 6, 4, Some((3, 4)));
    b.add_tileset(0, "Terreno", 2, 2, 2, vec![0; 32]);
    let map = b.add_layer(LayerSpec::tilemap("Mapa", 0));
    let bg = b.add_layer(LayerSpec::image("Fondo"));
    let _grp = b.add_layer(LayerSpec::group("Actor"));
    let hero = b.add_layer(LayerSpec::image("Cuerpo").with_child_level(1));
    let fx = b.add_layer(LayerSpec::image("Brillo").with_child_level(1));

    b.add_tag("idle", 1, 2, TagDirection::Forward);

    // Frame 1: fondo transparente, cuerpo 2x2 azul en (2,2) y un píxel solitario rojo en (6,6)
    let f0 = b.add_frame(110);
    b.add_tilemap_cel(f0, map, 0, 0, 2, 1, &[1, 0xC000_0001]);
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
    b.add_linked_cel(f1, map, 0, 0, 255, 0);
    b.add_linked_cel(f1, hero, 0, 0, 255, 0);
    b.add_compressed_cel(f1, fx, 2, 2, 1, 1, 255, 0, &[255, 255, 180, 255]);

    b.build()
}

fn fixture() -> std::path::PathBuf {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("aseprite-mcp-{}-{nonce}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("prueba píxel.aseprite");
    std::fs::write(&path, build_fixture_sprite()).unwrap();
    path
}

fn check_and_remove(path: &std::path::Path) {
    assert_eq!(std::fs::read(path).unwrap(), build_fixture_sprite());
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(path.parent().unwrap()).expect("la consulta no debe crear archivos");
}

#[tokio::test]
async fn catalog_and_inspection() {
    let sprite_path = fixture();
    let sprite_str = sprite_path.to_string_lossy().to_string();

    let (server_io, client_io) = tokio::io::duplex(64 * 1024);
    let server = AsepriteMcpServer::default();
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
        "get_palette",
        "run_lua_script",
        "set_palette",
        "quantize_palette",
        "replace_color",
        "outline",
        "dither",
        "adjust_color",
        "apply_convolution",
        "move_region",
        "copy_region",
        "erase_region",
        "flip",
        "rotate",
        "resize_canvas",
        "crop_canvas",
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
        "add_layer",
        "add_group",
        "delete_layer",
        "rename_layer",
        "duplicate_layer",
        "reorder_layer",
        "set_layer_props",
        "merge_layers",
        "generate_color_ramp",
        "get_tilemap",
        "list_slices",
        "read_design",
        "update_design",
        "list_snapshots",
        "compare_snapshot",
        "create_canvas",
        "copy_sprite",
        "revert_snapshot",
        "add_frames",
        "delete_frames",
        "set_frame_duration",
        "duplicate_frames",
        "copy_frames",
        "reorder_frames",
        "transfer_cels",
        "set_tag",
        "place_cel",
        "offset_cels",
        "tween_cels",
        "oscillate_cels",
        "create_tilemap",
        "edit_tiles",
        "set_slice",
        "export_sprite",
        "export_sheet",
        "import_layer",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    assert_eq!(names, expected);
    assert_eq!(tools.len(), expected.len());
    for tool in &tools {
        let schema = serde_json::to_value(tool).unwrap();
        assert_eq!(
            schema["annotations"]["readOnlyHint"],
            matches!(
                tool.name.as_ref(),
                "read_pixels"
                    | "get_sprite_info"
                    | "color_stats"
                    | "lint_sprite"
                    | "compare_frames"
                    | "audit_animation"
                    | "get_palette"
                    | "generate_color_ramp"
                    | "get_tilemap"
                    | "list_slices"
                    | "read_design"
                    | "list_snapshots"
                    | "compare_snapshot"
            )
        );
        assert!(schema["inputSchema"]["properties"].is_object());
        if matches!(
            tool.name.as_ref(),
            "export_sprite" | "export_sheet" | "view_sprite" | "import_layer"
        ) {
            assert_eq!(schema["annotations"]["destructiveHint"], true);
            assert_eq!(schema["annotations"]["idempotentHint"], false);
            assert!(
                schema["inputSchema"]["properties"]
                    .get("overwrite")
                    .is_some()
            );
        }
        assert_eq!(
            schema["inputSchema"]["properties"]
                .get("output_filename")
                .is_some(),
            matches!(tool.name.as_ref(), "copy_sprite" | "view_sprite")
        );
    }

    // 1b. Verificar el catálogo exacto de los siete prompts independientes (T15)
    let prompts = client.list_all_prompts().await.expect("listar prompts");
    let prompt_names: HashSet<String> = prompts.iter().map(|p| p.name.clone()).collect();
    let expected_prompts: HashSet<String> = [
        "boceto",
        "espinas",
        "acabado",
        "validar",
        "poses",
        "transicion",
        "validar-animacion",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    assert_eq!(prompt_names, expected_prompts);
    assert_eq!(prompts.len(), expected_prompts.len());
    for prompt in &prompts {
        assert!(
            prompt
                .description
                .as_deref()
                .is_some_and(|d| !d.trim().is_empty()),
            "descripción vacía en {}",
            prompt.name
        );
        let args = prompt.arguments.as_ref().expect("argumentos del prompt");
        assert!(args.iter().any(|a| {
            a.name == "filename"
                && a.description
                    .as_deref()
                    .is_some_and(|d| d.starts_with("Path to "))
        }));
        assert!(args.iter().any(|a| a.name == "request"));
        assert!(args.iter().all(|a| a.required == Some(false)));
    }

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

    // 3. view_sprite devuelve un resumen en inglés y una imagen PNG en base64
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
            .contains("Showing frames 1, 2")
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

    for (name, args, field, expected) in [
        (
            "get_palette",
            json!({"filename":sprite_str}),
            "colores",
            json!(["#1E78F0"]),
        ),
        (
            "generate_color_ramp",
            json!({"base_color":"#abc8","steps":3,"hue_shift_degrees":0,"lightness_range":0}),
            "colores",
            json!(vec!["#AABBCC88"; 3]),
        ),
        (
            "get_tilemap",
            json!({"filename":sprite_str,"layer":"Mapa","frame":2,"col":1,"row":0}),
            "voltear_x",
            json!(true),
        ),
        (
            "list_slices",
            json!({"filename":sprite_str}),
            "cantidad",
            json!(1),
        ),
    ] {
        let result = client
            .call_tool(
                CallToolRequestParams::new(name).with_arguments(args.as_object().unwrap().clone()),
            )
            .await
            .unwrap();
        assert_ne!(result.is_error, Some(true), "{name}");
        let data: Value = serde_json::from_str(&result.content[0].as_text().unwrap().text).unwrap();
        assert_eq!(data[field], expected, "{name}");
        if name == "get_tilemap" {
            assert_eq!(data["indice"], 1);
            assert_eq!(data["voltear_y"], true);
            assert_eq!(data["voltear_diagonal"], false);
        }
        if name == "list_slices" {
            assert_eq!(data["slices"][0]["pivote"], json!({"x":3,"y":4}));
        }
    }
    let invalid = client
        .call_tool(
            CallToolRequestParams::new("view_sprite").with_arguments(
                json!({
                    "filename":sprite_str,"output_filename":sprite_str
                })
                .as_object()
                .unwrap()
                .clone(),
            ),
        )
        .await;
    assert!(invalid.is_err() || invalid.unwrap().is_error == Some(true));
    client.cancel().await.expect("cerrar cliente MCP");
    server_task.abort();
    check_and_remove(&sprite_path);
}

fn session(dir: &std::path::Path, run: impl FnOnce(&mut dyn FnMut(&str, Value) -> Value)) {
    session_with(dir, "inexistente.exe", run)
}

fn session_with(
    dir: &std::path::Path,
    binary: &str,
    run: impl FnOnce(&mut dyn FnMut(&str, Value) -> Value),
) {
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Command, Stdio};
    let bin = env!("CARGO_BIN_EXE_aseprite-mcp");
    let mut child = Command::new(bin)
        .current_dir(dir)
        .env("ASEPRITE_SNAPSHOT_LIMIT", "30")
        .env("ASEPRITE_PATH", binary)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut request = |input: &mut std::process::ChildStdin, msg: Value| {
        writeln!(input, "{msg}").unwrap();
        let response: Value = serde_json::from_str(&output.next().unwrap().unwrap()).unwrap();
        assert_eq!(response["jsonrpc"], "2.0");
        assert_eq!(response["id"], msg["id"]);
        response["result"].clone()
    };
    let init = request(
        &mut input,
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
            "protocolVersion":"2025-11-25","clientInfo":{"name":"prueba","version":"1"},"capabilities":{}
        }}),
    );
    assert_eq!(init["serverInfo"]["name"], "aseprite-mcp");
    assert!(init["capabilities"]["tools"].is_object());
    assert!(init["capabilities"]["prompts"].is_object());
    assert!(init["capabilities"].get("resources").is_none());
    writeln!(
        input,
        "{}",
        json!({"jsonrpc":"2.0","method":"notifications/initialized"})
    )
    .unwrap();
    let tools = request(
        &mut input,
        json!({"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}),
    );
    assert_eq!(tools["tools"].as_array().unwrap().len(), 70);
    let prompts = request(
        &mut input,
        json!({"jsonrpc":"2.0","id":3,"method":"prompts/list","params":{}}),
    );
    assert_eq!(prompts["prompts"].as_array().unwrap().len(), 7);
    let mut id = 3;
    run(&mut |name, args| {
        id += 1;
        request(
            &mut input,
            json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":name,"arguments":args}}),
        )
    });
    drop(input);
    assert!(child.wait().unwrap().success());
    assert!(output.next().is_none());
}

fn data(result: Value) -> Value {
    assert_ne!(result["isError"], true, "{result}");
    serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap()
}

#[test]
fn reorder_and_compare_snapshot_over_stdio() {
    let dir = tempfile::tempdir().unwrap();
    let file = "orden.aseprite";
    let path = dir.path().join(file);
    let twin = dir.path().join("orden.design.md");
    let mut builder = SpriteBuilder::new(4, 4, ColorMode::Rgba);
    let layer = builder.add_layer(LayerSpec::image("Arte"));
    builder.add_tag("clave", 1, 3, TagDirection::PingPong);
    builder.add_slice("Pivote", 1, 0, 0, 2, 2, Some((1, 1)));
    let a = builder.add_frame(110);
    let b = builder.add_frame(70);
    let c = builder.add_frame(40);
    builder.add_frame(125);
    builder.add_compressed_cel(a, layer, 0, 0, 1, 1, 255, 0, &[250, 20, 10, 255]);
    builder.add_linked_cel(b, layer, 1, 0, 170, a as u16);
    builder.add_compressed_cel(c, layer, 2, 0, 1, 1, 255, 0, &[10, 200, 20, 255]);
    let original = builder.build();
    std::fs::write(&path, &original).unwrap();
    session(dir.path(), |call| {
        data(call(
            "update_design",
            json!({
                "filename":file, "changes":{"structure":{"frame":1,"bones":[
                    {"name":"raiz","pivot":[0,0],"end":[1,0],"layer":"Arte"}
                ]}}
            }),
        ));
        let prior_twin = std::fs::read(&twin).unwrap();
        let rejected = call(
            "reorder_frames",
            json!({
                "filename":file, "start_frame":2, "target_frame":4
            }),
        );
        assert_eq!(rejected["isError"], true, "{rejected}");
        assert!(rejected.to_string().contains("dividiría"));
        assert_eq!(std::fs::read(&path).unwrap(), original);
        let report = data(call(
            "reorder_frames",
            json!({
                "filename":file, "start_frame":2, "end_frame":3, "target_frame":1
            }),
        ));
        let moved = std::fs::read(&path).unwrap();
        let moved_twin = std::fs::read(&twin).unwrap();
        let sprite = SpriteFile::from_bytes(&moved).unwrap();
        assert_eq!(
            sprite
                .frames
                .iter()
                .map(|f| f.duration_ms)
                .collect::<Vec<_>>(),
            [70, 40, 110, 125]
        );
        use aseprite_format::CelContent;
        assert!(matches!(
            sprite.frames[0].cels[0].content,
            CelContent::Image { .. }
        ));
        assert_eq!(sprite.frames[0].cels[0].opacity, 170);
        assert_eq!(
            sprite.frames[2].cels[0].content,
            CelContent::Linked { target_frame: 0 }
        );
        assert_eq!(sprite.slices[0].keys[0].frame, 1);
        assert_eq!(sprite.tags[0].direction, TagDirection::PingPong);
        let args = json!({"filename":file, "snapshot_id":report["snapshot_id"]});
        let count = data(call("list_snapshots", json!({"filename":file})))["snapshots"]
            .as_array()
            .unwrap()
            .len();
        let comparison = data(call("compare_snapshot", args.clone()));
        assert_eq!(comparison["frames"].as_array().unwrap().len(), 3);
        assert_eq!(comparison["frames"][0]["snapshot_duration_ms"], 110);
        assert_eq!(
            comparison["design_fields"]["structure"]["current"]["frame"],
            3
        );
        assert_eq!(std::fs::read(&path).unwrap(), moved);
        assert_eq!(std::fs::read(&twin).unwrap(), moved_twin);
        assert_eq!(
            data(call("list_snapshots", json!({"filename":file})))["snapshots"]
                .as_array()
                .unwrap()
                .len(),
            count
        );
        data(call("revert_snapshot", args));
        assert_eq!(std::fs::read(&path).unwrap(), original);
        assert_eq!(std::fs::read(&twin).unwrap(), prior_twin);
    });
}

#[test]
#[ignore = "Requiere ASEPRITE_PATH real"]
fn real_transfer_cels_between_sprites() {
    let dir = tempfile::tempdir().unwrap();
    let exe = std::env::var("ASEPRITE_PATH").unwrap();
    let mut origin = SpriteBuilder::new(8, 8, ColorMode::Rgba);
    origin.set_palette(vec![Rgba::new(20, 30, 40, 255)]);
    let layer = origin.add_layer(LayerSpec::image("Brillo"));
    let a = origin.add_frame(90);
    origin.add_frame(100);
    let c = origin.add_frame(110);
    origin.add_compressed_cel(a, layer, 1, 2, 1, 1, 190, 0, &[20, 30, 40, 255]);
    origin.add_linked_cel(c, layer, 3, 4, 130, a as u16);
    let origin = origin.build();
    let source = dir.path().join("origen.aseprite");
    std::fs::write(&source, &origin).unwrap();
    let mut destination = SpriteBuilder::new(8, 8, ColorMode::Rgba);
    destination.set_palette(vec![Rgba::new(35, 80, 95, 255)]);
    let layer = destination.add_layer(LayerSpec::image("Destino"));
    let a = destination.add_frame(71);
    let b = destination.add_frame(72);
    destination.add_frame(73);
    destination.add_compressed_cel(a, layer, 0, 0, 1, 1, 255, 0, &[255, 255, 255, 255]);
    destination.add_compressed_cel(b, layer, 0, 0, 1, 1, 255, 0, &[40, 40, 40, 255]);
    let destination = destination.build();
    let output = dir.path().join("destino.aseprite");
    std::fs::write(&output, &destination).unwrap();
    session_with(dir.path(), &exe, |call| {
        let mut args = json!({
            "filename":"destino.aseprite", "source_filename":"origen.aseprite",
            "source_layer":"Brillo", "target_layer":"Destino", "start_frame":1,
            "end_frame":3, "target_frame":1,
        });
        assert_eq!(call("transfer_cels", args.clone())["isError"], true);
        assert_eq!(std::fs::read(&output).unwrap(), destination);
        args["overwrite"] = json!(true);
        data(call("transfer_cels", args));
        assert_eq!(std::fs::read(&source).unwrap(), origin);
        assert!(!dir.path().join("origen.design.md").exists());
        let sprite = SpriteFile::from_bytes(&std::fs::read(&output).unwrap()).unwrap();
        let cels = sprite.frames.iter().map(|f| &f.cels[0]).collect::<Vec<_>>();
        assert_eq!((cels[0].x, cels[0].y, cels[0].opacity), (1, 2, 190));
        assert_eq!((cels[2].x, cels[2].y, cels[2].opacity), (3, 4, 130));
        assert_eq!(cels[0].content, cels[2].content);
        assert_eq!(
            sprite.frames[1].cels,
            SpriteFile::from_bytes(&destination).unwrap().frames[1].cels
        );
    });
}

#[test]
#[ignore = "Requiere ASEPRITE_PATH real"]
fn real_reorder_reopens_link_and_tag_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let exe = std::env::var("ASEPRITE_PATH").unwrap();
    let file = "vinculos.aseprite";
    session_with(dir.path(), &exe, |call| {
        data(call(
            "create_canvas",
            json!({"filename":file, "width":4, "height":4}),
        ));
        data(call(
            "run_lua_script",
            json!({"filename":file, "script":r#"
            local layer = spr.layers[1]
            layer.isContinuous = true
            local image = Image(1, 1, spr.colorMode)
            image:drawPixel(0, 0, app.pixelColor.rgba(240, 20, 30, 255))
            local cel = spr:newCel(layer, 1, image, Point(1, 1))
            cel.data = "imagen compartida"
            spr:newFrame()
            spr:newFrame()
            local first = spr:newTag(1, 1)
            first.name, first.data = "primera", "texto de la primera"
            local last = spr:newTag(3, 3)
            last.name, last.data = "ultima", "texto de la ultima"
        "#}),
        ));
        let before = std::fs::read(dir.path().join(file)).unwrap();
        let original = SpriteFile::from_bytes(&before).unwrap();
        assert!(matches!(
            original.frames[2].cels[0].content,
            aseprite_format::CelContent::Linked { .. }
        ));
        data(call(
            "reorder_frames",
            json!({"filename":file, "start_frame":3, "target_frame":1}),
        ));
        data(call(
            "run_lua_script",
            json!({"filename":file, "script":r#"
            local layer = spr.layers[1]
            local first, moved = layer:cel(1), layer:cel(2)
            assert(first.image.id == moved.image.id)
            assert(moved.data == "imagen compartida")
            assert(spr.tags[1].name == "ultima" and spr.tags[1].data == "texto de la ultima")
            assert(spr.tags[2].name == "primera" and spr.tags[2].data == "texto de la primera")
        "#}),
        ));
    });
}

#[test]
#[ignore = "Requiere ASEPRITE_PATH real"]
fn real_phase5_cycle() {
    let dir = tempfile::tempdir().unwrap();
    let exe = std::env::var("ASEPRITE_PATH").unwrap();
    let file = "ciclo.aseprite";
    let source = dir.path().join(file);
    let twin = dir.path().join("ciclo.design.md");
    let mut original = (Vec::new(), Vec::new());
    let mut snapshot = Value::Null;
    session_with(dir.path(), &exe, |call| {
        data(call(
            "create_canvas",
            json!({"filename":file,"width":16,"height":16}),
        ));
        data(call(
            "add_frames",
            json!({"filename":file,"count":7,"duration_ms":100}),
        ));
        for layer in ["Base", "Brazo", "Luz", "Guía", "Destello"] {
            data(call(
                "add_layer",
                json!({"filename":file,"layer_name":layer}),
            ));
        }
        for (layer, x, y, color) in [
            ("Base", 6, 8, "#804020"),
            ("Brazo", 6, 6, "#AABBCC"),
            ("Luz", 8, 6, "#FFFF00"),
            ("Guía", 0, 0, "#FF00FF"),
            ("Destello", 2, 2, "#00FFFF"),
        ] {
            data(call(
                "draw_pixels",
                json!({"filename":file,"layer":layer,"frame":1,"create_if_missing":true,"pixels":[{"x":x,"y":y,"color":color}]}),
            ));
        }
        data(call(
            "update_design",
            json!({"filename":file,"changes":{"structure":{"frame":1,"guide":"Guía","support":"base","bones":[
                {"name":"base","pivot":[6,8],"end":[6,7],"layer":"Base"},
                {"name":"brazo","parent":"base","pivot":[6,8],"end":[6,6],"layer":"Brazo"},
                {"name":"luz","parent":"brazo","pivot":[6,6],"end":[8,6],"layer":"Luz"}
            ]}}}),
        ));
        original = (
            std::fs::read(&source).unwrap(),
            std::fs::read(&twin).unwrap(),
        );
        let time = data(call(
            "set_frame_duration",
            json!({"filename":file,"start_frame":1,"end_frame":8,"duration_ms":100}),
        ));
        snapshot = time["snapshot_id"].clone();
        assert_eq!(time["changed_pixels"], 0);
        data(call(
            "set_frame_duration",
            json!({"filename":file,"start_frame":2,"duration_ms":110}),
        ));
        let time = data(call(
            "set_frame_duration",
            json!({"filename":file,"start_frame":2,"duration_ms":100}),
        ));
        assert_eq!(time["changed_pixels"], 0);
        assert_eq!(time["structure_changed"], true);
        for (frame, angle) in [(2, 20), (3, 40), (4, 60), (5, 90), (6, 60), (7, 0), (8, 20)] {
            data(call(
                "place_cel",
                json!({"filename":file,"frame":frame,"bone_rotations":{"brazo":angle}}),
            ));
        }
        data(call(
            "copy_frames",
            json!({"filename":file,"source_frame":1,"target_frame":5,"layers":["Destello"]}),
        ));
        data(call(
            "place_cel",
            json!({"filename":file,"frame":5,"layer":"Destello","x":10,"y":2}),
        ));
        data(call(
            "tween_cels",
            json!({"filename":file,"layer":"Destello","start_frame":1,"end_frame":5,"kind":"position","easing":"linear","create":true}),
        ));
        data(call(
            "set_tag",
            json!({"filename":file,"name":"ciclo","from_frame":1,"to_frame":8,"direction":"forward"}),
        ));
        let info = data(call("get_sprite_info", json!({"filename":file})));
        assert_eq!(info["durations_ms"], json!(vec![100; 8]));
        data(call(
            "audit_animation",
            json!({"filename":file,"start_frame":1,"end_frame":8,"report_cels":true}),
        ));
        data(call(
            "compare_frames",
            json!({"filename":file,"frame_a":8,"frame_b":1}),
        ));
        let sprite = SpriteFile::from_path(&source).unwrap();
        assert_eq!(
            sprite.read_raw_layer_cel(1, "Base").unwrap(),
            sprite.read_raw_layer_cel(5, "Base").unwrap()
        );
        assert_ne!(
            sprite.read_raw_layer_cel(1, "Luz").unwrap(),
            sprite.read_raw_layer_cel(5, "Luz").unwrap()
        );
        assert_eq!(
            sprite.read_raw_layer_cel(1, "Luz").unwrap(),
            sprite.read_raw_layer_cel(7, "Luz").unwrap()
        );
        let pair = (
            std::fs::read(&source).unwrap(),
            std::fs::read(&twin).unwrap(),
        );
        data(call(
            "export_sprite",
            json!({"filename":file,"output":"ciclo.gif","tag":"ciclo"}),
        ));
        data(call(
            "export_sprite",
            json!({"filename":file,"output":"ciclo.png","frame":1}),
        ));
        data(call(
            "export_sheet",
            json!({"filename":file,"output":"hoja.png","data":"hoja.json","tag":"ciclo"}),
        ));
        let png = image::open(dir.path().join("ciclo.png"))
            .unwrap()
            .into_rgba8();
        assert_eq!(png.get_pixel(0, 0).0, [0, 0, 0, 0]);
        assert_eq!(sprite.render_frame(1, None).unwrap().pixels[0].a, 255);
        use image::AnimationDecoder;
        let gif = image::codecs::gif::GifDecoder::new(std::io::BufReader::new(
            std::fs::File::open(dir.path().join("ciclo.gif")).unwrap(),
        ))
        .unwrap();
        let frames = gif.into_frames().collect_frames().unwrap();
        assert_eq!(frames.len(), 8);
        assert!(
            frames
                .iter()
                .all(|f| f.delay().numer_denom_ms() == (100, 1))
        );
        assert_eq!(std::fs::read(&source).unwrap(), pair.0);
        assert_eq!(std::fs::read(&twin).unwrap(), pair.1);
    });
    session_with(dir.path(), &exe, |call| {
        data(call(
            "revert_snapshot",
            json!({"filename":file,"snapshot_id":snapshot}),
        ));
    });
    assert_eq!(std::fs::read(source).unwrap(), original.0);
    assert_eq!(std::fs::read(twin).unwrap(), original.1);
}

#[test]
#[ignore = "Requiere ASEPRITE_PATH real"]
fn real_phase5_without_bones() {
    let dir = tempfile::tempdir().unwrap();
    let exe = std::env::var("ASEPRITE_PATH").unwrap();
    let file = "destello.aseprite";
    image::RgbaImage::from_pixel(1, 1, image::Rgba([255, 255, 0, 255]))
        .save(dir.path().join("luz.png"))
        .unwrap();
    session_with(dir.path(), &exe, |call| {
        data(call(
            "create_canvas",
            json!({"filename":file,"width":16,"height":16}),
        ));
        data(call(
            "add_frames",
            json!({"filename":file,"count":2,"duration_ms":70}),
        ));
        data(call(
            "add_layer",
            json!({"filename":file,"layer_name":"Luz"}),
        ));
        for (frame, x) in [(1, 2), (3, 10)] {
            data(call(
                "import_layer",
                json!({"filename":file,"layer":"Luz","frame":frame,"image":"luz.png","x":x,"y":2}),
            ));
        }
        data(call(
            "tween_cels",
            json!({"filename":file,"layer":"Luz","start_frame":1,"end_frame":3,"kind":"position","easing":"linear","create":true}),
        ));
        let sprite = SpriteFile::from_path(dir.path().join(file)).unwrap();
        assert_eq!(
            sprite.read_raw_layer_cel(2, "Luz").unwrap().pixels[2 * 16 + 6],
            Rgba::new(255, 255, 0, 255)
        );
        assert!(data(call("read_design", json!({"filename":file})))["structure"].is_null());
    });
}

#[test]
#[ignore = "Requiere ASEPRITE_PATH real"]
fn real_phase5_maps_import() {
    let dir = tempfile::tempdir().unwrap();
    let exe = std::env::var("ASEPRITE_PATH").unwrap();
    let file = "mosaico.aseprite";
    let source = dir.path().join(file);
    let twin = dir.path().join("mosaico.design.md");
    image::RgbaImage::from_pixel(2, 2, image::Rgba([1, 2, 3, 255]))
        .save(dir.path().join("muestra.png"))
        .unwrap();
    let mut encoder = image::codecs::gif::GifEncoder::new(
        std::fs::File::create(dir.path().join("muestra.gif")).unwrap(),
    );
    for (r, ms) in [(64, 120), (128, 180)] {
        encoder
            .encode_frame(image::Frame::from_parts(
                image::RgbaImage::from_pixel(2, 2, image::Rgba([r, 0, 0, 255])),
                0,
                0,
                image::Delay::from_numer_denom_ms(ms, 1),
            ))
            .unwrap();
    }
    drop(encoder);
    session_with(dir.path(), &exe, |call| {
        data(call(
            "create_canvas",
            json!({"filename":file,"width":16,"height":16}),
        ));
        data(call(
            "create_tilemap",
            json!({"filename":file,"layer":"Mapa","tile_width":4,"tile_height":4}),
        ));
        data(call(
            "edit_tiles",
            json!({"filename":file,"layer":"Mapa","kind":"paint","tile_index":1,"pixels":[{"x":0,"y":0,"color":"#CE8022"}]}),
        ));
        data(call(
            "edit_tiles",
            json!({"filename":file,"layer":"Mapa","kind":"place","frame":1,"tiles":[{"col":1,"row":2,"tile_index":1}]}),
        ));
        let map = data(call(
            "get_tilemap",
            json!({"filename":file,"layer":"Mapa","frame":1,"col":1,"row":2}),
        ));
        assert_eq!(map["indice"], 1);
        assert_eq!(
            SpriteFile::from_path(&source)
                .unwrap()
                .render_frame(1, None)
                .unwrap()
                .get(4, 8),
            Rgba::new(206, 128, 34, 255)
        );
        data(call(
            "set_slice",
            json!({"filename":file,"name":"Origen","x":4,"y":8,"width":4,"height":4,"pivot_x":2,"pivot_y":1}),
        ));
        let slices = data(call("list_slices", json!({"filename":file})));
        assert_eq!(slices["slices"][0]["pivote"], json!({"x":2,"y":1}));
        let before = (
            std::fs::read(&source).unwrap(),
            std::fs::read(&twin).unwrap(),
        );
        let import = data(call(
            "import_layer",
            json!({"filename":file,"image":"muestra.png","layer":"Imagen","x":2,"y":3}),
        ));
        let args = json!({"filename":file,"image":"muestra.gif","layer":"Efecto","frame":2});
        assert_eq!(call("import_layer", args)["isError"], true);
        data(call(
            "import_layer",
            json!({"filename":file,"image":"muestra.gif","layer":"Efecto","frame":2,"extend_frames":true}),
        ));
        let result = SpriteFile::from_path(&source).unwrap();
        assert_eq!(result.frames[1].duration_ms, 120);
        assert_eq!(result.frames[2].duration_ms, 180);
        assert_eq!(
            result.read_raw_layer_cel(1, "Imagen").unwrap().pixels[3 * 16 + 2],
            Rgba::new(1, 2, 3, 255)
        );
        data(call(
            "revert_snapshot",
            json!({"filename":file,"snapshot_id":import["snapshot_id"]}),
        ));
        assert_eq!(std::fs::read(&source).unwrap(), before.0);
        assert_eq!(std::fs::read(&twin).unwrap(), before.1);
    });
}

#[test]
fn stdio_exporta_derivados_y_guarda_la_vista() {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    use image::{AnimationDecoder, codecs::gif::GifDecoder};
    use std::{fs, io::BufReader};

    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let source = "obra.aseprite";
    let twin = "obra.design.md";
    let design = "## Estructura\n- fotograma de referencia: 1\n- guía: Guía\n\n| Hueso | Padre | Pivote | Extremo | Capa |\n| --- | --- | --- | --- | --- |\n| raíz | — | (0, 0) | (1, 0) | Arte |\n";
    let mut builder = SpriteBuilder::new(2, 1, ColorMode::Rgba);
    let art = builder.add_layer(LayerSpec::image("Arte"));
    builder.add_layer(LayerSpec::group("Guía"));
    let guide = builder.add_layer(LayerSpec::image("Trazo").with_child_level(1));
    builder.add_tag("ida", 1, 3, TagDirection::PingPongReverse);
    let colors = [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]];
    for (color, time) in colors.iter().zip([33, 57, 71]) {
        let frame = builder.add_frame(time);
        builder.add_compressed_cel(frame, art, 0, 0, 1, 1, 255, 0, color);
        builder.add_compressed_cel(frame, guide, 1, 0, 1, 1, 255, 0, &[255, 255, 0, 255]);
    }
    let original = builder.build();
    fs::write(dir.join(source), &original).unwrap();
    fs::write(dir.join(twin), design).unwrap();
    fs::create_dir(dir.join("capas")).unwrap();

    session(dir, |call| {
        let pngs = data(call(
            "export_sprite",
            json!({"filename":source,"output":"fotograma","tag":"ida","scale":2}),
        ));
        assert_eq!(
            pngs["archivos"],
            json!(["fotograma-1.png", "fotograma-2.png", "fotograma-3.png"])
        );
        let png = image::open(dir.join("fotograma-1.png")).unwrap().to_rgba8();
        assert_eq!(png.dimensions(), (4, 2));
        assert_eq!(png.get_pixel(1, 1).0, colors[0]);
        assert_eq!(png.get_pixel(2, 1).0[3], 0);

        data(call(
            "export_sprite",
            json!({"filename":source,"output":"ciclo.gif","kind":"gif","tag":"ida","frame":1}),
        ));
        let file = fs::File::open(dir.join("ciclo.gif")).unwrap();
        let frames = GifDecoder::new(BufReader::new(file))
            .unwrap()
            .into_frames()
            .collect_frames()
            .unwrap();
        assert_eq!(frames.len(), 4);
        for (frame, (color, time)) in frames.iter().zip([(2, 70), (1, 60), (0, 30), (1, 60)]) {
            assert_eq!(frame.buffer().get_pixel(0, 0).0, colors[color]);
            assert_eq!(frame.buffer().get_pixel(1, 0).0[3], 0);
            assert_eq!(frame.delay().numer_denom_ms(), (time, 1));
        }

        data(call(
            "export_sheet",
            json!({"filename":source,"output":"hoja.png","data":"hoja.json","layout":"columns","columns":2,"padding":1}),
        ));
        let sheet = image::open(dir.join("hoja.png")).unwrap().to_rgba8();
        let positions: Value =
            serde_json::from_slice(&fs::read(dir.join("hoja.json")).unwrap()).unwrap();
        assert_eq!(sheet.dimensions(), (5, 3));
        assert_eq!(sheet.get_pixel(0, 2).0, colors[1]);
        assert_eq!(positions["frames"][1]["y"], 2);
        assert_eq!(positions["frames"][1]["duracion_ms"], 57);

        let layers = data(call(
            "export_sheet",
            json!({"filename":source,"output":"capas","layout":"layers","include_hidden":true}),
        ));
        assert_eq!(
            layers["archivos"],
            json!([dir
                .join("capas")
                .join("Arte.png")
                .strip_prefix(dir)
                .unwrap()])
        );
        assert!(dir.join("capas/Arte.png").is_file());
        assert!(!dir.join("capas/Trazo.png").exists());

        let options =
            json!({"filename":source,"output_filename":"vista.png","frames":"1","scale":1});
        let view = call("view_sprite", options.clone());
        assert_ne!(view["isError"], true, "{view}");
        let image_bytes = STANDARD
            .decode(view["content"][1]["data"].as_str().unwrap())
            .unwrap();
        assert_eq!(fs::read(dir.join("vista.png")).unwrap(), image_bytes);
        let publication: Value =
            serde_json::from_str(view["content"][2]["text"].as_str().unwrap()).unwrap();
        assert!(publication["snapshot_id"].is_string());
        assert_eq!(call("view_sprite", options)["isError"], true);
    });
    assert_eq!(fs::read(dir.join(source)).unwrap(), original);
    assert_eq!(fs::read_to_string(dir.join(twin)).unwrap(), design);
}

#[test]
fn stdio_without_aseprite() {
    let path = fixture();
    session(path.parent().unwrap(), |call| {
        assert_eq!(
            call("get_sprite_info", json!({"filename":"../fuera.aseprite"}))["isError"],
            true
        );
        let info = data(call(
            "get_sprite_info",
            json!({"filename":path.file_name().unwrap().to_str().unwrap()}),
        ));
        assert_eq!(info["durations_ms"], json!([110, 90]));
    });
    let help = std::process::Command::new(env!("CARGO_BIN_EXE_aseprite-mcp"))
        .arg("--help")
        .output()
        .unwrap();
    assert!(help.status.success() && help.stdout.is_empty());
    assert!(String::from_utf8(help.stderr).unwrap().contains("stdio"));
    check_and_remove(&path);
}

#[test]
fn design_survives_process_restart() {
    let tmp = tempfile::tempdir().unwrap();
    let filename = "objeto.v2.aseprite";
    let twin = tmp.path().join("objeto.v2.design.md");
    let sprite = tmp.path().join(filename);
    let bytes = build_fixture_sprite();
    std::fs::write(&sprite, &bytes).unwrap();
    let mut id = Value::Null;
    session(tmp.path(), |call| {
        assert_eq!(
            data(call("read_design", json!({"filename":filename})))["exists"],
            false
        );
        assert!(!twin.exists());
        assert_eq!(std::fs::read_dir(tmp.path()).unwrap().count(), 1);
        let update = data(call(
            "update_design",
            json!({"filename":filename,"changes":{"style":{"contorno":false},"decision":"Conservar el grano"}}),
        ));
        id = update["snapshot_id"].clone();
        assert!(id.is_string());
    });
    let original = std::fs::read(&twin).unwrap();
    let mut reverse = Value::Null;
    session(tmp.path(), |call| {
        let info = data(call(
            "read_design",
            json!({"filename":filename,"request":{"style":{"contorno":0}}}),
        ));
        assert_eq!(
            info["effective"]["style.contorno"],
            json!({"value":0,"source":"request"})
        );
        assert_eq!(std::fs::read(&twin).unwrap(), original);
        let steps = data(call("list_snapshots", json!({"filename":filename})));
        assert_eq!(steps["snapshots"][0]["id"], id);
        let args = json!({"filename":filename,"snapshot_id":id});
        assert_eq!(call("revert_snapshot", args.clone())["isError"], true);
        assert_eq!(std::fs::read(&twin).unwrap(), original);
        let restored = data(call(
            "revert_snapshot",
            json!({"filename":filename,"snapshot_id":id,"confirm_removal":true}),
        ));
        assert_eq!(restored["restored_id"], id);
        reverse = restored["snapshot_id"].clone();
        assert!(!twin.exists());
    });
    session(tmp.path(), |call| {
        data(call(
            "revert_snapshot",
            json!({"filename":filename,"snapshot_id":reverse}),
        ));
        assert_eq!(std::fs::read(&twin).unwrap(), original);
        std::fs::write(&twin, "edición externa").unwrap();
        let conflict = call(
            "revert_snapshot",
            json!({"filename":filename,"snapshot_id":id,"confirm_removal":true}),
        );
        assert_eq!(conflict["isError"], true);
        assert_eq!(std::fs::read_to_string(&twin).unwrap(), "edición externa");
    });
    assert_eq!(std::fs::read(sprite).unwrap(), bytes);
}

#[test]
fn two_mcp_writers() {
    let tmp = tempfile::tempdir().unwrap();
    let directory = tmp.path();
    let barrier = std::sync::Barrier::new(2);
    std::thread::scope(|scope| {
        for name in ["uno", "dos"] {
            let start = &barrier;
            scope.spawn(move||session(directory,|call|{
                start.wait();
                data(call("update_design",json!({"filename":"par.design.md","changes":{"decision":name,"style":{(name):true}}})));
            }));
        }
    });
    session(directory, |call| {
        let report = data(call("read_design", json!({"filename":"par.design.md"})));
        assert_eq!(report["fields"]["style"], json!({"uno":true,"dos":true}));
        let steps = data(call("list_snapshots", json!({"filename":"par.design.md"})));
        assert_eq!(steps["snapshots"].as_array().unwrap().len(), 2);
        assert_eq!(steps["external_changes"], false);
    });
}

#[test]
fn unavailable_writer() {
    let dir = tempfile::tempdir().unwrap();
    session(dir.path(), |call| {
        let result = call(
            "create_canvas",
            json!({"filename":"a.ase","width":2,"height":4}),
        );
        assert_eq!(result["isError"], true);
        assert!(
            result["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("ASEPRITE_PATH")
        );
        assert!(!dir.path().join("a.ase").exists());
        assert!(!dir.path().join("a.design.md").exists());
    })
}

#[test]
#[ignore = "Requiere ASEPRITE_PATH real"]
fn real_canvas() {
    let dir = tempfile::tempdir().unwrap();
    let exe = std::env::var("ASEPRITE_PATH").unwrap();
    let file = "obra ñ.ase";
    let md = dir.path().join("obra ñ.design.md");
    let manual = "## Notas\r\n<!-- manual -->\r\n";
    std::fs::write(&md, manual).unwrap();
    let mut id = Value::Null;
    session_with(dir.path(), &exe, |call| {
        let args = json!({"filename":file,"width":48,"height":64});
        id = data(call("create_canvas", args.clone()))["snapshot_id"].clone();
        let text = std::fs::read_to_string(&md).unwrap();
        assert!(
            text.contains(manual) && text.contains("48 × 64") && text.contains("create_canvas")
        );
        assert_eq!(call("create_canvas", args)["isError"], true);
        data(call(
            "copy_sprite",
            json!({"filename":file,"output_filename":"copia.aseprite"}),
        ));
        assert_eq!(
            std::fs::read(dir.path().join(file)).unwrap(),
            std::fs::read(dir.path().join("copia.aseprite")).unwrap()
        );
    });
    session_with(dir.path(), &exe, |call| {
        data(call(
            "revert_snapshot",
            json!({"filename":file,"snapshot_id":id,"confirm_removal":true}),
        ));
        assert_eq!(std::fs::read_to_string(&md).unwrap(), manual);
        assert!(!dir.path().join(file).exists());
    });
}

#[test]
#[ignore = "Requiere ASEPRITE_PATH real"]
fn real_layers() {
    let dir = tempfile::tempdir().unwrap();
    let exe = std::env::var("ASEPRITE_PATH").unwrap();
    session_with(dir.path(), &exe, |call| {
        let mut edit = |name: &str, mut args: Value| {
            args["filename"] = json!("a.aseprite");
            let result = call(name, args);
            assert_ne!(result["isError"], true, "{name} {result}");
            data(result)
        };
        edit("create_canvas", json!({"width":48,"height":64}));
        edit("add_group", json!({"group_name":"Guías"}));
        edit(
            "add_group",
            json!({"group_name":"Ejes","parent_group":"Guías"}),
        );
        edit(
            "add_layer",
            json!({"layer_name":"Brazo","group":"Guías/Ejes"}),
        );
        edit(
            "duplicate_layer",
            json!({"layer":"Guías/Ejes/Brazo","new_name":"Copia"}),
        );
        edit("reorder_layer", json!({"layer":"Copia","position":1}));
        edit("rename_layer", json!({"layer":"Copia","new_name":"Aux"}));
        edit("set_layer_props", json!({"layer":"Guías","visible":false}));
        let info = edit("get_sprite_info", json!({}));
        assert_eq!(info["layers"][1]["visible"], false);
        assert_eq!(info["layers"][3]["path"], "Guías/Ejes/Aux");
        edit("set_layer_props", json!({"layer":"Guías","visible":true}));
        edit("delete_layer", json!({"layer":"Aux"}));
        edit("add_layer", json!({"layer_name":"Brazo","group":"Guías"}));
        assert_eq!(
            call(
                "rename_layer",
                json!({"filename":"a.aseprite","layer":"Brazo","new_name":"ambigua"})
            )["isError"],
            true
        );
    });
}

#[test]
#[ignore = "Requiere ASEPRITE_PATH real"]
fn real_draw() {
    let dir = tempfile::tempdir().unwrap();
    let exe = std::env::var("ASEPRITE_PATH").unwrap();
    session_with(dir.path(), &exe, |call| {
        let mut edit = |name: &str, mut args: Value| {
            args["filename"] = json!("a.aseprite");
            let result = call(name, args);
            assert_ne!(result["isError"], true, "{name} {result}");
            data(result)
        };
        edit("create_canvas", json!({"width":48,"height":64}));
        let file = dir.path().join("a.aseprite");
        let view = || {
            aseprite_format::SpriteFile::from_path(&file)
                .unwrap()
                .render_frame(1, None)
                .unwrap()
        };
        let palette = edit("get_palette", json!({}));
        let r = edit(
            "draw_pixels",
            json!({"pixels":[{"x":2,"y":2,"color":"#f00"}]}),
        );
        assert_eq!(r["changed_pixels"], 1);
        assert_eq!(view().get(2, 2).r, 255);
        edit(
            "draw_rows",
            json!({"rows":["aa","a."],"legend":{"a":"#f0f"},"x":2,"y":4}),
        );
        edit(
            "draw_rect",
            json!({"x":8,"y":2,"width":8,"height":8,"color":"#abc","fill":false}),
        );
        assert_eq!(edit("get_palette", json!({})), palette);
        let fill = edit("fill_area", json!({"x":9,"y":3,"color":"#123"}));
        assert_eq!(fill["changed_pixels"], 36);
        edit(
            "draw_ellipse",
            json!({"center_x":20,"center_y":20,"radius_x":4,"radius_y":7,"fill":true,"color":"#123456"}),
        );
        edit(
            "draw_polygon",
            json!({"points":[{"x":3,"y":10},{"x":7,"y":15},{"x":1,"y":15}],"color":"#abc","fill":true}),
        );
        edit(
            "draw_gradient",
            json!({"x":1,"y":30,"width":25,"height":3,"color_start":"#fff","color_end":"#000","horizontal":true}),
        );
        assert_eq!(view().get(13, 31).r, 128);
        edit(
            "draw_iso_box",
            json!({"x":20,"y":42,"z":0,"w":4,"d":4,"h":4,"top":"#fff","left":"#aaa","right":"#777"}),
        );
        edit(
            "draw_text",
            json!({"x":1,"y":53,"text":"ABC","color":"#abcdef","scale":1}),
        );
        let art = view();
        edit("add_group", json!({"group_name":"Guías"}));
        edit("add_layer", json!({"layer_name":"Cola","group":"Guías"}));
        edit(
            "draw_path",
            json!({"layer":"Guías/Cola","points":[{"x":3,"y":2},{"x":3,"y":5},{"x":8,"y":6}],"color":"#0FF","thickness":1}),
        );
        assert!(view() != art);
        edit(
            "draw_line",
            json!({"layer":"Cola","x1":3,"y1":2,"x2":9,"y2":3,"color":"#0FF","thickness":1}),
        );
        edit("set_layer_props", json!({"layer":"Guías","visible":false}));
        assert!(view() == art);
        edit(
            "update_design",
            json!({"changes":{"structure":{"guide":"Guías/Cola","frame":1,"bones":[{"name":"base","pivot":[3,2],"end":[3,5]},{"name":"punta","parent":"base","pivot":[3,5],"end":[8,6]}]}}}),
        );
        assert_eq!(
            call(
                "delete_layer",
                json!({"filename":"a.aseprite","layer":"Cola"})
            )["isError"],
            true
        );
        assert!(view() == art);
    });
}

#[test]
#[ignore = "Requiere ASEPRITE_PATH real"]
fn real_transform() {
    let dir = tempfile::tempdir().unwrap();
    let exe = std::env::var("ASEPRITE_PATH").unwrap();
    session_with(dir.path(), &exe, |call| {
        let mut edit = |name: &str, mut args: Value| {
            args["filename"] = json!("a.aseprite");
            let result = call(name, args);
            assert_ne!(result["isError"], true, "{name} {result}");
            data(result)
        };
        edit("create_canvas", json!({"width":48,"height":64}));
        let view = || {
            aseprite_format::SpriteFile::from_path(dir.path().join("a.aseprite"))
                .unwrap()
                .render_frame(1, None)
                .unwrap()
        };
        edit(
            "draw_pixels",
            json!({"pixels":[{"x":2,"y":2,"color":"#f00"},{"x":12,"y":12,"color":"#0f0"}]}),
        );
        edit(
            "copy_region",
            json!({"x":2,"y":2,"width":2,"height":2,"dest_x":3,"dest_y":2}),
        );
        edit(
            "move_region",
            json!({"x":2,"y":2,"width":2,"height":2,"dest_x":3,"dest_y":2}),
        );
        assert_eq!(view().get(2, 2).a, 0);
        assert_eq!(view().get(4, 2).r, 255);
        edit("flip", json!({"direction":"vertical","region":"3,2,2,2"}));
        assert_eq!(view().get(4, 3).r, 255);
        edit("rotate", json!({"angle":90,"region":"3,2,2,2"}));
        assert_eq!(view().get(3, 2).r, 255);
        edit("erase_region", json!({"x":3,"y":2,"width":1,"height":2}));
        assert_eq!(view().get(3, 2).a, 0);
        assert_eq!(view().get(12, 12).g, 255);
        edit("crop_canvas", json!({"x":10,"y":10,"width":8,"height":8}));
        assert_eq!(view().get(2, 2).g, 255);
        edit("resize_canvas", json!({"width":16,"height":16}));
        assert_eq!(view().get(4, 4).g, 255);
        let before = view();
        assert_eq!(
            call(
                "erase_region",
                json!({"filename":"a.aseprite","x":12,"y":12,"width":6,"height":6})
            )["isError"],
            true
        );
        assert!(view() == before);
    });
}

#[test]
#[ignore = "Requiere ASEPRITE_PATH real"]
fn real_filters() {
    let dir = tempfile::tempdir().unwrap();
    let exe = std::env::var("ASEPRITE_PATH").unwrap();
    session_with(dir.path(), &exe, |call| {
        let mut edit = |name: &str, mut args: Value| {
            args["filename"] = json!("a.aseprite");
            let result = call(name, args);
            assert_ne!(result["isError"], true, "{name} {result}");
            data(result)
        };
        edit("create_canvas", json!({"width":48,"height":64}));
        let view = || {
            aseprite_format::SpriteFile::from_path(dir.path().join("a.aseprite"))
                .unwrap()
                .render_frame(1, None)
                .unwrap()
        };
        edit(
            "draw_rect",
            json!({"x":2,"y":2,"width":4,"height":4,"color":"#f00","fill":true}),
        );
        edit("set_palette", json!({"colors":["#000","#f00","#fff"]}));
        edit(
            "replace_color",
            json!({"from_color":"#f00","to_color":"#0F0","region":"3,3,1,1"}),
        );
        assert_eq!(view().get(3, 3).g, 255);
        assert_eq!(view().get(3, 2).g, 0);
        edit("adjust_color", json!({"kind":"invert","region":"3,3,1,1"}));
        assert_eq!(view().get(3, 3).b, 255);
        edit(
            "apply_convolution",
            json!({"matrix":"blur-3x3","region":"3,3,1,1"}),
        );
        assert_eq!(view().get(3, 3).b, 28);
        assert_eq!(view().get(3, 2).b, 0);
        edit(
            "quantize_palette",
            json!({"action":"snap","region":"3,3,1,1"}),
        );
        assert_eq!(view().get(3, 3).b, 0);
        edit(
            "outline",
            json!({"color":"#fff","diagonals":false,"region":"1,1,4,4"}),
        );
        assert_eq!(view().get(1, 2).a, 255);
        assert_eq!(view().get(1, 5).a, 0);
        edit(
            "dither",
            json!({"kind":"pattern","color_a":"#000","color_b":"#fff","density":0.5,"x":12,"y":12,"width":4,"height":4}),
        );
        assert_eq!(view().get(12, 12).r, 255);
        assert_eq!(view().get(13, 12).r, 0);
        edit(
            "quantize_palette",
            json!({"action":"extract","max_colors":8,"confirm_global":true}),
        );
        edit(
            "create_canvas",
            json!({"width":4,"height":4,"color_mode":"indexed","overwrite":true}),
        );
        edit(
            "set_palette",
            json!({"colors":["#000","#fff"],"confirm_global":true}),
        );
        edit(
            "draw_pixels",
            json!({"pixels":[{"x":0,"y":0,"color":"#fff"}]}),
        );
        assert_eq!(view().get(0, 0).r, 255);
        let before = view();
        assert_eq!(
            call(
                "set_palette",
                json!({"filename":"a.aseprite","colors":["#000","#0ff"]})
            )["isError"],
            true
        );
        assert!(view() == before);
    });
}

#[test]
#[ignore = "Requiere ASEPRITE_PATH real"]
fn real_control() {
    let dir = tempfile::tempdir().unwrap();
    let exe = std::env::var("ASEPRITE_PATH").unwrap();
    session_with(dir.path(), &exe, |call| {
        let mut edit = |name: &str, mut args: Value| {
            args["filename"] = json!("a.aseprite");
            let result = call(name, args);
            assert_ne!(result["isError"], true, "{name} {result}");
            data(result)
        };
        edit("create_canvas", json!({"width":48,"height":64}));
        let file = dir.path().join("a.aseprite");
        let pair = || {
            (
                std::fs::read(&file).unwrap(),
                std::fs::read(file.with_extension("design.md")).unwrap(),
            )
        };
        let initial = pair();
        let report = edit(
            "run_lua_script",
            json!({"script":"spr.frames[1].duration=0.21\nprint('duración')"}),
        );
        assert_eq!(report["changed_pixels"], 0);
        assert_eq!(report["structure_changed"], true);
        assert_eq!(edit("get_sprite_info", json!({}))["durations_ms"][0], 210);
        edit(
            "revert_snapshot",
            json!({"snapshot_id":report["snapshot_id"]}),
        );
        assert!(pair() == initial);
        for script in [
            "spr:saveAs(spr.filename)\nerror('fallo')",
            "print('ERROR:cancelar')",
            "print(string.rep('x',70000))",
            "this is not Lua",
            &"x".repeat(65537),
        ] {
            assert_eq!(
                call(
                    "run_lua_script",
                    json!({"filename":"a.aseprite","script":script})
                )["isError"],
                true
            );
            assert!(pair() == initial);
        }
        let result = call("list_snapshots", json!({"filename":"a.aseprite"}));
        assert_eq!(data(result)["snapshots"].as_array().unwrap().len(), 3);
    });
}

#[test]
fn protected_layers_and_links() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("ligado.ase");
    let mut b = SpriteBuilder::new(4, 4, ColorMode::Rgba);
    let l = b.add_layer(LayerSpec::image("Arte"));
    let mut locked = LayerSpec::image("Bloqueada");
    locked.flags = 1;
    b.add_layer(locked);
    let f = b.add_frame(100);
    b.add_compressed_cel(f, l, 0, 0, 1, 1, 255, 0, &[255; 4]);
    let f = b.add_frame(120);
    b.add_linked_cel(f, l, 0, 0, 255, 0);
    let bytes = b.build();
    std::fs::write(&path, &bytes).unwrap();
    session(tmp.path(), |call| {
        for (layer, frame, reason) in [
            ("Arte", 1, "vinculada"),
            ("Arte", 2, "vinculada"),
            ("Bloqueada", 1, "bloqueada"),
        ] {
            let result = call(
                "draw_pixels",
                json!({"filename":"ligado.ase","layer":layer,"frame":frame,"pixels":[{"x":0,"y":0,"color":"#000"}]}),
            );
            assert!(
                result["content"][0]["text"]
                    .as_str()
                    .unwrap()
                    .contains(reason),
                "{result}"
            );
        }
        assert_eq!(std::fs::read(path).unwrap(), bytes);
    });
}

#[test]
#[ignore = "Requiere ASEPRITE_PATH real"]
fn real_scope() {
    let dir = tempfile::tempdir().unwrap();
    let exe = std::env::var("ASEPRITE_PATH").unwrap();
    session_with(dir.path(), &exe, |call| {
        let mut edit = |name: &str, mut args: Value| {
            args["filename"] = json!("a.aseprite");
            let result = call(name, args);
            assert_ne!(result["isError"], true, "{name} {result}");
            data(result)
        };
        edit("create_canvas", json!({"width":48,"height":64}));
        let path = dir.path().join("a.aseprite");
        edit(
            "run_lua_script",
            json!({"script":"spr.layers[1].name='Arte'\nfor i=1,2 do spr:newEmptyFrame() end\nfor i=1,3 do local img=Image(spr.spec) img:drawPixel(3,4,app.pixelColor.rgba(1,2,3,255)) img:drawPixel(4,4,app.pixelColor.rgba(1,2,3,255)) spr:newCel(spr.layers[1],i,img) end"}),
        );
        let before = std::fs::read(&path).unwrap();
        let md = std::fs::read(path.with_extension("design.md")).unwrap();
        let r = edit(
            "replace_color",
            json!({"layer":"Arte","frame":1,"end_frame":2,"region":"3,4,1,1","from_color":"#010203","to_color":"#ff00ff"}),
        );
        assert_eq!(r["changed_pixels"], 2);
        let s = aseprite_format::SpriteFile::from_path(&path).unwrap();
        for frame in 1..=3 {
            let view = s.render_frame(frame, None).unwrap();
            assert_eq!(view.get(3, 4).r, if frame <= 2 { 255 } else { 1 });
            assert_eq!(view.get(4, 4).r, 1);
        }
        edit("revert_snapshot", json!({"snapshot_id":r["snapshot_id"]}));
        assert!(std::fs::read(&path).unwrap() == before);
        assert!(std::fs::read(path.with_extension("design.md")).unwrap() == md);
        edit("add_layer", json!({"layer_name":"Capa"}));
        edit(
            "draw_pixels",
            json!({"layer":"Capa","frame":2,"pixels":[{"x":1,"y":2,"color":"#FF0"}]}),
        );
        edit(
            "set_layer_props",
            json!({"layer":"Capa","opacity":200,"blend_mode":"normal"}),
        );
        let merged = edit("merge_layers", json!({"layer":"Capa","action":"down"}));
        assert_eq!(merged["changed_pixels"], 0);
        assert_eq!(
            edit("get_sprite_info", json!({}))["layers"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
    });
}

#[tokio::test]
async fn prompts_isolation_and_read_only_contracts() {
    let sprite_path = fixture();
    let sprite_str = sprite_path.to_string_lossy().to_string();
    let dir = sprite_path.parent().unwrap().to_path_buf();
    let entries_before: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();

    let (server_io, client_io) = tokio::io::duplex(64 * 1024);
    let server = AsepriteMcpServer::default();
    let server_task = tokio::spawn(async move {
        let running = server.serve(server_io).await.expect("iniciar servidor MCP");
        let _ = running.waiting().await;
    });
    let client = TestMcpClient
        .serve(client_io)
        .await
        .expect("conectar cliente MCP");

    let cases = [
        (
            "boceto",
            json!({"filename": &sprite_str, "request": "Baldosa de río continuo", "layer": "Agua", "region": "0,0,8,8"}),
            false,
        ),
        (
            "espinas",
            json!({"filename": "nuevo.aseprite", "request": "Lámpara articulada 48x64", "layer": "Guías/Ejes", "frame": "1"}),
            false,
        ),
        (
            "acabado",
            json!({"filename": &sprite_str, "request": "Ajustar solo uniones", "layer": "Actor/Cuerpo", "frames": "1-2", "region": "2,2,2,2"}),
            false,
        ),
        (
            "validar",
            json!({"filename": &sprite_str, "request": "Revisar reflejo en (6,6)", "layer": "Actor/Cuerpo", "frame": "1", "region": "0,0,8,8"}),
            true,
        ),
        (
            "poses",
            json!({"filename": &sprite_str, "request": "Claves en 1 y 5 de 100 ms", "frames": "1,5", "tag": "idle"}),
            false,
        ),
        (
            "transicion",
            json!({"filename": &sprite_str, "request": "Completar 2-4 con arco", "frames": "2-4", "layer": "Actor/Cuerpo", "tag": "idle"}),
            false,
        ),
        (
            "validar-animacion",
            json!({"filename": &sprite_str, "request": "Revisar ciclo y apoyo fijo", "frames": "1-2", "tag": "idle"}),
            true,
        ),
    ];

    for (name, full_args, is_read_only) in cases {
        // 1. Invocación sin argumentos (trabajo nuevo o consulta abierta)
        let bare = client
            .get_prompt(GetPromptRequestParams::new(name))
            .await
            .unwrap_or_else(|e| panic!("prompt {name} sin argumentos: {e}"));
        assert!(bare.description.as_deref().is_some_and(|d| !d.is_empty()));
        assert_eq!(bare.messages.len(), 1);
        assert_eq!(bare.messages[0].role, Role::User);
        let bare_text = &bare.messages[0].content.as_text().unwrap().text;
        assert!(
            bare_text.contains("No explicit arguments were supplied"),
            "{name}"
        );

        // 2. Invocación con valores nulos/vacíos y con argumentos completos
        let null_res = client
            .get_prompt(
                GetPromptRequestParams::new(name).with_arguments(
                    json!({"filename": null, "request": "   "})
                        .as_object()
                        .unwrap()
                        .clone(),
                ),
            )
            .await
            .unwrap_or_else(|e| panic!("prompt {name} con nulos: {e}"));
        assert!(
            null_res.messages[0]
                .content
                .as_text()
                .unwrap()
                .text
                .contains("No explicit arguments were supplied")
        );

        let full = client
            .get_prompt(
                GetPromptRequestParams::new(name)
                    .with_arguments(full_args.as_object().unwrap().clone()),
            )
            .await
            .unwrap_or_else(|e| panic!("prompt {name} completo: {e}"));
        let text = &full.messages[0].content.as_text().unwrap().text;
        assert!(text.starts_with(&format!("# `/{name}` ")));
        for (arg, value) in full_args.as_object().unwrap() {
            assert!(text.contains(&format!("- `{arg}`: {}", value.as_str().unwrap())));
        }

        // Precedencia artística, neutralidad y política de referencias (3 alcances + sin visión)
        assert!(
            text.contains(
                "the user's current request first, followed by the work's design sidecar"
            ) && text.contains("then its linked master"),
            "{name}"
        );
        assert!(
            text.contains("Description only")
                && text.contains("One-time application")
                && text.contains("Explicit persistence")
                && text.contains("only when the user requests it and this command permits editing")
                && text.contains("In an editing command, use `update_design` only if")
                && text.contains("the client cannot provide visual input"),
            "{name}"
        );
        assert!(
            text.contains("without invoking another prompt"),
            "debe prohibir encadenamiento en {name}"
        );

        if is_read_only {
            assert!(
                text.contains("never pass `output_filename`")
                    && text.contains("This command is strictly read-only")
                    && text
                        .contains("This also applies if asked to apply or save a reference trait"),
                "lectura estricta en {name}"
            );
        } else {
            assert!(
                text.contains("snapshot_id") && text.contains("revert_snapshot"),
                "trazabilidad de respaldo en {name}"
            );
        }

        if name == "poses" {
            for prompt in [bare_text, text] {
                let (reference, keys) = prompt.split_once("Build keyframes").unwrap();
                assert!(reference.contains("`/espinas`"));
                assert!(reference.contains("before drawing any pose"));
                assert!(reference.contains("`changes.structure`"));
                assert!(reference.contains("subjects without joints"));
                assert!(keys.contains("use its existing guide"));
                assert!(keys.contains("independent cel"));
                assert!(keys.contains("perspective"));
                assert!(keys.contains("guides hidden"));
            }
        }

        if name == "transicion" {
            assert!(text.contains("It edits only the frames strictly between them"));
            assert!(text.contains("These tools edit an inclusive range"));
        }

        // Rechazo de campos desconocidos en prompts/get
        let bad = client
            .get_prompt(
                GetPromptRequestParams::new(name)
                    .with_arguments(json!({"unknown_arg": "x"}).as_object().unwrap().clone()),
            )
            .await;
        assert!(bad.is_err(), "campo desconocido debe rechazarse en {name}");
    }

    // Invocar lecturas de validación sobre un sprite sin gemelo ni maestro (T16)
    for (tool, args) in [
        ("read_design", json!({"filename": &sprite_str})),
        (
            "get_sprite_info",
            json!({"filename": &sprite_str, "include_bounds": true}),
        ),
        ("lint_sprite", json!({"filename": &sprite_str, "frame": 1})),
        (
            "audit_animation",
            json!({"filename": &sprite_str, "report_cels": true}),
        ),
        (
            "compare_frames",
            json!({"filename": &sprite_str, "frame_a": 1, "frame_b": 2}),
        ),
        (
            "view_sprite",
            json!({"filename": &sprite_str, "frames": "1-2"}),
        ),
    ] {
        let res = client
            .call_tool(
                CallToolRequestParams::new(tool).with_arguments(args.as_object().unwrap().clone()),
            )
            .await
            .unwrap();
        assert_ne!(res.is_error, Some(true), "{tool}");
    }

    let entries_after: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(
        entries_before, entries_after,
        "lectura pura sin archivos nuevos"
    );

    client.cancel().await.expect("cerrar cliente MCP");
    server_task.abort();
    check_and_remove(&sprite_path);
}

#[test]
fn animation_validation_evidence_and_project_isolation() {
    // T17: deriva de 1 px en apoyo, pausa prevista (vinculada), duplicado no vinculado y cierre 8 -> 1
    let tmp = tempfile::tempdir().unwrap();
    let anim_dir = tmp.path().join("anim");
    std::fs::create_dir(&anim_dir).unwrap();
    let anim_path = anim_dir.join("ciclo.aseprite");

    let mut b = SpriteBuilder::new(8, 8, ColorMode::Rgba);
    let support = b.add_layer(LayerSpec::image("Base"));
    let body = b.add_layer(LayerSpec::image("Brazo"));
    b.add_tag("ciclo", 1, 8, TagDirection::Forward);

    let pixel = |x: usize, y: usize, rgba: [u8; 4]| {
        let mut buf = vec![0u8; 8 * 8 * 4];
        let off = (y * 8 + x) * 4;
        buf[off..off + 4].copy_from_slice(&rgba);
        buf
    };
    let base_ok = pixel(3, 7, [120, 80, 40, 255]);
    let base_drift = pixel(4, 7, [120, 80, 40, 255]); // deriva de 1 px en frame 8

    for idx in 0..8u16 {
        let f = b.add_frame(100);
        if idx == 7 {
            b.add_compressed_cel(f, support, 0, 0, 8, 8, 255, 0, &base_drift);
        } else if idx == 0 {
            b.add_compressed_cel(f, support, 0, 0, 8, 8, 255, 0, &base_ok);
        } else {
            b.add_linked_cel(f, support, 0, 0, 255, 0);
        }

        match idx {
            // Frame 1: inicio en x=2
            0 => {
                b.add_compressed_cel(
                    f,
                    body,
                    0,
                    0,
                    8,
                    8,
                    255,
                    0,
                    &pixel(2, 3, [40, 180, 220, 255]),
                );
            }
            // Frame 2 y Frame 3 (pausa prevista mediante vínculo a frame 2)
            1 => {
                b.add_compressed_cel(
                    f,
                    body,
                    0,
                    0,
                    8,
                    8,
                    255,
                    0,
                    &pixel(3, 3, [40, 180, 220, 255]),
                );
            }
            2 => {
                b.add_linked_cel(f, body, 0, 0, 255, 1);
            }
            // Frame 4 y Frame 5 (duplicado accidental: celdas independientes idénticas)
            3 | 4 => {
                b.add_compressed_cel(
                    f,
                    body,
                    0,
                    0,
                    8,
                    8,
                    255,
                    0,
                    &pixel(5, 3, [40, 180, 220, 255]),
                );
            }
            // Frame 6, 7 y 8 (cierre discontinuo en 8 -> 1 porque brazo queda en x=6)
            5 => {
                b.add_compressed_cel(
                    f,
                    body,
                    0,
                    0,
                    8,
                    8,
                    255,
                    0,
                    &pixel(6, 3, [40, 180, 220, 255]),
                );
            }
            6 => {
                b.add_compressed_cel(
                    f,
                    body,
                    0,
                    0,
                    8,
                    8,
                    255,
                    0,
                    &pixel(4, 3, [40, 180, 220, 255]),
                );
            }
            _ => {
                b.add_compressed_cel(
                    f,
                    body,
                    0,
                    0,
                    8,
                    8,
                    255,
                    0,
                    &pixel(6, 3, [40, 180, 220, 255]),
                );
            }
        }
    }
    let anim_bytes = b.build();
    std::fs::write(&anim_path, &anim_bytes).unwrap();

    session(&anim_dir, |call| {
        let info = data(call(
            "get_sprite_info",
            json!({"filename": "ciclo.aseprite"}),
        ));
        let total_ms: u64 = info["durations_ms"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_u64().unwrap())
            .sum();
        assert_eq!(total_ms, 800);

        let audit = data(call(
            "audit_animation",
            json!({"filename": "ciclo.aseprite", "report_cels": true}),
        ));
        // Frame 3 de Brazo está vinculado a frame 2 (pausa explícita), mientras que frame 5 no tiene vínculo
        let cels_f3 = audit["cels"][2]["cels"].as_array().unwrap();
        let brazo_f3 = cels_f3.iter().find(|c| c["layer"] == "Brazo").unwrap();
        assert_eq!(brazo_f3["linked_frame"], 2);
        let cels_f5 = audit["cels"][4]["cels"].as_array().unwrap();
        let brazo_f5 = cels_f5.iter().find(|c| c["layer"] == "Brazo").unwrap();
        assert!(brazo_f5["linked_frame"].is_null());

        let pause_cmp = data(call(
            "compare_frames",
            json!({"filename": "ciclo.aseprite", "frame_a": 2, "frame_b": 3}),
        ));
        assert_eq!(pause_cmp["changed_pixels"], 0);

        let dup_cmp = data(call(
            "compare_frames",
            json!({"filename": "ciclo.aseprite", "frame_a": 4, "frame_b": 5}),
        ));
        assert_eq!(dup_cmp["changed_pixels"], 0);

        // Cierre discontinuo 8 -> 1 y deriva de 1 px en Base verificada por coordenada exacta
        let loop_cmp = data(call(
            "compare_frames",
            json!({"filename": "ciclo.aseprite", "frame_a": 8, "frame_b": 1}),
        ));
        assert_eq!(loop_cmp["changed_pixels"], 4);
        let base_f1 = data(call(
            "read_pixels",
            json!({"filename": "ciclo.aseprite", "layer": "Base", "frame": 1, "region": "3,7,2,1", "format": "rgba"}),
        ));
        let base_f8 = data(call(
            "read_pixels",
            json!({"filename": "ciclo.aseprite", "layer": "Base", "frame": 8, "region": "3,7,2,1", "format": "rgba"}),
        ));
        assert_eq!(base_f1["pixels"][0]["a"], 255);
        assert_eq!(base_f1["pixels"][1]["a"], 0);
        assert_eq!(base_f8["pixels"][0]["a"], 0);
        assert_eq!(base_f8["pixels"][1]["a"], 255);
    });
    assert_eq!(std::fs::read(&anim_path).unwrap(), anim_bytes);
    assert!(!anim_dir.join("ciclo.design.md").exists());
    assert!(!anim_dir.join(".aseprite-backups").exists());

    // T19 y T23: dos proyectos con maestros opuestos, un tercero sin estilo y persistencia explícita de referencia
    let p_a = tmp.path().join("proyecto_a");
    let p_b = tmp.path().join("proyecto_b");
    let p_c = tmp.path().join("proyecto_c");
    for d in [&p_a, &p_b, &p_c] {
        std::fs::create_dir(d).unwrap();
    }
    std::fs::write(p_c.join("libre.aseprite"), &anim_bytes).unwrap();

    session(&p_a, |call| {
        data(call(
            "update_design",
            json!({"filename": "master-icono.design.md", "changes": {
                "style": {"contorno": "1px negro", "sombras": "planas"},
                "palette": {"Borde": "#10121C"}
            }}),
        ));
        data(call(
            "update_design",
            json!({"filename": "llave.design.md", "changes": {
                "master": "master-icono.design.md",
                "style": {"sombras": "tramado Bayer"}
            }}),
        ));
        let eff = data(call(
            "read_design",
            json!({"filename": "llave.aseprite", "request": {"style": {"contorno": "sin contorno en diente"}}}),
        ));
        assert_eq!(
            eff["effective"]["style.contorno"]["value"],
            "sin contorno en diente"
        );
        assert_eq!(eff["effective"]["style.contorno"]["source"], "request");
        assert_eq!(eff["effective"]["style.sombras"]["value"], "tramado Bayer");
        assert_eq!(eff["effective"]["style.sombras"]["source"], "twin");
        assert_eq!(eff["effective"]["palette.Borde"]["source"], "master");

        // Guardar explícitamente un rasgo extraído de referencia solo en el gemelo deja intacto el maestro (T23)
        let master_before = std::fs::read(p_a.join("master-icono.design.md")).unwrap();
        let saved = data(call(
            "update_design",
            json!({"filename": "llave.design.md", "changes": {
                "palette": {"Metal": "#9AA7B8"},
                "reference": "referencias/metal.png (solo paleta metálica autorizada)",
                "decision": "Guardar únicamente el tono metálico extraído de referencias/metal.png en el gemelo."
            }}),
        ));
        assert!(saved["snapshot_id"].as_str().is_some_and(|s| !s.is_empty()));
        assert_eq!(
            std::fs::read(p_a.join("master-icono.design.md")).unwrap(),
            master_before
        );
    });

    session(&p_b, |call| {
        data(call(
            "update_design",
            json!({"filename": "master-paisaje.design.md", "changes": {
                "style": {"contorno": "sin contorno", "sombras": "planos atmosféricos"},
                "palette": {"Cielo": "#5C8AB8"}
            }}),
        ));
        data(call(
            "update_design",
            json!({"filename": "valle.design.md", "changes": {"master": "master-paisaje.design.md"}}),
        ));
        let eff = data(call("read_design", json!({"filename": "valle.aseprite"})));
        assert_eq!(eff["effective"]["style.contorno"]["value"], "sin contorno");
        assert!(eff["effective"].get("palette.Borde").is_none());
        assert!(eff["effective"].get("palette.Metal").is_none());
    });

    session(&p_c, |call| {
        let eff = data(call("read_design", json!({"filename": "libre.aseprite"})));
        assert_eq!(eff["exists"], false);
        assert_eq!(eff["effective"], json!({}));
        assert!(!p_c.join("libre.design.md").exists());
    });
}

#[test]
#[ignore = "Requiere ASEPRITE_PATH real"]
fn real_rotated_cel_local_edit() {
    let dir = tempfile::tempdir().unwrap();
    let exe = std::env::var("ASEPRITE_PATH").unwrap();
    let file = "rotado.aseprite";
    session_with(dir.path(), &exe, |call| {
        data(call(
            "create_canvas",
            json!({"filename": file, "width": 24, "height": 24}),
        ));
        data(call(
            "add_frames",
            json!({"filename": file, "count": 1, "duration_ms": 100}),
        ));
        for layer in ["Base", "Pieza"] {
            data(call(
                "add_layer",
                json!({"filename": file, "layer_name": layer}),
            ));
        }
        data(call(
            "draw_rect",
            json!({"filename": file, "layer": "Base", "frame": 1, "x": 10, "y": 18, "width": 4, "height": 3, "color": "#805030", "fill": true}),
        ));
        data(call(
            "draw_rect",
            json!({"filename": file, "layer": "Pieza", "frame": 1, "x": 10, "y": 8, "width": 4, "height": 6, "color": "#FFD060", "fill": true}),
        ));
        data(call(
            "update_design",
            json!({"filename": file, "changes": {"structure": {
                "frame": 1,
                "support": "base",
                "bones": [
                    {"name": "base", "pivot": [12, 20], "end": [12, 18], "layer": "Base"},
                    {"name": "pieza", "parent": "base", "pivot": [12, 18], "end": [12, 8], "layer": "Pieza"}
                ]
            }}}),
        ));
        data(call(
            "place_cel",
            json!({"filename": file, "frame": 2, "overwrite": true, "bone_rotations": {"pieza": 15}}),
        ));
        // Margen transparente expandido fuera de 24x24: replace_color local funciona
        let ok = data(call(
            "replace_color",
            json!({"filename": file, "layer": "Pieza", "frame": 2, "region": "8,4,14,16", "from_color": "#FFD060", "to_color": "#FFF0A0"}),
        ));
        assert!(ok["changed_pixels"].as_u64().unwrap() > 0);
        // Si desplazamos píxeles opacos reales fuera del lienzo, la guarda detiene la edición
        data(call(
            "place_cel",
            json!({"filename": file, "layer": "Pieza", "frame": 2, "x": 18, "y": 0}),
        ));
        let blocked = call(
            "replace_color",
            json!({"filename": file, "layer": "Pieza", "frame": 2, "from_color": "#FFF0A0", "to_color": "#FF0000"}),
        );
        assert_eq!(blocked["isError"], true);
        assert!(
            blocked["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("Región fuera del lienzo")
        );
    });
}
