//! Localización del ejecutable de Aseprite y tiempo máximo de cada invocación.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::error::BatchError;

/// Tiempo de espera por defecto de una invocación `aseprite --batch`.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(60);

/// Cantidad de snapshots previos que se conservan por archivo.
pub const DEFAULT_SNAPSHOT_LIMIT: usize = 30;

/// Tope aceptado para `ASEPRITE_SNAPSHOT_LIMIT`.
const MAX_SNAPSHOT_LIMIT: usize = 10_000;

/// Binario y timeout resueltos para construir un [`crate::AsepriteRunner`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunnerConfig {
    /// Ejecutable de Aseprite (ruta absoluta cuando se resolvió en `PATH`).
    pub binary: PathBuf,
    /// Tiempo máximo de cada proceso.
    pub timeout: Duration,
}

impl RunnerConfig {
    /// Lee `ASEPRITE_PATH`, `PATH` y `ASEPRITE_TIMEOUT_SECONDS`.
    pub fn from_env() -> Result<Self, BatchError> {
        let configured = std::env::var_os("ASEPRITE_PATH");
        let path_var = std::env::var_os("PATH").unwrap_or_default();
        Ok(Self {
            binary: resolve_binary(configured.as_deref(), path_var.as_os_str())?,
            timeout: timeout_from_env(),
        })
    }
}

/// Interpreta un valor de `ASEPRITE_TIMEOUT_SECONDS`.
///
/// Un valor ausente, vacío, no numérico, no finito o no positivo vuelve al
/// predeterminado de 60 s. Se aceptan fracciones (`1.5`).
pub fn parse_timeout(raw: Option<&str>) -> Duration {
    let Some(raw) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return DEFAULT_TIMEOUT;
    };
    match raw.parse::<f64>() {
        Ok(seconds) if seconds.is_finite() && seconds > 0.0 => {
            Duration::try_from_secs_f64(seconds).unwrap_or(DEFAULT_TIMEOUT)
        }
        _ => DEFAULT_TIMEOUT,
    }
}

/// Timeout efectivo según el entorno del proceso.
pub fn timeout_from_env() -> Duration {
    match std::env::var("ASEPRITE_TIMEOUT_SECONDS") {
        Ok(raw) => parse_timeout(Some(&raw)),
        Err(_) => DEFAULT_TIMEOUT,
    }
}

/// Interpreta `ASEPRITE_SNAPSHOT_LIMIT`.
///
/// `0` desactiva el historial. Un valor ausente, vacío, no numérico o por
/// encima de 10000 vuelve a 30.
pub fn parse_snapshot_limit(raw: Option<&str>) -> usize {
    let Some(raw) = raw.map(str::trim).filter(|value| !value.is_empty()) else {
        return DEFAULT_SNAPSHOT_LIMIT;
    };
    match raw.parse::<usize>() {
        Ok(limit) if limit <= MAX_SNAPSHOT_LIMIT => limit,
        _ => DEFAULT_SNAPSHOT_LIMIT,
    }
}

/// Límite de snapshots según el entorno del proceso.
pub fn snapshot_limit_from_env() -> usize {
    match std::env::var("ASEPRITE_SNAPSHOT_LIMIT") {
        Ok(raw) => parse_snapshot_limit(Some(&raw)),
        Err(_) => DEFAULT_SNAPSHOT_LIMIT,
    }
}

/// Resuelve el ejecutable de Aseprite.
///
/// `configured` es el valor de `ASEPRITE_PATH` (si existe). Una ruta con
/// directorio debe existir en disco. Un nombre suelto, o la ausencia de
/// configuración, se busca en `path_var`.
pub fn resolve_binary(configured: Option<&OsStr>, path_var: &OsStr) -> Result<PathBuf, BatchError> {
    if let Some(raw) = configured.filter(|value| !value.is_empty()) {
        let path = PathBuf::from(raw);
        if is_explicit_path(&path) {
            if path.is_file() {
                return Ok(path);
            }
            return Err(BatchError::AsepritePathMissing(path.display().to_string()));
        }
        if let Some(found) = search_path([path.as_os_str()], path_var) {
            return Ok(found);
        }
        return Err(BatchError::AsepriteNotFound);
    }

    search_path(executable_names(), path_var).ok_or(BatchError::AsepriteNotFound)
}

fn is_explicit_path(path: &Path) -> bool {
    path.is_absolute() || path.components().take(2).count() > 1
}

fn executable_names() -> &'static [&'static str] {
    if cfg!(windows) {
        &["aseprite.exe", "aseprite.cmd", "aseprite.bat", "aseprite"]
    } else {
        &["aseprite"]
    }
}

fn search_path<I, N>(names: I, path_var: &OsStr) -> Option<PathBuf>
where
    I: IntoIterator<Item = N>,
    N: AsRef<OsStr>,
{
    let names: Vec<std::ffi::OsString> = names
        .into_iter()
        .map(|name| name.as_ref().to_os_string())
        .collect();
    for dir in std::env::split_paths(path_var) {
        if dir.as_os_str().is_empty() {
            continue;
        }
        for name in &names {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::UNIX_EPOCH;

    fn scratch_dir() -> PathBuf {
        static N: AtomicU64 = AtomicU64::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let nanos = std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("aseprite-batch-cfg-{nanos}-{n}"));
        fs::create_dir_all(&dir).expect("directorio temporal");
        dir
    }

    #[test]
    fn timeout_invalido_vuelve_al_predeterminado() {
        assert_eq!(parse_timeout(None), DEFAULT_TIMEOUT);
        assert_eq!(parse_timeout(Some("")), DEFAULT_TIMEOUT);
        assert_eq!(parse_timeout(Some("0")), DEFAULT_TIMEOUT);
        assert_eq!(parse_timeout(Some("-4")), DEFAULT_TIMEOUT);
        assert_eq!(parse_timeout(Some("no-es-numero")), DEFAULT_TIMEOUT);
        assert_eq!(parse_timeout(Some("inf")), DEFAULT_TIMEOUT);
        assert_eq!(parse_timeout(Some("nan")), DEFAULT_TIMEOUT);
        assert_eq!(parse_timeout(Some("15")), Duration::from_secs(15));
        assert_eq!(parse_timeout(Some("1.5")), Duration::from_millis(1500));
    }

    #[test]
    fn el_limite_de_snapshots_acepta_cero_y_rechaza_basura() {
        assert_eq!(parse_snapshot_limit(None), DEFAULT_SNAPSHOT_LIMIT);
        assert_eq!(parse_snapshot_limit(Some("")), DEFAULT_SNAPSHOT_LIMIT);
        assert_eq!(parse_snapshot_limit(Some("0")), 0);
        assert_eq!(parse_snapshot_limit(Some("12")), 12);
        assert_eq!(parse_snapshot_limit(Some("-1")), DEFAULT_SNAPSHOT_LIMIT);
        assert_eq!(parse_snapshot_limit(Some("10001")), DEFAULT_SNAPSHOT_LIMIT);
        assert_eq!(parse_snapshot_limit(Some("no")), DEFAULT_SNAPSHOT_LIMIT);
    }

    #[test]
    fn resuelve_nombre_en_path_y_rechaza_ruta_ausente() {
        let dir = scratch_dir();
        let file_name = if cfg!(windows) {
            "aseprite.exe"
        } else {
            "aseprite"
        };
        let binary = dir.join(file_name);
        fs::write(&binary, b"").expect("binario ficticio");

        let found = resolve_binary(None, dir.as_os_str()).expect("encontrado en PATH");
        assert_eq!(found, binary);

        let by_name =
            resolve_binary(Some(OsStr::new(file_name)), dir.as_os_str()).expect("nombre suelto");
        assert_eq!(by_name, binary);

        let missing = dir.join("no-existe").join("aseprite.exe");
        let err = resolve_binary(Some(missing.as_os_str()), dir.as_os_str())
            .expect_err("ruta explícita ausente");
        assert!(matches!(err, BatchError::AsepritePathMissing(_)));

        let empty_path = OsStr::new("");
        let err = resolve_binary(None, empty_path).expect_err("PATH vacío");
        assert!(matches!(err, BatchError::AsepriteNotFound));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn ruta_explicita_existente_no_busca_en_path() {
        let dir = scratch_dir();
        let binary = dir.join("mi-aseprite");
        fs::write(&binary, b"").expect("binario ficticio");
        let found =
            resolve_binary(Some(binary.as_os_str()), OsStr::new("")).expect("ruta explícita");
        assert_eq!(found, binary);
        let _ = fs::remove_dir_all(&dir);
    }
}
