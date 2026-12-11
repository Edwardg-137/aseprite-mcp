//! Registro y validación de regiones y transformaciones.
//!
//! Los rechazos de tamaño, color, ángulo y ruta no necesitan Aseprite.

use std::collections::HashSet;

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

#[tokio::test]
async fn regiones_exponen_esquemas_y_validan_antes_de_aseprite() {
    let (server_io, client_io) = tokio::io::duplex(64 * 1024);
    let server = AsepriteMcpServer::new();
    let server_task = tokio::spawn(async move {
        let running = server.serve(server_io).await.expect("servidor");
        let _ = running.waiting().await;
    });
    let client = TestMcpClient.serve(client_io).await.expect("cliente");

    let tools = client.list_all_tools().await.expect("listar");
    let names_expected = [
        "move_region",
        "copy_region",
        "erase_region",
        "flip",
        "rotate",
        "resize_canvas",
        "crop_canvas",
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
                .is_some()
        );
    }

    let moved = tools
        .iter()
        .find(|tool| tool.name == "move_region")
        .unwrap();
    let props = serde_json::to_value(moved.input_schema.as_ref()).unwrap();
    let props = props["properties"].as_object().unwrap();
    for key in [
        "filename", "x", "y", "width", "height", "dest_x", "dest_y", "layer",
    ] {
        assert!(props.contains_key(key), "move_region no documenta {key}");
    }

    let dir = std::env::temp_dir().join(format!("aseprite-mcp-transform-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    let missing = dir.join("no-esta.aseprite");

    let bad_size = client
        .call_tool(
            CallToolRequestParams::new("move_region").with_arguments(
                json!({
                    "filename": missing.to_string_lossy(),
                    "x": 0, "y": 0, "width": 0, "height": 4,
                    "dest_x": 1, "dest_y": 1
                })
                .as_object()
                .cloned()
                .unwrap(),
            ),
        )
        .await
        .expect("tamaño");
    assert_eq!(bad_size.is_error, Some(true));
    assert!(text_of(&bad_size).contains("1 y"));

    let bad_color = client
        .call_tool(
            CallToolRequestParams::new("erase_region").with_arguments(
                json!({
                    "filename": missing.to_string_lossy(),
                    "color": "rojo"
                })
                .as_object()
                .cloned()
                .unwrap(),
            ),
        )
        .await
        .expect("color");
    assert_eq!(bad_color.is_error, Some(true));
    assert!(text_of(&bad_color).contains("Color inválido"));

    let bad_angle = client
        .call_tool(
            CallToolRequestParams::new("rotate").with_arguments(
                json!({
                    "filename": missing.to_string_lossy(),
                    "angle": 45
                })
                .as_object()
                .cloned()
                .unwrap(),
            ),
        )
        .await
        .expect("ángulo");
    assert_eq!(bad_angle.is_error, Some(true));
    assert!(text_of(&bad_angle).contains("90, 180 o 270"));

    let traversal = client
        .call_tool(
            CallToolRequestParams::new("crop_canvas").with_arguments(
                json!({
                    "filename": dir.join("..").join("fuera.aseprite").to_string_lossy(),
                    "x": 0, "y": 0, "width": 4, "height": 4
                })
                .as_object()
                .cloned()
                .unwrap(),
            ),
        )
        .await
        .expect("traversal");
    assert_eq!(traversal.is_error, Some(true));
    assert!(text_of(&traversal).contains(".."));

    let absent = client
        .call_tool(
            CallToolRequestParams::new("resize_canvas").with_arguments(
                json!({
                    "filename": missing.to_string_lossy(),
                    "width": 8,
                    "height": 8
                })
                .as_object()
                .cloned()
                .unwrap(),
            ),
        )
        .await
        .expect("ausente");
    assert_eq!(absent.is_error, Some(true));
    assert!(text_of(&absent).contains("No existe el archivo"));

    client.cancel().await.expect("cerrar cliente");
    server_task.abort();
    let _ = std::fs::remove_dir_all(&dir);
}
