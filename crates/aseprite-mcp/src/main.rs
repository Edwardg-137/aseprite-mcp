use std::process::ExitCode;

use aseprite_mcp::AsepriteMcpServer;
use rmcp::ServiceExt;

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    if let Some(arg) = std::env::args_os().nth(1) {
        if arg == "--help" || arg == "-h" {
            eprintln!(
                "aseprite-mcp {} — servidor MCP de inspección, edición y diseño por stdio. Iniciar sin argumentos.",
                env!("CARGO_PKG_VERSION")
            );
            return ExitCode::SUCCESS;
        }
        eprintln!("Argumento desconocido. Usa --help para consultar el modo de inicio.");
        return ExitCode::FAILURE;
    }
    let server = AsepriteMcpServer::default();
    match server
        .serve((tokio::io::stdin(), tokio::io::stdout()))
        .await
    {
        Ok(running) => match running.waiting().await {
            Ok(_) => return ExitCode::SUCCESS,
            Err(err) => eprintln!("Error durante la sesión MCP: {err}"),
        },
        Err(err) => eprintln!("No se pudo iniciar el servidor MCP por stdio: {err}"),
    }
    ExitCode::FAILURE
}
