//! Ejecución asíncrona de `aseprite --batch` con timeout, `stdin` cerrado
//! y detección de líneas `ERROR:` impresas por el script Lua.

use std::ffi::OsString;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use crate::config::RunnerConfig;
use crate::error::{BatchError, duration_seconds};

const OUTPUT_LIMIT: usize = 2_000;

/// Salida capturada de un proceso ya terminado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapturedOutput {
    /// Código de salida. `None` si el proceso terminó por una señal.
    pub code: Option<i32>,
    /// Salida estándar decodificada con reemplazo de bytes no UTF-8.
    pub stdout: String,
    /// Salida de error decodificada con reemplazo de bytes no UTF-8.
    pub stderr: String,
}

/// Resultado de un comando que terminó con código 0 y sin líneas `ERROR:`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOutput {
    /// Salida estándar completa.
    pub stdout: String,
    /// Salida de error completa (avisos de Aseprite que no invalidan el comando).
    pub stderr: String,
    /// Código de salida, siempre 0 en un resultado correcto.
    pub code: i32,
}

/// Lanza un proceso y espera su salida respetando el timeout.
///
/// La implementación de producción ([`TokioSpawner`]) cierra `stdin`, mata el
/// proceso si vence el plazo y espera a que termine para no dejarlo huérfano.
pub trait ProcessSpawner: Send + Sync {
    /// Ejecuta `program` con `args` y devuelve la salida capturada.
    fn run(
        &self,
        program: &Path,
        args: &[OsString],
        timeout: Duration,
    ) -> impl Future<Output = Result<CapturedOutput, BatchError>> + Send;
}

/// Lanzador real basado en [`tokio::process::Command`].
#[derive(Debug, Default, Clone, Copy)]
pub struct TokioSpawner;

impl ProcessSpawner for TokioSpawner {
    async fn run(
        &self,
        program: &Path,
        args: &[OsString],
        timeout: Duration,
    ) -> Result<CapturedOutput, BatchError> {
        let mut child = tokio::process::Command::new(program)
            .args(args)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(map_spawn_error)?;

        let mut stdout = child.stdout.take().ok_or_else(|| {
            BatchError::Spawn("Aseprite no expuso la salida estándar".to_string())
        })?;
        let mut stderr = child.stderr.take().ok_or_else(|| {
            BatchError::Spawn("Aseprite no expuso la salida de error".to_string())
        })?;

        let collected = tokio::time::timeout(timeout, async {
            let mut out_buf = Vec::new();
            let mut err_buf = Vec::new();
            let (out_res, err_res) = tokio::join!(
                tokio::io::AsyncReadExt::read_to_end(&mut stdout, &mut out_buf),
                tokio::io::AsyncReadExt::read_to_end(&mut stderr, &mut err_buf),
            );
            out_res?;
            err_res?;
            Ok::<_, std::io::Error>((out_buf, err_buf))
        })
        .await;

        match collected {
            Ok(Ok((out_buf, err_buf))) => {
                let status = child.wait().await.map_err(BatchError::from)?;
                Ok(CapturedOutput {
                    code: status.code(),
                    stdout: String::from_utf8_lossy(&out_buf).into_owned(),
                    stderr: String::from_utf8_lossy(&err_buf).into_owned(),
                })
            }
            Ok(Err(error)) => {
                kill_and_reap(&mut child).await;
                Err(BatchError::Io(error))
            }
            Err(_elapsed) => {
                kill_and_reap(&mut child).await;
                Err(BatchError::Timeout {
                    seconds: duration_seconds(timeout),
                })
            }
        }
    }
}

fn map_spawn_error(error: std::io::Error) -> BatchError {
    if error.kind() == std::io::ErrorKind::NotFound {
        BatchError::AsepriteNotFound
    } else {
        BatchError::Spawn(error.to_string())
    }
}

async fn kill_and_reap(child: &mut tokio::process::Child) {
    if child.start_kill().is_err() {
        return;
    }
    let _ = tokio::time::timeout(Duration::from_secs(2), child.wait()).await;
}

/// Ejecutor de comandos y scripts Lua sobre Aseprite.
#[derive(Debug, Clone)]
pub struct AsepriteRunner<S: ProcessSpawner = TokioSpawner> {
    binary: PathBuf,
    timeout: Duration,
    spawner: S,
}

impl AsepriteRunner<TokioSpawner> {
    /// Construye un ejecutor con el binario y el timeout del entorno.
    pub fn from_env() -> Result<Self, BatchError> {
        Ok(Self::from_config(RunnerConfig::from_env()?))
    }

    /// Construye un ejecutor real a partir de una configuración ya resuelta.
    pub fn from_config(config: RunnerConfig) -> Self {
        Self::new(config.binary, config.timeout, TokioSpawner)
    }
}

impl<S: ProcessSpawner> AsepriteRunner<S> {
    /// Construye un ejecutor con un lanzador concreto (real o de prueba).
    pub fn new(binary: PathBuf, timeout: Duration, spawner: S) -> Self {
        Self {
            binary,
            timeout,
            spawner,
        }
    }

    /// Ruta del ejecutable que se va a lanzar.
    pub fn binary(&self) -> &Path {
        &self.binary
    }

    /// Timeout configurado para cada proceso.
    pub fn timeout(&self) -> Duration {
        self.timeout
    }

    /// Ejecuta `aseprite` con argumentos ya separados, sin pasar por un shell.
    pub async fn run_command(&self, args: &[OsString]) -> Result<CommandOutput, BatchError> {
        tracing::debug!(
            program = %self.binary.display(),
            timeout_s = duration_seconds(self.timeout),
            "ejecutando proceso de Aseprite"
        );
        let captured = self.spawner.run(&self.binary, args, self.timeout).await?;
        interpret_output(captured)
    }

    /// Escribe `script` en un `.lua` temporal, lo ejecuta y borra el archivo
    /// aunque el proceso falle o agote el tiempo.
    ///
    /// Si `sprite` es `Some`, se abre ese archivo antes del script
    /// (`aseprite --batch <sprite> --script <lua>`).
    pub async fn execute_script(
        &self,
        script: &str,
        sprite: Option<&Path>,
    ) -> Result<CommandOutput, BatchError> {
        let temp = TempScript::create(script).await?;
        let mut args = Vec::with_capacity(4);
        args.push(OsString::from("--batch"));
        if let Some(sprite) = sprite {
            args.push(sprite.as_os_str().to_os_string());
        }
        args.push(OsString::from("--script"));
        args.push(temp.path.as_os_str().to_os_string());
        let result = self.run_command(&args).await;
        drop(temp);
        result
    }
}

/// Interpreta la salida de Aseprite.
///
/// Una línea que empieza por `ERROR:` es un fallo aunque el código sea 0:
/// el modo `--batch` no propaga a la salida del proceso los errores impresos
/// desde Lua.
pub fn interpret_output(captured: CapturedOutput) -> Result<CommandOutput, BatchError> {
    if let Some(message) = script_error_message(&captured.stdout) {
        return Err(BatchError::Script { message });
    }
    let code = captured.code.unwrap_or(-1);
    if code != 0 {
        let detail = failure_detail(&captured.stderr, &captured.stdout);
        return Err(BatchError::Failed { code, detail });
    }
    Ok(CommandOutput {
        stdout: captured.stdout,
        stderr: captured.stderr,
        code,
    })
}

/// Devuelve el mensaje de la primera línea `ERROR:<mensaje>`, ya recortado.
pub fn script_error_message(stdout: &str) -> Option<String> {
    for line in stdout.lines() {
        if let Some(rest) = line.strip_prefix("ERROR:") {
            let message = rest.trim();
            if message.is_empty() {
                return Some("El script de Aseprite reportó un error".to_string());
            }
            return Some(message.to_string());
        }
    }
    None
}

fn failure_detail(stderr: &str, stdout: &str) -> String {
    let preferred = if stderr.trim().is_empty() {
        stdout
    } else {
        stderr
    };
    truncate_output(preferred)
}

fn truncate_output(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.chars().count() <= OUTPUT_LIMIT {
        return trimmed.to_string();
    }
    let kept: String = trimmed.chars().take(OUTPUT_LIMIT).collect();
    format!("{kept}…")
}

struct TempScript {
    path: PathBuf,
}

impl TempScript {
    async fn create(script: &str) -> Result<Self, BatchError> {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("aseprite-mcp-{}-{n}.lua", std::process::id()));
        tokio::fs::write(&path, script.as_bytes())
            .await
            .map_err(|error| {
                BatchError::Spawn(format!("No se pudo escribir el script temporal: {error}"))
            })?;
        Ok(Self { path })
    }
}

impl Drop for TempScript {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    fn ok_output(stdout: &str) -> CapturedOutput {
        CapturedOutput {
            code: Some(0),
            stdout: stdout.to_string(),
            stderr: String::new(),
        }
    }

    #[test]
    fn error_lua_con_codigo_cero_es_fallo() {
        let err = interpret_output(ok_output("pintando\nERROR:No se encontró la capa\n"))
            .expect_err("ERROR: debe fallar");
        match err {
            BatchError::Script { message } => {
                assert_eq!(message, "No se encontró la capa");
            }
            other => panic!("variante inesperada: {other}"),
        }
    }

    #[test]
    fn error_vacio_tiene_mensaje_propio() {
        let err = interpret_output(ok_output("ERROR:   \n")).expect_err("ERROR vacío");
        assert!(matches!(
            err,
            BatchError::Script { message } if message.contains("reportó un error")
        ));
    }

    #[test]
    fn codigo_distinto_de_cero_sin_error_lua() {
        let err = interpret_output(CapturedOutput {
            code: Some(7),
            stdout: String::new(),
            stderr: "fallo nativo".to_string(),
        })
        .expect_err("código 7");
        match err {
            BatchError::Failed { code, detail } => {
                assert_eq!(code, 7);
                assert_eq!(detail, "fallo nativo");
            }
            other => panic!("variante inesperada: {other}"),
        }
    }

    #[test]
    fn la_linea_error_tiene_prioridad_sobre_el_codigo() {
        let err = interpret_output(CapturedOutput {
            code: Some(1),
            stdout: "ERROR:paleta inválida\n".to_string(),
            stderr: "ruido".to_string(),
        })
        .expect_err("prioriza ERROR:");
        assert!(matches!(err, BatchError::Script { .. }));
    }

    #[test]
    fn salida_correcta_conserva_avisos() {
        let out = interpret_output(CapturedOutput {
            code: Some(0),
            stdout: "OK\n".to_string(),
            stderr: "aviso\n".to_string(),
        })
        .expect("éxito");
        assert_eq!(out.stdout, "OK\n");
        assert_eq!(out.stderr, "aviso\n");
        assert_eq!(out.code, 0);
    }

    #[test]
    fn no_confunde_una_linea_que_solo_menciona_error() {
        let out = interpret_output(ok_output("sin ERROR: al inicio\nOK\n")).expect("éxito");
        assert!(out.stdout.contains("OK"));
    }

    #[test]
    fn trunca_el_detalle_largo() {
        let stderr = "x".repeat(OUTPUT_LIMIT + 50);
        let err = interpret_output(CapturedOutput {
            code: Some(1),
            stdout: String::new(),
            stderr,
        })
        .expect_err("detalle largo");
        match err {
            BatchError::Failed { detail, .. } => {
                assert!(detail.ends_with('…'));
                assert!(detail.chars().count() <= OUTPUT_LIMIT + 1);
            }
            other => panic!("variante inesperada: {other}"),
        }
    }

    struct MockSpawner {
        stdout: String,
        code: Option<i32>,
        delay: Duration,
        seen_script: Mutex<Option<String>>,
        script_existed: Mutex<bool>,
    }

    impl ProcessSpawner for MockSpawner {
        async fn run(
            &self,
            _program: &Path,
            args: &[OsString],
            _timeout: Duration,
        ) -> Result<CapturedOutput, BatchError> {
            let script = args.windows(2).find_map(|pair| {
                if pair[0] == "--script" {
                    Some(PathBuf::from(&pair[1]))
                } else {
                    None
                }
            });
            if let Some(path) = script {
                let existed = path.is_file();
                let body = std::fs::read_to_string(&path).unwrap_or_default();
                *self.script_existed.lock().expect("flag") = existed;
                *self.seen_script.lock().expect("script") = Some(body);
            }
            if !self.delay.is_zero() {
                tokio::time::sleep(self.delay).await;
            }
            Ok(CapturedOutput {
                code: self.code,
                stdout: self.stdout.clone(),
                stderr: String::new(),
            })
        }
    }

    #[tokio::test]
    async fn el_script_temporal_se_borra_y_conserva_unicode() {
        let spawner = MockSpawner {
            stdout: "OK\n".to_string(),
            code: Some(0),
            delay: Duration::ZERO,
            seen_script: Mutex::new(None),
            script_existed: Mutex::new(false),
        };
        let runner =
            AsepriteRunner::new(PathBuf::from("aseprite"), Duration::from_secs(5), spawner);
        let sprite = Path::new("sprite.aseprite");
        let out = runner
            .execute_script("print('capa/niño')\n", Some(sprite))
            .await
            .expect("script");
        assert_eq!(out.stdout, "OK\n");
        assert_eq!(
            runner
                .spawner
                .seen_script
                .lock()
                .expect("script")
                .as_deref(),
            Some("print('capa/niño')\n")
        );
        assert!(*runner.spawner.script_existed.lock().expect("flag"));
        let body = runner
            .spawner
            .seen_script
            .lock()
            .expect("script")
            .clone()
            .expect("cuerpo");
        assert!(
            !std::env::temp_dir()
                .read_dir()
                .expect("temp")
                .filter_map(Result::ok)
                .any(|entry| {
                    entry
                        .file_name()
                        .to_string_lossy()
                        .starts_with(&format!("aseprite-mcp-{}", std::process::id()))
                        && std::fs::read_to_string(entry.path()).ok().as_deref()
                            == Some(body.as_str())
                })
        );
    }

    #[tokio::test]
    async fn el_script_se_borra_tambien_si_lua_falla() {
        let spawner = MockSpawner {
            stdout: "ERROR:boom\n".to_string(),
            code: Some(0),
            delay: Duration::ZERO,
            seen_script: Mutex::new(None),
            script_existed: Mutex::new(false),
        };
        let runner =
            AsepriteRunner::new(PathBuf::from("aseprite"), Duration::from_secs(5), spawner);
        let err = runner
            .execute_script("print('ERROR:boom')\n", None)
            .await
            .expect_err("error lua");
        assert!(matches!(err, BatchError::Script { .. }));
        assert!(*runner.spawner.script_existed.lock().expect("flag"));
    }

    #[tokio::test]
    async fn timeout_real_detiene_un_proceso_colgado() {
        let (program, args): (PathBuf, Vec<OsString>) = if cfg!(windows) {
            (
                PathBuf::from("powershell.exe"),
                vec![
                    OsString::from("-NoProfile"),
                    OsString::from("-Command"),
                    OsString::from("Start-Sleep -Seconds 20"),
                ],
            )
        } else {
            (PathBuf::from("sleep"), vec![OsString::from("20")])
        };
        let runner = AsepriteRunner::from_config(RunnerConfig {
            binary: program,
            timeout: Duration::from_millis(400),
        });
        let started = std::time::Instant::now();
        let err = runner.run_command(&args).await.expect_err("timeout");
        assert!(
            matches!(err, BatchError::Timeout { .. }),
            "se esperaba timeout y llegó {err}"
        );
        assert!(
            started.elapsed() < Duration::from_secs(8),
            "el proceso no se detuvo a tiempo"
        );
    }

    #[tokio::test]
    async fn captura_stdout_sin_usar_la_entrada_estandar() {
        let (program, args): (PathBuf, Vec<OsString>) = if cfg!(windows) {
            (
                PathBuf::from("powershell.exe"),
                vec![
                    OsString::from("-NoProfile"),
                    OsString::from("-Command"),
                    OsString::from("Write-Output 'hola-batch'"),
                ],
            )
        } else {
            (PathBuf::from("echo"), vec![OsString::from("hola-batch")])
        };
        let runner = AsepriteRunner::from_config(RunnerConfig {
            binary: program,
            timeout: Duration::from_secs(10),
        });
        let out = runner.run_command(&args).await.expect("eco");
        assert!(out.stdout.contains("hola-batch"));
    }

    #[tokio::test]
    async fn aseprite_real_responde_si_esta_instalado() {
        let Ok(runner) = AsepriteRunner::from_env() else {
            eprintln!("Aseprite no está disponible; se omite la prueba real");
            return;
        };
        let out = runner
            .run_command(&[OsString::from("--version")])
            .await
            .expect("aseprite --version");
        let combined = format!("{}{}", out.stdout, out.stderr).to_lowercase();
        assert!(
            combined.contains("aseprite") || !combined.trim().is_empty(),
            "salida de versión vacía"
        );
    }

    #[test]
    fn el_lanzador_de_prueba_es_compartible() {
        let _shared: Arc<AsepriteRunner<MockSpawner>> = Arc::new(AsepriteRunner::new(
            PathBuf::from("aseprite"),
            Duration::from_secs(1),
            MockSpawner {
                stdout: String::new(),
                code: Some(0),
                delay: Duration::ZERO,
                seen_script: Mutex::new(None),
                script_existed: Mutex::new(false),
            },
        ));
    }
}
