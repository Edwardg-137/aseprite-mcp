//! Punto de entrada del binario `aseprite-mcp`.
//!
//! Reserva estrictamente `stdout` para mensajes JSON-RPC del protocolo MCP;
//! cualquier traza o diagnóstico se emite exclusivamente hacia `stderr`.

use std::process::ExitCode;

use aseprite_mcp::AsepriteMcpServer;
use aseprite_mcp::cli::{Cli, Commands};
use clap::Parser;
use rmcp::ServiceExt;
use tracing_subscriber::EnvFilter;

fn init_stderr_tracing() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .with_target(false)
        .try_init();
}

#[tokio::main]
async fn main() -> ExitCode {
    init_stderr_tracing();
    let cli = Cli::parse();

    if let Some(Commands::Studio { port }) = cli.command {
        eprintln!(
            "El modo independiente Live Studio (127.0.0.1:{port}) se integrará en la Fase 4 de desarrollo."
        );
        return ExitCode::SUCCESS;
    }

    if cli.ui {
        tracing::info!(
            port = cli.port,
            "Bandera --ui detectada; la interfaz web Live Studio se activará en la Fase 4"
        );
    }

    let server = AsepriteMcpServer::new();
    match server.serve(rmcp::transport::stdio()).await {
        Ok(running) => {
            if let Err(err) = running.waiting().await {
                tracing::error!("Sesión MCP finalizada con error: {err}");
                return ExitCode::FAILURE;
            }
            ExitCode::SUCCESS
        }
        Err(err) => {
            tracing::error!("No se pudo iniciar el servidor MCP sobre stdio: {err}");
            ExitCode::FAILURE
        }
    }
}
