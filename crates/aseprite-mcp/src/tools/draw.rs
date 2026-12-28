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
use std::collections::BTreeMap;
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Point {
    x: i32,
    y: i32,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Pixel {
    x: i32,
    y: i32,
    color: String,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DrawPixels {
    filename: String,
    layer: Option<String>,
    frame: Option<u16>,
    region: Option<String>,
    create_if_missing: Option<bool>,
    pixels: Vec<Pixel>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DrawRows {
    filename: String,
    layer: Option<String>,
    frame: Option<u16>,
    region: Option<String>,
    create_if_missing: Option<bool>,
    x: i32,
    y: i32,
    rows: Vec<String>,
    legend: BTreeMap<String, String>,
    outline: Option<String>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DrawLine {
    filename: String,
    layer: Option<String>,
    frame: Option<u16>,
    region: Option<String>,
    create_if_missing: Option<bool>,
    x1: i32,
    y1: i32,
    x2: i32,
    y2: i32,
    color: String,
    thickness: u8,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DrawPath {
    filename: String,
    layer: Option<String>,
    frame: Option<u16>,
    region: Option<String>,
    create_if_missing: Option<bool>,
    points: Vec<Point>,
    color: String,
    thickness: u8,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DrawRect {
    filename: String,
    layer: Option<String>,
    frame: Option<u16>,
    region: Option<String>,
    create_if_missing: Option<bool>,
    x: i32,
    y: i32,
    width: u16,
    height: u16,
    color: String,
    fill: bool,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DrawEllipse {
    filename: String,
    layer: Option<String>,
    frame: Option<u16>,
    region: Option<String>,
    create_if_missing: Option<bool>,
    center_x: i32,
    center_y: i32,
    radius_x: u16,
    radius_y: u16,
    color: String,
    fill: bool,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DrawPolygon {
    filename: String,
    layer: Option<String>,
    frame: Option<u16>,
    region: Option<String>,
    create_if_missing: Option<bool>,
    points: Vec<Point>,
    color: String,
    fill: bool,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct FillArea {
    filename: String,
    layer: Option<String>,
    frame: Option<u16>,
    region: Option<String>,
    create_if_missing: Option<bool>,
    x: i32,
    y: i32,
    color: String,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DrawGradient {
    filename: String,
    layer: Option<String>,
    frame: Option<u16>,
    region: Option<String>,
    create_if_missing: Option<bool>,
    x: i32,
    y: i32,
    width: u16,
    height: u16,
    color_start: String,
    color_end: String,
    horizontal: bool,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DrawIsoBox {
    filename: String,
    layer: Option<String>,
    frame: Option<u16>,
    region: Option<String>,
    create_if_missing: Option<bool>,
    x: i32,
    y: i32,
    z: i32,
    w: u16,
    d: u16,
    h: u16,
    top: String,
    left: String,
    right: String,
    outline: Option<String>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DrawText {
    filename: String,
    layer: Option<String>,
    frame: Option<u16>,
    region: Option<String>,
    create_if_missing: Option<bool>,
    text: String,
    x: i32,
    y: i32,
    color: String,
    scale: u8,
    letter_spacing: Option<u8>,
    anchor: Option<String>,
}

#[tool_router(router=draw_router,vis="pub(crate)")]
impl AsepriteMcpServer {
    #[tool(
        name = "draw_pixels",
        description = "Coloca píxeles con color hexadecimal individual.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn draw_pixels(
        &self,
        Parameters(p): Parameters<DrawPixels>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("draw_pixels", &p.filename, &p)).await
    }

    #[tool(
        name = "draw_rows",
        description = "Estampa filas con leyenda de colores por símbolo. El punto y el espacio sin color dejan intacto el fondo.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn draw_rows(
        &self,
        Parameters(p): Parameters<DrawRows>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("draw_rows", &p.filename, &p)).await
    }

    #[tool(
        name = "draw_line",
        description = "Traza una línea con grosor de 1 a 32 píxeles.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn draw_line(
        &self,
        Parameters(p): Parameters<DrawLine>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("draw_line", &p.filename, &p)).await
    }

    #[tool(
        name = "draw_path",
        description = "Une puntos consecutivos con grosor de 1 a 32 píxeles.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn draw_path(
        &self,
        Parameters(p): Parameters<DrawPath>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("draw_path", &p.filename, &p)).await
    }

    #[tool(
        name = "draw_rect",
        description = "Traza un rectángulo, relleno si fill es true.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn draw_rect(
        &self,
        Parameters(p): Parameters<DrawRect>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("draw_rect", &p.filename, &p)).await
    }

    #[tool(
        name = "draw_ellipse",
        description = "Dibuja una elipse por centro y radios.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn draw_ellipse(
        &self,
        Parameters(p): Parameters<DrawEllipse>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("draw_ellipse", &p.filename, &p)).await
    }

    #[tool(
        name = "draw_polygon",
        description = "Cierra tres o más vértices. fill incluye el interior.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn draw_polygon(
        &self,
        Parameters(p): Parameters<DrawPolygon>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("draw_polygon", &p.filename, &p)).await
    }

    #[tool(
        name = "fill_area",
        description = "Rellena el área contigua del mismo color dentro de region.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn fill_area(
        &self,
        Parameters(p): Parameters<FillArea>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("fill_area", &p.filename, &p)).await
    }

    #[tool(
        name = "draw_gradient",
        description = "Interpola RGBA en línea horizontal o vertical.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn draw_gradient(
        &self,
        Parameters(p): Parameters<DrawGradient>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("draw_gradient", &p.filename, &p)).await
    }

    #[tool(
        name = "draw_iso_box",
        description = "Proyecta una caja 2:1 desde la esquina trasera de su base. z es elevación, w y d son pasos y h es altura.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn draw_iso_box(
        &self,
        Parameters(p): Parameters<DrawIsoBox>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("draw_iso_box", &p.filename, &p)).await
    }

    #[tool(
        name = "draw_text",
        description = "Dibuja ASCII imprimible con la fuente interna 5×7. Ancla topleft, center o borde indicado.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn draw_text(
        &self,
        Parameters(p): Parameters<DrawText>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("draw_text", &p.filename, &p)).await
    }
}
