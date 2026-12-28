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
        description = "Traslada los píxeles de una región en una celda. Admite solapamiento.",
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
        description = "Copia los píxeles visibles de la región al destino indicado.",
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
        description = "Borra el rectángulo completo o un color dentro de él. Sin rectángulo exige color.",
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
        description = "Refleja dentro de la región o del lienzo. Usa horizontal o vertical.",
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
        description = "Gira 90, 180 o 270 grados en sentido horario dentro de la región. Los cuartos de vuelta requieren un cuadrado.",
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
        description = "Escala el sprite completo a las nuevas dimensiones.",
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
        description = "Recorta todo el sprite dentro del lienzo.",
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
