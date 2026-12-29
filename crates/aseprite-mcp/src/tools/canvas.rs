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
struct CreateCanvas {
    filename: String,
    /// Width in pixels.
    width: u16,
    /// Height in pixels.
    height: u16,
    /// `rgba`, `grayscale`, or `indexed`.
    color_mode: Option<String>,
    #[serde(default)]
    overwrite: bool,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CopySprite {
    filename: String,
    output_filename: String,
    #[serde(default)]
    overwrite: bool,
}

#[tool_router(router=canvas_router,vis="pub(crate)")]
impl AsepriteMcpServer {
    #[tool(
        name = "create_canvas",
        description = "Create a canvas and its design sidecar with a backup of the prior state. Replacing an existing sprite requires overwrite.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn create_canvas(
        &self,
        Parameters(p): Parameters<CreateCanvas>,
    ) -> Result<CallToolResult, McpError> {
        run(move || { if p.width==0 || p.height==0 || u32::from(p.width)*u32::from(p.height)>16_777_216 {
return Err("Se requieren dimensiones positivas y hasta 16 777 216 píxeles".into());
}
let mode=match p.color_mode.as_deref().unwrap_or("rgba").to_ascii_lowercase().as_str() {
"rgb"|"rgba"=>"RGB","grayscale"|"gray"|"gris"=>"GRAY","indexed"|"indexado"=>"INDEXED",_=>return Err("Modo de color desconocido".into())
};
let body=format!("spr = Sprite({},{},ColorMode.{mode})\nassert(spr.width == {} and spr.height == {})",p.width,p.height,p.width,p.height);
aseprite_batch::edit(Path::new(&p.filename),"create_canvas",Some(p.overwrite),"lienzo",&body) }).await
    }

    #[tool(
        name = "copy_sprite",
        description = "Copy the sprite byte for byte and prepare an independent design sidecar. Back up the destination and reject design conflicts.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn copy_sprite(
        &self,
        Parameters(p): Parameters<CopySprite>,
    ) -> Result<CallToolResult, McpError> {
        run(move || {
            aseprite_batch::copy_sprite(
                Path::new(&p.filename),
                Path::new(&p.output_filename),
                p.overwrite,
            )
        })
        .await
    }
}
