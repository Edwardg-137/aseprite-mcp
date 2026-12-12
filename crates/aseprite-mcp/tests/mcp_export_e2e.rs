//! Registro y exportación en memoria.
//!
//! PNG, GIF y la hoja no necesitan Aseprite. Importar una imagen sí, salvo
//! cuando la ruta o el formato se rechazan antes.

use std::collections::HashSet;

use aseprite_format::{ColorMode, LayerSpec, SpriteBuilder};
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
    let mut builder = SpriteBuilder::new(2, 2, ColorMode::Rgba);
    let layer = builder.add_layer(LayerSpec::image("Heroe"));
    let frame = builder.add_frame(100);
    builder.add_compressed_cel(frame, layer, 0, 0, 1, 1, 255, 0, &[255, 0, 0, 255]);
    builder.build()
}

#[tokio::test]
async fn exportacion_escribe_png_y_rechaza_la_importacion_invalida() {
    let (server_io, client_io) = tokio::io::duplex(64 * 1024);
    let server = AsepriteMcpServer::new();
    let server_task = tokio::spawn(async move {
        let running = server.serve(server_io).await.expect("servidor");
        let _ = running.waiting().await;
    });
    let client = TestMcpClient.serve(client_io).await.expect("cliente");

    let tools = client.list_all_tools().await.expect("listar");
    let names_expected = ["export_sprite", "export_sheet", "import_layer"];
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
                .is_some()
        );
    }
    let sprite_tool = tools
        .iter()
        .find(|tool| tool.name == "export_sprite")
        .unwrap();
    let props = serde_json::to_value(sprite_tool.input_schema.as_ref()).unwrap();
    for key in ["filename", "output", "kind", "scale", "background"] {
        assert!(
            props["properties"].get(key).is_some(),
            "export_sprite no documenta {key}"
        );
    }

    let dir = std::env::temp_dir().join(format!("aseprite-mcp-export-e2e-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    let sprite = dir.join("hero.aseprite");
    std::fs::write(&sprite, fixture()).expect("fixture");
    let png = dir.join("hero.png");

    let exported = client
        .call_tool(
            CallToolRequestParams::new("export_sprite").with_arguments(
                json!({
                    "filename": sprite.to_string_lossy(),
                    "output": png.to_string_lossy(),
                    "kind": "png",
                    "frame": 1
                })
                .as_object()
                .cloned()
                .unwrap(),
            ),
        )
        .await
        .expect("exportar");
    assert_ne!(exported.is_error, Some(true), "{}", text_of(&exported));
    let bytes = std::fs::read(&png).expect("png");
    assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));

    let missing = client
        .call_tool(
            CallToolRequestParams::new("import_layer").with_arguments(
                json!({
                    "filename": sprite.to_string_lossy(),
                    "image": dir.join("no-esta.png").to_string_lossy(),
                    "layer": "Ref"
                })
                .as_object()
                .cloned()
                .unwrap(),
            ),
        )
        .await
        .expect("importar");
    assert_eq!(missing.is_error, Some(true));
    assert!(text_of(&missing).contains("No existe"));

    let traversal = client
        .call_tool(
            CallToolRequestParams::new("export_sprite").with_arguments(
                json!({
                    "filename": "../secreto.aseprite",
                    "output": png.to_string_lossy()
                })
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
