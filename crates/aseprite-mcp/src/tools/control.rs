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
    /// Sprite existente que se abrirá en la copia temporal.
    filename: String,
    /// Lua de confianza, hasta 65 536 bytes. El servidor guarda el sprite activo al terminar.
    script: String,
}
#[tool_router(router=control_router,vis="pub(crate)")]
impl AsepriteMcpServer {
    #[tool(
        name = "run_lua_script",
        description = "Ejecuta Lua de confianza sobre la copia de filename, disponible como spr y app.activeSprite. Puede acceder al sistema. Solo se respaldan el sprite y el gemelo gestionados. No uses rutas originales. ERROR: cancela la publicación.",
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
