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
    /// Path to an .aseprite, .ase, .design.md, or `master-<name>.design.md` file.
    filename: String,
    /// Overrides from the current request. They apply only to this read.
    #[serde(default)]
    request: Fields,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct UpdateDesign {
    /// Selected sprite or document. To edit a master, specify its path directly.
    filename: String,
    /// Only the fields the user asked to save.
    changes: Changes,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ListSnapshots {
    /// Sprite, design sidecar, master, or `history_filename` for a derived output.
    filename: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CompareSnapshot {
    /// Path to the sprite or its design sidecar.
    filename: String,
    /// Identifier of the prior state returned by list_snapshots.
    snapshot_id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RevertSnapshot {
    /// Sprite, design sidecar, master, or `history_filename` for a derived output.
    filename: String,
    /// Identifier of the prior state returned by `list_snapshots`.
    snapshot_id: String,
    /// Use `true` only after explicit authorization to remove the specified files.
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
        description = "Read the design sidecar or master and measured sprite data. Resolve fields from the current request, sidecar, and linked master in that order, and report each field's source. Leave unspecified traits open. This read does not create files or analyze references.",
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
        description = "Create or update only the requested design fields. Preserve manual text, back up the prior state, and return snapshot_id. To edit a master, explicitly select it as the destination.",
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
        description = "List verified prior versions of a work, newest first. Report external changes and pending operations without writing files.",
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
        name = "compare_snapshot",
        description = "Compare a verified prior state with the current sprite and design sidecar. Report visible pixel changes, frame durations, sprite metadata, and design fields without restoring or writing files.",
        annotations(
            read_only_hint = true,
            idempotent_hint = true,
            destructive_hint = false
        )
    )]
    async fn compare_snapshot(
        &self,
        Parameters(p): Parameters<CompareSnapshot>,
    ) -> Result<CallToolResult, McpError> {
        run(move || aseprite_batch::compare_snapshot(Path::new(&p.filename), &p.snapshot_id)).await
    }
    #[tool(
        name = "revert_snapshot",
        description = "Restore a previous sprite and sidecar or master, and save a backup of the current state so the restoration can be undone. Stop on manual changes. Ask for authorization before confirming any file removal.",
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
