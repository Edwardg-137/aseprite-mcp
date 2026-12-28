//! Diseño e historial de un trabajo o de su maestro explícito.
use super::{tool_error, tool_json};
use crate::AsepriteMcpServer;
use aseprite_design::{Changes, Fields};
use rmcp::{
    ErrorData as McpError,
    handler::server::wrapper::Parameters,
    model::CallToolResult,
    schemars::{self, JsonSchema},
    tool, tool_router,
};
use serde::Deserialize;
use serde_json::Value;
use std::path::Path;

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ReadDesign {
    /// Archivo .aseprite, .ase, .design.md o `master-<nombre>.design.md`.
    filename: String,
    /// Excepciones de la solicitud actual. Solo se aplican a esta lectura.
    #[serde(default)]
    request: Fields,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct UpdateDesign {
    /// Sprite o documento elegido. Para modificar el maestro indica su ruta directamente.
    filename: String,
    /// Solo campos que el usuario ha pedido guardar.
    changes: Changes,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ListSnapshots {
    /// Sprite, gemelo, maestro o history_filename de una salida.
    filename: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RevertSnapshot {
    /// Sprite, gemelo, maestro o history_filename de una salida.
    filename: String,
    /// Identificador del estado previo devuelto por list_snapshots.
    snapshot_id: String,
    /// Usa true solo tras autorización explícita de retirar los archivos indicados.
    #[serde(default)]
    confirm_removal: bool,
}

pub(super) async fn run(
    task: impl FnOnce() -> Result<Value, Box<dyn std::error::Error + Send + Sync>> + Send + 'static,
) -> Result<CallToolResult, McpError> {
    match tokio::task::spawn_blocking(task).await {
        Ok(Ok(value)) => tool_json(&value),
        Ok(Err(e)) => tool_error(format!("No se pudo completar la operación: {e}")),
        Err(e) => tool_error(format!("Se interrumpió la operación: {e}")),
    }
}

#[tool_router(router = design_router, vis = "pub(crate)")]
impl AsepriteMcpServer {
    #[tool(
        name = "read_design",
        description = "Consulta el gemelo o maestro y los datos medidos. Resuelve cada campo por solicitud, gemelo y maestro, con procedencia. Los rasgos omitidos quedan abiertos. No crea archivos ni analiza referencias.",
        annotations(
            read_only_hint = true,
            idempotent_hint = true,
            destructive_hint = false
        )
    )]
    async fn read_design(
        &self,
        Parameters(p): Parameters<ReadDesign>,
    ) -> Result<CallToolResult, McpError> {
        run(move || aseprite_batch::read_design(Path::new(&p.filename), &p.request)).await
    }
    #[tool(
        name = "update_design",
        description = "Crea o actualiza solo los campos de diseño solicitados. Conserva el texto manual, respalda el estado anterior y devuelve snapshot_id. Solo modifica el maestro si es el destino explícito.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn update_design(
        &self,
        Parameters(p): Parameters<UpdateDesign>,
    ) -> Result<CallToolResult, McpError> {
        run(move || aseprite_batch::update_design(Path::new(&p.filename), &p.changes)).await
    }
    #[tool(
        name = "list_snapshots",
        description = "Lista las versiones previas verificadas de un trabajo, de la más reciente a la más antigua. Informa de cambios externos y operaciones pendientes sin escribir.",
        annotations(
            read_only_hint = true,
            idempotent_hint = true,
            destructive_hint = false
        )
    )]
    async fn list_snapshots(
        &self,
        Parameters(p): Parameters<ListSnapshots>,
    ) -> Result<CallToolResult, McpError> {
        run(move || aseprite_batch::list_snapshots(Path::new(&p.filename))).await
    }
    #[tool(
        name = "revert_snapshot",
        description = "Restaura el estado previo de la pareja o del maestro y crea una copia para deshacer la restauración. Se detiene ante cambios manuales. Si retiraría archivos, solicita autorización antes de confirmar.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn revert_snapshot(
        &self,
        Parameters(p): Parameters<RevertSnapshot>,
    ) -> Result<CallToolResult, McpError> {
        run(move || {
            aseprite_batch::revert_snapshot(
                Path::new(&p.filename),
                &p.snapshot_id,
                p.confirm_removal,
            )
        })
        .await
    }
}
