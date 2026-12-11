//! Decodificador binario nativo de archivos `.aseprite`, compositor RGBA de capas
//! en memoria, inspección de píxeles, auditoría de calidad y generación de hojas
//! de contacto (*contact sheets*) para Pixel Art.

/// Versión del crate `aseprite-format`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_definida() {
        assert!(!VERSION.is_empty());
    }
}
