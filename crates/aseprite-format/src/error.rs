//! Tipos de error del decodificador y analizador de archivos `.aseprite`.

use std::path::PathBuf;
use thiserror::Error;

/// Resultado estándar para operaciones sobre archivos `.aseprite`.
pub type Result<T> = std::result::Result<T, AsepriteError>;

/// Errores producidos al leer, decodificar, componer o analizar un sprite `.aseprite`.
#[derive(Debug, Error)]
pub enum AsepriteError {
    #[error("No se pudo leer el archivo '{path}': {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("Cabecera .aseprite inválida: se esperaba 0xA5E0 y se encontró 0x{found:04X}")]
    InvalidMagic { found: u16 },

    #[error("Cabecera de frame {frame} inválida: se esperaba 0xF1FA y se encontró 0x{found:04X}")]
    InvalidFrameMagic { frame: usize, found: u16 },

    #[error("Fin de archivo inesperado al leer {context}")]
    UnexpectedEof { context: &'static str },

    #[error("Profundidad de color no soportada: {0} bpp (se esperaba 8, 16 o 32)")]
    UnsupportedColorDepth(u16),

    #[error("Dimensiones de lienzo inválidas: {width}x{height}")]
    InvalidDimensions { width: u16, height: u16 },

    #[error("Error al descomprimir datos zlib en {context}: {details}")]
    Decompression {
        context: &'static str,
        details: String,
    },

    #[error("Cadena UTF-8 inválida en {context}: {details}")]
    InvalidUtf8 {
        context: &'static str,
        details: String,
    },

    #[error("El frame {requested} está fuera de rango (el sprite tiene {total} frame(s))")]
    FrameOutOfRange { requested: usize, total: usize },

    #[error("No se encontró la capa '{0}'")]
    LayerNotFound(String),

    #[error("Selección o parámetro inválido: {0}")]
    InvalidParameter(String),

    #[error("La región {region} queda fuera del lienzo de {width}x{height}")]
    RegionOutOfBounds {
        region: String,
        width: u32,
        height: u32,
    },

    #[error("Error al codificar imagen PNG: {0}")]
    ImageEncoding(String),
}
