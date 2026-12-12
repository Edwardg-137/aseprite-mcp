//! Errores del motor de knowledge.

use thiserror::Error;

/// Resultado de leer, escribir o resolver un documento de knowledge.
pub type Result<T> = std::result::Result<T, KnowledgeError>;

/// Error de ruta, de lectura o de escritura de un documento Markdown.
#[derive(Debug, Error)]
pub enum KnowledgeError {
    /// Mensaje ya redactado en español para devolverlo tal cual al cliente MCP.
    #[error("{0}")]
    Message(String),
}

impl KnowledgeError {
    pub(crate) fn message(text: impl Into<String>) -> Self {
        Self::Message(text.into())
    }
}

pub(crate) fn io_error(
    action: &str,
    path: &std::path::Path,
    source: std::io::Error,
) -> KnowledgeError {
    KnowledgeError::message(format!(
        "No se pudo {action} '{}': {source}",
        path.display()
    ))
}
