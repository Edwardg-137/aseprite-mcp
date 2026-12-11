//! Ejecutor transaccional de scripts Lua sobre `aseprite --batch`,
//! serialización por archivo y gestión de *snapshots* reversibles.

/// Versión del crate `aseprite-batch`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_definida() {
        assert!(!VERSION.is_empty());
    }
}
