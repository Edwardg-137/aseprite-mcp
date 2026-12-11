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
    #[arg(long, env = "ASEPRITE_UI_PORT", default_value_t = 8420)]
    pub port: u16,

    #[command(subcommand)]
    pub command: Option<Commands>,
}

#[derive(Debug, Clone, Subcommand)]
pub enum Commands {
    /// Inicia el entorno visual Live Studio de forma independiente (sin transporte MCP stdio).
    Studio {
        /// Puerto local en 127.0.0.1 donde levantar la interfaz web.
        #[arg(long, default_value_t = 8420)]
        port: u16,
    },
}
