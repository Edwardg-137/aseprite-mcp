use super::design::run;
use crate::AsepriteMcpServer;
use rmcp::{
    ErrorData as McpError,
    handler::server::wrapper::Parameters,
    model::CallToolResult,
    schemars::{self, JsonSchema},
    tool, tool_router,
};
use serde::Deserialize;
use std::path::Path;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RunLua {
    /// Existing sprite to open as a temporary copy.
    filename: String,
    /// Trusted Lua code, up to 65,536 bytes. The server saves the active sprite when the script finishes.
    script: String,
}
#[tool_router(router=control_router,vis="pub(crate)")]
impl AsepriteMcpServer {
    #[tool(
        name = "run_lua_script",
        description = "Run trusted Lua on a copy of filename, available as spr and app.activeSprite. Lua has system access. Backups cover the managed sprite and its sidecar only. Keep original file paths out of the script. A line starting with ERROR: cancels publication.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn run_lua_script(
        &self,
        Parameters(p): Parameters<RunLua>,
    ) -> Result<CallToolResult, McpError> {
        run(move || {
            if p.script.trim().is_empty() || p.script.len() > 65_536 || p.script.contains('\0') {
                return Err(
                    "Se requiere un script no vacío de hasta 65 536 bytes sin caracteres nulos"
                        .into(),
                );
            }
            aseprite_batch::edit(
                Path::new(&p.filename),
                "run_lua_script",
                None,
                "Lua",
                &p.script,
            )
        })
        .await
    }
}
