//! Registro y validación de paleta y efectos.
//!
//! La lectura, la rampa y los rechazos de argumentos no necesitan Aseprite.

use std::collections::HashSet;

use aseprite_format::{ColorMode, LayerSpec, Rgba, SpriteBuilder};
use aseprite_mcp::AsepriteMcpServer;
use rmcp::{
    ClientHandler, ServiceExt,
    model::{CallToolRequestParams, ClientCapabilities, ClientConfig, Implementation},
};
use serde_json::json;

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

fn text_of(result: &rmcp::model::CallToolResult) -> String {
    result
        .content
        .first()
        .and_then(|block| block.as_text())
        .map(|text| text.text.clone())
        .unwrap_or_default()
}

fn fixture() -> Vec<u8> {
    let mut builder = SpriteBuilder::new(4, 4, ColorMode::Rgba);
    builder.set_palette(vec![
        Rgba::new(15, 56, 15, 255),
        Rgba::new(155, 188, 15, 255),
    ]);
    let layer = builder.add_layer(LayerSpec::image("Fondo"));
    let frame = builder.add_frame(100);
    builder.add_compressed_cel(frame, layer, 0, 0, 1, 1, 255, 0, &[15, 56, 15, 255]);
    builder.build()
}

#[tokio::test]
async fn paleta_expone_esquemas_y_valida_antes_de_aseprite() {
    let (server_io, client_io) = tokio::io::duplex(64 * 1024);
    let server = AsepriteMcpServer::new();
    let server_task = tokio::spawn(async move {
        let running = server.serve(server_io).await.expect("servidor");
        let _ = running.waiting().await;
    });
    let client = TestMcpClient.serve(client_io).await.expect("cliente");

    let tools = client.list_all_tools().await.expect("listar");
    let names_expected = [
        "get_palette",
        "set_palette",
        "generate_color_ramp",
        "quantize_palette",
        "replace_color",
        "outline",
        "dither",
        "adjust_color",
        "apply_convolution",
    ];
    let names: HashSet<_> = tools.iter().map(|tool| tool.name.to_string()).collect();
    for name in names_expected {
        assert!(names.contains(name), "falta la herramienta {name}");
        let tool = tools.iter().find(|tool| tool.name == name).expect(name);
        let description = tool.description.as_deref().unwrap_or("");
        assert!(
            description.len() > 40,
            "descripción de {name} corta: {description}"
        );
        let schema = serde_json::to_value(tool.input_schema.as_ref()).expect("esquema");
        assert!(
            schema
                .get("properties")
                .and_then(|value| value.as_object())
                .is_some(),
            "{name} no publica properties"
        );
    }

    let ramp_tool = tools
        .iter()
        .find(|tool| tool.name == "generate_color_ramp")
        .unwrap();
    let ramp_props = serde_json::to_value(ramp_tool.input_schema.as_ref()).unwrap();
    assert!(ramp_props["properties"].get("base_color").is_some());
    let set_tool = tools
        .iter()
        .find(|tool| tool.name == "set_palette")
        .unwrap();
    let set_props = serde_json::to_value(set_tool.input_schema.as_ref()).unwrap();
    for key in ["filename", "colors", "preset", "color_mode"] {
        assert!(
            set_props["properties"].get(key).is_some(),
            "set_palette no documenta {key}"
        );
    }

    let dir = std::env::temp_dir().join(format!("aseprite-mcp-palette-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    let sprite = dir.join("paleta.aseprite");
    std::fs::write(&sprite, fixture()).expect("fixture");
    let sprite = sprite.to_string_lossy().to_string();

    let ramp = client
        .call_tool(
            CallToolRequestParams::new("generate_color_ramp").with_arguments(
                json!({ "base_color": "#FF0000", "steps": 5 })
                    .as_object()
                    .cloned()
                    .unwrap(),
            ),
        )
        .await
        .expect("rampa");
    assert_ne!(ramp.is_error, Some(true), "{}", text_of(&ramp));
    let body: serde_json::Value = serde_json::from_str(&text_of(&ramp)).expect("json de rampa");
    let colors = body["colores"].as_array().expect("colores");
    assert_eq!(colors.len(), 5);
    assert_eq!(colors[2], "#FF0000");

    let palette = client
        .call_tool(
            CallToolRequestParams::new("get_palette")
                .with_arguments(json!({ "filename": sprite }).as_object().cloned().unwrap()),
        )
        .await
        .expect("paleta");
    assert_ne!(palette.is_error, Some(true), "{}", text_of(&palette));
    let body: serde_json::Value = serde_json::from_str(&text_of(&palette)).expect("json de paleta");
    assert_eq!(body["modo"], "rgba");
    assert_eq!(body["cantidad"], 2);
    assert_eq!(body["colores"][0], "#0F380F");
    assert_eq!(body["colores"][1], "#9BBC0F");

    let bad_ramp = client
        .call_tool(
            CallToolRequestParams::new("generate_color_ramp").with_arguments(
                json!({ "base_color": "#FF0000", "steps": 1 })
                    .as_object()
                    .cloned()
                    .unwrap(),
            ),
        )
        .await
        .expect("rampa corta");
    assert_eq!(bad_ramp.is_error, Some(true));

    let bad_preset = client
        .call_tool(
            CallToolRequestParams::new("set_palette").with_arguments(
                json!({ "filename": sprite, "preset": "no-existe" })
                    .as_object()
                    .cloned()
                    .unwrap(),
            ),
        )
        .await
        .expect("preset");
    assert_eq!(bad_preset.is_error, Some(true));
    assert!(text_of(&bad_preset).contains("pico8"));

    let bad_replace = client
        .call_tool(
            CallToolRequestParams::new("replace_color").with_arguments(
                json!({ "filename": sprite, "from_color": "rojo" })
                    .as_object()
                    .cloned()
                    .unwrap(),
            ),
        )
        .await
        .expect("reemplazo");
    assert_eq!(bad_replace.is_error, Some(true));

    let bad_matrix = client
        .call_tool(
            CallToolRequestParams::new("apply_convolution").with_arguments(
                json!({ "filename": sprite, "matrix": "no-existe" })
                    .as_object()
                    .cloned()
                    .unwrap(),
            ),
        )
        .await
        .expect("matriz");
    assert_eq!(bad_matrix.is_error, Some(true));
    assert!(text_of(&bad_matrix).contains("blur-3x3"));

    let bad_dither = client
        .call_tool(
            CallToolRequestParams::new("dither").with_arguments(
                json!({
                    "filename": sprite,
                    "kind": "pattern",
                    "x": 0, "y": 0, "width": 0, "height": 2,
                    "color_a": "#000", "color_b": "#fff"
                })
                .as_object()
                .cloned()
                .unwrap(),
            ),
        )
        .await
        .expect("tramado");
    assert_eq!(bad_dither.is_error, Some(true));

    let traversal = client
        .call_tool(
            CallToolRequestParams::new("get_palette").with_arguments(
                json!({ "filename": "../secreto.aseprite" })
                    .as_object()
                    .cloned()
                    .unwrap(),
            ),
        )
        .await
        .expect("ruta");
    assert_eq!(traversal.is_error, Some(true));
    assert!(text_of(&traversal).contains(".."));

    let _ = client.cancel().await;
    server_task.abort();
}
