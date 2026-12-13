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
        return run_studio(port).await;
    }

    let server = AsepriteMcpServer::with_studio_port(cli.port);
    if cli.ui
        && let Err(error) = server.open_studio().await
    {
        eprintln!("Live Studio no se pudo abrir ({error}). La sesión MCP sigue activa.");
    }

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

async fn run_studio(port: u16) -> ExitCode {
    let server = AsepriteMcpServer::with_studio_port(port);
    match server.open_studio().await {
        Ok(info) => {
            if let Err(error) = open_browser(&info.url) {
                eprintln!("No se pudo abrir el navegador ({error}). Abre {}", info.url);
            }
            if tokio::signal::ctrl_c().await.is_err() {
                std::future::pending::<()>().await;
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("No se pudo abrir Live Studio: {error}");
            ExitCode::FAILURE
        }
    }
}

fn open_browser(url: &str) -> std::io::Result<()> {
    let mut command = browser_command(url);
    command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    let mut child = command.spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(windows)]
fn browser_command(url: &str) -> std::process::Command {
    let mut command = std::process::Command::new("cmd");
    command.args(["/C", "start", "", url]);
    command
}

#[cfg(target_os = "macos")]
fn browser_command(url: &str) -> std::process::Command {
    let mut command = std::process::Command::new("open");
    command.arg(url);
    command
}

#[cfg(all(unix, not(target_os = "macos")))]
fn browser_command(url: &str) -> std::process::Command {
    let mut command = std::process::Command::new("xdg-open");
    command.arg(url);
    command
}
