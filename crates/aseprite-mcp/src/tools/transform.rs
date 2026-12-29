use super::design::run;
use super::managed;
use crate::AsepriteMcpServer;
use rmcp::{
    ErrorData as McpError,
    handler::server::wrapper::Parameters,
    model::CallToolResult,
    schemars::{self, JsonSchema},
    tool, tool_router,
};
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct MoveRegion {
    filename: String,
    layer: Option<String>,
    frame: Option<u16>,
    x: i32,
    y: i32,
    width: u16,
    height: u16,
    dest_x: i32,
    dest_y: i32,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CopyRegion {
    filename: String,
    layer: Option<String>,
    frame: Option<u16>,
    x: i32,
    y: i32,
    width: u16,
    height: u16,
    dest_x: i32,
    dest_y: i32,
    target_layer: Option<String>,
    target_frame: Option<u16>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct EraseRegion {
    filename: String,
    layer: Option<String>,
    frame: Option<u16>,
    x: Option<i32>,
    y: Option<i32>,
    width: Option<u16>,
    height: Option<u16>,
    color: Option<String>,
    tolerance: Option<u8>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Flip {
    filename: String,
    layer: Option<String>,
    frame: Option<u16>,
    direction: String,
    region: Option<String>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Rotate {
    filename: String,
    layer: Option<String>,
    frame: Option<u16>,
    angle: u16,
    region: Option<String>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ResizeCanvas {
    filename: String,
    width: u16,
    height: u16,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CropCanvas {
    filename: String,
    x: i32,
    y: i32,
    width: u16,
    height: u16,
}

#[tool_router(router=transform_router,vis="pub(crate)")]
impl AsepriteMcpServer {
    #[tool(
        name = "move_region",
        description = "Move the pixels in a region within a cel. The source and destination may overlap.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn move_region(
        &self,
        Parameters(p): Parameters<MoveRegion>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("move_region", &p.filename, &p)).await
    }

    #[tool(
        name = "copy_region",
        description = "Copy visible pixels from the region to the specified destination.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn copy_region(
        &self,
        Parameters(p): Parameters<CopyRegion>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("copy_region", &p.filename, &p)).await
    }

    #[tool(
        name = "erase_region",
        description = "Erase the entire rectangle or a single color within it. If no rectangle is given, a color is required.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn erase_region(
        &self,
        Parameters(p): Parameters<EraseRegion>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("erase_region", &p.filename, &p)).await
    }

    #[tool(
        name = "flip",
        description = "Flip pixels within the region or canvas. Use horizontal or vertical.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn flip(&self, Parameters(p): Parameters<Flip>) -> Result<CallToolResult, McpError> {
        run(move || managed("flip", &p.filename, &p)).await
    }

    #[tool(
        name = "rotate",
        description = "Rotate the region 90, 180, or 270 degrees clockwise. Quarter turns require a square region.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn rotate(&self, Parameters(p): Parameters<Rotate>) -> Result<CallToolResult, McpError> {
        run(move || managed("rotate", &p.filename, &p)).await
    }

    #[tool(
        name = "resize_canvas",
        description = "Scale the entire sprite to the new dimensions.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn resize_canvas(
        &self,
        Parameters(p): Parameters<ResizeCanvas>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("resize_canvas", &p.filename, &p)).await
    }

    #[tool(
        name = "crop_canvas",
        description = "Crop the sprite to a rectangle inside the canvas.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn crop_canvas(
        &self,
        Parameters(p): Parameters<CropCanvas>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("crop_canvas", &p.filename, &p)).await
    }
}
