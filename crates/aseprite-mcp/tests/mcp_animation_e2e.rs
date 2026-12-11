//! Registro y validación de las herramientas de animación.
//!
//! Los rechazos de rango, curva y ruta no necesitan Aseprite.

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
async fn animacion_expone_esquemas_y_valida_antes_de_aseprite() {
    let (server_io, client_io) = tokio::io::duplex(64 * 1024);
    let server = AsepriteMcpServer::new();
    let server_task = tokio::spawn(async move {
        let running = server.serve(server_io).await.expect("servidor");
        let _ = running.waiting().await;
    });
    let client = TestMcpClient.serve(client_io).await.expect("cliente");

    let tools = client.list_all_tools().await.expect("listar");
    let names_expected = [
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

    let tween = tools.iter().find(|tool| tool.name == "tween_cels").unwrap();
    let props = serde_json::to_value(tween.input_schema.as_ref()).unwrap();
    for key in [
        "filename",
        "layer",
        "kind",
        "start_frame",
        "end_frame",
        "easing",
    ] {
        assert!(
            props["properties"].get(key).is_some(),
            "tween_cels no documenta {key}"
        );
    }

    let dir = std::env::temp_dir().join(format!("aseprite-mcp-anim-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    let missing = dir.join("no-esta.aseprite");
    let missing = missing.to_string_lossy().to_string();

    let bad_count = client
        .call_tool(
            CallToolRequestParams::new("add_frames").with_arguments(
                json!({ "filename": missing, "count": 0 })
                    .as_object()
                    .cloned()
                    .unwrap(),
            ),
        )
        .await
        .expect("count");
    assert_eq!(bad_count.is_error, Some(true));
    assert!(text_of(&bad_count).contains("1 y"));

    let missing_file = client
        .call_tool(
            CallToolRequestParams::new("add_frames").with_arguments(
                json!({ "filename": missing, "count": 1 })
                    .as_object()
                    .cloned()
                    .unwrap(),
            ),
        )
        .await
        .expect("archivo");
    assert_eq!(missing_file.is_error, Some(true));
    assert!(text_of(&missing_file).contains("No existe"));

    let bad_direction = client
        .call_tool(
            CallToolRequestParams::new("set_tag").with_arguments(
                json!({
                    "filename": missing,
                    "name": "idle",
                    "from_frame": 1,
                    "to_frame": 2,
                    "direction": "lado"
                })
                .as_object()
                .cloned()
                .unwrap(),
            ),
        )
        .await
        .expect("dirección");
    assert_eq!(bad_direction.is_error, Some(true));
    assert!(text_of(&bad_direction).contains("pingpong"));

    let bad_tween = client
        .call_tool(
            CallToolRequestParams::new("tween_cels").with_arguments(
                json!({
                    "filename": missing,
                    "layer": "Heroe",
                    "kind": "sepia",
                    "start_frame": 1,
                    "end_frame": 4
                })
                .as_object()
                .cloned()
                .unwrap(),
            ),
        )
        .await
        .expect("tween");
    assert_eq!(bad_tween.is_error, Some(true));

    let bad_wave = client
        .call_tool(
            CallToolRequestParams::new("oscillate_cels").with_arguments(
                json!({
                    "filename": missing,
                    "layer": "Heroe",
                    "start_frame": 1,
                    "end_frame": 4,
                    "amplitude_x": 0,
                    "amplitude_y": 0
                })
                .as_object()
                .cloned()
                .unwrap(),
            ),
        )
        .await
        .expect("onda");
    assert_eq!(bad_wave.is_error, Some(true));

    let traversal = client
        .call_tool(
            CallToolRequestParams::new("delete_frames").with_arguments(
                json!({ "filename": "../secreto.aseprite", "start_frame": 1 })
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
