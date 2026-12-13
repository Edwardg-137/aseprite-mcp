//! Definición de argumentos de línea de comandos para `aseprite-mcp`.

use clap::{Parser, Subcommand};

/// Servidor Model Context Protocol (MCP) en Rust para Aseprite con motor híbrido
/// en memoria y entorno visual opcional Live Studio.
#[derive(Debug, Clone, Parser)]
#[command(name = "aseprite-mcp", version, about, long_about = None)]
pub struct Cli {
    /// Activa el servidor web local Live Studio junto con el canal MCP por stdio.
    #[arg(long, env = "ASEPRITE_UI", default_value_t = false)]
    pub ui: bool,

    /// Puerto preferido en 127.0.0.1 para el servidor Live Studio cuando `--ui` está activo.
    #[arg(long, env = "ASEPRITE_UI_PORT", default_value_t = crate::studio::DEFAULT_STUDIO_PORT)]
    pub port: u16,

    #[command(subcommand)]
    pub command: Option<Commands>,
}

#[derive(Debug, Clone, Subcommand)]
pub enum Commands {
    /// Inicia el entorno visual Live Studio de forma independiente (sin transporte MCP stdio).
    Studio {
        /// Puerto local en 127.0.0.1 donde levantar la interfaz web.
        #[arg(long, default_value_t = crate::studio::DEFAULT_STUDIO_PORT)]
        port: u16,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::studio::DEFAULT_STUDIO_PORT;

    #[test]
    fn los_tres_modos_salen_de_la_linea_de_comandos() {
        if std::env::var_os("ASEPRITE_UI").is_none() {
            let headless = Cli::try_parse_from(["aseprite-mcp"]).expect("headless");
            assert!(!headless.ui);
            assert!(headless.command.is_none());
        }
        let ui = Cli::try_parse_from(["aseprite-mcp", "--ui"]).expect("ui");
        assert!(ui.ui);
        assert!(ui.command.is_none());
        if std::env::var_os("ASEPRITE_UI_PORT").is_none() {
            assert_eq!(ui.port, DEFAULT_STUDIO_PORT);
        }
        let studio = Cli::try_parse_from(["aseprite-mcp", "studio"]).expect("studio");
        match studio.command {
            Some(Commands::Studio { port }) => assert_eq!(port, DEFAULT_STUDIO_PORT),
            other => panic!("se esperaba el subcomando studio, llegó {other:?}"),
        }
    }
}
