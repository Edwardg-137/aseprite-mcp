//! Validación preventiva de rutas de entrada y salida en herramientas MCP.

use std::path::{Component, Path};

/// Rechaza rutas vacías o con segmentos `..` (*path traversal*) para rutas de escritura.
pub fn validate_output_path(raw: &str) -> Result<(), String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("La ruta de salida no puede estar vacía".to_string());
    }
    let path = Path::new(trimmed);
    for comp in path.components() {
        if matches!(comp, Component::ParentDir) {
            return Err(format!(
                "Ruta de salida rechazada por seguridad (contiene '..'): '{trimmed}'"
            ));
        }
    }
    Ok(())
}
