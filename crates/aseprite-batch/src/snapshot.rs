//! Anillo en memoria con los bytes previos de cada mutación y restauración atómica.

use std::collections::{HashMap, VecDeque};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::error::BatchError;
use crate::lock::canonical_sprite_key;

const ARGS_LIMIT: usize = 500;

/// Copia ligera de un paso, sin los bytes del sprite.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotInfo {
    /// Identificador opaco, estable durante la vida del proceso.
    pub id: String,
    /// Instante de la captura, en milisegundos Unix.
    pub unix_ms: u64,
    /// El mismo instante en UTC, `YYYY-MM-DDTHH:MM:SS.mmmZ`.
    pub created_at: String,
    /// Herramienta que iba a ejecutarse.
    pub tool: String,
    /// Argumentos resumidos, recortados.
    pub args_summary: String,
    /// Tamaño de la copia previa. `0` si el archivo todavía no existía.
    pub byte_len: usize,
}

#[derive(Debug, Clone)]
enum PriorBytes {
    Absent,
    Present(Vec<u8>),
}

#[derive(Debug, Clone)]
struct StoredSnapshot {
    info: SnapshotInfo,
    prior: PriorBytes,
}

/// Dónde está la imagen posterior a un paso.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SnapshotAfter {
    /// El paso siguiente guardó estos bytes. `None` si el archivo ya no estaba.
    Saved(Option<Vec<u8>>),
    /// Este es el paso más nuevo: el después es el archivo en disco.
    CurrentFile,
}

/// Historial por archivo. Conserva como mucho `limit` pasos y descarta los más viejos.
#[derive(Debug)]
pub struct SnapshotStore {
    limit: usize,
    files: Mutex<HashMap<PathBuf, VecDeque<StoredSnapshot>>>,
}

impl SnapshotStore {
    /// Crea un anillo. `limit == 0` no guarda nada.
    pub fn new(limit: usize) -> Self {
        Self {
            limit,
            files: Mutex::new(HashMap::new()),
        }
    }

    /// Guarda los bytes actuales y devuelve la ficha del paso.
    ///
    /// `None` cuando el historial está desactivado.
    pub fn record(
        &self,
        path: &Path,
        tool: &str,
        args_summary: &str,
        prior: Option<Vec<u8>>,
    ) -> Option<SnapshotInfo> {
        if self.limit == 0 {
            return None;
        }
        let prior = match prior {
            Some(bytes) => PriorBytes::Present(bytes),
            None => PriorBytes::Absent,
        };
        let byte_len = match &prior {
            PriorBytes::Absent => 0,
            PriorBytes::Present(bytes) => bytes.len(),
        };
        let unix_ms = unix_now_ms();
        let info = SnapshotInfo {
            id: next_snapshot_id(unix_ms),
            unix_ms,
            created_at: format_unix_ms_utc(unix_ms),
            tool: tool.to_string(),
            args_summary: summarize(args_summary),
            byte_len,
        };
        let stored = StoredSnapshot {
            info: info.clone(),
            prior,
        };
        let key = canonical_sprite_key(path);
        let mut files = self.files.lock().unwrap_or_else(|err| err.into_inner());
        let queue = files.entry(key).or_default();
        queue.push_back(stored);
        while queue.len() > self.limit {
            queue.pop_front();
        }
        Some(info)
    }

    /// Lista el historial de más antiguo a más reciente.
    pub fn list(&self, path: &Path) -> Vec<SnapshotInfo> {
        let key = canonical_sprite_key(path);
        let files = self.files.lock().unwrap_or_else(|err| err.into_inner());
        files
            .get(&key)
            .map(|queue| queue.iter().map(|item| item.info.clone()).collect())
            .unwrap_or_default()
    }

    /// Bytes previos al paso y, si hay un paso más nuevo, los bytes que ese
    /// paso capturó justo después. Si este es el último, el después está en disco.
    pub(crate) fn around(
        &self,
        path: &Path,
        snapshot_id: &str,
    ) -> Result<(Option<Vec<u8>>, SnapshotAfter), BatchError> {
        let key = canonical_sprite_key(path);
        let files = self.files.lock().unwrap_or_else(|err| err.into_inner());
        let queue = files
            .get(&key)
            .ok_or_else(|| BatchError::SnapshotNotFound(snapshot_id.to_string()))?;
        let index = queue
            .iter()
            .position(|item| item.info.id == snapshot_id)
            .ok_or_else(|| BatchError::SnapshotNotFound(snapshot_id.to_string()))?;
        let before = match &queue[index].prior {
            PriorBytes::Absent => None,
            PriorBytes::Present(bytes) => Some(bytes.clone()),
        };
        let after = match queue.get(index + 1) {
            Some(next) => SnapshotAfter::Saved(match &next.prior {
                PriorBytes::Absent => None,
                PriorBytes::Present(bytes) => Some(bytes.clone()),
            }),
            None => SnapshotAfter::CurrentFile,
        };
        Ok((before, after))
    }

    /// Recupera la copia previa. El archivo ausente se representa con `None`.
    pub fn prior_bytes(
        &self,
        path: &Path,
        snapshot_id: &str,
    ) -> Result<Option<Vec<u8>>, BatchError> {
        let key = canonical_sprite_key(path);
        let files = self.files.lock().unwrap_or_else(|err| err.into_inner());
        let queue = files
            .get(&key)
            .ok_or_else(|| BatchError::SnapshotNotFound(snapshot_id.to_string()))?;
        let stored = queue
            .iter()
            .find(|item| item.info.id == snapshot_id)
            .ok_or_else(|| BatchError::SnapshotNotFound(snapshot_id.to_string()))?;
        Ok(match &stored.prior {
            PriorBytes::Absent => None,
            PriorBytes::Present(bytes) => Some(bytes.clone()),
        })
    }
}

/// Escribe `bytes` en un temporal del mismo directorio y lo renombra encima del destino.
pub async fn replace_file_atomic(path: &Path, bytes: &[u8]) -> Result<(), BatchError> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty());
    let parent = parent.unwrap_or_else(|| Path::new("."));
    let file_name = path
        .file_name()
        .unwrap_or_else(|| OsStr::new("sprite.aseprite"));
    let mut tmp_name = file_name.to_os_string();
    tmp_name.push(format!(".{}.tmp", std::process::id()));
    let tmp = parent.join(tmp_name);
    if let Err(error) = tokio::fs::write(&tmp, bytes).await {
        return Err(BatchError::Io(error));
    }
    if let Err(error) = tokio::fs::rename(&tmp, path).await {
        let _ = tokio::fs::remove_file(&tmp).await;
        return Err(BatchError::Io(error));
    }
    Ok(())
}

fn summarize(args: &str) -> String {
    if args.chars().count() <= ARGS_LIMIT {
        return args.to_string();
    }
    let kept: String = args.chars().take(ARGS_LIMIT).collect();
    format!("{kept}…")
}

fn unix_now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or(0)
        .try_into()
        .unwrap_or(u64::MAX)
}

fn next_snapshot_id(unix_ms: u64) -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{unix_ms:x}-{n}")
}

/// Convierte milisegundos Unix a una marca UTC legible.
pub fn format_unix_ms_utc(unix_ms: u64) -> String {
    let secs = unix_ms / 1000;
    let millis = (unix_ms % 1000) as u32;
    let days = i64::try_from(secs / 86_400).unwrap_or(i64::MAX);
    let tod = (secs % 86_400) as u32;
    let (year, month, day) = civil_from_days(days);
    let hour = tod / 3600;
    let minute = (tod % 3600) / 60;
    let second = tod % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{millis:03}Z")
}

/// Días civiles desde 1970-01-01. Algoritmo de Howard Hinnant, dominio público.
fn civil_from_days(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = u64::try_from(z - era * 146_097).unwrap_or(0);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let year = i64::try_from(yoe).unwrap_or(0) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year + 1 } else { year };
    (
        i32::try_from(year).unwrap_or(i32::MAX),
        month as u32,
        day as u32,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_fecha_utc_cubre_epoca_bisiesto_y_una_hora_conocida() {
        assert_eq!(format_unix_ms_utc(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(format_unix_ms_utc(86_400_000), "1970-01-02T00:00:00.000Z");
        assert_eq!(
            format_unix_ms_utc(18_321_u64 * 86_400 * 1_000),
            "2020-02-29T00:00:00.000Z"
        );
        assert_eq!(
            format_unix_ms_utc(1_700_000_000_000_u64),
            "2023-11-14T22:13:20.000Z"
        );
    }

    #[test]
    fn el_anillo_olvida_el_paso_mas_viejo_y_recorta_argumentos() {
        let dir = std::env::temp_dir();
        let path = dir.join("anillo.aseprite");
        let store = SnapshotStore::new(2);
        let first = store
            .record(&path, "draw_pixels", "uno", Some(b"a".to_vec()))
            .expect("primero");
        let _second = store
            .record(&path, "draw_line", "dos", Some(b"bb".to_vec()))
            .expect("segundo");
        let third = store
            .record(&path, "fill_area", &"x".repeat(600), Some(b"ccc".to_vec()))
            .expect("tercero");
        let listed = store.list(&path);
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].tool, "draw_line");
        assert_eq!(listed[1].id, third.id);
        assert!(listed[1].args_summary.ends_with('…'));
        assert_eq!(listed[1].args_summary.chars().count(), ARGS_LIMIT + 1);
        assert!(store.prior_bytes(&path, &first.id).is_err());
        assert_eq!(
            store.prior_bytes(&path, &third.id).expect("bytes"),
            Some(b"ccc".to_vec())
        );
        assert!(SnapshotStore::new(0).record(&path, "x", "", None).is_none());
    }

    #[test]
    fn el_despues_de_un_paso_es_el_antes_del_siguiente() {
        let path = std::env::temp_dir().join("alrededor.aseprite");
        let store = SnapshotStore::new(4);
        let primero = store
            .record(&path, "draw", "a", Some(b"antes".to_vec()))
            .expect("primero");
        let segundo = store
            .record(&path, "fill", "b", Some(b"medio".to_vec()))
            .expect("segundo");
        let (antes, despues) = store.around(&path, &primero.id).expect("par");
        assert_eq!(antes.as_deref(), Some(b"antes".as_slice()));
        assert_eq!(despues, SnapshotAfter::Saved(Some(b"medio".to_vec())));
        let (antes, despues) = store.around(&path, &segundo.id).expect("ultimo");
        assert_eq!(antes.as_deref(), Some(b"medio".as_slice()));
        assert_eq!(despues, SnapshotAfter::CurrentFile);
        assert!(store.around(&path, "no-esta").is_err());
    }
}
