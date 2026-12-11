//! Registro, esquemas y validación de las herramientas de lienzo y capas.
//!
//! La copia de un `.aseprite` no necesita Aseprite. Crear un lienzo nuevo sí:
//! si el ejecutable no está en el entorno, la prueba comprueba el error.

use std::collections::HashSet;

use aseprite_format::{ColorMode, LayerSpec, SpriteBuilder, SpriteFile};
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

fn fixture() -> Vec<u8> {
    let mut builder = SpriteBuilder::new(4, 4, ColorMode::Rgba);
    let layer = builder.add_layer(LayerSpec::image("Heroe"));
    let frame = builder.add_frame(100);
    builder.add_compressed_cel(frame, layer, 1, 1, 1, 1, 255, 0, &[10, 20, 30, 255]);
    builder.build()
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
async fn lienzo_y_capas_exponen_esquemas_y_validan_antes_de_aseprite() {
    let (server_io, client_io) = tokio::io::duplex(64 * 1024);
    let server = AsepriteMcpServer::new();
    let server_task = tokio::spawn(async move {
        let running = server.serve(server_io).await.expect("servidor");
        let _ = running.waiting().await;
    });
    let client = TestMcpClient.serve(client_io).await.expect("cliente");

    let tools = client.list_all_tools().await.expect("listar");
    let canvas = [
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
    ];
    let names: HashSet<_> = tools.iter().map(|tool| tool.name.to_string()).collect();
    for name in canvas {
        assert!(names.contains(name), "falta la herramienta {name}");
        let tool = tools.iter().find(|tool| tool.name == name).expect(name);
        let description = tool.description.as_deref().unwrap_or("");
        assert!(
            description.len() > 40,
            "descripción de {name} demasiado corta: {description}"
        );
        let schema = serde_json::to_value(tool.input_schema.as_ref()).expect("esquema");
        assert!(
            schema
                .get("properties")
                .and_then(Value::as_object)
                .is_some(),
            "esquema de {name} sin propiedades: {schema}"
        );
    }

    let create = tools
        .iter()
        .find(|tool| tool.name == "create_canvas")
        .unwrap();
    let schema = serde_json::to_value(create.input_schema.as_ref()).unwrap();
    let props = schema["properties"].as_object().unwrap();
    for key in ["width", "height", "filename"] {
        assert!(props.contains_key(key), "create_canvas no documenta {key}");
    }
    let width_desc = props["width"]["description"].as_str().unwrap_or("");
    assert!(width_desc.contains("píxeles"), "{width_desc}");

    let dir = std::env::temp_dir().join(format!("aseprite-mcp-canvas-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");

    let bad_size = client
        .call_tool(
            CallToolRequestParams::new("create_canvas").with_arguments(
                json!({
                    "width": 0,
                    "height": 8,
                    "filename": dir.join("vacio.aseprite").to_string_lossy(),
                })
                .as_object()
                .cloned()
                .unwrap(),
            ),
        )
        .await
        .expect("create_canvas inválido");
    assert_eq!(bad_size.is_error, Some(true));
    assert!(text_of(&bad_size).contains("1 y 65535"));

    let traversal = client
        .call_tool(
            CallToolRequestParams::new("create_canvas").with_arguments(
                json!({
                    "width": 8,
                    "height": 8,
                    "filename": dir.join("..").join("fuera.aseprite").to_string_lossy(),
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

    let missing = client
        .call_tool(
            CallToolRequestParams::new("add_layer").with_arguments(
                json!({
                    "filename": dir.join("no-esta.aseprite").to_string_lossy(),
                    "layer_name": "Sombra",
                })
                .as_object()
                .cloned()
                .unwrap(),
            ),
        )
        .await
        .expect("add_layer");
    assert_eq!(missing.is_error, Some(true));
    assert!(text_of(&missing).contains("No existe el archivo"));

    let source = dir.join("origen.aseprite");
    let dest = dir.join("copia.aseprite");
    std::fs::write(&source, fixture()).expect("origen");
    let copied = client
        .call_tool(
            CallToolRequestParams::new("copy_sprite").with_arguments(
                json!({
                    "filename": source.to_string_lossy(),
                    "output_filename": dest.to_string_lossy(),
                })
                .as_object()
                .cloned()
                .unwrap(),
            ),
        )
        .await
        .expect("copy_sprite");
    assert_ne!(copied.is_error, Some(true), "{}", text_of(&copied));
    let copy_json: Value = serde_json::from_str(&text_of(&copied)).expect("json de copia");
    assert!(copy_json["snapshot_id"].is_string());
    assert_eq!(copy_json["pixeles_cambiados"], 1);
    let parsed = SpriteFile::from_path(&dest).expect("leer copia");
    assert_eq!(parsed.width, 4);
    assert!(parsed.find_layer("Heroe").is_some());

    let again = client
        .call_tool(
            CallToolRequestParams::new("copy_sprite").with_arguments(
                json!({
                    "filename": source.to_string_lossy(),
                    "output_filename": dest.to_string_lossy(),
                    "overwrite": false,
                })
                .as_object()
                .cloned()
                .unwrap(),
            ),
        )
        .await
        .expect("copy repetida");
    assert_eq!(again.is_error, Some(true));
    assert!(text_of(&again).contains("ya existe"));

    let created = dir.join("nuevo.aseprite");
    let create_res = client
        .call_tool(
            CallToolRequestParams::new("create_canvas").with_arguments(
                json!({
                    "width": 8,
                    "height": 8,
                    "filename": created.to_string_lossy(),
                    "color_mode": "rgba",
                })
                .as_object()
                .cloned()
                .unwrap(),
            ),
        )
        .await
        .expect("create_canvas");
    let create_text = text_of(&create_res);
    if create_res.is_error == Some(true) {
        assert!(
            create_text.contains("No se encontró Aseprite"),
            "error inesperado al crear lienzo: {create_text}"
        );
    } else {
        let sprite = SpriteFile::from_path(&created).expect("lienzo creado");
        assert_eq!(sprite.width, 8);
        assert_eq!(sprite.height, 8);
    }

    client.cancel().await.expect("cerrar cliente");
    server_task.abort();
    let _ = std::fs::remove_dir_all(&dir);
}
