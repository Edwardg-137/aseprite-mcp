//! Mutex asíncrono por ruta canónica de archivo `.aseprite`.
//!
//! Dos llamadas paralelas sobre el mismo sprite esperan su turno. Sprites
//! distintos se ejecutan a la vez. La clave ignora diferencias de escritura
//! (`dir/./sprite.aseprite` y la ruta absoluta del mismo archivo comparten
//! el mutex).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};

use tokio::sync::{Mutex, OwnedMutexGuard};

/// Mapa de mutex vivos, indexado por la ruta canónica del sprite.
#[derive(Debug, Default)]
pub struct FileLockMap {
    inner: std::sync::Mutex<HashMap<PathBuf, Weak<Mutex<()>>>>,
}

/// Permiso exclusivo sobre un sprite. Se libera al descartarse.
#[must_use = "el guard mantiene el mutex; al descartarlo el archivo queda libre"]
#[derive(Debug)]
pub struct FileLockGuard {
    _guard: OwnedMutexGuard<()>,
}

impl FileLockMap {
    /// Crea un mapa vacío.
    pub fn new() -> Self {
        Self::default()
    }

    /// Espera el turno del sprite indicado y lo reserva hasta soltar el guard.
    pub async fn lock(&self, path: &Path) -> FileLockGuard {
        let key = canonical_sprite_key(path);
        let mutex = self.mutex_for(key);
        FileLockGuard {
            _guard: mutex.lock_owned().await,
        }
    }

    fn mutex_for(&self, key: PathBuf) -> Arc<Mutex<()>> {
        let mut map = self.inner.lock().unwrap_or_else(|err| err.into_inner());
        map.retain(|_, weak| weak.strong_count() > 0);
        if let Some(existing) = map.get(&key).and_then(Weak::upgrade) {
            return existing;
        }
        let mutex = Arc::new(Mutex::new(()));
        map.insert(key, Arc::downgrade(&mutex));
        mutex
    }
}

/// Ruta estable usada como clave de serialización.
///
/// Si el archivo existe, se usa [`std::fs::canonicalize`]. Si todavía no
/// existe (por ejemplo, un lienzo que el script va a crear), se canoniza el
/// directorio padre y se conserva el nombre.
pub fn canonical_sprite_key(path: &Path) -> PathBuf {
    if let Ok(canonical) = path.canonicalize() {
        return canonical;
    }
    if let (Some(parent), Some(name)) = (path.parent(), path.file_name())
        && let Ok(parent) = parent.canonicalize()
    {
        return parent.join(name);
    }
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, UNIX_EPOCH};

    fn scratch_dir() -> PathBuf {
        static N: AtomicUsize = AtomicUsize::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let nanos = std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("aseprite-batch-lock-{nanos}-{n}"));
        fs::create_dir_all(&dir).expect("directorio temporal");
        dir
    }

    #[test]
    fn la_clave_canoniza_el_mismo_archivo_y_un_archivo_nuevo() {
        let dir = scratch_dir();
        let file = dir.join("hero.aseprite");
        fs::write(&file, b"x").expect("fixture");

        let via_dot = dir.join(".").join("hero.aseprite");
        assert_eq!(canonical_sprite_key(&file), canonical_sprite_key(&via_dot));

        let missing = dir.join(".").join("nuevo.aseprite");
        let direct = dir.join("nuevo.aseprite");
        assert_eq!(
            canonical_sprite_key(&missing),
            canonical_sprite_key(&direct)
        );
        assert!(canonical_sprite_key(&direct).is_absolute());

        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn el_mismo_sprite_se_serializa_aunque_la_ruta_se_escriba_distinto() {
        let dir = scratch_dir();
        let file = dir.join("hero.aseprite");
        fs::write(&file, b"x").expect("fixture");
        let via_dot = dir.join(".").join("hero.aseprite");

        let map = Arc::new(FileLockMap::new());
        let current = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let mut tasks = Vec::new();

        for path in [file.clone(), via_dot.clone(), file, via_dot] {
            let map = Arc::clone(&map);
            let current = Arc::clone(&current);
            let peak = Arc::clone(&peak);
            tasks.push(tokio::spawn(async move {
                let _guard = map.lock(&path).await;
                let now = current.fetch_add(1, Ordering::SeqCst) + 1;
                peak.fetch_max(now, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(40)).await;
                current.fetch_sub(1, Ordering::SeqCst);
            }));
        }

        for task in tasks {
            task.await.expect("tarea de bloqueo");
        }
        assert_eq!(peak.load(Ordering::SeqCst), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn sprites_distintos_avanzan_en_paralelo() {
        let dir = scratch_dir();
        let left = dir.join("a.aseprite");
        let right = dir.join("b.aseprite");
        fs::write(&left, b"a").expect("fixture");
        fs::write(&right, b"b").expect("fixture");

        let map = Arc::new(FileLockMap::new());
        let barrier = Arc::new(tokio::sync::Barrier::new(2));

        let run = |path: PathBuf| {
            let map = Arc::clone(&map);
            let barrier = Arc::clone(&barrier);
            tokio::spawn(async move {
                let _guard = map.lock(&path).await;
                barrier.wait().await;
            })
        };

        let first = run(left);
        let second = run(right);
        let joined = async {
            first.await.expect("tarea a");
            second.await.expect("tarea b");
        };
        tokio::time::timeout(Duration::from_secs(2), joined)
            .await
            .expect("los sprites distintos no deben bloquearse entre sí");
        let _ = fs::remove_dir_all(&dir);
    }
}
