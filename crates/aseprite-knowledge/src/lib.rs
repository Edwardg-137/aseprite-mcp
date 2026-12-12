//! Lectura y escritura de knowledge en Markdown: frontmatter, `[[wiki-links]]`,
//! skills y guías de proyecto.
//!
//! Los documentos viven en `ASEPRITE_KNOWLEDGE_DIR` o, si no está definida, en
//! `~/.aseprite-mcp/knowledge`. El layout es `skills/<nombre>.md` y
//! `projects/<proyecto>/project.md`, con briefs, guías y una carpeta `refs/`
//! opcional. La inspección visual de esas referencias no forma parte de este módulo.

mod defaults;
mod error;
mod markdown;
mod model;
mod path;
mod store;

pub use error::{KnowledgeError, Result};
pub use markdown::media_kind;
pub use model::{
    DocRole, GuideLink, KnowledgeDoc, KnowledgeReading, ListedProject, LoadedDoc, MediaKind,
    ProjectOverview, SaveGuide, SaveSkill, SavedDoc, WorkflowGuide,
};
pub use path::resolve_root;
pub use store::{KnowledgeStore, matches_document};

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
