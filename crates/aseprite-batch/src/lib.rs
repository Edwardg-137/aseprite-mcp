//! Ejecutor transaccional de scripts Lua sobre `aseprite --batch`,
//! serialización por archivo y gestión de *snapshots* reversibles.
//!
//! Este módulo cubre la ruta de escritura del motor híbrido: localizar
//! Aseprite, lanzarlo sin tocar `stdin` ni `stdout` del servidor MCP, y
//! tratar como fallo cualquier línea `ERROR:` impresa por Lua.

mod config;
mod error;
mod lock;
mod lua;
mod runner;

pub use config::{DEFAULT_TIMEOUT, RunnerConfig, parse_timeout, resolve_binary, timeout_from_env};
pub use error::BatchError;
pub use lock::{FileLockGuard, FileLockMap, canonical_sprite_key};
pub use lua::{
    FIND_LAYER, HSL, ISOLATE_LAYER, LuaRegion, NORMALIZE_CEL, PSET, drawing_prelude, lua_escape,
    lua_quote, validate_sprite_path, wrap_in_transaction, wrap_native_command,
};
pub use runner::{
    AsepriteRunner, CapturedOutput, CommandOutput, ProcessSpawner, TokioSpawner, interpret_output,
    script_error_message,
};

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
