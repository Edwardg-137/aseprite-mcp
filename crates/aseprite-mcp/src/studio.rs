//! Servidor HTTP de Live Studio en 127.0.0.1.
//!
//! Sirve el lienzo, reenvía cada `MutationEvent` por WebSocket y avisa si el
//! sprite abierto cambia fuera del agente. No escucha hasta que alguien lo abre.

use std::ffi::OsString;
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use aseprite_batch::{BatchEngine, MutationEvent, canonical_sprite_key, validate_sprite_path};
use aseprite_format::SpriteFile;
use aseprite_knowledge::{KnowledgeStore, KnowledgeWatcher, SaveGuide, SaveSkill};

use crate::tools::knowledge::reference_json;
use axum::Router;
use axum::body::to_bytes;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Request, State};
use axum::http::header;
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use futures_util::stream::SplitSink;
use futures_util::{SinkExt, StreamExt};
use notify::{Event, EventKind, RecursiveMode, Watcher};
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

// shortcut: un MutationEvent tapa los notify de esa ruta durante 1 s, ampliarlo si el aviso del sistema llega después.
const PROPIO_MS: u64 = 1000;

// Magenta opaco: no aparece en el sprite y marca solo el píxel que cambió.
const MASCARA_RGBA: [u8; 4] = [255, 0, 255, 255];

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
    knowledge: Option<PathBuf>,
    slot: Arc<Mutex<Slot>>,
}

#[derive(Clone)]
struct EstadoStudio {
    batch: Arc<BatchEngine>,
    knowledge: Option<PathBuf>,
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
    pub(crate) fn new(batch: Arc<BatchEngine>, preferred: u16, knowledge: Option<PathBuf>) -> Self {
        Self {
            batch,
            knowledge,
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
        let knowledge = self.knowledge.clone();
        tokio::spawn(async move {
            let server = axum::serve(listener, router(batch, knowledge)).with_graceful_shutdown(
                async move {
                    let _ = stopped.await;
                },
            );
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

fn router(batch: Arc<BatchEngine>, knowledge: Option<PathBuf>) -> Router {
    Router::new()
        .route("/", get(pagina))
        .route("/ws", get(eventos))
        .route("/referencia", post(recibir_referencia))
        .with_state(EstadoStudio { batch, knowledge })
}

// axum exige un futuro aunque la página ya esté lista.
#[allow(clippy::unused_async)]
async fn pagina() -> Html<&'static str> {
    Html(PAGINA)
}

// El archivo va en el cuerpo: un vídeo no cabe bien como texto JSON en el socket.
async fn recibir_referencia(State(estado): State<EstadoStudio>, request: Request) -> Response {
    let query = request.uri().query().unwrap_or("").to_string();
    let (clase, nombre, destino, archivo) = match consulta_referencia(&query) {
        Ok(partes) => partes,
        Err(mensaje) => return json_http(error_json(&mensaje)),
    };
    // shortcut: el cuerpo se lee entero en memoria, escribir por trozos si un vídeo no cabe en RAM.
    let bytes = match to_bytes(request.into_body(), usize::MAX).await {
        Ok(bytes) => bytes,
        Err(_) => {
            return json_http(error_json(
                "No se pudo leer el archivo completo. No se escribió nada",
            ));
        }
    };
    let root = estado.knowledge.clone();
    let mensaje = match tokio::task::spawn_blocking(move || {
        dejar_referencia(root.as_deref(), &clase, &nombre, &destino, &archivo, &bytes)
    })
    .await
    {
        Ok(Ok(relativa)) => json!({
            "tipo": "conocimiento",
            "accion": "referencia",
            "refs": relativa,
        })
        .to_string(),
        Ok(Err(mensaje)) => error_json(&mensaje),
        Err(error) => error_json(&format!("No se pudo guardar la referencia: {error}")),
    };
    json_http(mensaje)
}

fn json_http(body: String) -> Response {
    (
        [(header::CONTENT_TYPE, "application/json; charset=utf-8")],
        body,
    )
        .into_response()
}

fn consulta_referencia(query: &str) -> Result<(String, String, String, String), String> {
    let mut clase = String::new();
    let mut nombre = String::new();
    let mut destino = String::new();
    let mut archivo = String::new();
    if !query.is_empty() {
        for pair in query.split('&') {
            if pair.is_empty() {
                continue;
            }
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            let key = decodificar_query(key)?;
            let value = decodificar_query(value)?;
            match key.as_str() {
                "clase" => clase = value,
                "nombre" => nombre = value,
                "destino" => destino = value,
                "archivo" => archivo = value,
                _ => {}
            }
        }
    }
    if nombre.trim().is_empty() || (clase != "skill" && clase != "proyecto") {
        return Err("Abre una skill o un proyecto antes de soltar una referencia".to_string());
    }
    if archivo.trim().is_empty() {
        return Err("El nombre del archivo no puede estar vacío".to_string());
    }
    Ok((clase, nombre, destino, archivo))
}

fn decodificar_query(raw: &str) -> Result<String, String> {
    let input = raw.as_bytes();
    let mut out = Vec::with_capacity(input.len());
    let mut index = 0;
    while index < input.len() {
        match input[index] {
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            b'%' => {
                if index + 2 >= input.len() {
                    return Err("La consulta está mal codificada".to_string());
                }
                let hex = std::str::from_utf8(&input[index + 1..index + 3])
                    .map_err(|_| "La consulta está mal codificada".to_string())?;
                let byte = u8::from_str_radix(hex, 16)
                    .map_err(|_| "La consulta está mal codificada".to_string())?;
                out.push(byte);
                index += 3;
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8(out).map_err(|_| "La consulta no es texto".to_string())
}

fn dejar_referencia(
    root: Option<&Path>,
    clase: &str,
    nombre: &str,
    destino: &str,
    archivo: &str,
    bytes: &[u8],
) -> Result<String, String> {
    let store = abrir_conocimiento(root)?;
    match clase {
        "skill" => store
            .deposit_skill_reference(nombre, archivo, bytes)
            .map_err(|error| error.to_string()),
        "proyecto" => store
            .deposit_guide_reference(nombre, destino, archivo, bytes)
            .map_err(|error| error.to_string()),
        _ => Err("clase admite skill o proyecto".to_string()),
    }
}

// axum exige un futuro; la mejora del socket ocurre al devolver la respuesta.
#[allow(clippy::unused_async)]
async fn eventos(ws: WebSocketUpgrade, State(estado): State<EstadoStudio>) -> Response {
    let events = estado.batch.subscribe();
    let batch = Arc::clone(&estado.batch);
    let knowledge = estado.knowledge.clone();
    ws.on_upgrade(move |socket| emitir(socket, events, batch, knowledge))
}

struct Vista {
    ruta: Option<String>,
    capa: Option<String>,
    bytes: Option<Vec<u8>>,
}

enum Llegada {
    Reloj,
    Evento(Result<MutationEvent, broadcast::error::RecvError>),
    Cliente(Option<Result<Message, axum::Error>>),
}

async fn emitir(
    socket: WebSocket,
    mut events: broadcast::Receiver<MutationEvent>,
    batch: Arc<BatchEngine>,
    knowledge: Option<PathBuf>,
) {
    let (mut writer, mut reader) = socket.split();
    let mut vista = Vista {
        ruta: None,
        capa: None,
        bytes: None,
    };
    let mut watcher: Option<KnowledgeWatcher> = None;
    let mut vigilancia_rota = false;
    let mut ojo = OjoSprite::nuevo();
    // shortcut: consulta cada 400 ms, bajarlo si el editor tiene que ver el cambio al instante.
    let mut reloj = tokio::time::interval(Duration::from_millis(400));
    reloj.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    'estudio: loop {
        let llegada = tokio::select! {
            _ = reloj.tick() => Llegada::Reloj,
            event = events.recv() => Llegada::Evento(event),
            incoming = reader.next() => Llegada::Cliente(incoming),
        };
        match llegada {
            Llegada::Reloj => {
                if watcher.is_none() && !vigilancia_rota {
                    match abrir_conocimiento(knowledge.as_deref()) {
                        Ok(store) => match store.watch_existing() {
                            Ok(started) => watcher = started,
                            Err(_) => vigilancia_rota = true,
                        },
                        Err(_) => vigilancia_rota = true,
                    }
                }
                if let Some(activo) = &watcher {
                    let cambios = activo.poll();
                    if !cambios.is_empty() {
                        let payload = json!({
                            "tipo": "vigilancia",
                            "cambios": cambios.iter().map(|cambio| json!({
                                "ruta": cambio.path,
                                "accion": cambio.kind.clave(),
                            })).collect::<Vec<_>>(),
                        });
                        if enviar_texto(&mut writer, &payload.to_string())
                            .await
                            .is_err()
                        {
                            break;
                        }
                    }
                }
                loop {
                    match events.try_recv() {
                        Ok(event) => {
                            if aplicar_mutacion(&mut writer, &mut vista, &mut ojo, event)
                                .await
                                .is_err()
                            {
                                break 'estudio;
                            }
                        }
                        Err(broadcast::error::TryRecvError::Lagged(_)) => {}
                        Err(broadcast::error::TryRecvError::Empty) => break,
                        Err(broadcast::error::TryRecvError::Closed) => break 'estudio,
                    }
                }
                if mirar_sprite(&mut writer, &mut vista, &batch, &mut ojo)
                    .await
                    .is_err()
                {
                    break;
                }
            }
            Llegada::Evento(Ok(event)) => {
                if aplicar_mutacion(&mut writer, &mut vista, &mut ojo, event)
                    .await
                    .is_err()
                {
                    break;
                }
            }
            Llegada::Evento(Err(broadcast::error::RecvError::Lagged(_))) => {}
            Llegada::Evento(Err(broadcast::error::RecvError::Closed)) => break,
            Llegada::Cliente(Some(Ok(Message::Text(text)))) => {
                let antes = vista.ruta.clone();
                if let Some(mensaje) =
                    orden_del_cliente(&text, &mut vista, &batch, knowledge.as_deref()).await
                    && enviar_texto(&mut writer, &mensaje).await.is_err()
                {
                    break;
                }
                if vista.ruta != antes {
                    ojo.pendiente = false;
                    ojo.retenido = None;
                    ojo.fallo = None;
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
    writer: &mut SplitSink<WebSocket, Message>,
    payload: &str,
) -> Result<(), axum::Error> {
    writer.send(Message::Text(payload.to_string().into())).await
}

struct OjoSprite {
    vigilante: Option<VigilanteSprite>,
    fallo: Option<String>,
    pendiente: bool,
    retenido: Option<Vec<u8>>,
    propio: Option<(PathBuf, Instant)>,
}

impl OjoSprite {
    fn nuevo() -> Self {
        Self {
            vigilante: None,
            fallo: None,
            pendiente: false,
            retenido: None,
            propio: None,
        }
    }

    fn propio_cubre(&self, clave: &Path) -> bool {
        self.propio
            .as_ref()
            .is_some_and(|(ruta, hasta)| Instant::now() < *hasta && ruta == clave)
    }
}

struct VigilanteSprite {
    clave: PathBuf,
    nombre: OsString,
    _watcher: Box<dyn Watcher + Send>,
    rx: Receiver<notify::Result<Event>>,
}

// shortcut: en macOS se sondea cada 200 ms porque FSEvents puede tumbar el hilo, volver a recommended_watcher cuando notify acepte los flags nuevos.
fn nuevo_vigilante(
    tx: std::sync::mpsc::Sender<notify::Result<Event>>,
) -> Result<Box<dyn Watcher + Send>, notify::Error> {
    if cfg!(target_os = "macos") {
        Ok(Box::new(notify::PollWatcher::new(
            tx,
            notify::Config::default().with_poll_interval(Duration::from_millis(200)),
        )?))
    } else {
        Ok(Box::new(notify::recommended_watcher(tx)?))
    }
}

impl VigilanteSprite {
    fn abrir(ruta: &Path) -> Result<Self, String> {
        let nombre = ruta
            .file_name()
            .ok_or_else(|| format!("No se pudo vigilar '{}': no es un archivo", ruta.display()))?
            .to_os_string();
        let padre = ruta
            .parent()
            .filter(|padre| padre.is_dir())
            .ok_or_else(|| {
                format!(
                    "No se pudo vigilar '{}': la carpeta no existe",
                    ruta.display()
                )
            })?;
        let (tx, rx) = std::sync::mpsc::channel();
        let mut watcher = nuevo_vigilante(tx)
            .map_err(|error| format!("No se pudo vigilar '{}': {error}", ruta.display()))?;
        // shortcut: se vigila la carpeta del sprite para ver el renombrado atómico, vigilar el archivo si notify avisa del reemplazo.
        watcher
            .watch(padre, RecursiveMode::NonRecursive)
            .map_err(|error| format!("No se pudo vigilar '{}': {error}", ruta.display()))?;
        let vigia = Self {
            clave: canonical_sprite_key(ruta),
            nombre,
            _watcher: watcher,
            rx,
        };
        vigia.poll()?;
        Ok(vigia)
    }

    fn poll(&self) -> Result<bool, String> {
        let mut cambio = false;
        loop {
            match self.rx.try_recv() {
                Ok(Ok(event)) => {
                    if self.afecta(&event) {
                        cambio = true;
                    }
                }
                Ok(Err(error)) => {
                    return Err(format!("No se pudo vigilar el sprite: {error}"));
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    return Err("No se pudo vigilar el sprite: la vigilancia se cortó".to_string());
                }
            }
        }
        Ok(cambio)
    }

    fn afecta(&self, event: &Event) -> bool {
        match event.kind {
            EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_) | EventKind::Any => {
            }
            _ => return false,
        }
        if event.paths.is_empty() {
            return true;
        }
        event.paths.iter().any(|path| {
            canonical_sprite_key(path) == self.clave
                || path.file_name() == Some(self.nombre.as_os_str())
        })
    }
}

async fn aplicar_mutacion(
    writer: &mut SplitSink<WebSocket, Message>,
    vista: &mut Vista,
    ojo: &mut OjoSprite,
    event: MutationEvent,
) -> Result<(), axum::Error> {
    let Ok(payload) = serde_json::to_string(&event) else {
        return Ok(());
    };
    enviar_texto(writer, &payload).await?;
    if !es_aseprite(&event.path) {
        return Ok(());
    }
    ojo.propio = Some((
        canonical_sprite_key(Path::new(&event.path)),
        Instant::now() + Duration::from_millis(PROPIO_MS),
    ));
    ojo.pendiente = false;
    ojo.retenido = None;
    if vista.ruta.as_deref() != Some(event.path.as_str()) {
        vista.capa = None;
        vista.bytes = None;
    }
    vista.ruta = Some(event.path.clone());
    let mut lienzo = lienzo_para(&event.path, vista.capa.as_deref()).await;
    if lienzo.is_err() && vista.capa.take().is_some() {
        lienzo = lienzo_para(&event.path, None).await;
    }
    match lienzo {
        Ok((mensaje, bytes)) => {
            vista.bytes = Some(bytes);
            enviar_texto(writer, &mensaje).await?;
        }
        Err(message) => {
            enviar_texto(writer, &error_json(&message)).await?;
        }
    }
    Ok(())
}

async fn mirar_sprite(
    writer: &mut SplitSink<WebSocket, Message>,
    vista: &mut Vista,
    batch: &BatchEngine,
    ojo: &mut OjoSprite,
) -> Result<(), axum::Error> {
    let Some(ruta) = vista.ruta.clone() else {
        ojo.vigilante = None;
        ojo.pendiente = false;
        ojo.retenido = None;
        return Ok(());
    };
    if ojo.fallo.as_deref() == Some(ruta.as_str()) {
        return Ok(());
    }
    let clave = canonical_sprite_key(Path::new(&ruta));
    let misma = ojo
        .vigilante
        .as_ref()
        .is_some_and(|vigia| vigia.clave == clave);
    if !misma {
        match VigilanteSprite::abrir(Path::new(&ruta)) {
            Ok(vigia) => ojo.vigilante = Some(vigia),
            Err(mensaje) => {
                ojo.vigilante = None;
                ojo.fallo = Some(ruta);
                return enviar_texto(writer, &error_json(&mensaje)).await;
            }
        }
    }
    let cambio = match ojo.vigilante.as_ref().map(VigilanteSprite::poll) {
        Some(Ok(cambio)) => cambio,
        Some(Err(mensaje)) => {
            ojo.vigilante = None;
            ojo.fallo = Some(ruta);
            return enviar_texto(writer, &error_json(&mensaje)).await;
        }
        None => false,
    };
    if !cambio && !ojo.pendiente {
        return Ok(());
    }
    let leidos = tokio::fs::read(&ruta).await.ok();
    if ojo.propio_cubre(&clave) {
        ojo.pendiente = false;
        ojo.retenido = None;
        if let Some(bytes) = leidos {
            vista.bytes = Some(bytes);
        }
        return Ok(());
    }
    if leidos.is_some() && leidos == vista.bytes && ojo.retenido.is_none() {
        ojo.pendiente = false;
        return Ok(());
    }
    if !ojo.pendiente {
        // shortcut: el cambio espera un tick de 400 ms por si el MutationEvent aún no llegó, bajar el reloj si el aviso tiene que salir en el mismo tick.
        ojo.retenido = vista.bytes.clone();
        ojo.pendiente = true;
        return Ok(());
    }
    ojo.pendiente = false;
    let previo = ojo.retenido.take();
    if let Some(previo) = previo {
        let _ = batch.anotar_externo(Path::new(&ruta), &previo);
    }
    let mut lienzo = lienzo_para(&ruta, vista.capa.as_deref()).await;
    if lienzo.is_err() && vista.capa.take().is_some() {
        lienzo = lienzo_para(&ruta, None).await;
    }
    match lienzo {
        Ok((mensaje, bytes)) => {
            vista.bytes = Some(bytes);
            let mensaje = con_historial(batch, &ruta, mensaje);
            enviar_texto(writer, &mensaje).await?;
        }
        Err(message) => {
            if let Some(bytes) = leidos {
                vista.bytes = Some(bytes);
            }
            enviar_texto(writer, &error_json(&message)).await?;
        }
    }
    enviar_texto(
        writer,
        &json!({
            "tipo": "externo",
            "mensaje": "El archivo cambió fuera del turno del agente.",
        })
        .to_string(),
    )
    .await
}

async fn orden_del_cliente(
    text: &str,
    vista: &mut Vista,
    batch: &BatchEngine,
    knowledge: Option<&Path>,
) -> Option<String> {
    let value: Value = serde_json::from_str(text).ok()?;
    if let Some(accion) = texto(&value, "conocimiento") {
        return Some(conocimiento(knowledge, accion, &value).await);
    }
    if let Some(id) = texto(&value, "restaurar") {
        return restaurar(batch, texto(&value, "ruta").unwrap_or(""), id).await;
    }
    if let Some(id) = texto(&value, "comparar") {
        return Some(comparar(batch, texto(&value, "ruta").unwrap_or(""), id).await);
    }
    if let Some(ruta) = texto(&value, "abrir") {
        return Some(match preparar_ruta(ruta) {
            Ok(ruta) => {
                vista.ruta = Some(ruta.clone());
                vista.capa = None;
                vista.bytes = None;
                match lienzo_para(&ruta, None).await {
                    Ok((mensaje, bytes)) => {
                        vista.bytes = Some(bytes);
                        con_historial(batch, &ruta, mensaje)
                    }
                    Err(message) => error_json(&message),
                }
            }
            Err(message) => error_json(&message),
        });
    }
    if value.get("escritorio").is_some() {
        return Some(abrir_en_escritorio(batch, vista.ruta.as_deref()));
    }
    let capa = texto(&value, "capa")?;
    let capa = capa.trim();
    vista.capa = if capa.is_empty() {
        None
    } else {
        Some(capa.to_string())
    };
    let Some(ruta) = vista.ruta.clone() else {
        return Some(error_json("Abre un .aseprite antes de elegir una capa"));
    };
    Some(match lienzo_para(&ruta, vista.capa.as_deref()).await {
        Ok((mensaje, bytes)) => {
            vista.bytes = Some(bytes);
            mensaje
        }
        Err(message) => error_json(&message),
    })
}

async fn lienzo_para(ruta: &str, capa: Option<&str>) -> Result<(String, Vec<u8>), String> {
    let ruta = ruta.to_string();
    let capa = capa.map(str::to_string);
    match tokio::task::spawn_blocking(move || lienzo_json(&ruta, capa.as_deref())).await {
        Ok(result) => result,
        Err(error) => Err(format!("No se pudo componer el lienzo: {error}")),
    }
}

fn texto<'a>(value: &'a Value, clave: &str) -> Option<&'a str> {
    value.get(clave).and_then(|item| item.as_str())
}

async fn conocimiento(root: Option<&Path>, accion: &str, value: &Value) -> String {
    let root = root.map(Path::to_path_buf);
    let accion = accion.to_string();
    let clase = texto(value, "clase").unwrap_or("").to_string();
    let nombre = texto(value, "nombre").unwrap_or("").to_string();
    let destino = texto(value, "destino").unwrap_or("").to_string();
    let titulo = texto(value, "titulo").unwrap_or("").to_string();
    let etiquetas = texto(value, "etiquetas").unwrap_or("").to_string();
    let skills = texto(value, "skills").unwrap_or("").to_string();
    let refs = texto(value, "refs").unwrap_or("").to_string();
    let referencia = texto(value, "referencia").unwrap_or("").to_string();
    let cuerpo = texto(value, "cuerpo").unwrap_or("").to_string();
    match tokio::task::spawn_blocking(move || {
        let store = abrir_conocimiento(root.as_deref())?;
        match accion.as_str() {
            "listar" => listar_conocimiento(&store),
            "leer" => leer_conocimiento(&store, &clase, &nombre, &destino),
            "grafo" => grafo_conocimiento(&store),
            "guardar" => guardar_conocimiento(
                &store,
                &Edicion {
                    clase: &clase,
                    nombre: &nombre,
                    destino: &destino,
                    titulo: &titulo,
                    etiquetas: &etiquetas,
                    skills: &skills,
                    refs: &refs,
                    cuerpo: &cuerpo,
                },
            ),
            "ver" => ver_referencia(&store, &clase, &nombre, &destino, &referencia),
            _ => Err("conocimiento admite listar, leer, guardar, grafo o ver".to_string()),
        }
    })
    .await
    {
        Ok(Ok(mensaje)) => mensaje,
        Ok(Err(message)) => error_json(&message),
        Err(error) => error_json(&format!("No se pudo usar knowledge: {error}")),
    }
}

fn abrir_conocimiento(root: Option<&Path>) -> Result<KnowledgeStore, String> {
    match root {
        Some(root) => KnowledgeStore::new(root).map_err(|error| error.to_string()),
        None => KnowledgeStore::from_env().map_err(|error| error.to_string()),
    }
}

fn listar_conocimiento(store: &KnowledgeStore) -> Result<String, String> {
    let skills = store.list_skills().map_err(|error| error.to_string())?;
    let proyectos = store
        .matching_projects("", "", "")
        .map_err(|error| error.to_string())?;
    serde_json::to_string(&json!({
        "tipo": "conocimiento",
        "accion": "lista",
        "raiz": store.root().display().to_string(),
        "skills": skills.iter().map(|doc| json!({
            "slug": doc.slug,
            "titulo": doc.title,
        })).collect::<Vec<_>>(),
        "proyectos": proyectos.iter().map(|project| json!({
            "nombre": project.name,
            "titulo": project.title,
            "guias": project.guides.iter().map(|guide| json!({
                "slug": guide.slug,
                "titulo": guide.title,
            })).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
    }))
    .map_err(|error| format!("No se pudo serializar el knowledge: {error}"))
}

fn grafo_conocimiento(store: &KnowledgeStore) -> Result<String, String> {
    let graph = store.knowledge_graph().map_err(|error| error.to_string())?;
    serde_json::to_string(&json!({
        "tipo": "conocimiento",
        "accion": "grafo",
        "nodos": graph.nodes.iter().map(|node| json!({
            "id": node.id,
            "clase": node.kind.clave(),
            "titulo": node.title,
            "nombre": node.name,
            "destino": node.target,
        })).collect::<Vec<_>>(),
        "aristas": graph.edges.iter().map(|edge| json!({
            "desde": edge.from,
            "hacia": edge.to,
        })).collect::<Vec<_>>(),
    }))
    .map_err(|error| format!("No se pudo serializar el grafo: {error}"))
}

fn leer_conocimiento(
    store: &KnowledgeStore,
    clase: &str,
    nombre: &str,
    destino: &str,
) -> Result<String, String> {
    let reading = match clase {
        "skill" => store
            .read_skill(nombre, false, 0)
            .map_err(|error| error.to_string())?,
        "proyecto" => store
            .read_project(nombre, destino, false, 0)
            .map_err(|error| error.to_string())?,
        _ => return Err("clase admite skill o proyecto".to_string()),
    };
    let Some(doc) = reading
        .documents
        .iter()
        .find(|item| item.depth == 0)
        .map(|item| &item.doc)
    else {
        return Err("Ese documento no tiene texto".to_string());
    };
    serde_json::to_string(&json!({
        "tipo": "conocimiento",
        "accion": "documento",
        "clase": clase,
        "nombre": nombre,
        "destino": destino,
        "titulo": doc.title,
        "etiquetas": doc.tags.join(", "),
        "skills": doc.linked_skills.join(", "),
        "refs": doc.refs.join(", "),
        "cuerpo": doc.body,
    }))
    .map_err(|error| format!("No se pudo serializar el documento: {error}"))
}

struct Edicion<'a> {
    clase: &'a str,
    nombre: &'a str,
    destino: &'a str,
    titulo: &'a str,
    etiquetas: &'a str,
    skills: &'a str,
    refs: &'a str,
    cuerpo: &'a str,
}

fn guardar_conocimiento(store: &KnowledgeStore, edicion: &Edicion<'_>) -> Result<String, String> {
    let saved = match edicion.clase {
        "skill" => store
            .save_skill(SaveSkill {
                name: edicion.nombre,
                content: edicion.cuerpo,
                title: edicion.titulo,
                tags: edicion.etiquetas,
                linked_skills: edicion.skills,
                attach_references: edicion.refs,
                copy_references: false,
                overwrite: true,
            })
            .map_err(|error| error.to_string())?,
        "proyecto" => store
            .save_project_guide(SaveGuide {
                project: edicion.nombre,
                target: edicion.destino,
                content: edicion.cuerpo,
                title: edicion.titulo,
                tags: edicion.etiquetas,
                linked_skills: edicion.skills,
                attach_references: edicion.refs,
                copy_references: false,
                overwrite: true,
                is_entity_folder: false,
            })
            .map_err(|error| error.to_string())?,
        _ => return Err("clase admite skill o proyecto".to_string()),
    };
    serde_json::to_string(&json!({
        "tipo": "conocimiento",
        "accion": "guardado",
        "slug": saved.slug,
        "mensaje": "Documento guardado",
    }))
    .map_err(|error| format!("No se pudo serializar el guardado: {error}"))
}

fn ver_referencia(
    store: &KnowledgeStore,
    clase: &str,
    nombre: &str,
    destino: &str,
    referencia: &str,
) -> Result<String, String> {
    let view = match clase {
        "skill" => store
            .view_skill_reference(nombre, referencia)
            .map_err(|error| error.to_string())?,
        "proyecto" => store
            .view_guide_reference(nombre, destino, referencia)
            .map_err(|error| error.to_string())?,
        _ => return Err("clase admite skill o proyecto".to_string()),
    };
    serde_json::to_string(&json!({
        "tipo": "conocimiento",
        "accion": "vista",
        "referencia": referencia,
        "datos": reference_json(&view),
        "png": BASE64_STANDARD.encode(&view.png),
    }))
    .map_err(|error| format!("No se pudo serializar la vista: {error}"))
}

async fn restaurar(batch: &BatchEngine, ruta: &str, id: &str) -> Option<String> {
    let ruta = match preparar_ruta(ruta) {
        Ok(ruta) => ruta,
        Err(message) => return Some(error_json(&message)),
    };
    let id = id.trim();
    if id.is_empty() {
        return Some(error_json("Indica el paso a restaurar"));
    }
    match batch.revert_snapshot(Path::new(&ruta), id).await {
        Ok(_) => None,
        Err(error) => Some(error_json(&error.to_string())),
    }
}

async fn comparar(batch: &BatchEngine, ruta: &str, id: &str) -> String {
    let ruta = match preparar_ruta(ruta) {
        Ok(ruta) => ruta,
        Err(message) => return error_json(&message),
    };
    let id = id.trim().to_string();
    if id.is_empty() {
        return error_json("Indica el paso a comparar");
    }
    let (antes, despues) = match batch.snapshot_pair(Path::new(&ruta), &id).await {
        Ok(pair) => pair,
        Err(error) => return error_json(&error.to_string()),
    };
    match tokio::task::spawn_blocking(move || {
        comparacion_json(&ruta, &id, antes.as_deref(), despues.as_deref())
    })
    .await
    {
        Ok(Ok(mensaje)) => mensaje,
        Ok(Err(message)) => error_json(&message),
        Err(error) => error_json(&format!("No se pudo comparar el paso: {error}")),
    }
}

fn con_historial(batch: &BatchEngine, ruta: &str, mensaje: String) -> String {
    let mut value: Value = match serde_json::from_str(&mensaje) {
        Ok(value) => value,
        Err(_) => return mensaje,
    };
    if value.get("tipo").and_then(|item| item.as_str()) != Some("lienzo") {
        return mensaje;
    }
    let pasos = batch
        .list_snapshots(Path::new(ruta))
        .into_iter()
        .map(|info| {
            json!({
                "id": info.id,
                "herramienta": info.tool,
                "argumentos": info.args_summary,
                "creado": info.created_at,
            })
        })
        .collect::<Vec<_>>();
    value["historial"] = json!(pasos);
    value.to_string()
}

const AVISO_ESCRITORIO: &str = "No guardes desde Aseprite mientras el agente esté dibujando.";

fn abrir_en_escritorio(batch: &BatchEngine, ruta: Option<&str>) -> String {
    let Some(ruta) = ruta else {
        return error_json("Abre un .aseprite antes de abrirlo en Aseprite");
    };
    let ruta = match preparar_ruta(ruta) {
        Ok(ruta) => ruta,
        Err(message) => return error_json(&message),
    };
    if !Path::new(&ruta).is_file() {
        return error_json(&format!("No se encontró el archivo '{ruta}'"));
    }
    let binary = batch.binary();
    if binary_explicito_ausente(binary) {
        return error_json(&format!(
            "La ruta configurada en ASEPRITE_PATH no existe: {}",
            binary.display()
        ));
    }
    match lanzar_escritorio(binary, &ruta) {
        Ok(()) => json!({
            "tipo": "aseprite",
            "ruta": ruta,
            "aviso": AVISO_ESCRITORIO,
        })
        .to_string(),
        Err(message) => error_json(&message),
    }
}

fn binary_explicito_ausente(binary: &Path) -> bool {
    binary
        .parent()
        .is_some_and(|parent| !parent.as_os_str().is_empty())
        && !binary.is_file()
}

fn comando_escritorio(binary: &Path, ruta: &str) -> std::process::Command {
    let mut command = std::process::Command::new(binary);
    command
        .arg(ruta)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    command
}

fn lanzar_escritorio(binary: &Path, ruta: &str) -> Result<(), String> {
    let mut child = comando_escritorio(binary, ruta).spawn().map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            "No se encontró Aseprite. Define ASEPRITE_PATH o instala el ejecutable en PATH"
                .to_string()
        } else {
            format!("No se pudo abrir Aseprite: {error}")
        }
    })?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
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

fn lienzo_json(ruta: &str, capa: Option<&str>) -> Result<(String, Vec<u8>), String> {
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
    let texto = serde_json::to_string(&json!({
        "tipo": "lienzo",
        "ruta": ruta,
        "ancho": sprite.width,
        "alto": sprite.height,
        "capa": capa,
        "capas": capas,
        "etiquetas": etiquetas,
        "frames": frames,
    }))
    .map_err(|error| format!("No se pudo serializar el lienzo: {error}"))?;
    Ok((texto, bytes))
}

fn error_json(mensaje: &str) -> String {
    json!({ "tipo": "error", "mensaje": mensaje }).to_string()
}

fn comparacion_json(
    ruta: &str,
    id: &str,
    antes: Option<&[u8]>,
    despues: Option<&[u8]>,
) -> Result<String, String> {
    let antes = decodificar_sprite(antes)?;
    let despues = decodificar_sprite(despues)?;
    if antes.is_none() && despues.is_none() {
        return Err("Ese paso no tiene una imagen que comparar".to_string());
    }
    let ancho = medida_sprite(|sprite| sprite.width, antes.as_ref(), despues.as_ref());
    let alto = medida_sprite(|sprite| sprite.height, antes.as_ref(), despues.as_ref());
    let frames = antes
        .as_ref()
        .map(|sprite| sprite.frames.len())
        .unwrap_or(0)
        .max(
            despues
                .as_ref()
                .map(|sprite| sprite.frames.len())
                .unwrap_or(0),
        );
    // shortcut: antes, después y máscara comparten el tope del lienzo, comprimir si no caben.
    let pixeles = (ancho as usize)
        .checked_mul(alto as usize)
        .and_then(|total| total.checked_mul(4))
        .and_then(|total| total.checked_mul(frames))
        .and_then(|total| total.checked_mul(3))
        .ok_or_else(|| {
            "La comparación supera el tamaño que el lienzo en vivo puede enviar".to_string()
        })?;
    if pixeles > MAX_RGBA_BYTES {
        return Err(format!(
            "La comparación supera los {MAX_RGBA_BYTES} bytes de RGBA que el lienzo en vivo puede enviar"
        ));
    }
    let mut vista_antes = Vec::with_capacity(frames);
    let mut vista_despues = Vec::with_capacity(frames);
    let mut mascara = Vec::with_capacity(frames);
    for frame in 1..=frames {
        let crudo_antes = crudo_de_frame(antes.as_ref(), frame, ancho, alto)?;
        let crudo_despues = crudo_de_frame(despues.as_ref(), frame, ancho, alto)?;
        let crudo_mascara = mascara_de(&crudo_antes, &crudo_despues);
        vista_antes.push(json!({ "numero": frame, "rgba": BASE64_STANDARD.encode(crudo_antes) }));
        vista_despues
            .push(json!({ "numero": frame, "rgba": BASE64_STANDARD.encode(crudo_despues) }));
        mascara.push(json!({ "numero": frame, "rgba": BASE64_STANDARD.encode(crudo_mascara) }));
    }
    serde_json::to_string(&json!({
        "tipo": "comparacion",
        "id": id,
        "ruta": ruta,
        "ancho": ancho,
        "alto": alto,
        "antes": vista_antes,
        "despues": vista_despues,
        "mascara": mascara,
    }))
    .map_err(|error| format!("No se pudo serializar la comparación: {error}"))
}

fn decodificar_sprite(bytes: Option<&[u8]>) -> Result<Option<SpriteFile>, String> {
    match bytes {
        None => Ok(None),
        Some(bytes) => SpriteFile::from_bytes(bytes)
            .map(Some)
            .map_err(|error| error.to_string()),
    }
}

fn medida_sprite(
    medida: impl Fn(&SpriteFile) -> u16,
    antes: Option<&SpriteFile>,
    despues: Option<&SpriteFile>,
) -> u16 {
    antes
        .map(&medida)
        .unwrap_or(0)
        .max(despues.map(&medida).unwrap_or(0))
}

fn crudo_de_frame(
    sprite: Option<&SpriteFile>,
    frame: usize,
    ancho: u16,
    alto: u16,
) -> Result<Vec<u8>, String> {
    let ancho = usize::from(ancho);
    let alto = usize::from(alto);
    let mut raw = vec![0u8; ancho * alto * 4];
    let Some(sprite) = sprite.filter(|sprite| frame > 0 && frame <= sprite.frames.len()) else {
        return Ok(raw);
    };
    let canvas = sprite
        .render_frame(frame, None)
        .map_err(|error| error.to_string())?;
    for y in 0..canvas.height {
        for x in 0..canvas.width {
            let pixel = canvas.pixels[(y * canvas.width + x) as usize].to_array();
            let index = (y as usize * ancho + x as usize) * 4;
            raw[index..index + 4].copy_from_slice(&pixel);
        }
    }
    Ok(raw)
}

fn mascara_de(antes: &[u8], despues: &[u8]) -> Vec<u8> {
    let mut raw = vec![0u8; antes.len()];
    for index in (0..antes.len()).step_by(4) {
        if antes[index..index + 4] != despues[index..index + 4] {
            raw[index..index + 4].copy_from_slice(&MASCARA_RGBA);
        }
    }
    raw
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

        let compuesto: Value = serde_json::from_str(&lienzo_json(&ruta, None).unwrap().0).unwrap();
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
            serde_json::from_str(&lienzo_json(&ruta, Some("Fondo")).unwrap().0).unwrap();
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

    #[test]
    fn la_mascara_marca_solo_el_pixel_que_cambio() {
        let antes = sprite_plano([255, 0, 0, 255]);
        let mut builder = SpriteBuilder::new(2, 2, ColorMode::Rgba);
        let capa = builder.add_layer(LayerSpec::image("Capa"));
        let frame = builder.add_frame(100);
        let mut pixels = [255u8, 0, 0, 255].repeat(4);
        pixels[..4].copy_from_slice(&[0, 0, 255, 255]);
        builder.add_compressed_cel(frame, capa, 0, 0, 2, 2, 255, 0, &pixels);
        let despues = builder.build();
        let comparado: Value = serde_json::from_str(
            &comparacion_json("hero.aseprite", "paso-1", Some(&antes), Some(&despues)).unwrap(),
        )
        .unwrap();
        assert_eq!(
            pixel(comparado["antes"][0]["rgba"].as_str().unwrap(), 0),
            [255, 0, 0, 255]
        );
        assert_eq!(
            pixel(comparado["despues"][0]["rgba"].as_str().unwrap(), 0),
            [0, 0, 255, 255]
        );
        assert_eq!(
            pixel(comparado["mascara"][0]["rgba"].as_str().unwrap(), 0),
            MASCARA_RGBA
        );
        assert_eq!(
            pixel(comparado["mascara"][0]["rgba"].as_str().unwrap(), 1),
            [0, 0, 0, 0]
        );
    }

    fn sprite_plano(color: [u8; 4]) -> Vec<u8> {
        let mut builder = SpriteBuilder::new(2, 2, ColorMode::Rgba);
        let capa = builder.add_layer(LayerSpec::image("Capa"));
        let frame = builder.add_frame(100);
        builder.add_compressed_cel(frame, capa, 0, 0, 2, 2, 255, 0, &color.repeat(4));
        builder.build()
    }

    #[test]
    fn el_escritorio_exige_el_archivo_abierto_y_no_usa_un_shell() {
        let batch = BatchEngine::session();
        let vacio = abrir_en_escritorio(&batch, None);
        assert!(vacio.contains("Abre un .aseprite"), "{vacio}");
        let falta = abrir_en_escritorio(&batch, Some(r"C:\no-existe-aseprite-mcp\hero.aseprite"));
        assert!(falta.contains("No se encontró"), "{falta}");
        let traviesa = abrir_en_escritorio(&batch, Some("../fuera.aseprite"));
        assert!(traviesa.contains(".."), "{traviesa}");
        assert!(!binary_explicito_ausente(Path::new("aseprite.exe")));
        let ausente = std::env::temp_dir()
            .join("no-existe-aseprite-mcp")
            .join("aseprite.exe");
        assert!(binary_explicito_ausente(&ausente), "{}", ausente.display());

        let comando = comando_escritorio(Path::new("aseprite.exe"), r"C:\dibujo\hero.aseprite");
        assert_eq!(comando.get_program(), std::ffi::OsStr::new("aseprite.exe"));
        let args: Vec<_> = comando.get_args().collect();
        assert_eq!(args, [std::ffi::OsStr::new(r"C:\dibujo\hero.aseprite")]);
    }
}
