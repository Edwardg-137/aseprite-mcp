//! Registro y lectura en memoria de tilemaps y slices.
//!
//! Crear la capa y editar tiles necesita Aseprite. Leer el mapa, listar los
//! slices y rechazar argumentos no.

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
    let mut builder = SpriteBuilder::new(8, 8, ColorMode::Rgba);
    let mut strip = vec![0u8; 2 * 4 * 4];
    strip[16..20].copy_from_slice(&[255, 0, 0, 255]);
    builder.add_tileset(0, "Terreno", 2, 2, 2, strip);
    let layer = builder.add_layer(LayerSpec::tilemap("Mapa", 0));
    let frame = builder.add_frame(100);
    builder.add_tilemap_cel(frame, layer, 0, 0, 2, 1, &[1, 0xC000_0001]);
    builder.add_slice("Boton", 1, 1, 2, 6, 4, Some((3, 4)));
    builder.build()
}

#[tokio::test]
async fn tiles_exponen_esquemas_y_leen_en_memoria() {
    let (server_io, client_io) = tokio::io::duplex(64 * 1024);
    let server = AsepriteMcpServer::new();
    let server_task = tokio::spawn(async move {
        let running = server.serve(server_io).await.expect("servidor");
        let _ = running.waiting().await;
    });
    let client = TestMcpClient.serve(client_io).await.expect("cliente");

    let tools = client.list_all_tools().await.expect("listar");
    let names_expected = [
        "create_tilemap",
        "edit_tiles",
        "get_tilemap",
        "set_slice",
        "list_slices",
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

    let edit = tools.iter().find(|tool| tool.name == "edit_tiles").unwrap();
    let props = serde_json::to_value(edit.input_schema.as_ref()).unwrap();
    for key in ["filename", "layer", "kind", "pixels", "tiles"] {
        assert!(
            props["properties"].get(key).is_some(),
            "edit_tiles no documenta {key}"
        );
    }

    let dir = std::env::temp_dir().join(format!("aseprite-mcp-tiles-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    let sprite = dir.join("mapa.aseprite");
    std::fs::write(&sprite, fixture()).expect("fixture");
    let sprite = sprite.to_string_lossy().to_string();

    let map = client
        .call_tool(
            CallToolRequestParams::new("get_tilemap").with_arguments(
                json!({ "filename": sprite, "layer": "Mapa", "col": 1, "row": 0 })
                    .as_object()
                    .cloned()
                    .unwrap(),
            ),
        )
        .await
        .expect("mapa");
    assert_ne!(map.is_error, Some(true), "{}", text_of(&map));
    let body: serde_json::Value = serde_json::from_str(&text_of(&map)).expect("json");
    assert_eq!(body["ancho_tile"], 2);
    assert_eq!(body["indice"], 1);
    assert_eq!(body["voltear_x"], true);

    let slices = client
        .call_tool(
            CallToolRequestParams::new("list_slices")
                .with_arguments(json!({ "filename": sprite }).as_object().cloned().unwrap()),
        )
        .await
        .expect("slices");
    assert_ne!(slices.is_error, Some(true), "{}", text_of(&slices));
    let body: serde_json::Value = serde_json::from_str(&text_of(&slices)).expect("json");
    assert_eq!(body["slices"][0]["nombre"], "Boton");
    assert_eq!(body["slices"][0]["pivote"]["y"], 4);

    let bad_size = client
        .call_tool(
            CallToolRequestParams::new("create_tilemap").with_arguments(
                json!({ "filename": sprite, "layer": "Suelo", "tile_width": 0, "tile_height": 8 })
                    .as_object()
                    .cloned()
                    .unwrap(),
            ),
        )
        .await
        .expect("tamaño");
    assert_eq!(bad_size.is_error, Some(true));

    let bad_paint = client
        .call_tool(
            CallToolRequestParams::new("edit_tiles").with_arguments(
                json!({
                    "filename": sprite,
                    "layer": "Mapa",
                    "kind": "paint",
                    "tile_index": 0,
                    "pixels": [{ "x": 0, "y": 0, "color": "#fff" }]
                })
                .as_object()
                .cloned()
                .unwrap(),
            ),
        )
        .await
        .expect("pintar");
    assert_eq!(bad_paint.is_error, Some(true));

    let traversal = client
        .call_tool(
            CallToolRequestParams::new("list_slices").with_arguments(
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
