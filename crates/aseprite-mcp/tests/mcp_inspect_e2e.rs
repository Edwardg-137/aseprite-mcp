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
async fn read_only_catalog() {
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
        "generate_color_ramp",
        "get_tilemap",
        "list_slices",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    assert_eq!(names, expected);
    assert_eq!(tools.len(), expected.len());
    for tool in &tools {
        let schema = serde_json::to_value(tool).unwrap();
        assert_eq!(schema["annotations"]["readOnlyHint"], true);
        assert!(schema["inputSchema"]["properties"].is_object());
        assert!(
            schema["inputSchema"]["properties"]
                .get("output_filename")
                .is_none()
        );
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
                    "filename":sprite_str,"output_filename":sprite_path.with_extension("png")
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

#[test]
fn stdio_without_aseprite() {
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Command, Stdio};
    let path = fixture();
    let bin = env!("CARGO_BIN_EXE_aseprite-mcp");
    let mut child = Command::new(bin)
        .current_dir(path.parent().unwrap())
        .env("ASEPRITE_PATH", "inexistente.exe")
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
    assert_eq!(tools["tools"].as_array().unwrap().len(), 11);
    for (id, filename) in [
        (3, "../fuera.aseprite"),
        (4, path.file_name().unwrap().to_str().unwrap()),
    ] {
        let result = request(
            &mut input,
            json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{
                "name":"get_sprite_info","arguments":{"filename":filename}
            }}),
        );
        if id == 3 {
            assert_eq!(result["isError"], true);
        } else {
            let data: Value =
                serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
            assert_eq!(data["durations_ms"], json!([110, 90]));
        }
    }
    drop(input);
    assert!(child.wait().unwrap().success());
    assert!(output.next().is_none());
    let help = Command::new(bin).arg("--help").output().unwrap();
    assert!(help.status.success() && help.stdout.is_empty());
    assert!(String::from_utf8(help.stderr).unwrap().contains("stdio"));
    check_and_remove(&path);
}
