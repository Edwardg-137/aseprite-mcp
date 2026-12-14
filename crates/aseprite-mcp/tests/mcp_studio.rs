//! Live Studio local: el headless no escucha, el puerto ocupado cede el sitio
//! y el WebSocket recibe el `MutationEvent` del mismo bus.

use std::net::Ipv4Addr;
use std::time::Duration;

use aseprite_format::{ColorMode, LayerSpec, SpriteBuilder, TagDirection};
use aseprite_mcp::AsepriteMcpServer;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use rmcp::{
    ClientHandler, ServiceExt,
    model::{CallToolRequestParams, ClientCapabilities, ClientConfig, Implementation},
};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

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

async fn puerto_libre() -> u16 {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .expect("puerto libre");
    listener.local_addr().expect("dirección").port()
}

#[tokio::test]
async fn el_mcp_headless_no_abre_el_puerto() {
    let port = puerto_libre().await;
    let (server_io, client_io) = tokio::io::duplex(64 * 1024);
    let server = AsepriteMcpServer::with_studio_port(port);
    let server_task = tokio::spawn(async move {
        let running = server.serve(server_io).await.expect("servidor");
        let _ = running.waiting().await;
    });
    let client = TestMcpClient.serve(client_io).await.expect("cliente");

    let status = client
        .call_tool(
            CallToolRequestParams::new("studio_control")
                .with_arguments(json!({ "action": "status" }).as_object().cloned().unwrap()),
        )
        .await
        .expect("status");
    assert_ne!(status.is_error, Some(true), "{}", text_of(&status));
    let body: Value = serde_json::from_str(&text_of(&status)).unwrap();
    assert_eq!(body["activo"], false);

    TcpListener::bind((Ipv4Addr::LOCALHOST, port))
        .await
        .expect("el modo headless ocupó el puerto");

    let _ = client.cancel().await;
    server_task.abort();
}

#[tokio::test]
async fn el_estudio_cede_el_puerto_ocupado_y_el_websocket_recibe_la_mutacion() {
    let (ocupado, preferido) = {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .expect("puerto ocupado");
        let port = listener.local_addr().expect("dirección").port();
        (listener, port)
    };

    let (server_io, client_io) = tokio::io::duplex(64 * 1024);
    let server = AsepriteMcpServer::with_studio_port(preferido);
    let server_task = tokio::spawn(async move {
        let running = server.serve(server_io).await.expect("servidor");
        let _ = running.waiting().await;
    });
    let client = TestMcpClient.serve(client_io).await.expect("cliente");

    let tools = client.list_all_tools().await.expect("listar");
    let tool = tools
        .iter()
        .find(|tool| tool.name == "studio_control")
        .expect("falta studio_control");
    let description = tool.description.as_deref().unwrap_or("");
    assert!(description.len() > 40, "descripción corta: {description}");
    let props = serde_json::to_value(tool.input_schema.as_ref()).unwrap();
    assert!(props["properties"].get("action").is_some());
    for name in ["list_snapshots", "revert_snapshot"] {
        assert!(
            tools.iter().any(|tool| tool.name == name),
            "{name} debe seguir siendo una herramienta aparte"
        );
    }

    let opened = client
        .call_tool(
            CallToolRequestParams::new("studio_control")
                .with_arguments(json!({ "action": "open" }).as_object().cloned().unwrap()),
        )
        .await
        .expect("abrir");
    assert_ne!(opened.is_error, Some(true), "{}", text_of(&opened));
    let body: Value = serde_json::from_str(&text_of(&opened)).unwrap();
    assert_eq!(body["activo"], true);
    let port = body["puerto"].as_u64().expect("puerto") as u16;
    assert_ne!(port, preferido, "debe saltar el puerto ocupado");
    let url = body["url"].as_str().expect("url");
    assert_eq!(url, format!("http://127.0.0.1:{port}/"));
    assert_eq!(ocupado.local_addr().expect("ocupado").port(), preferido);

    let pagina = leer_pagina(port).await;
    assert!(
        pagina.starts_with("HTTP/1.1 200"),
        "la página no respondió 200: {pagina}"
    );
    assert!(pagina.contains("Live Studio"));
    assert!(pagina.contains("/ws"));
    assert!(pagina.contains("Cuadrícula"));
    assert!(pagina.contains("max=\"32\""));
    assert!(pagina.contains("Piel de cebolla"));
    assert!(pagina.contains("Restaurar"));
    assert!(pagina.contains("Máscara"));
    assert!(pagina.contains("Knowledge"));
    assert!(pagina.contains("id=\"cuerpo\""));
    assert!(pagina.contains("id=\"grafo\""));
    assert!(pagina.contains("data-soltar=\"referencia\""));
    assert!(pagina.contains("Vista del agente"));
    assert!(pagina.contains("id=\"vista-hoja\""));
    assert!(pagina.contains("Abrir en Aseprite"));
    assert!(pagina.contains("id=\"aviso-aseprite\""));
    assert!(pagina.contains("No guardes desde Aseprite mientras el agente esté dibujando."));

    let mut socket = conectar_eventos(port).await;

    let dir = std::env::temp_dir().join(format!(
        "aseprite-mcp-studio-{}-{preferido}",
        std::process::id()
    ));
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

    let evento = tokio::time::timeout(Duration::from_secs(5), leer_texto(&mut socket))
        .await
        .expect("el websocket no envió la mutación");
    assert!(
        evento.contains("\"tool\":\"copy_sprite\""),
        "evento inesperado: {evento}"
    );

    let again = client
        .call_tool(
            CallToolRequestParams::new("studio_control")
                .with_arguments(json!({ "action": "open" }).as_object().cloned().unwrap()),
        )
        .await
        .expect("abrir otra vez");
    assert_ne!(again.is_error, Some(true), "{}", text_of(&again));
    let again_body: Value = serde_json::from_str(&text_of(&again)).unwrap();
    assert_eq!(again_body["puerto"], port);

    let bad = client
        .call_tool(
            CallToolRequestParams::new("studio_control")
                .with_arguments(json!({ "action": "revert" }).as_object().cloned().unwrap()),
        )
        .await
        .expect("acción ajena");
    assert_eq!(bad.is_error, Some(true));
    assert!(text_of(&bad).contains("open"));

    let status = client
        .call_tool(
            CallToolRequestParams::new("studio_control")
                .with_arguments(json!({ "action": "status" }).as_object().cloned().unwrap()),
        )
        .await
        .expect("la sesión MCP sigue");
    assert_ne!(status.is_error, Some(true), "{}", text_of(&status));
    let status_body: Value = serde_json::from_str(&text_of(&status)).unwrap();
    assert_eq!(status_body["puerto"], port);

    let _ = std::fs::remove_dir_all(&dir);
    drop(ocupado);
    drop(socket);
    let _ = client.cancel().await;
    server_task.abort();
}

#[tokio::test]
async fn abrir_por_el_websocket_compone_el_lienzo_y_una_ruta_mala_no_cierra_la_sesion() {
    let port = puerto_libre().await;
    let (server_io, client_io) = tokio::io::duplex(64 * 1024);
    let server = AsepriteMcpServer::with_studio_port(port);
    let server_task = tokio::spawn(async move {
        let running = server.serve(server_io).await.expect("servidor");
        let _ = running.waiting().await;
    });
    let client = TestMcpClient.serve(client_io).await.expect("cliente");
    let opened = client
        .call_tool(
            CallToolRequestParams::new("studio_control")
                .with_arguments(json!({ "action": "open" }).as_object().cloned().unwrap()),
        )
        .await
        .expect("abrir estudio");
    assert_ne!(opened.is_error, Some(true), "{}", text_of(&opened));
    let body: Value = serde_json::from_str(&text_of(&opened)).unwrap();
    let studio_port = body["puerto"].as_u64().unwrap() as u16;

    let dir = std::env::temp_dir().join(format!(
        "aseprite-mcp-lienzo-ws-{}-{studio_port}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let sprite = dir.join("hero.aseprite");
    std::fs::write(&sprite, sprite_de_dos_capas()).unwrap();

    let mut socket = conectar_eventos(studio_port).await;
    enviar_texto(
        &mut socket,
        &json!({ "abrir": sprite.to_string_lossy() }).to_string(),
    )
    .await;
    let lienzo = leer_tipo(&mut socket, "lienzo").await;
    let doc: Value = serde_json::from_str(&lienzo).unwrap();
    assert_eq!(doc["ancho"], 2);
    assert_eq!(doc["etiquetas"][0]["direccion"], "pingpong");
    assert_eq!(primer_pixel(&doc), [0, 0, 255, 255]);

    enviar_texto(&mut socket, &json!({ "capa": "Fondo" }).to_string()).await;
    let aislado = leer_tipo(&mut socket, "lienzo").await;
    let doc: Value = serde_json::from_str(&aislado).unwrap();
    assert_eq!(doc["capa"], "Fondo");
    assert_eq!(primer_pixel(&doc), [255, 0, 0, 255]);

    enviar_texto(&mut socket, r#"{"abrir":"../secreto.aseprite"}"#).await;
    let error = leer_tipo(&mut socket, "error").await;
    assert!(error.contains(".."), "{error}");

    enviar_texto(
        &mut socket,
        &json!({ "abrir": sprite.to_string_lossy() }).to_string(),
    )
    .await;
    let otra = leer_tipo(&mut socket, "lienzo").await;
    assert!(otra.contains("\"ancho\":2"), "{otra}");

    let _ = std::fs::remove_dir_all(&dir);
    drop(socket);
    let _ = client.cancel().await;
    server_task.abort();
}

#[tokio::test]
async fn abrir_en_aseprite_ignora_la_ruta_del_cliente_y_el_socket_sigue() {
    let port = puerto_libre().await;
    let (server_io, client_io) = tokio::io::duplex(64 * 1024);
    let server = AsepriteMcpServer::with_studio_port(port);
    let server_task = tokio::spawn(async move {
        let running = server.serve(server_io).await.expect("servidor");
        let _ = running.waiting().await;
    });
    let client = TestMcpClient.serve(client_io).await.expect("cliente");
    let opened = client
        .call_tool(
            CallToolRequestParams::new("studio_control")
                .with_arguments(json!({ "action": "open" }).as_object().cloned().unwrap()),
        )
        .await
        .expect("abrir estudio");
    assert_ne!(opened.is_error, Some(true), "{}", text_of(&opened));
    let body: Value = serde_json::from_str(&text_of(&opened)).unwrap();
    let studio_port = body["puerto"].as_u64().unwrap() as u16;

    let dir = std::env::temp_dir().join(format!(
        "aseprite-mcp-escritorio-{}-{studio_port}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let sprite = dir.join("hero.aseprite");
    std::fs::write(&sprite, sprite_plano([0, 0, 255, 255])).unwrap();

    let mut socket = conectar_eventos(studio_port).await;
    enviar_texto(
        &mut socket,
        r#"{"escritorio":"C:/Windows/System32/notepad.exe"}"#,
    )
    .await;
    let sin_archivo = leer_tipo(&mut socket, "error").await;
    assert!(sin_archivo.contains("Abre un .aseprite"), "{sin_archivo}");
    assert!(!sin_archivo.contains("notepad"), "{sin_archivo}");

    enviar_texto(
        &mut socket,
        &json!({ "abrir": sprite.to_string_lossy() }).to_string(),
    )
    .await;
    let lienzo = leer_tipo(&mut socket, "lienzo").await;
    assert!(lienzo.contains("\"ancho\":2"), "{lienzo}");

    std::fs::remove_file(&sprite).unwrap();
    enviar_texto(
        &mut socket,
        r#"{"escritorio":"C:/Windows/System32/notepad.exe"}"#,
    )
    .await;
    let falta = leer_tipo(&mut socket, "error").await;
    assert!(falta.contains("No se encontró"), "{falta}");
    assert!(falta.contains("hero.aseprite"), "{falta}");
    assert!(!falta.contains("notepad"), "{falta}");

    std::fs::write(&sprite, sprite_plano([0, 0, 255, 255])).unwrap();
    enviar_texto(
        &mut socket,
        &json!({ "abrir": sprite.to_string_lossy() }).to_string(),
    )
    .await;
    let otra = leer_tipo(&mut socket, "lienzo").await;
    assert!(otra.contains("\"ancho\":2"), "{otra}");

    let _ = std::fs::remove_dir_all(&dir);
    drop(socket);
    let _ = client.cancel().await;
    server_task.abort();
}

fn sprite_de_dos_capas() -> Vec<u8> {
    let mut builder = SpriteBuilder::new(2, 2, ColorMode::Rgba);
    let fondo = builder.add_layer(LayerSpec::image("Fondo"));
    let tinta = builder.add_layer(LayerSpec::image("Tinta"));
    let primero = builder.add_frame(100);
    let segundo = builder.add_frame(50);
    let rojo = [255u8, 0, 0, 255].repeat(4);
    let verde = [0u8, 255, 0, 255].repeat(4);
    builder.add_compressed_cel(primero, fondo, 0, 0, 2, 2, 255, 0, &rojo);
    builder.add_compressed_cel(primero, tinta, 0, 0, 1, 1, 255, 0, &[0, 0, 255, 255]);
    builder.add_compressed_cel(segundo, fondo, 0, 0, 2, 2, 255, 0, &verde);
    builder.add_tag("idle", 1, 2, TagDirection::PingPong);
    builder.build()
}

fn primer_pixel(doc: &Value) -> [u8; 4] {
    let rgba = doc["frames"][0]["rgba"].as_str().unwrap();
    let bytes = BASE64_STANDARD.decode(rgba).unwrap();
    bytes[0..4].try_into().unwrap()
}

async fn enviar_texto(stream: &mut TcpStream, text: &str) {
    let payload = text.as_bytes();
    let mut frame = vec![0x81];
    if payload.len() < 126 {
        frame.push(0x80 | payload.len() as u8);
    } else {
        frame.push(0x80 | 126);
        frame.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    }
    let mask = [1u8, 2, 3, 4];
    frame.extend_from_slice(&mask);
    frame.extend(
        payload
            .iter()
            .enumerate()
            .map(|(index, byte)| byte ^ mask[index % 4]),
    );
    stream.write_all(&frame).await.expect("enviar");
    stream.flush().await.expect("vaciar");
}

async fn leer_tipo(stream: &mut TcpStream, tipo: &str) -> String {
    let marca = format!("\"tipo\":\"{tipo}\"");
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let text = leer_texto(stream).await;
            if text.contains(&marca) {
                return text;
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("no llegó un mensaje {tipo}"))
}

async fn juntar(stream: &mut TcpStream, total: Duration) -> Vec<String> {
    let inicio = tokio::time::Instant::now();
    let mut vistos = Vec::new();
    while inicio.elapsed() < total {
        let resta = total.saturating_sub(inicio.elapsed());
        match tokio::time::timeout(resta, leer_texto(stream)).await {
            Ok(text) => vistos.push(text),
            Err(_) => break,
        }
    }
    vistos
}

#[tokio::test]
async fn comparar_un_paso_marca_el_pixel_y_restaurar_devuelve_el_archivo() {
    let port = puerto_libre().await;
    let (server_io, client_io) = tokio::io::duplex(64 * 1024);
    let server = AsepriteMcpServer::with_studio_port(port);
    let server_task = tokio::spawn(async move {
        let running = server.serve(server_io).await.expect("servidor");
        let _ = running.waiting().await;
    });
    let client = TestMcpClient.serve(client_io).await.expect("cliente");
    let opened = client
        .call_tool(
            CallToolRequestParams::new("studio_control")
                .with_arguments(json!({ "action": "open" }).as_object().cloned().unwrap()),
        )
        .await
        .expect("abrir estudio");
    assert_ne!(opened.is_error, Some(true), "{}", text_of(&opened));
    let body: Value = serde_json::from_str(&text_of(&opened)).unwrap();
    let studio_port = body["puerto"].as_u64().unwrap() as u16;

    let dir = std::env::temp_dir().join(format!(
        "aseprite-mcp-historial-{}-{studio_port}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let origen = dir.join("nuevo.aseprite");
    let destino = dir.join("hero.aseprite");
    let rojo = sprite_plano([255, 0, 0, 255]);
    std::fs::write(&destino, &rojo).unwrap();
    std::fs::write(&origen, sprite_con_pixel_azul()).unwrap();

    let mut socket = conectar_eventos(studio_port).await;
    let copied = client
        .call_tool(
            CallToolRequestParams::new("copy_sprite").with_arguments(
                json!({
                    "filename": origen.to_string_lossy(),
                    "output_filename": destino.to_string_lossy(),
                    "overwrite": true
                })
                .as_object()
                .cloned()
                .unwrap(),
            ),
        )
        .await
        .expect("copiar");
    assert_ne!(copied.is_error, Some(true), "{}", text_of(&copied));

    let evento = tokio::time::timeout(Duration::from_secs(5), leer_texto(&mut socket))
        .await
        .expect("sin mutación");
    let doc: Value = serde_json::from_str(&evento).expect(&evento);
    let id = doc["snapshot_id"].as_str().expect("snapshot");
    assert_eq!(doc["tool"], "copy_sprite");

    enviar_texto(
        &mut socket,
        &json!({ "comparar": id, "ruta": destino.to_string_lossy() }).to_string(),
    )
    .await;
    let comparado = leer_tipo(&mut socket, "comparacion").await;
    let doc: Value = serde_json::from_str(&comparado).unwrap();
    assert_eq!(pixel_de(&doc["antes"][0]["rgba"], 0), [255, 0, 0, 255]);
    assert_eq!(pixel_de(&doc["despues"][0]["rgba"], 0), [0, 0, 255, 255]);
    assert_eq!(pixel_de(&doc["mascara"][0]["rgba"], 0), [255, 0, 255, 255]);
    assert_eq!(pixel_de(&doc["mascara"][0]["rgba"], 1), [0, 0, 0, 0]);

    enviar_texto(
        &mut socket,
        &json!({ "restaurar": id, "ruta": destino.to_string_lossy() }).to_string(),
    )
    .await;
    let restaurado = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let text = leer_texto(&mut socket).await;
            if text.contains("\"tool\":\"revert_snapshot\"") {
                return text;
            }
        }
    })
    .await
    .expect("no llegó la restauración");
    assert!(restaurado.contains("\"success\":true"), "{restaurado}");
    assert_eq!(std::fs::read(&destino).unwrap(), rojo);

    let _ = std::fs::remove_dir_all(&dir);
    drop(socket);
    let _ = client.cancel().await;
    server_task.abort();
}

#[tokio::test]
async fn el_editor_lista_una_skill_y_guarda_el_markdown_sin_frontmatter_a_mano() {
    let port = puerto_libre().await;
    let root = std::env::temp_dir().join(format!(
        "aseprite-mcp-knowledge-ui-{}-{port}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    let (server_io, client_io) = tokio::io::duplex(64 * 1024);
    let server = AsepriteMcpServer::with_studio_port_and_knowledge(port, &root);
    let server_task = tokio::spawn(async move {
        let running = server.serve(server_io).await.expect("servidor");
        let _ = running.waiting().await;
    });
    let client = TestMcpClient.serve(client_io).await.expect("cliente");
    let opened = client
        .call_tool(
            CallToolRequestParams::new("studio_control")
                .with_arguments(json!({ "action": "open" }).as_object().cloned().unwrap()),
        )
        .await
        .expect("abrir estudio");
    assert_ne!(opened.is_error, Some(true), "{}", text_of(&opened));
    let body: Value = serde_json::from_str(&text_of(&opened)).unwrap();
    let studio_port = body["puerto"].as_u64().unwrap() as u16;
    let mut socket = conectar_eventos(studio_port).await;

    enviar_texto(&mut socket, r#"{"conocimiento":"listar"}"#).await;
    let lista = leer_tipo(&mut socket, "conocimiento").await;
    let doc: Value = serde_json::from_str(&lista).unwrap();
    assert_eq!(doc["accion"], "lista");
    assert!(
        doc["skills"]
            .as_array()
            .unwrap()
            .iter()
            .any(|skill| skill["slug"] == "character"),
        "{lista}"
    );

    enviar_texto(
        &mut socket,
        r#"{"conocimiento":"leer","clase":"skill","nombre":"character"}"#,
    )
    .await;
    let leido = leer_tipo(&mut socket, "conocimiento").await;
    let doc: Value = serde_json::from_str(&leido).unwrap();
    assert_eq!(doc["accion"], "documento");
    assert_eq!(doc["titulo"], "Animación de personajes");
    assert!(doc["cuerpo"].as_str().unwrap().contains("poses clave"));
    assert!(doc["skills"].as_str().unwrap().contains("idle"));

    enviar_texto(&mut socket, r#"{"conocimiento":"grafo"}"#).await;
    let red = leer_tipo(&mut socket, "conocimiento").await;
    let doc: Value = serde_json::from_str(&red).unwrap();
    assert_eq!(doc["accion"], "grafo");
    assert!(
        doc["aristas"]
            .as_array()
            .unwrap()
            .iter()
            .any(|edge| { edge["desde"] == "skill:character" && edge["hacia"] == "skill:idle" }),
        "{red}"
    );

    enviar_texto(
        &mut socket,
        r#"{"conocimiento":"guardar","clase":"skill","nombre":"nota","titulo":"Nota de estudio","etiquetas":"prueba","skills":"character","refs":"","cuerpo":"Hola [[character]]"}"#,
    )
    .await;
    let guardado = leer_tipo(&mut socket, "conocimiento").await;
    let doc: Value = serde_json::from_str(&guardado).unwrap();
    assert_eq!(doc["accion"], "guardado");
    assert_eq!(doc["slug"], "nota");
    let archivo = std::fs::read_to_string(root.join("skills").join("nota.md")).unwrap();
    assert!(archivo.contains("title: \"Nota de estudio\""), "{archivo}");
    assert!(archivo.contains("skills: [character]"), "{archivo}");
    assert!(archivo.contains("Hola [[character]]"), "{archivo}");

    enviar_texto(
        &mut socket,
        r#"{"conocimiento":"leer","clase":"skill","nombre":"../nota"}"#,
    )
    .await;
    let error = leer_tipo(&mut socket, "error").await;
    assert!(error.contains(".."), "{error}");

    drop(socket);
    let _ = client.cancel().await;
    server_task.abort();
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn soltar_un_png_en_la_skill_escribe_refs_y_el_socket_sigue() {
    let port = puerto_libre().await;
    let root =
        std::env::temp_dir().join(format!("aseprite-mcp-soltar-{}-{port}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (server_io, client_io) = tokio::io::duplex(64 * 1024);
    let server = AsepriteMcpServer::with_studio_port_and_knowledge(port, &root);
    let server_task = tokio::spawn(async move {
        let running = server.serve(server_io).await.expect("servidor");
        let _ = running.waiting().await;
    });
    let client = TestMcpClient.serve(client_io).await.expect("cliente");
    let opened = client
        .call_tool(
            CallToolRequestParams::new("studio_control")
                .with_arguments(json!({ "action": "open" }).as_object().cloned().unwrap()),
        )
        .await
        .expect("abrir estudio");
    assert_ne!(opened.is_error, Some(true), "{}", text_of(&opened));
    let body: Value = serde_json::from_str(&text_of(&opened)).unwrap();
    let studio_port = body["puerto"].as_u64().unwrap() as u16;
    let pagina = leer_pagina(studio_port).await;
    assert!(pagina.contains("Live Studio"));
    assert!(pagina.contains("/ws"));
    assert!(pagina.contains("Cuadrícula"));
    assert!(pagina.contains("max=\"32\""));
    assert!(pagina.contains("Piel de cebolla"));
    assert!(pagina.contains("Restaurar"));
    assert!(pagina.contains("Máscara"));
    assert!(pagina.contains("Knowledge"));
    assert!(pagina.contains("id=\"cuerpo\""));
    assert!(pagina.contains("id=\"grafo\""));
    assert!(pagina.contains("data-soltar=\"referencia\""));
    assert!(pagina.contains("Vista del agente"));
    assert!(pagina.contains("id=\"vista-hoja\""));
    assert!(pagina.contains("Abrir en Aseprite"));
    assert!(pagina.contains("id=\"aviso-aseprite\""));

    let mut socket = conectar_eventos(studio_port).await;
    let png = b"\x89PNG\r\n\x1a\npunto";
    let puesto = post_referencia(
        studio_port,
        "clase=skill&nombre=nota&destino=&archivo=punto.png",
        png,
    )
    .await;
    let doc: Value = serde_json::from_str(cuerpo_http(&puesto).trim()).unwrap_or_else(|_| {
        panic!("respuesta inesperada: {puesto}");
    });
    assert_eq!(doc["tipo"], "conocimiento");
    assert_eq!(doc["refs"], "refs/punto.png");
    let archivo = root.join("skills").join("refs").join("punto.png");
    assert_eq!(std::fs::read(&archivo).unwrap(), png);
    assert!(!root.join("skills").join("nota").join("refs").exists());
    assert!(!root.join("skills").join("nota.md").exists());

    let repetido = post_referencia(
        studio_port,
        "clase=skill&nombre=nota&destino=&archivo=punto.png",
        b"otro",
    )
    .await;
    let error: Value = serde_json::from_str(cuerpo_http(&repetido).trim()).unwrap();
    assert_eq!(error["tipo"], "error", "{repetido}");
    assert!(
        error["mensaje"]
            .as_str()
            .unwrap()
            .contains("No se sustituye"),
        "{repetido}"
    );
    assert_eq!(std::fs::read(&archivo).unwrap(), png);

    for (query, motivo) in [
        ("clase=skill&nombre=nota&archivo=..", ".."),
        ("clase=skill&nombre=nota&archivo=notas.txt", "notas.txt"),
        ("clase=skill&nombre=nota&archivo=%20", "vacío"),
    ] {
        let respuesta = post_referencia(studio_port, query, b"no").await;
        let error: Value = serde_json::from_str(cuerpo_http(&respuesta).trim()).unwrap();
        assert_eq!(error["tipo"], "error", "{respuesta}");
        assert!(
            error["mensaje"].as_str().unwrap().contains(motivo),
            "{respuesta}"
        );
    }
    assert_eq!(std::fs::read(&archivo).unwrap(), png);

    enviar_texto(&mut socket, r#"{"conocimiento":"listar"}"#).await;
    let lista = leer_tipo(&mut socket, "conocimiento").await;
    assert!(lista.contains("\"accion\":\"lista\""), "{lista}");

    drop(socket);
    let _ = client.cancel().await;
    server_task.abort();
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn un_markdown_externo_avisa_en_el_socket_y_el_socket_sigue() {
    let port = puerto_libre().await;
    let root = std::env::temp_dir().join(format!(
        "aseprite-mcp-watch-ws-{}-{port}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("skills")).unwrap();
    let (server_io, client_io) = tokio::io::duplex(64 * 1024);
    let server = AsepriteMcpServer::with_studio_port_and_knowledge(port, &root);
    let server_task = tokio::spawn(async move {
        let running = server.serve(server_io).await.expect("servidor");
        let _ = running.waiting().await;
    });
    let client = TestMcpClient.serve(client_io).await.expect("cliente");
    let opened = client
        .call_tool(
            CallToolRequestParams::new("studio_control")
                .with_arguments(json!({ "action": "open" }).as_object().cloned().unwrap()),
        )
        .await
        .expect("abrir estudio");
    assert_ne!(opened.is_error, Some(true), "{}", text_of(&opened));
    let body: Value = serde_json::from_str(&text_of(&opened)).unwrap();
    let studio_port = body["puerto"].as_u64().unwrap() as u16;
    let mut socket = conectar_eventos(studio_port).await;
    tokio::time::sleep(Duration::from_millis(600)).await;

    std::fs::write(root.join("skills").join("extra.md"), "# Extra\n").unwrap();
    let aviso = leer_tipo(&mut socket, "vigilancia").await;
    assert!(aviso.contains("skills/extra.md"), "{aviso}");

    enviar_texto(&mut socket, r#"{"conocimiento":"listar"}"#).await;
    let lista = leer_tipo(&mut socket, "conocimiento").await;
    assert!(lista.contains("\"accion\":\"lista\""), "{lista}");

    drop(socket);
    let _ = client.cancel().await;
    server_task.abort();
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn un_sprite_reescrito_fuera_avisa_y_el_lienzo_sigue() {
    let port = puerto_libre().await;
    let root = std::env::temp_dir().join(format!(
        "aseprite-mcp-externo-{}-{port}",
        std::process::id()
    ));
    let knowledge = root.join("knowledge");
    let sprite_dir = root.join("dibujo");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&sprite_dir).unwrap();
    let sprite = sprite_dir.join("hero.aseprite");
    let rojo = sprite_plano([255, 0, 0, 255]);
    let azul = sprite_plano([0, 0, 255, 255]);
    std::fs::write(&sprite, &rojo).unwrap();
    let ruta = sprite.to_string_lossy().to_string();

    let (server_io, client_io) = tokio::io::duplex(64 * 1024);
    let server = AsepriteMcpServer::with_studio_port_and_knowledge(port, &knowledge);
    let server_task = tokio::spawn(async move {
        let running = server.serve(server_io).await.expect("servidor");
        let _ = running.waiting().await;
    });
    let client = TestMcpClient.serve(client_io).await.expect("cliente");
    let opened = client
        .call_tool(
            CallToolRequestParams::new("studio_control")
                .with_arguments(json!({ "action": "open" }).as_object().cloned().unwrap()),
        )
        .await
        .expect("abrir estudio");
    assert_ne!(opened.is_error, Some(true), "{}", text_of(&opened));
    let body: Value = serde_json::from_str(&text_of(&opened)).unwrap();
    let studio_port = body["puerto"].as_u64().unwrap() as u16;
    let mut socket = conectar_eventos(studio_port).await;

    enviar_texto(&mut socket, &json!({ "abrir": &ruta }).to_string()).await;
    let lienzo = leer_tipo(&mut socket, "lienzo").await;
    let doc: Value = serde_json::from_str(&lienzo).unwrap();
    assert_eq!(primer_pixel(&doc), [255, 0, 0, 255]);
    tokio::time::sleep(Duration::from_millis(1200)).await;

    std::fs::write(&sprite, &azul).unwrap();
    let aviso = leer_tipo(&mut socket, "externo").await;
    assert!(
        aviso.contains("El archivo cambió fuera del turno del agente."),
        "{aviso}"
    );
    assert!(
        !knowledge.exists(),
        "el vigilante del sprite no crea knowledge"
    );

    enviar_texto(&mut socket, r#"{"capa":""}"#).await;
    let sigue = leer_tipo(&mut socket, "lienzo").await;
    let doc: Value = serde_json::from_str(&sigue).unwrap();
    assert_eq!(primer_pixel(&doc), [0, 0, 255, 255], "{sigue}");

    let listed = client
        .call_tool(
            CallToolRequestParams::new("list_snapshots")
                .with_arguments(json!({ "filename": ruta }).as_object().cloned().unwrap()),
        )
        .await
        .expect("historial");
    assert_ne!(listed.is_error, Some(true), "{}", text_of(&listed));
    let body: Value = serde_json::from_str(&text_of(&listed)).unwrap();
    let snapshots = body["snapshots"].as_array().unwrap();
    assert_eq!(snapshots.len(), 1, "{body}");
    assert_eq!(snapshots[0]["herramienta"], "externo");
    assert_eq!(snapshots[0]["bytes"], rojo.len());

    drop(socket);
    let _ = client.cancel().await;
    server_task.abort();
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn una_mutacion_del_motor_no_avisa_como_externa() {
    let port = puerto_libre().await;
    let root =
        std::env::temp_dir().join(format!("aseprite-mcp-propio-{}-{port}", std::process::id()));
    let knowledge = root.join("knowledge");
    let sprite_dir = root.join("dibujo");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&sprite_dir).unwrap();
    let origen = sprite_dir.join("origen.aseprite");
    let destino = sprite_dir.join("hero.aseprite");
    std::fs::write(&origen, sprite_plano([0, 0, 255, 255])).unwrap();
    std::fs::write(&destino, sprite_plano([255, 0, 0, 255])).unwrap();
    let ruta = destino.to_string_lossy().to_string();

    let (server_io, client_io) = tokio::io::duplex(64 * 1024);
    let server = AsepriteMcpServer::with_studio_port_and_knowledge(port, &knowledge);
    let server_task = tokio::spawn(async move {
        let running = server.serve(server_io).await.expect("servidor");
        let _ = running.waiting().await;
    });
    let client = TestMcpClient.serve(client_io).await.expect("cliente");
    let opened = client
        .call_tool(
            CallToolRequestParams::new("studio_control")
                .with_arguments(json!({ "action": "open" }).as_object().cloned().unwrap()),
        )
        .await
        .expect("abrir estudio");
    assert_ne!(opened.is_error, Some(true), "{}", text_of(&opened));
    let body: Value = serde_json::from_str(&text_of(&opened)).unwrap();
    let studio_port = body["puerto"].as_u64().unwrap() as u16;
    let mut socket = conectar_eventos(studio_port).await;

    enviar_texto(&mut socket, &json!({ "abrir": &ruta }).to_string()).await;
    let lienzo = leer_tipo(&mut socket, "lienzo").await;
    assert!(lienzo.contains("\"tipo\":\"lienzo\""), "{lienzo}");
    tokio::time::sleep(Duration::from_millis(1200)).await;

    let copied = client
        .call_tool(
            CallToolRequestParams::new("copy_sprite").with_arguments(
                json!({
                    "filename": origen.to_string_lossy(),
                    "output_filename": ruta,
                    "overwrite": true
                })
                .as_object()
                .cloned()
                .unwrap(),
            ),
        )
        .await
        .expect("copiar");
    assert_ne!(copied.is_error, Some(true), "{}", text_of(&copied));

    let vistos = juntar(&mut socket, Duration::from_millis(1500)).await;
    assert!(
        vistos
            .iter()
            .any(|texto| texto.contains("\"tool\":\"copy_sprite\"")),
        "no llegó la mutación: {vistos:?}"
    );
    assert!(
        vistos
            .iter()
            .all(|texto| !texto.contains("\"tipo\":\"externo\"")),
        "la copia del motor se contó como externa: {vistos:?}"
    );

    let listed = client
        .call_tool(
            CallToolRequestParams::new("list_snapshots")
                .with_arguments(json!({ "filename": ruta }).as_object().cloned().unwrap()),
        )
        .await
        .expect("historial");
    let body: Value = serde_json::from_str(&text_of(&listed)).unwrap();
    let snapshots = body["snapshots"].as_array().unwrap();
    assert!(
        snapshots
            .iter()
            .all(|paso| paso["herramienta"] != "externo"),
        "{body}"
    );
    assert!(
        snapshots
            .iter()
            .any(|paso| paso["herramienta"] == "copy_sprite"),
        "{body}"
    );

    drop(socket);
    let _ = client.cancel().await;
    server_task.abort();
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn la_vista_del_agente_devuelve_la_hoja_y_el_socket_sigue() {
    let port = puerto_libre().await;
    let root =
        std::env::temp_dir().join(format!("aseprite-mcp-vista-{}-{port}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (server_io, client_io) = tokio::io::duplex(64 * 1024);
    let server = AsepriteMcpServer::with_studio_port_and_knowledge(port, &root);
    let server_task = tokio::spawn(async move {
        let running = server.serve(server_io).await.expect("servidor");
        let _ = running.waiting().await;
    });
    let client = TestMcpClient.serve(client_io).await.expect("cliente");
    let opened = client
        .call_tool(
            CallToolRequestParams::new("studio_control")
                .with_arguments(json!({ "action": "open" }).as_object().cloned().unwrap()),
        )
        .await
        .expect("abrir estudio");
    assert_ne!(opened.is_error, Some(true), "{}", text_of(&opened));
    let body: Value = serde_json::from_str(&text_of(&opened)).unwrap();
    let studio_port = body["puerto"].as_u64().unwrap() as u16;
    let mut socket = conectar_eventos(studio_port).await;

    let png = png_solido();
    let puesto = post_referencia(
        studio_port,
        "clase=skill&nombre=nota&destino=&archivo=punto.png",
        &png,
    )
    .await;
    let doc: Value = serde_json::from_str(cuerpo_http(&puesto).trim()).unwrap();
    assert_eq!(doc["refs"], "refs/punto.png", "{puesto}");

    enviar_texto(
        &mut socket,
        r#"{"conocimiento":"ver","clase":"skill","nombre":"nota","referencia":"refs/punto.png"}"#,
    )
    .await;
    let vista = leer_tipo(&mut socket, "conocimiento").await;
    let doc: Value = serde_json::from_str(&vista).unwrap();
    assert_eq!(doc["accion"], "vista");
    assert_eq!(doc["datos"]["ancho"], 2);
    assert_eq!(doc["datos"]["alto"], 2);
    assert!(
        doc["datos"]["colores"]
            .as_array()
            .unwrap()
            .iter()
            .any(|color| color == "#00B428"),
        "{vista}"
    );
    let hoja = BASE64_STANDARD
        .decode(doc["png"].as_str().unwrap())
        .unwrap();
    assert!(hoja.starts_with(b"\x89PNG"));
    assert!(!root.join("skills").join("nota.md").exists());

    enviar_texto(
        &mut socket,
        r#"{"conocimiento":"ver","clase":"skill","nombre":"nota","referencia":"../fuera.png"}"#,
    )
    .await;
    let error = leer_tipo(&mut socket, "error").await;
    assert!(error.contains(".."), "{error}");

    enviar_texto(&mut socket, r#"{"conocimiento":"listar"}"#).await;
    let lista = leer_tipo(&mut socket, "conocimiento").await;
    assert!(lista.contains("\"accion\":\"lista\""), "{lista}");

    drop(socket);
    let _ = client.cancel().await;
    server_task.abort();
    let _ = std::fs::remove_dir_all(&root);
}

fn png_solido() -> Vec<u8> {
    let mut bytes = Vec::new();
    image::RgbaImage::from_pixel(2, 2, image::Rgba([0, 180, 40, 255]))
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )
        .unwrap();
    bytes
}

fn sprite_plano(color: [u8; 4]) -> Vec<u8> {
    let mut builder = SpriteBuilder::new(2, 2, ColorMode::Rgba);
    let capa = builder.add_layer(LayerSpec::image("Capa"));
    let frame = builder.add_frame(100);
    builder.add_compressed_cel(frame, capa, 0, 0, 2, 2, 255, 0, &color.repeat(4));
    builder.build()
}

fn sprite_con_pixel_azul() -> Vec<u8> {
    let mut builder = SpriteBuilder::new(2, 2, ColorMode::Rgba);
    let capa = builder.add_layer(LayerSpec::image("Capa"));
    let frame = builder.add_frame(100);
    let mut pixels = [255u8, 0, 0, 255].repeat(4);
    pixels[..4].copy_from_slice(&[0, 0, 255, 255]);
    builder.add_compressed_cel(frame, capa, 0, 0, 2, 2, 255, 0, &pixels);
    builder.build()
}

fn pixel_de(rgba: &Value, indice: usize) -> [u8; 4] {
    let bytes = BASE64_STANDARD.decode(rgba.as_str().unwrap()).unwrap();
    bytes[indice * 4..indice * 4 + 4].try_into().unwrap()
}

async fn post_referencia(port: u16, query: &str, body: &[u8]) -> String {
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port))
        .await
        .expect("conectar");
    let request = format!(
        "POST /referencia?{query} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream
        .write_all(request.as_bytes())
        .await
        .expect("cabecera");
    stream.write_all(body).await.expect("cuerpo");
    stream.flush().await.expect("vaciar");
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await.expect("leer");
    String::from_utf8(raw).expect("utf-8")
}

fn cuerpo_http(raw: &str) -> &str {
    raw.split_once("\r\n\r\n")
        .map(|(_, body)| body)
        .unwrap_or(raw)
}

async fn leer_pagina(port: u16) -> String {
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port))
        .await
        .expect("conectar");
    let request = format!("GET / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    stream
        .write_all(request.as_bytes())
        .await
        .expect("escribir");
    stream.flush().await.expect("vaciar");
    let mut body = Vec::new();
    stream.read_to_end(&mut body).await.expect("leer");
    String::from_utf8(body).expect("utf-8")
}

async fn conectar_eventos(port: u16) -> TcpStream {
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port))
        .await
        .expect("conectar ws");
    let request = format!(
        "GET /ws HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
    );
    stream
        .write_all(request.as_bytes())
        .await
        .expect("escribir");
    stream.flush().await.expect("vaciar");
    let header = tokio::time::timeout(Duration::from_secs(5), leer_cabecera(&mut stream))
        .await
        .expect("el websocket no contestó");
    assert!(
        header.contains("101"),
        "el estudio no aceptó el websocket: {header}"
    );
    stream
}

async fn leer_cabecera(stream: &mut TcpStream) -> String {
    let mut buf = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        stream.read_exact(&mut byte).await.expect("cabecera");
        buf.push(byte[0]);
        if buf.ends_with(b"\r\n\r\n") {
            break;
        }
        assert!(buf.len() < 8192, "cabecera enorme");
    }
    String::from_utf8(buf).expect("utf-8")
}

async fn leer_texto(stream: &mut TcpStream) -> String {
    loop {
        let mut header = [0u8; 2];
        stream.read_exact(&mut header).await.expect("frame");
        let opcode = header[0] & 0x0f;
        let masked = header[1] & 0x80 != 0;
        let mut len = (header[1] & 0x7f) as usize;
        if len == 126 {
            let mut extended = [0u8; 2];
            stream.read_exact(&mut extended).await.expect("longitud");
            len = u16::from_be_bytes(extended) as usize;
        } else if len == 127 {
            panic!("el frame del estudio supera los 65535 bytes");
        }
        let mask = if masked {
            let mut mask = [0u8; 4];
            stream.read_exact(&mut mask).await.expect("máscara");
            Some(mask)
        } else {
            None
        };
        let mut payload = vec![0u8; len];
        if len > 0 {
            stream.read_exact(&mut payload).await.expect("datos");
        }
        if let Some(mask) = mask {
            for (index, byte) in payload.iter_mut().enumerate() {
                *byte ^= mask[index % 4];
            }
        }
        if opcode == 0x1 {
            return String::from_utf8(payload).expect("utf-8");
        }
        if opcode == 0x8 {
            panic!("el websocket se cerró antes del evento");
        }
    }
}
