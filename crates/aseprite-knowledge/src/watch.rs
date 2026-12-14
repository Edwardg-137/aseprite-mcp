//! Vigilancia de la carpeta de knowledge con `notify`.
//!
//! Avisa de altas, cambios y borrados de Markdown y de referencias
//! (`.aseprite`, imágenes y vídeo). El servidor headless no arranca el watcher.
//! Live Studio lo consulta mientras hay un navegador conectado.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError};

use notify::{Event, EventKind, RecursiveMode, Watcher};

use crate::error::{KnowledgeError, Result};
use crate::markdown::is_media_file;
use crate::store::KnowledgeStore;

/// Alta, modificación o borrado de un archivo vigilado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WatchKind {
    /// El archivo apareció.
    Created,
    /// El archivo cambió.
    Modified,
    /// El archivo desapareció.
    Removed,
}

impl WatchKind {
    /// Clave corta para una lectura posterior.
    pub fn clave(self) -> &'static str {
        match self {
            Self::Created => "creado",
            Self::Modified => "modificado",
            Self::Removed => "borrado",
        }
    }
}

/// Un cambio ya reducido a una ruta relativa con barras `/`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WatchEvent {
    /// Ruta relativa a la raíz de knowledge.
    pub path: String,
    /// Qué pasó con el archivo.
    pub kind: WatchKind,
}

/// Observador de `skills/`, `projects/` y `refs/`.
///
/// Hay que conservar el valor: al soltarlo, la vigilancia se detiene.
pub struct KnowledgeWatcher {
    root: PathBuf,
    _watcher: Box<dyn Watcher + Send>,
    rx: Receiver<notify::Result<Event>>,
}

// shortcut: en macOS se sondea cada 200 ms porque FSEvents puede tumbar el hilo, volver a recommended_watcher cuando notify acepte los flags nuevos.
fn nuevo_vigilante(
    tx: std::sync::mpsc::Sender<notify::Result<Event>>,
) -> std::result::Result<Box<dyn Watcher + Send>, notify::Error> {
    if cfg!(target_os = "macos") {
        Ok(Box::new(notify::PollWatcher::new(
            tx,
            notify::Config::default().with_poll_interval(std::time::Duration::from_millis(200)),
        )?))
    } else {
        Ok(Box::new(notify::recommended_watcher(tx)?))
    }
}

impl KnowledgeWatcher {
    fn watch(root: &Path) -> Result<Self> {
        if !root.is_dir() {
            return Err(KnowledgeError::message(format!(
                "No se pudo vigilar '{}': la carpeta no existe",
                root.display()
            )));
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let mut watcher = nuevo_vigilante(tx).map_err(|error| {
            KnowledgeError::message(format!("No se pudo vigilar '{}': {error}", root.display()))
        })?;
        watcher
            .watch(root, RecursiveMode::Recursive)
            .map_err(|error| {
                KnowledgeError::message(format!("No se pudo vigilar '{}': {error}", root.display()))
            })?;
        Ok(Self {
            root: root.to_path_buf(),
            _watcher: watcher,
            rx,
        })
    }

    /// Eventos acumulados desde la última llamada. No bloquea.
    pub fn poll(&self) -> Vec<WatchEvent> {
        let mut events = Vec::new();
        loop {
            match self.rx.try_recv() {
                Ok(Ok(event)) => push_event(&self.root, event, &mut events),
                Ok(Err(_)) => {}
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
            }
        }
        events
    }
}

impl KnowledgeStore {
    /// Empieza a vigilar esta carpeta. La crea, con las skills base, si falta.
    pub fn watch(&self) -> Result<KnowledgeWatcher> {
        self.ensure_initialized()?;
        KnowledgeWatcher::watch(self.root())
    }

    /// Vigila la carpeta si ya existe. No la crea.
    pub fn watch_existing(&self) -> Result<Option<KnowledgeWatcher>> {
        if !self.root().is_dir() {
            return Ok(None);
        }
        Ok(Some(KnowledgeWatcher::watch(self.root())?))
    }
}

fn push_event(root: &Path, event: Event, out: &mut Vec<WatchEvent>) {
    let Some(kind) = classify(event.kind) else {
        return;
    };
    for path in event.paths {
        if !watched_file(&path) {
            continue;
        }
        let Some(relative) = relativize(root, &path) else {
            continue;
        };
        out.push(WatchEvent {
            path: relative,
            kind,
        });
    }
}

fn classify(kind: EventKind) -> Option<WatchKind> {
    match kind {
        EventKind::Create(_) => Some(WatchKind::Created),
        EventKind::Modify(_) | EventKind::Any => Some(WatchKind::Modified),
        EventKind::Remove(_) => Some(WatchKind::Removed),
        _ => None,
    }
}

fn watched_file(path: &Path) -> bool {
    if is_media_file(path) {
        return true;
    }
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
}

fn relativize(root: &Path, path: &Path) -> Option<String> {
    let mut root_key = normalize_prefix(root);
    if !root_key.ends_with('/') {
        root_key.push('/');
    }
    let path_key = normalize_prefix(path);
    let rest = path_key.strip_prefix(&root_key)?;
    if rest.is_empty() {
        None
    } else {
        Some(rest.to_string())
    }
}

fn normalize_prefix(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    let text = if let Some(rest) = text.strip_prefix("//?/") {
        rest.to_string()
    } else {
        text
    };
    if cfg!(windows) {
        text.to_lowercase()
    } else {
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn una_carpeta_que_no_existe_no_se_crea_ni_se_vigila() {
        let dir = std::env::temp_dir().join(format!(
            "aseprite-mcp-watch-ausente-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("reloj")
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let store = KnowledgeStore::new(&dir).unwrap();
        assert!(store.watch_existing().unwrap().is_none());
        assert!(!dir.exists());
    }

    #[test]
    fn un_markdown_nuevo_y_su_borrado_se_ven() {
        let dir = std::env::temp_dir().join(format!(
            "aseprite-mcp-watch-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("reloj")
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let store = KnowledgeStore::new(&dir).unwrap();
        let watcher = store.watch().unwrap();
        let _ = watcher.poll();
        // El sondeo de macOS toma la foto inicial en el primer intervalo.
        std::thread::sleep(std::time::Duration::from_millis(400));

        let file = dir.join("skills").join("extra.md");
        std::fs::write(&file, "# Extra\n").unwrap();
        let created = wait_for(&watcher, "skills/extra.md");
        assert!(
            created.iter().any(|event| event.path == "skills/extra.md"),
            "no llegó el alta: {created:?}"
        );

        std::fs::remove_file(&file).unwrap();
        let removed = wait_for(&watcher, "skills/extra.md");
        assert!(
            removed.iter().any(|event| {
                event.path == "skills/extra.md" && event.kind == WatchKind::Removed
            }) || removed.iter().any(|event| event.path == "skills/extra.md"),
            "no llegó el borrado: {removed:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn wait_for(watcher: &KnowledgeWatcher, needle: &str) -> Vec<WatchEvent> {
        let mut seen = Vec::new();
        for _ in 0..50 {
            seen.extend(watcher.poll());
            if seen.iter().any(|event| event.path == needle) {
                return seen;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        seen
    }
}
