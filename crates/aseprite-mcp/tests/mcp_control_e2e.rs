//! Lua libre y restauración de snapshots.
//!
//! Listar y revertir no necesitan Aseprite: la copia de un sprite deja un
//! snapshot del destino. El script solo se rechaza antes de lanzar el proceso.

use std::collections::HashSet;

use aseprite_format::{ColorMode, SpriteBuilder};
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

fn text_of(result: &rmcp::model::CallToolResult) -> String {
    result
        .content
        .first()
        .and_then(|block| block.as_text())
        .map(|text| text.text.clone())
        .unwrap_or_default()
}

fn sprite_bytes() -> Vec<u8> {
    SpriteBuilder::new(2, 2, ColorMode::Rgba).build()
}

#[tokio::test]
async fn el_historial_resta_el_archivo_creado_por_una_copia() {
    let (server_io, client_io) = tokio::io::duplex(64 * 1024);
    let server = AsepriteMcpServer::new();
    let server_task = tokio::spawn(async move {
        let running = server.serve(server_io).await.expect("servidor");
        let _ = running.waiting().await;
    });
    let client = TestMcpClient.serve(client_io).await.expect("cliente");

    let tools = client.list_all_tools().await.expect("listar");
    let names: HashSet<_> = tools.iter().map(|tool| tool.name.to_string()).collect();
    for name in ["run_lua_script", "list_snapshots", "revert_snapshot"] {
        assert!(names.contains(name), "falta la herramienta {name}");
        let tool = tools.iter().find(|tool| tool.name == name).expect(name);
        let description = tool.description.as_deref().unwrap_or("");
        assert!(
            description.len() > 40,
            "descripción de {name} corta: {description}"
        );
    }
    let lua = tools
        .iter()
        .find(|tool| tool.name == "run_lua_script")
        .unwrap();
    let props = serde_json::to_value(lua.input_schema.as_ref()).unwrap();
    for key in ["script", "filename"] {
        assert!(
            props["properties"].get(key).is_some(),
            "run_lua_script no documenta {key}"
        );
    }

    let empty = client
        .call_tool(
            CallToolRequestParams::new("run_lua_script")
                .with_arguments(json!({ "script": "  " }).as_object().cloned().unwrap()),
        )
        .await
        .expect("script vacío");
    assert_eq!(empty.is_error, Some(true));
    assert!(text_of(&empty).contains("vacío"));

    let dir = std::env::temp_dir().join(format!("aseprite-mcp-control-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    let source = dir.join("origen.aseprite");
    let dest = dir.join("copia.aseprite");
    std::fs::write(&source, sprite_bytes()).expect("origen");

    let copied = client
        .call_tool(
            CallToolRequestParams::new("copy_sprite").with_arguments(
                json!({
                    "filename": source.to_string_lossy(),
                    "output_filename": dest.to_string_lossy()
                })
                .as_object()
                .cloned()
                .unwrap(),
            ),
        )
        .await
        .expect("copiar");
    assert_ne!(copied.is_error, Some(true), "{}", text_of(&copied));
    assert!(dest.is_file());

    let listed = client
        .call_tool(
            CallToolRequestParams::new("list_snapshots").with_arguments(
                json!({ "filename": dest.to_string_lossy() })
                    .as_object()
                    .cloned()
                    .unwrap(),
            ),
        )
        .await
        .expect("listar snapshots");
    assert_ne!(listed.is_error, Some(true), "{}", text_of(&listed));
    let history: Value = serde_json::from_str(&text_of(&listed)).unwrap();
    assert_eq!(history["cantidad"], 1);
    assert_eq!(history["snapshots"][0]["herramienta"], "copy_sprite");
    assert_eq!(history["snapshots"][0]["bytes"], 0);
    let snapshot_id = history["snapshots"][0]["id"].as_str().unwrap();

    let restored = client
        .call_tool(
            CallToolRequestParams::new("revert_snapshot").with_arguments(
                json!({
                    "filename": dest.to_string_lossy(),
                    "snapshot_id": snapshot_id
                })
                .as_object()
                .cloned()
                .unwrap(),
            ),
        )
        .await
        .expect("revertir");
    assert_ne!(restored.is_error, Some(true), "{}", text_of(&restored));
    assert!(
        !dest.exists(),
        "restaurar el paso previo a la copia debe borrar el destino"
    );

    let missing = client
        .call_tool(
            CallToolRequestParams::new("revert_snapshot").with_arguments(
                json!({
                    "filename": source.to_string_lossy(),
                    "snapshot_id": "no-existe"
                })
                .as_object()
                .cloned()
                .unwrap(),
            ),
        )
        .await
        .expect("snapshot ausente");
    assert_eq!(missing.is_error, Some(true));
    assert!(text_of(&missing).contains("snapshot"));

    let traversal = client
        .call_tool(
            CallToolRequestParams::new("list_snapshots").with_arguments(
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
