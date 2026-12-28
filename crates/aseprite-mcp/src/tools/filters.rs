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
struct ColorSwap {
    from: String,
    to: String,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetPalette {
    filename: String,
    colors: Option<Vec<String>>,
    color_mode: Option<String>,
    confirm_global: Option<bool>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct QuantizePalette {
    filename: String,
    layer: Option<String>,
    frame: Option<u16>,
    end_frame: Option<u16>,
    region: Option<String>,
    action: String,
    max_colors: Option<u16>,
    with_alpha: Option<bool>,
    confirm_global: Option<bool>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ReplaceColor {
    filename: String,
    layer: Option<String>,
    frame: Option<u16>,
    end_frame: Option<u16>,
    region: Option<String>,
    from_color: Option<String>,
    to_color: Option<String>,
    mappings: Option<Vec<ColorSwap>>,
    tolerance: Option<u8>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Outline {
    filename: String,
    layer: Option<String>,
    frame: Option<u16>,
    color: String,
    diagonals: bool,
    region: Option<String>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Dither {
    filename: String,
    layer: Option<String>,
    frame: Option<u16>,
    kind: String,
    x: i32,
    y: i32,
    width: u16,
    height: u16,
    color_start: Option<String>,
    color_end: Option<String>,
    horizontal: Option<bool>,
    color_a: Option<String>,
    color_b: Option<String>,
    density: Option<f64>,
    create_if_missing: Option<bool>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AdjustColor {
    filename: String,
    layer: Option<String>,
    frame: Option<u16>,
    kind: String,
    hue: Option<i16>,
    saturation: Option<i16>,
    lightness: Option<i16>,
    brightness: Option<i16>,
    contrast: Option<i16>,
    region: Option<String>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ApplyConvolution {
    filename: String,
    layer: Option<String>,
    frame: Option<u16>,
    matrix: String,
    region: Option<String>,
}

#[tool_router(router=filters_router,vis="pub(crate)")]
impl AsepriteMcpServer {
    #[tool(
        name = "set_palette",
        description = "Sustituye la paleta del sprite completo o convierte su modo. Para imagen indexada o conversión requiere confirm_global.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn set_palette(
        &self,
        Parameters(p): Parameters<SetPalette>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("set_palette", &p.filename, &p)).await
    }

    #[tool(
        name = "quantize_palette",
        description = "snap aproxima colores de la celda a la paleta. extract regenera la paleta global con max_colors y confirm_global.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn quantize_palette(
        &self,
        Parameters(p): Parameters<QuantizePalette>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("quantize_palette", &p.filename, &p)).await
    }

    #[tool(
        name = "replace_color",
        description = "Sustituye colores en el rango indicado. Conserva el alfa. end_frame 0 alcanza el final.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn replace_color(
        &self,
        Parameters(p): Parameters<ReplaceColor>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("replace_color", &p.filename, &p)).await
    }

    #[tool(
        name = "outline",
        description = "Añade un contorno de un píxel en zonas transparentes sin salir de la región.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn outline(
        &self,
        Parameters(p): Parameters<Outline>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("outline", &p.filename, &p)).await
    }

    #[tool(
        name = "dither",
        description = "Tramado ordenado 4×4. gradient requiere dos extremos y horizontal. pattern requiere color_a, color_b y density entre 0 y 1.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn dither(&self, Parameters(p): Parameters<Dither>) -> Result<CallToolResult, McpError> {
        run(move || managed("dither", &p.filename, &p)).await
    }

    #[tool(
        name = "adjust_color",
        description = "Ajuste local hsl, brightness o invert. Tono en grados de -180 a 180 y demás cambios de -100 a 100.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn adjust_color(
        &self,
        Parameters(p): Parameters<AdjustColor>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("adjust_color", &p.filename, &p)).await
    }

    #[tool(
        name = "apply_convolution",
        description = "Filtro local 3×3. Usa blur-3x3, sharpen-3x3, edges-find o misc-emboss. Conserva el alfa.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn apply_convolution(
        &self,
        Parameters(p): Parameters<ApplyConvolution>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("apply_convolution", &p.filename, &p)).await
    }
}
