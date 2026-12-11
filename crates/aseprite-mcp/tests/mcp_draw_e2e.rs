//! Registro y validación de las herramientas de dibujo.
//!
//! Los esquemas y los rechazos (color, filas, ruta, archivo ausente) no
//! necesitan Aseprite. El script solo se ejecuta si el binario está instalado.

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
async fn dibujo_expone_esquemas_y_valida_antes_de_aseprite() {
    let (server_io, client_io) = tokio::io::duplex(64 * 1024);
    let server = AsepriteMcpServer::new();
    let server_task = tokio::spawn(async move {
        let running = server.serve(server_io).await.expect("servidor");
        let _ = running.waiting().await;
    });
    let client = TestMcpClient.serve(client_io).await.expect("cliente");

    let tools = client.list_all_tools().await.expect("listar");
    let drawing = [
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
    ];
    let names: HashSet<_> = tools.iter().map(|tool| tool.name.to_string()).collect();
    for name in drawing {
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

    let pixels = tools
        .iter()
        .find(|tool| tool.name == "draw_pixels")
        .unwrap();
    let schema = serde_json::to_value(pixels.input_schema.as_ref()).unwrap();
    let props = schema["properties"].as_object().unwrap();
    for key in ["filename", "pixels", "layer", "frame", "region"] {
        assert!(props.contains_key(key), "draw_pixels no documenta {key}");
    }

    let dir = std::env::temp_dir().join(format!("aseprite-mcp-draw-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    let missing = dir.join("no-esta.aseprite");

    let bad_color = client
        .call_tool(
            CallToolRequestParams::new("draw_pixels").with_arguments(
                json!({
                    "filename": missing.to_string_lossy(),
                    "pixels": [{"x": 0, "y": 0, "color": "rojo"}]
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

    let bad_rows = client
        .call_tool(
            CallToolRequestParams::new("draw_rows").with_arguments(
                json!({
                    "filename": missing.to_string_lossy(),
                    "x": 0,
                    "y": 0,
                    "rows": ["##", "#"],
                    "legend": {"#": "#fff"}
                })
                .as_object()
                .cloned()
                .unwrap(),
            ),
        )
        .await
        .expect("filas");
    assert_eq!(bad_rows.is_error, Some(true));
    assert!(text_of(&bad_rows).contains("fila"));

    let traversal = client
        .call_tool(
            CallToolRequestParams::new("draw_line").with_arguments(
                json!({
                    "filename": dir.join("..").join("fuera.aseprite").to_string_lossy(),
                    "x1": 0, "y1": 0, "x2": 1, "y2": 1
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
            CallToolRequestParams::new("draw_line").with_arguments(
                json!({
                    "filename": missing.to_string_lossy(),
                    "x1": 0, "y1": 0, "x2": 2, "y2": 0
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
