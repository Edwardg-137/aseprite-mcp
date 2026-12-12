//! Catálogo y contrato JSON de las herramientas de knowledge.
//!
//! El servidor de esta prueba apunta a un directorio temporal. No crea ni lee
//! el knowledge real del usuario, y no llama a Aseprite.

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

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

fn json_of(result: &rmcp::model::CallToolResult) -> Value {
    serde_json::from_str(&text_of(result)).unwrap_or(Value::Null)
}

struct TempRoot(PathBuf);

impl TempRoot {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "aseprite-mcp-knowledge-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("reloj")
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("carpeta temporal");
        Self(path)
    }
}

impl Drop for TempRoot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[tokio::test]
async fn el_servidor_expone_el_motor_de_documentos() {
    let root = TempRoot::new();
    let (server_io, client_io) = tokio::io::duplex(64 * 1024);
    let server = AsepriteMcpServer::with_knowledge_root(&root.0);
    let server_task = tokio::spawn(async move {
        let running = server.serve(server_io).await.expect("servidor");
        let _ = running.waiting().await;
    });
    let client = TestMcpClient.serve(client_io).await.expect("cliente");

    let tools = client.list_all_tools().await.expect("listar");
    assert_eq!(
        tools.len(),
        71,
        "el catálogo debe sumar las seis herramientas de knowledge"
    );
    let names: HashSet<_> = tools.iter().map(|tool| tool.name.to_string()).collect();
    for name in [
        "list_knowledge",
        "get_knowledge",
        "save_skill",
        "save_project_guide",
        "animation_workflow_guide",
        "view_reference",
    ] {
        assert!(names.contains(name), "falta {name}");
        let tool = tools.iter().find(|tool| tool.name == name).unwrap();
        let description = tool.description.as_deref().unwrap_or("");
        assert!(description.len() > 40, "descripción corta de {name}");
    }
    assert!(!names.contains("get_skill"));
    assert!(!names.contains("get_project_context"));
    assert!(!names.contains("create_project"));

    let listed = client
        .call_tool(CallToolRequestParams::new("list_knowledge"))
        .await
        .expect("listar knowledge");
    assert_ne!(listed.is_error, Some(true), "{}", text_of(&listed));
    let listed_json = json_of(&listed);
    assert_eq!(listed_json["cantidad_skills"], 4);
    assert!(
        listed_json["raiz"]
            .as_str()
            .unwrap()
            .contains(root.0.file_name().unwrap().to_string_lossy().as_ref())
    );
    let skills = listed_json["skills"].as_array().unwrap();
    assert!(skills.iter().any(|skill| {
        skill["slug"] == "character" && skill["titulo"] == "Animación de personajes"
    }));
    assert!(root.0.join("skills").join("character.md").is_file());

    let character = client
        .call_tool(
            CallToolRequestParams::new("get_knowledge").with_arguments(
                json!({ "skill_name": "character", "include_linked": false })
                    .as_object()
                    .cloned()
                    .unwrap(),
            ),
        )
        .await
        .expect("leer character");
    assert_ne!(character.is_error, Some(true), "{}", text_of(&character));
    let character_json = json_of(&character);
    assert_eq!(character_json["documentos"][0]["rol"], "principal");
    assert_eq!(character_json["documentos"][0]["slug"], "character");
    assert!(
        character_json["documentos"][0]["cuerpo"]
            .as_str()
            .unwrap()
            .contains("erase_region")
    );

    let empty = client
        .call_tool(CallToolRequestParams::new("get_knowledge"))
        .await
        .expect("sin destino");
    assert_eq!(empty.is_error, Some(true));
    assert!(text_of(&empty).contains("skill_name o project"));

    let both = client
        .call_tool(
            CallToolRequestParams::new("get_knowledge").with_arguments(
                json!({ "skill_name": "idle", "project": "juego" })
                    .as_object()
                    .cloned()
                    .unwrap(),
            ),
        )
        .await
        .expect("ambos");
    assert_eq!(both.is_error, Some(true));
    assert!(text_of(&both).contains("no los dos"));

    let traversal = client
        .call_tool(
            CallToolRequestParams::new("get_knowledge").with_arguments(
                json!({ "skill_name": "../secreto" })
                    .as_object()
                    .cloned()
                    .unwrap(),
            ),
        )
        .await
        .expect("traversal");
    assert_eq!(traversal.is_error, Some(true));
    assert!(text_of(&traversal).contains(".."));

    let depth = client
        .call_tool(
            CallToolRequestParams::new("get_knowledge").with_arguments(
                json!({ "skill_name": "idle", "max_depth": -1 })
                    .as_object()
                    .cloned()
                    .unwrap(),
            ),
        )
        .await
        .expect("profundidad");
    assert_eq!(depth.is_error, Some(true));
    assert!(text_of(&depth).contains("max_depth"));

    let bad_kind = client
        .call_tool(
            CallToolRequestParams::new("list_knowledge")
                .with_arguments(json!({ "kind": "nope" }).as_object().cloned().unwrap()),
        )
        .await
        .expect("kind");
    assert_eq!(bad_kind.is_error, Some(true));
    assert!(text_of(&bad_kind).contains("kind"));

    let saved = client
        .call_tool(
            CallToolRequestParams::new("save_skill").with_arguments(
                json!({
                    "skill_name": "salto_base",
                    "title": "Salto Base",
                    "tags": "salto",
                    "linked_skills": "character",
                    "content": "Agacharse antes de despegar."
                })
                .as_object()
                .cloned()
                .unwrap(),
            ),
        )
        .await
        .expect("guardar");
    assert_ne!(saved.is_error, Some(true), "{}", text_of(&saved));
    let saved_json = json_of(&saved);
    assert_eq!(saved_json["slug"], "salto_base");
    assert_eq!(saved_json["referencias"], 0);
    assert!(saved_json["mensaje"].as_str().unwrap().contains("guardada"));

    let again = client
        .call_tool(
            CallToolRequestParams::new("save_skill").with_arguments(
                json!({
                    "skill_name": "salto_base",
                    "content": "otro",
                    "overwrite": false
                })
                .as_object()
                .cloned()
                .unwrap(),
            ),
        )
        .await
        .expect("overwrite");
    assert_eq!(again.is_error, Some(true));
    assert!(text_of(&again).contains("overwrite"));

    let guide = client
        .call_tool(
            CallToolRequestParams::new("save_project_guide").with_arguments(
                json!({
                    "project": "juego3",
                    "target": "correr",
                    "title": "Correr",
                    "content": "Ciclo de cuatro frames.",
                    "linked_skills": "salto_base"
                })
                .as_object()
                .cloned()
                .unwrap(),
            ),
        )
        .await
        .expect("guía");
    assert_ne!(guide.is_error, Some(true), "{}", text_of(&guide));
    assert!(
        root.0
            .join("projects")
            .join("juego3")
            .join("project.md")
            .is_file()
    );
    assert!(
        root.0
            .join("projects")
            .join("juego3")
            .join("correr.md")
            .is_file()
    );

    let project = client
        .call_tool(
            CallToolRequestParams::new("get_knowledge").with_arguments(
                json!({
                    "project": "juego3",
                    "target": "correr",
                    "include_linked": true,
                    "max_depth": 1
                })
                .as_object()
                .cloned()
                .unwrap(),
            ),
        )
        .await
        .expect("proyecto");
    assert_ne!(project.is_error, Some(true), "{}", text_of(&project));
    let project_json = json_of(&project);
    let bodies = project_json["documentos"]
        .as_array()
        .unwrap()
        .iter()
        .map(|doc| doc["cuerpo"].as_str().unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(bodies.contains("Ciclo de cuatro frames."));
    assert!(bodies.contains("Agacharse antes de despegar."));
    assert!(bodies.contains("Contexto general del proyecto"));

    let workflow = client
        .call_tool(
            CallToolRequestParams::new("animation_workflow_guide")
                .with_arguments(json!({ "use_case": "idle" }).as_object().cloned().unwrap()),
        )
        .await
        .expect("flujo");
    assert_ne!(workflow.is_error, Some(true), "{}", text_of(&workflow));
    let workflow_json = json_of(&workflow);
    assert_eq!(workflow_json["caso"], "idle");
    assert_eq!(workflow_json["slug"], "idle");
    assert!(
        workflow_json["cuerpo"]
            .as_str()
            .unwrap()
            .contains("pingpong")
    );

    let _ = client.cancel().await;
    server_task.abort();
}

#[tokio::test]
async fn view_reference_devuelve_json_y_png() {
    let root = TempRoot::new();
    let png = root.0.join("pose.png");
    image::RgbaImage::from_pixel(4, 4, image::Rgba([0, 180, 40, 255]))
        .save(&png)
        .expect("png");

    let (server_io, client_io) = tokio::io::duplex(64 * 1024);
    let server = AsepriteMcpServer::with_knowledge_root(&root.0);
    let server_task = tokio::spawn(async move {
        let running = server.serve(server_io).await.expect("servidor");
        let _ = running.waiting().await;
    });
    let client = TestMcpClient.serve(client_io).await.expect("cliente");

    let seen = client
        .call_tool(
            CallToolRequestParams::new("view_reference").with_arguments(
                json!({ "reference_path": png.to_str().unwrap() })
                    .as_object()
                    .cloned()
                    .unwrap(),
            ),
        )
        .await
        .expect("ver referencia");
    assert_ne!(seen.is_error, Some(true), "{}", text_of(&seen));
    assert_eq!(seen.content.len(), 2);
    let body = json_of(&seen);
    assert_eq!(body["tipo"], "imagen");
    assert_eq!(body["formato"], "png");
    assert_eq!(body["ancho"], 4);
    assert_eq!(body["alto"], 4);
    assert_eq!(body["cantidad_frames"], 1);
    assert!(
        body["colores"]
            .as_array()
            .unwrap()
            .iter()
            .any(|color| color == "#00B428")
    );
    let image = seen.content[1].as_image().expect("imagen");
    assert_eq!(image.mime_type, "image/png");
    assert!(!image.data.is_empty());

    let missing = client
        .call_tool(
            CallToolRequestParams::new("view_reference").with_arguments(
                json!({ "reference_path": r"..\fuera.png" })
                    .as_object()
                    .cloned()
                    .unwrap(),
            ),
        )
        .await
        .expect("ruta invalida");
    assert_eq!(missing.is_error, Some(true));
    assert!(text_of(&missing).contains(".."));

    let _ = client.cancel().await;
    server_task.abort();
}
