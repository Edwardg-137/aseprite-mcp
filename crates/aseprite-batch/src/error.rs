//! Errores del ejecutor `aseprite --batch`, del generador Lua y de los snapshots.

use thiserror::Error;

/// Error producido al localizar Aseprite, ejecutar un script o restaurar un snapshot.
#[derive(Debug, Error)]
pub enum BatchError {
    /// `ASEPRITE_PATH` vacío o ausente y `aseprite` no está en `PATH`.
    #[error("No se encontró Aseprite. Define ASEPRITE_PATH o instala el ejecutable en PATH")]
    AsepriteNotFound,

    /// `ASEPRITE_PATH` apunta a un archivo que no existe.
    #[error("La ruta configurada en ASEPRITE_PATH no existe: {0}")]
    AsepritePathMissing(String),

    /// El proceso superó `ASEPRITE_TIMEOUT_SECONDS` y fue detenido.
    #[error(
        "Aseprite no terminó en {seconds:.3} s y fue detenido. Amplía ASEPRITE_TIMEOUT_SECONDS si la operación es legítima"
    )]
    Timeout { seconds: f64 },

    /// Aseprite terminó con un código distinto de cero y el script no imprimió `ERROR:`.
    #[error("Aseprite terminó con código {code}: {detail}")]
    Failed { code: i32, detail: String },

    /// El script imprimió una línea `ERROR:<mensaje>` (Aseprite puede salir con código 0).
    #[error("{message}")]
    Script { message: String },

    /// La ruta del sprite está vacía.
    #[error("La ruta del sprite no puede estar vacía")]
    EmptyPath,

    /// La ruta contiene un segmento `..`.
    #[error("Ruta rechazada por seguridad (contiene '..'): '{path}'")]
    PathTraversal { path: String },

    /// No se pudo crear el proceso (permisos, ejecutable ilegible, etc.).
    #[error("No se pudo ejecutar Aseprite: {0}")]
    Spawn(String),

    /// El sprite que había que abrir no está en disco.
    #[error("No existe el archivo '{0}'")]
    FileNotFound(String),

    /// El destino de una copia ya existe y no se pidió sustituirlo.
    #[error("El archivo de destino ya existe: '{0}'")]
    DestinationExists(String),

    /// Origen y destino resuelven al mismo archivo.
    #[error("El origen y el destino son el mismo archivo")]
    SamePath,

    /// El identificador no está en el anillo de snapshots de ese archivo.
    #[error("No se encontró el snapshot '{0}'")]
    SnapshotNotFound(String),

    /// El binario `.aseprite` no se pudo decodificar al calcular el diff.
    #[error("{0}")]
    Format(#[from] aseprite_format::AsepriteError),

    /// Fallo de entrada/salida al leer o escribir un sprite o un script temporal.
    #[error("Error de E/S: {0}")]
    Io(#[from] std::io::Error),
}

/// Segundos con tres decimales, aptos para el mensaje de timeout.
pub fn duration_seconds(duration: std::time::Duration) -> f64 {
    duration.as_secs_f64()
}
