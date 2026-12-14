//! Punto de entrada de una mutación: bloqueo, snapshot, script, diff y evento.

use std::path::Path;

use aseprite_format::Rect;
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;

use crate::diff::{PixelDiff, diff_sprite_bytes};
use crate::error::BatchError;
use crate::lock::{FileLockGuard, FileLockMap, canonical_sprite_key};
use crate::lua::validate_sprite_path;
use crate::runner::{AsepriteRunner, CommandOutput, ProcessSpawner, TokioSpawner};
use crate::snapshot::{SnapshotAfter, SnapshotInfo, SnapshotStore, replace_file_atomic};

const EVENT_CAPACITY: usize = 64;

/// Petición de una herramienta que modifica un `.aseprite`.
#[derive(Debug, Clone)]
pub struct MutationRequest {
    /// Ruta del sprite. Se rechaza si contiene `..`.
    pub sprite_path: std::path::PathBuf,
    /// Nombre de la herramienta MCP.
    pub tool: String,
    /// Argumentos resumidos para el historial.
    pub args_summary: String,
    /// Script Lua completo.
    pub script: String,
    /// Si es `true`, Aseprite abre el archivo antes del script y debe existir.
    pub open_existing: bool,
}

/// Lo que ve el llamador cuando el script terminó bien.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MutationReport {
    /// Salida estándar de Aseprite.
    pub stdout: String,
    /// Snapshot tomado antes de mutar. `None` si el historial está desactivado.
    pub snapshot_id: Option<String>,
    /// Píxeles compuestos que cambiaron.
    pub changed_pixels: usize,
    /// Caja que encierra esos píxeles.
    pub changed_bounds: Option<Rect>,
    /// Tiempo del diff, en milisegundos.
    pub diff_ms: u64,
    /// Aviso si el sprite resultante no se pudo decodificar.
    pub warning: Option<String>,
}

/// Aviso publicado para Live Studio. No se encola si nadie está suscrito.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MutationEvent {
    /// Ruta tal como la pidió la herramienta.
    pub path: String,
    /// Snapshot previo, si se guardó.
    pub snapshot_id: Option<String>,
    /// Herramienta invocada.
    pub tool: String,
    /// Argumentos resumidos.
    pub args_summary: String,
    /// `false` cuando el script imprimió `ERROR:` o el proceso falló.
    pub success: bool,
    /// Mensaje de error del script o del proceso.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Píxeles cambiados. Cero si el diff no se pudo calcular.
    pub changed_pixels: usize,
    /// Caja de cambio del compuesto.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub changed_bounds: Option<Rect>,
    /// Milisegundos del diff.
    pub diff_ms: u64,
    /// Aviso de decodificación, distinto de un fallo del script.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
}

/// Motor transaccional compartido por el servidor MCP.
#[derive(Debug)]
pub struct BatchEngine<S: ProcessSpawner + std::fmt::Debug = TokioSpawner> {
    runner: AsepriteRunner<S>,
    locks: FileLockMap,
    snapshots: SnapshotStore,
    events: broadcast::Sender<MutationEvent>,
}

impl BatchEngine<TokioSpawner> {
    /// Motor real: binario y límites salen del entorno.
    pub fn from_env() -> Result<Self, BatchError> {
        Ok(Self::new(
            AsepriteRunner::from_env()?,
            crate::snapshot_limit_from_env(),
        ))
    }

    /// Sesión de servidor. No exige que Aseprite esté instalado: si falta,
    /// el fallo aparece al ejecutar una herramienta que lo necesite.
    pub fn session() -> Self {
        let binary = std::env::var_os("ASEPRITE_PATH")
            .filter(|value| !value.is_empty())
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                std::path::PathBuf::from(if cfg!(windows) {
                    "aseprite.exe"
                } else {
                    "aseprite"
                })
            });
        Self::new(
            AsepriteRunner::new(binary, crate::timeout_from_env(), TokioSpawner),
            crate::snapshot_limit_from_env(),
        )
    }
}

impl<S: ProcessSpawner + std::fmt::Debug> BatchEngine<S> {
    /// Motor con un lanzador y un tamaño de anillo explícitos.
    pub fn new(runner: AsepriteRunner<S>, snapshot_limit: usize) -> Self {
        let (events, _) = broadcast::channel(EVENT_CAPACITY);
        Self {
            runner,
            locks: FileLockMap::new(),
            snapshots: SnapshotStore::new(snapshot_limit),
            events,
        }
    }

    /// Suscripción al bus. El canal no retiene eventos anteriores.
    pub fn subscribe(&self) -> broadcast::Receiver<MutationEvent> {
        self.events.subscribe()
    }

    /// Ejecutable que usan las mutaciones. Puede no existir: el fallo aparece al lanzarlo.
    pub fn binary(&self) -> &Path {
        self.runner.binary()
    }

    /// Historial del sprite, del paso más antiguo al más reciente.
    pub fn list_snapshots(&self, path: &Path) -> Vec<SnapshotInfo> {
        self.snapshots.list(path)
    }

    /// Anota en el anillo los bytes previos a un guardado que no hizo el agente.
    ///
    /// No lanza Lua ni Aseprite. `None` si el historial está desactivado.
    pub fn anotar_externo(&self, path: &Path, prior: &[u8]) -> Option<SnapshotInfo> {
        self.snapshots
            .record(path, "externo", "", Some(prior.to_vec()))
    }

    /// Bytes del archivo justo antes y justo después de un paso.
    ///
    /// El después de un paso viejo es lo que capturó el paso siguiente.
    /// En el paso más nuevo, el después es el archivo que hay ahora en disco.
    pub async fn snapshot_pair(
        &self,
        path: &Path,
        snapshot_id: &str,
    ) -> Result<(Option<Vec<u8>>, Option<Vec<u8>>), BatchError> {
        let (before, after) = self.snapshots.around(path, snapshot_id)?;
        let after = match after {
            SnapshotAfter::Saved(bytes) => bytes,
            SnapshotAfter::CurrentFile => read_optional(path).await?,
        };
        Ok((before, after))
    }

    /// Ejecuta Lua sin abrir un sprite y sin guardar un snapshot.
    ///
    /// Sirve para un script que no parte de un `.aseprite`. Si el script
    /// imprime una línea `ERROR:`, el resultado es un error.
    pub async fn run_script(&self, script: &str) -> Result<CommandOutput, BatchError> {
        self.runner.execute_script(script, None).await
    }

    /// Ejecuta un script con snapshot previo, diff posterior y evento.
    ///
    /// Si el script falla, el snapshot se conserva para poder restaurar y el
    /// error original se devuelve después de publicar el evento.
    pub async fn mutate(&self, request: MutationRequest) -> Result<MutationReport, BatchError> {
        let path_text = request.sprite_path.display().to_string();
        validate_sprite_path(&path_text)?;
        let _guard = self.locks.lock(&request.sprite_path).await;
        let prior = read_optional(&request.sprite_path).await?;
        if request.open_existing && prior.is_none() {
            return Err(BatchError::FileNotFound(path_text));
        }
        let recorded = self.snapshots.record(
            &request.sprite_path,
            &request.tool,
            &request.args_summary,
            prior.clone(),
        );
        let sprite = request
            .open_existing
            .then_some(request.sprite_path.as_path());
        let script_result = self.runner.execute_script(&request.script, sprite).await;
        let after = read_optional(&request.sprite_path).await?;
        let outcome = diff_outcome(prior.as_deref(), after.as_deref()).await;
        let (success, stdout, error) = match &script_result {
            Ok(output) => (true, output.stdout.clone(), None),
            Err(error) => (false, String::new(), Some(error.to_string())),
        };
        let snapshot_id = recorded.as_ref().map(|info| info.id.clone());
        self.publish(MutationEvent {
            path: path_text,
            snapshot_id: snapshot_id.clone(),
            tool: request.tool,
            args_summary: recorded
                .as_ref()
                .map(|info| info.args_summary.clone())
                .unwrap_or_else(|| request.args_summary.clone()),
            success,
            error,
            changed_pixels: outcome.changed_pixels,
            changed_bounds: outcome.changed_bounds,
            diff_ms: outcome.diff_ms,
            warning: outcome.warning.clone(),
        });
        script_result?;
        Ok(MutationReport {
            stdout,
            snapshot_id,
            changed_pixels: outcome.changed_pixels,
            changed_bounds: outcome.changed_bounds,
            diff_ms: outcome.diff_ms,
            warning: outcome.warning,
        })
    }

    /// Restaura de forma atómica los bytes guardados en `snapshot_id`.
    ///
    /// Si aquel paso se tomó cuando el archivo no existía, la restauración lo borra.
    pub async fn revert_snapshot(
        &self,
        path: &Path,
        snapshot_id: &str,
    ) -> Result<MutationReport, BatchError> {
        let path_text = path.display().to_string();
        validate_sprite_path(&path_text)?;
        let _guard = self.locks.lock(path).await;
        let saved = self.snapshots.prior_bytes(path, snapshot_id)?;
        let before = read_optional(path).await?;
        match &saved {
            None => {
                if tokio::fs::try_exists(path).await? {
                    tokio::fs::remove_file(path).await?;
                }
            }
            Some(bytes) => replace_file_atomic(path, bytes).await?,
        }
        let after = read_optional(path).await?;
        let outcome = diff_outcome(before.as_deref(), after.as_deref()).await;
        self.publish(MutationEvent {
            path: path_text,
            snapshot_id: Some(snapshot_id.to_string()),
            tool: "revert_snapshot".to_string(),
            args_summary: snapshot_id.to_string(),
            success: true,
            error: None,
            changed_pixels: outcome.changed_pixels,
            changed_bounds: outcome.changed_bounds,
            diff_ms: outcome.diff_ms,
            warning: outcome.warning.clone(),
        });
        Ok(MutationReport {
            stdout: String::new(),
            snapshot_id: Some(snapshot_id.to_string()),
            changed_pixels: outcome.changed_pixels,
            changed_bounds: outcome.changed_bounds,
            diff_ms: outcome.diff_ms,
            warning: outcome.warning,
        })
    }

    /// Copia los bytes de un `.aseprite` a otro, con snapshot del destino.
    ///
    /// No lanza Aseprite: el archivo es opaco y una copia exacta conserva
    /// capas, frames y metadatos. Si el destino no existía, restaurar el
    /// snapshot lo borra.
    pub async fn copy_sprite_file(
        &self,
        source: &Path,
        dest: &Path,
        overwrite: bool,
    ) -> Result<MutationReport, BatchError> {
        let source_text = source.display().to_string();
        let dest_text = dest.display().to_string();
        validate_sprite_path(&source_text)?;
        validate_sprite_path(&dest_text)?;
        if canonical_sprite_key(source) == canonical_sprite_key(dest) {
            return Err(BatchError::SamePath);
        }
        let _guards = self.lock_ordered(source, dest).await;
        let bytes = match read_optional(source).await? {
            Some(bytes) => bytes,
            None => return Err(BatchError::FileNotFound(source_text)),
        };
        let prior = read_optional(dest).await?;
        if prior.is_some() && !overwrite {
            return Err(BatchError::DestinationExists(dest_text));
        }
        let recorded = self
            .snapshots
            .record(dest, "copy_sprite", &source_text, prior.clone());
        replace_file_atomic(dest, &bytes).await?;
        let outcome = diff_outcome(prior.as_deref(), Some(bytes.as_slice())).await;
        let snapshot_id = recorded.as_ref().map(|info| info.id.clone());
        self.publish(MutationEvent {
            path: dest_text,
            snapshot_id: snapshot_id.clone(),
            tool: "copy_sprite".to_string(),
            args_summary: source_text,
            success: true,
            error: None,
            changed_pixels: outcome.changed_pixels,
            changed_bounds: outcome.changed_bounds,
            diff_ms: outcome.diff_ms,
            warning: outcome.warning.clone(),
        });
        Ok(MutationReport {
            stdout: String::new(),
            snapshot_id,
            changed_pixels: outcome.changed_pixels,
            changed_bounds: outcome.changed_bounds,
            diff_ms: outcome.diff_ms,
            warning: outcome.warning,
        })
    }

    async fn lock_ordered(&self, left: &Path, right: &Path) -> (FileLockGuard, FileLockGuard) {
        if canonical_sprite_key(left) <= canonical_sprite_key(right) {
            let first = self.locks.lock(left).await;
            let second = self.locks.lock(right).await;
            (first, second)
        } else {
            let first = self.locks.lock(right).await;
            let second = self.locks.lock(left).await;
            (first, second)
        }
    }

    fn publish(&self, event: MutationEvent) {
        if self.events.receiver_count() == 0 {
            return;
        }
        let _ = self.events.send(event);
    }
}

struct DiffOutcome {
    changed_pixels: usize,
    changed_bounds: Option<Rect>,
    diff_ms: u64,
    warning: Option<String>,
}

async fn diff_outcome(before: Option<&[u8]>, after: Option<&[u8]>) -> DiffOutcome {
    let before = before.map(|bytes| bytes.to_vec());
    let after = after.map(|bytes| bytes.to_vec());
    let joined =
        tokio::task::spawn_blocking(move || diff_sprite_bytes(before.as_deref(), after.as_deref()))
            .await;
    match joined {
        Ok(Ok(PixelDiff {
            changed_pixels,
            changed_bounds,
            diff_ms,
        })) => DiffOutcome {
            changed_pixels,
            changed_bounds,
            diff_ms,
            warning: None,
        },
        Ok(Err(error)) => DiffOutcome {
            changed_pixels: 0,
            changed_bounds: None,
            diff_ms: 0,
            warning: Some(error.to_string()),
        },
        Err(error) => DiffOutcome {
            changed_pixels: 0,
            changed_bounds: None,
            diff_ms: 0,
            warning: Some(format!("No se pudo calcular el diff: {error}")),
        },
    }
}

async fn read_optional(path: &Path) -> Result<Option<Vec<u8>>, BatchError> {
    match tokio::fs::read(path).await {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(BatchError::Io(error)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;
    use std::sync::{Arc, Mutex as StdMutex};
    use std::time::Duration;

    use aseprite_format::{ColorMode, LayerSpec, SpriteBuilder};

    use crate::runner::CapturedOutput;

    fn pixel_sprite(x: u32) -> Vec<u8> {
        let mut builder = SpriteBuilder::new(2, 2, ColorMode::Rgba);
        let layer = builder.add_layer(LayerSpec::image("Capa"));
        let frame = builder.add_frame(100);
        let mut pixels = vec![0u8; 16];
        let offset = (x * 4) as usize;
        pixels[offset..offset + 4].copy_from_slice(&[255, 0, 0, 255]);
        builder.add_compressed_cel(frame, layer, 0, 0, 2, 2, 255, 0, &pixels);
        builder.build()
    }

    #[derive(Debug)]
    struct Rewriter {
        path: std::path::PathBuf,
        next: Arc<StdMutex<Vec<u8>>>,
        stdout: Arc<StdMutex<String>>,
    }

    impl ProcessSpawner for Rewriter {
        async fn run(
            &self,
            _program: &Path,
            _args: &[OsString],
            _timeout: Duration,
        ) -> Result<CapturedOutput, BatchError> {
            let bytes = self.next.lock().expect("bytes").clone();
            if !bytes.is_empty() {
                std::fs::write(&self.path, &bytes).expect("escribir sprite");
            }
            Ok(CapturedOutput {
                code: Some(0),
                stdout: self.stdout.lock().expect("stdout").clone(),
                stderr: String::new(),
            })
        }
    }

    fn engine_for(
        path: &Path,
        next: Arc<StdMutex<Vec<u8>>>,
        stdout: Arc<StdMutex<String>>,
        limit: usize,
    ) -> BatchEngine<Rewriter> {
        let runner = AsepriteRunner::new(
            std::path::PathBuf::from("aseprite"),
            Duration::from_secs(5),
            Rewriter {
                path: path.to_path_buf(),
                next,
                stdout,
            },
        );
        BatchEngine::new(runner, limit)
    }

    #[tokio::test]
    async fn mutar_publica_el_diff_y_revertir_restaura_los_bytes() {
        let dir =
            std::env::temp_dir().join(format!("aseprite-batch-engine-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        let file = dir.join("hero.aseprite");
        let original = pixel_sprite(0);
        let moved = pixel_sprite(1);
        std::fs::write(&file, &original).expect("original");

        let next = Arc::new(StdMutex::new(moved.clone()));
        let stdout = Arc::new(StdMutex::new("OK\n".to_string()));
        let engine = engine_for(&file, next, stdout, 2);
        let mut events = engine.subscribe();

        let dotted = dir.join(".").join("hero.aseprite");
        let report = engine
            .mutate(MutationRequest {
                sprite_path: dotted.clone(),
                tool: "draw_pixels".to_string(),
                args_summary: "x=1".to_string(),
                script: "print('ok')".to_string(),
                open_existing: true,
            })
            .await
            .expect("mutación");
        assert_eq!(report.changed_pixels, 2);
        assert_eq!(report.changed_bounds, Some(Rect::new(0, 0, 2, 1)));
        assert_eq!(std::fs::read(&file).expect("despues"), moved);

        let event = events.try_recv().expect("evento");
        assert!(event.success);
        assert_eq!(event.snapshot_id, report.snapshot_id);
        assert_eq!(event.changed_pixels, 2);
        assert_eq!(event.tool, "draw_pixels");

        let listed = engine.list_snapshots(&file);
        assert_eq!(listed.len(), 1);
        let id = report.snapshot_id.expect("id");
        let restored = engine.revert_snapshot(&file, &id).await.expect("revert");
        assert_eq!(std::fs::read(&file).expect("restaurado"), original);
        assert_eq!(restored.changed_pixels, 2);
        let revert_event = events.try_recv().expect("evento de revert");
        assert_eq!(revert_event.tool, "revert_snapshot");
        assert!(revert_event.success);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn un_script_fallido_conserva_el_snapshot_y_no_hay_evento_sin_suscriptor() {
        let dir =
            std::env::temp_dir().join(format!("aseprite-batch-engine-fail-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        let file = dir.join("hero.aseprite");
        let original = pixel_sprite(0);
        std::fs::write(&file, &original).expect("original");
        let next = Arc::new(StdMutex::new(Vec::new()));
        let stdout = Arc::new(StdMutex::new("ERROR:No se encontró la capa\n".to_string()));
        let engine = engine_for(&file, Arc::clone(&next), stdout, 2);

        let err = engine
            .mutate(MutationRequest {
                sprite_path: file.clone(),
                tool: "draw_line".to_string(),
                args_summary: "rota".to_string(),
                script: "print('ERROR:No se encontró la capa')".to_string(),
                open_existing: true,
            })
            .await
            .expect_err("el script falla");
        assert!(matches!(err, BatchError::Script { .. }));
        assert_eq!(engine.list_snapshots(&file).len(), 1);
        assert_eq!(std::fs::read(&file).expect("intacto"), original);

        let missing = dir.join("no-esta.aseprite");
        let err = engine
            .mutate(MutationRequest {
                sprite_path: missing,
                tool: "draw_line".to_string(),
                args_summary: String::new(),
                script: String::new(),
                open_existing: true,
            })
            .await
            .expect_err("archivo ausente");
        assert!(matches!(err, BatchError::FileNotFound(_)));

        let err = engine
            .mutate(MutationRequest {
                sprite_path: dir.join("..").join("fuera.aseprite"),
                tool: "draw_line".to_string(),
                args_summary: String::new(),
                script: String::new(),
                open_existing: false,
            })
            .await
            .expect_err("traversal");
        assert!(matches!(err, BatchError::PathTraversal { .. }));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn crear_un_archivo_ausente_cuenta_los_pixeles_nuevos() {
        let dir =
            std::env::temp_dir().join(format!("aseprite-batch-engine-new-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        let file = dir.join("nuevo.aseprite");
        let created = pixel_sprite(0);
        let next = Arc::new(StdMutex::new(created));
        let stdout = Arc::new(StdMutex::new("OK\n".to_string()));
        let engine = engine_for(&file, next, stdout, 1);
        let report = engine
            .mutate(MutationRequest {
                sprite_path: file.clone(),
                tool: "create_canvas".to_string(),
                args_summary: "2x2".to_string(),
                script: "-- crea el archivo".to_string(),
                open_existing: false,
            })
            .await
            .expect("crear");
        assert_eq!(report.changed_pixels, 1);
        assert_eq!(report.changed_bounds, Some(Rect::new(0, 0, 1, 1)));
        let id = report.snapshot_id.expect("snapshot de ausencia");
        engine.revert_snapshot(&file, &id).await.expect("borrar");
        assert!(!file.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn copiar_bytes_crea_snapshot_y_rechaza_sin_sobrescribir() {
        let dir =
            std::env::temp_dir().join(format!("aseprite-batch-engine-copy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        let source = dir.join("origen.aseprite");
        let dest = dir.join("copia.aseprite");
        let bytes = pixel_sprite(0);
        std::fs::write(&source, &bytes).expect("origen");
        let engine = engine_for(
            &source,
            Arc::new(StdMutex::new(Vec::new())),
            Arc::new(StdMutex::new("OK\n".to_string())),
            4,
        );
        let report = engine
            .copy_sprite_file(&source, &dest, false)
            .await
            .expect("copia");
        assert_eq!(std::fs::read(&dest).expect("destino"), bytes);
        assert_eq!(report.changed_pixels, 1);
        let err = engine
            .copy_sprite_file(&source, &dest, false)
            .await
            .expect_err("sin sobrescribir");
        assert!(matches!(err, BatchError::DestinationExists(_)));
        let id = report.snapshot_id.expect("snapshot");
        engine
            .revert_snapshot(&dest, &id)
            .await
            .expect("revertir copia");
        assert!(!dest.exists());
        let err = engine
            .copy_sprite_file(&source, &source, false)
            .await
            .expect_err("mismo archivo");
        assert!(matches!(err, BatchError::SamePath));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
