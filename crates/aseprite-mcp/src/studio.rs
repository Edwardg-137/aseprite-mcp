//! Servidor HTTP de Live Studio en 127.0.0.1.
//!
//! Sirve el lienzo y reenvía cada `MutationEvent` por WebSocket.
//! No escucha hasta que alguien lo abre.

use std::net::Ipv4Addr;
use std::sync::Arc;

use aseprite_batch::{BatchEngine, MutationEvent, validate_sprite_path};
use aseprite_format::SpriteFile;
use axum::Router;
use axum::extract::State;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::response::{Html, Response};
use axum::routing::get;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::sync::{Mutex, broadcast, oneshot};

/// Puerto que usan `--ui` y `studio` cuando no se pide otro.
pub(crate) const DEFAULT_STUDIO_PORT: u16 = 8420;

// shortcut: 32 puertos seguidos, ampliar si una máquina acumula más sesiones abiertas.
const PORT_ATTEMPTS: u16 = 32;

const PAGINA: &str = include_str!("live_studio.html");

// shortcut: 4 MiB de RGBA en bruto, comprimir el envío si un sprite de trabajo no cabe.
const MAX_RGBA_BYTES: usize = 4 * 1024 * 1024;

/// Dirección en la que quedó escuchando el estudio.
#[derive(Debug)]
pub struct StudioInfo {
    pub port: u16,
    pub url: String,
}

impl StudioInfo {
    fn at(port: u16) -> Self {
        Self {
            port,
            url: format!("http://127.0.0.1:{port}/"),
        }
    }
}

#[derive(Clone)]
pub(crate) struct Studio {
    batch: Arc<BatchEngine>,
    slot: Arc<Mutex<Slot>>,
}

struct Slot {
    preferred: u16,
    running: Option<Running>,
}

struct Running {
    port: u16,
    _shutdown: oneshot::Sender<()>,
}

impl Studio {
    pub(crate) fn new(batch: Arc<BatchEngine>, preferred: u16) -> Self {
        Self {
            batch,
            slot: Arc::new(Mutex::new(Slot {
                preferred,
                running: None,
            })),
        }
    }

    pub(crate) async fn status(&self) -> Option<StudioInfo> {
        let slot = self.slot.lock().await;
        slot.running
            .as_ref()
            .map(|running| StudioInfo::at(running.port))
    }

    pub(crate) async fn open(&self) -> Result<StudioInfo, String> {
        let mut slot = self.slot.lock().await;
        if let Some(running) = &slot.running {
            return Ok(StudioInfo::at(running.port));
        }
        let (listener, port) = bind_from(slot.preferred).await?;
        let (shutdown, stopped) = oneshot::channel();
        let batch = Arc::clone(&self.batch);
        tokio::spawn(async move {
            let server = axum::serve(listener, router(batch)).with_graceful_shutdown(async move {
                let _ = stopped.await;
            });
            if let Err(error) = server.await {
                tracing::error!("Live Studio se detuvo: {error}");
            }
        });
        slot.running = Some(Running {
            port,
            _shutdown: shutdown,
        });
        let info = StudioInfo::at(port);
        eprintln!("Live Studio en {}", info.url);
        Ok(info)
    }
}

fn router(batch: Arc<BatchEngine>) -> Router {
    Router::new()
        .route("/", get(pagina))
        .route("/ws", get(eventos))
        .with_state(batch)
}

// axum exige un futuro aunque la página ya esté lista.
#[allow(clippy::unused_async)]
async fn pagina() -> Html<&'static str> {
    Html(PAGINA)
}

// axum exige un futuro; la mejora del socket ocurre al devolver la respuesta.
#[allow(clippy::unused_async)]
async fn eventos(ws: WebSocketUpgrade, State(batch): State<Arc<BatchEngine>>) -> Response {
    let events = batch.subscribe();
    ws.on_upgrade(move |socket| emitir(socket, events))
}

struct Vista {
    ruta: Option<String>,
    capa: Option<String>,
}

enum Llegada {
    Evento(Result<MutationEvent, broadcast::error::RecvError>),
    Cliente(Option<Result<Message, axum::Error>>),
}

async fn emitir(socket: WebSocket, mut events: broadcast::Receiver<MutationEvent>) {
    let (mut writer, mut reader) = socket.split();
    let mut vista = Vista {
        ruta: None,
        capa: None,
    };
    loop {
        let llegada = tokio::select! {
            event = events.recv() => Llegada::Evento(event),
            incoming = reader.next() => Llegada::Cliente(incoming),
        };
        match llegada {
            Llegada::Evento(Ok(event)) => {
                let Ok(payload) = serde_json::to_string(&event) else {
                    continue;
                };
                if enviar_texto(&mut writer, &payload).await.is_err() {
                    break;
                }
                if !es_aseprite(&event.path) {
                    continue;
                }
                if vista.ruta.as_deref() != Some(event.path.as_str()) {
                    vista.capa = None;
                }
                vista.ruta = Some(event.path.clone());
                let mut lienzo = lienzo_para(&event.path, vista.capa.as_deref()).await;
                if lienzo.is_err() && vista.capa.take().is_some() {
                    lienzo = lienzo_para(&event.path, None).await;
                }
                let mensaje = lienzo.unwrap_or_else(|message| error_json(&message));
                if enviar_texto(&mut writer, &mensaje).await.is_err() {
                    break;
                }
            }
            Llegada::Evento(Err(broadcast::error::RecvError::Lagged(_))) => {}
            Llegada::Evento(Err(broadcast::error::RecvError::Closed)) => break,
            Llegada::Cliente(Some(Ok(Message::Text(text)))) => {
                if let Some(mensaje) = orden_del_cliente(&text, &mut vista).await
                    && enviar_texto(&mut writer, &mensaje).await.is_err()
                {
                    break;
                }
            }
            Llegada::Cliente(Some(Ok(Message::Ping(payload)))) => {
                if writer.send(Message::Pong(payload)).await.is_err() {
                    break;
                }
            }
            Llegada::Cliente(Some(Ok(Message::Close(_))))
            | Llegada::Cliente(Some(Err(_)))
            | Llegada::Cliente(None) => break,
            Llegada::Cliente(Some(Ok(_))) => {}
        }
    }
}

async fn enviar_texto(
    writer: &mut futures_util::stream::SplitSink<WebSocket, Message>,
    payload: &str,
) -> Result<(), axum::Error> {
    writer.send(Message::Text(payload.to_string().into())).await
}

async fn orden_del_cliente(text: &str, vista: &mut Vista) -> Option<String> {
    let value: Value = serde_json::from_str(text).ok()?;
    if let Some(ruta) = value.get("abrir").and_then(|item| item.as_str()) {
        return Some(match preparar_ruta(ruta) {
            Ok(ruta) => {
                vista.ruta = Some(ruta.clone());
                vista.capa = None;
                lienzo_para(&ruta, None)
                    .await
                    .unwrap_or_else(|message| error_json(&message))
            }
            Err(message) => error_json(&message),
        });
    }
    let capa = value.get("capa").and_then(|item| item.as_str())?;
    let capa = capa.trim();
    vista.capa = if capa.is_empty() {
        None
    } else {
        Some(capa.to_string())
    };
    let Some(ruta) = vista.ruta.clone() else {
        return Some(error_json("Abre un .aseprite antes de elegir una capa"));
    };
    Some(
        lienzo_para(&ruta, vista.capa.as_deref())
            .await
            .unwrap_or_else(|message| error_json(&message)),
    )
}

async fn lienzo_para(ruta: &str, capa: Option<&str>) -> Result<String, String> {
    let ruta = ruta.to_string();
    let capa = capa.map(str::to_string);
    match tokio::task::spawn_blocking(move || lienzo_json(&ruta, capa.as_deref())).await {
        Ok(result) => result,
        Err(error) => Err(format!("No se pudo componer el lienzo: {error}")),
    }
}

fn preparar_ruta(raw: &str) -> Result<String, String> {
    let ruta = raw.trim();
    validate_sprite_path(ruta).map_err(|error| error.to_string())?;
    if !es_aseprite(ruta) {
        return Err("La ruta debe terminar en .aseprite".to_string());
    }
    Ok(ruta.to_string())
}

fn es_aseprite(ruta: &str) -> bool {
    ruta.trim().to_ascii_lowercase().ends_with(".aseprite")
}

fn lienzo_json(ruta: &str, capa: Option<&str>) -> Result<String, String> {
    preparar_ruta(ruta)?;
    let bytes =
        std::fs::read(ruta).map_err(|error| format!("No se pudo leer '{ruta}': {error}"))?;
    let sprite = SpriteFile::from_bytes(&bytes).map_err(|error| error.to_string())?;
    let pixeles = (sprite.width as usize)
        .checked_mul(sprite.height as usize)
        .and_then(|total| total.checked_mul(4))
        .and_then(|total| total.checked_mul(sprite.frames.len()))
        .ok_or_else(|| {
            "El sprite supera el tamaño que el lienzo en vivo puede enviar".to_string()
        })?;
    if pixeles > MAX_RGBA_BYTES {
        return Err(format!(
            "El sprite supera los {MAX_RGBA_BYTES} bytes de RGBA que el lienzo en vivo puede enviar"
        ));
    }
    let mut frames = Vec::with_capacity(sprite.frames.len());
    for (index, frame) in sprite.frames.iter().enumerate() {
        let canvas = sprite
            .render_frame(index + 1, capa)
            .map_err(|error| error.to_string())?;
        let mut raw = Vec::with_capacity(canvas.pixels.len() * 4);
        for pixel in &canvas.pixels {
            raw.extend_from_slice(&pixel.to_array());
        }
        frames.push(json!({
            "numero": index + 1,
            "ms": frame.duration_ms,
            "rgba": BASE64_STANDARD.encode(raw),
        }));
    }
    let capas = sprite
        .layers
        .iter()
        .map(|layer| {
            json!({
                "nombre": layer.name,
                "ruta": layer.full_path,
                "nivel": layer.child_level,
                "grupo": layer.is_group(),
                "visible": layer.flags.visible,
            })
        })
        .collect::<Vec<_>>();
    let etiquetas = sprite
        .tags
        .iter()
        .map(|tag| {
            json!({
                "nombre": tag.name,
                "desde": tag.from_frame,
                "hasta": tag.to_frame,
                "direccion": tag.direction.as_str(),
            })
        })
        .collect::<Vec<_>>();
    serde_json::to_string(&json!({
        "tipo": "lienzo",
        "ruta": ruta,
        "ancho": sprite.width,
        "alto": sprite.height,
        "capa": capa,
        "capas": capas,
        "etiquetas": etiquetas,
        "frames": frames,
    }))
    .map_err(|error| format!("No se pudo serializar el lienzo: {error}"))
}

fn error_json(mensaje: &str) -> String {
    json!({ "tipo": "error", "mensaje": mensaje }).to_string()
}

async fn bind_from(preferred: u16) -> Result<(TcpListener, u16), String> {
    let mut candidate = preferred;
    let mut occupied = false;
    for _ in 0..PORT_ATTEMPTS {
        match TcpListener::bind((Ipv4Addr::LOCALHOST, candidate)).await {
            Ok(listener) => {
                let port = listener
                    .local_addr()
                    .map_err(|error| format!("No se pudo leer el puerto de Live Studio: {error}"))?
                    .port();
                return Ok((listener, port));
            }
            Err(error) if error.kind() == std::io::ErrorKind::AddrInUse => {
                occupied = true;
                candidate = match candidate.checked_add(1) {
                    Some(next) => next,
                    None => break,
                };
            }
            Err(error) => {
                return Err(format!(
                    "No se pudo escuchar en 127.0.0.1:{candidate}: {error}"
                ));
            }
        }
    }
    if occupied {
        Err(format!(
            "No hay un puerto libre junto a {preferred} en 127.0.0.1"
        ))
    } else {
        Err(format!("No se pudo escuchar en 127.0.0.1:{preferred}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use aseprite_format::{ColorMode, LayerSpec, SpriteBuilder, TagDirection};

    fn sprite_de_prueba() -> Vec<u8> {
        let mut builder = SpriteBuilder::new(2, 2, ColorMode::Rgba);
        let fondo = builder.add_layer(LayerSpec::image("Fondo"));
        let tinta = builder.add_layer(LayerSpec::image("Tinta"));
        let primero = builder.add_frame(100);
        let segundo = builder.add_frame(50);
        let rojo = [255u8, 0, 0, 255].repeat(4);
        let azul = [0u8, 0, 255, 255];
        let verde = [0u8, 255, 0, 255].repeat(4);
        builder.add_compressed_cel(primero, fondo, 0, 0, 2, 2, 255, 0, &rojo);
        builder.add_compressed_cel(primero, tinta, 0, 0, 1, 1, 255, 0, &azul);
        builder.add_compressed_cel(segundo, fondo, 0, 0, 2, 2, 255, 0, &verde);
        builder.add_tag("idle", 1, 2, TagDirection::PingPong);
        builder.build()
    }

    fn pixel(rgba: &str, indice: usize) -> [u8; 4] {
        let bytes = BASE64_STANDARD.decode(rgba).expect("base64");
        bytes[indice * 4..indice * 4 + 4].try_into().unwrap()
    }

    #[test]
    fn el_lienzo_trae_la_etiqueta_y_al_aislar_cambia_el_pixel() {
        let dir = std::env::temp_dir().join(format!("aseprite-mcp-lienzo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("hero.aseprite");
        std::fs::write(&path, sprite_de_prueba()).unwrap();
        let ruta = path.to_string_lossy().to_string();

        let compuesto: Value = serde_json::from_str(&lienzo_json(&ruta, None).unwrap()).unwrap();
        assert_eq!(compuesto["ancho"], 2);
        assert_eq!(compuesto["frames"][0]["ms"], 100);
        assert_eq!(compuesto["frames"][1]["ms"], 50);
        assert_eq!(compuesto["etiquetas"][0]["nombre"], "idle");
        assert_eq!(compuesto["etiquetas"][0]["direccion"], "pingpong");
        assert_eq!(compuesto["capas"][1]["ruta"], "Tinta");
        assert_eq!(
            pixel(compuesto["frames"][0]["rgba"].as_str().unwrap(), 0),
            [0, 0, 255, 255]
        );
        assert_eq!(
            pixel(compuesto["frames"][0]["rgba"].as_str().unwrap(), 1),
            [255, 0, 0, 255]
        );

        let aislado: Value =
            serde_json::from_str(&lienzo_json(&ruta, Some("Fondo")).unwrap()).unwrap();
        assert_eq!(aislado["capa"], "Fondo");
        assert_eq!(
            pixel(aislado["frames"][0]["rgba"].as_str().unwrap(), 0),
            [255, 0, 0, 255]
        );
        assert_eq!(
            pixel(aislado["frames"][1]["rgba"].as_str().unwrap(), 0),
            [0, 255, 0, 255]
        );

        assert!(
            lienzo_json("../secreto.aseprite", None)
                .unwrap_err()
                .contains("..")
        );
        assert!(
            lienzo_json("hero.png", None)
                .unwrap_err()
                .contains(".aseprite")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
