//! Servidor HTTP de Live Studio en 127.0.0.1.
//!
//! Sirve una página mínima y reenvía cada `MutationEvent` por WebSocket.
//! No escucha hasta que alguien lo abre.

use std::net::Ipv4Addr;
use std::sync::Arc;

use aseprite_batch::{BatchEngine, MutationEvent};
use axum::Router;
use axum::extract::State;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::response::{Html, Response};
use axum::routing::get;
use tokio::net::TcpListener;
use tokio::sync::{Mutex, broadcast, oneshot};

/// Puerto que usan `--ui` y `studio` cuando no se pide otro.
pub(crate) const DEFAULT_STUDIO_PORT: u16 = 8420;

// shortcut: 32 puertos seguidos, ampliar si una máquina acumula más sesiones abiertas.
const PORT_ATTEMPTS: u16 = 32;

const PAGINA: &str = r#"<!DOCTYPE html>
<html lang="es">
<head>
<meta charset="utf-8">
<title>Live Studio</title>
<style>
body { font: 14px/1.45 sans-serif; margin: 1.5rem; }
pre { white-space: pre-wrap; word-break: break-word; }
</style>
</head>
<body>
<h1>Live Studio</h1>
<p id="estado">Conectando con el bus de mutaciones…</p>
<pre id="eventos" aria-live="polite"></pre>
<script>
const estado = document.getElementById("estado");
const eventos = document.getElementById("eventos");
const socket = new WebSocket("ws://" + location.host + "/ws");
socket.onopen = () => { estado.textContent = "Escuchando mutaciones."; };
socket.onerror = () => { estado.textContent = "No se pudo conectar con el bus."; };
socket.onclose = () => { estado.textContent = "Conexión cerrada."; };
socket.onmessage = (message) => { eventos.textContent += message.data + "\n"; };
</script>
</body>
</html>
"#;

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

async fn emitir(mut socket: WebSocket, mut events: broadcast::Receiver<MutationEvent>) {
    // shortcut: la desconexión se nota al enviar el siguiente evento, partir el socket si quedan tareas colgadas.
    loop {
        let event = match events.recv().await {
            Ok(event) => event,
            Err(broadcast::error::RecvError::Lagged(_)) => continue,
            Err(broadcast::error::RecvError::Closed) => break,
        };
        let Ok(payload) = serde_json::to_string(&event) else {
            continue;
        };
        if socket.send(Message::Text(payload.into())).await.is_err() {
            break;
        }
    }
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
