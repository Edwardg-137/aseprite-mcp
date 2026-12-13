//! Lectura y escritura de knowledge en Markdown: frontmatter, `[[wiki-links]]`,
//! skills, guías de proyecto, hojas de contacto de referencias y vigilancia
//! de la carpeta con `notify`.
//!
//! Los documentos viven en `ASEPRITE_KNOWLEDGE_DIR` o, si no está definida, en
//! `.aseprite-mcp/knowledge` del repositorio git del directorio actual, y si
//! ese no existe en `~/.aseprite-mcp/knowledge`. El layout es `skills/<nombre>.md` y
//! `projects/<proyecto>/project.md`, con briefs, guías y una carpeta `refs/`
//! opcional. `.aseprite`, `.png` y `.gif` se inspeccionan en Rust. El vídeo
//! usa `ffmpeg` del sistema si `FFMPEG_PATH` o el `PATH` lo encuentran.

mod defaults;
mod error;
mod markdown;
mod model;
mod path;
mod reference;
mod store;
mod video;
mod watch;

pub use error::{KnowledgeError, Result};
pub use markdown::media_kind;
pub use model::{
    DocRole, GraphEdge, GraphKind, GraphNode, GuideLink, KnowledgeDoc, KnowledgeGraph,
    KnowledgeReading, ListedProject, LoadedDoc, MediaKind, ProjectOverview, SaveGuide, SaveSkill,
    SavedDoc, WorkflowGuide,
};
pub use path::resolve_root;
pub use reference::{ReferenceBound, ReferenceLayer, ReferenceQuery, ReferenceTag, ReferenceView};
pub use store::{KnowledgeStore, matches_document};
pub use watch::{KnowledgeWatcher, WatchEvent, WatchKind};

/// Versión del crate `aseprite-knowledge`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_definida() {
        assert!(!VERSION.is_empty());
    }
}
