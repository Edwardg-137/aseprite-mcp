//! Motor de gestión de *Knowledge* en Markdown (frontmatter, `[[wiki-links]]`,
//! *skills*, guías de proyecto y hojas de contacto de referencias multimedia).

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
