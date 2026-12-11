//! Módulo 7: Inspección y Calidad (7 herramientas unificadas 100 % en Rust puro).
//!
//! Opera directamente sobre el binario `.aseprite` en memoria (~1–3 ms) sin lanzar
//! subprocesos externos de Aseprite:
//! - `view_sprite`
//! - `read_pixels`
//! - `get_sprite_info`
//! - `color_stats`
//! - `lint_sprite`
//! - `compare_frames`
//! - `audit_animation`

use std::path::Path;

use aseprite_format::{
    AuditAnimationOptions, ContactSheetOptions, MAX_SHEET_PX, PixelReadFormat, Rect, SpriteFile,
};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use rmcp::{
    ErrorData as McpError,
    handler::server::wrapper::Parameters,
    model::{CallToolResult, ContentBlock},
    schemars::{self, JsonSchema},
    tool, tool_router,
};
use serde::{Deserialize, Serialize};

use crate::security::validate_output_path;
use crate::server::AsepriteMcpServer;

fn tool_error(msg: impl Into<String>) -> Result<CallToolResult, McpError> {
    Ok(CallToolResult::error(vec![ContentBlock::text(msg.into())]))
}

fn tool_json<T: Serialize>(value: &T) -> Result<CallToolResult, McpError> {
    match serde_json::to_string(value) {
        Ok(json) => Ok(CallToolResult::success(vec![ContentBlock::text(json)])),
        Err(e) => tool_error(format!("Error al serializar respuesta JSON: {e}")),
    }
}

// ============================================================================
// Esquemas de entrada (JSON Schema en español)
// ============================================================================

#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
pub struct ViewSpriteParams {
    /// Ruta del archivo `.aseprite` a visualizar.
    pub filename: String,

    /// Frames a mostrar en base 1: `"3"`, `"1-4"` o `"1,3,6-8"` (máximo 16; vacío muestra hasta los primeros 16).
    #[serde(default)]
    pub frames: Option<String>,

    /// Mostrar únicamente esta capa o grupo (por nombre exacto o ruta `"grupo/capa"`, incluso si está oculta).
    #[serde(default)]
    pub layer: Option<String>,

    /// Subregión `"x,y,ancho,alto"` en píxeles globales del sprite para hacer zoom conservando las reglas globales.
    #[serde(default)]
    pub region: Option<String>,

    /// Factor de zoom entero `1..=64` (`0` o vacío elige automáticamente la mayor escala nítida sin superar 1568 px).
    #[serde(default)]
    pub scale: Option<u32>,

    /// Dibujar cuadrícula de píxeles con líneas reforzadas cada 8 px cuando la escala es 4x o superior (por defecto `true`).
    #[serde(default)]
    pub grid: Option<bool>,

    /// Dibujar reglas numeradas de coordenadas `x` (arriba) e `y` (izquierda) (por defecto `true`).
    #[serde(default)]
    pub rulers: Option<bool>,

    /// Cantidad de frames previos a superponer como fantasmas traslúcidos (*onion-skin*, por defecto `0`).
    #[serde(default)]
    pub onion_before: Option<usize>,

    /// Cantidad de frames siguientes a superponer como fantasmas traslúcidos (*onion-skin*, por defecto `0`).
    #[serde(default)]
    pub onion_after: Option<usize>,

    /// Opacidad `0..=255` de los fantasmas *onion-skin* cuando `onion_before` u `onion_after` > 0 (por defecto `100`).
    #[serde(default)]
    pub onion_opacity: Option<u8>,

    /// Ruta opcional donde guardar también una copia PNG en disco de la hoja de contacto generada.
    #[serde(default)]
    pub output_filename: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
pub struct ReadPixelsParams {
    /// Ruta del archivo `.aseprite` a leer.
    pub filename: String,

    /// Índice del frame a leer en base 1 (por defecto `1`).
    #[serde(default)]
    pub frame: Option<usize>,

    /// Capa o grupo a leer (vacío lee la composición visible de todas las capas).
    #[serde(default)]
    pub layer: Option<String>,

    /// Región `"x,y,ancho,alto"` o coordenada puntual `"x,y"` en píxeles globales (vacío lee todo el lienzo).
    #[serde(default)]
    pub region: Option<String>,

    /// Formato de salida: `"rows"` (por defecto: filas de caracteres + leyenda hexadecimal compatible con `draw_rows`) o `"rgba"` (lista detallada de píxeles).
    #[serde(default)]
    pub format: Option<String>,

    /// Si es `true` junto con `layer`, lee los píxeles crudos del *cel* sin aplicar opacidad ni modo de mezcla de capa (por defecto `false`).
    #[serde(default)]
    pub raw_cel: Option<bool>,
}

#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
pub struct GetSpriteInfoParams {
    /// Ruta del archivo `.aseprite` a inspeccionar.
    pub filename: String,

    /// Si es `true`, calcula también la caja delimitadora (*bounding box*) de los píxeles dibujados por frame (por defecto `false`).
    #[serde(default)]
    pub include_bounds: Option<bool>,

    /// Selección de frames en base 1 para `include_bounds=true` (`"3"`, `"1-4"`, `"1,3,6-8"`; vacío mide todos).
    #[serde(default)]
    pub frames: Option<String>,

    /// Capa o grupo opcional a medir cuando `include_bounds=true` (vacío mide todas las capas visibles).
    #[serde(default)]
    pub layer: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
pub struct ColorStatsParams {
    /// Ruta del archivo `.aseprite` a analizar.
    pub filename: String,

    /// Frame o selección de frames en base 1 a analizar (por defecto `"1"`; usa `"1-4"` para varios frames).
    #[serde(default)]
    pub frames: Option<String>,

    /// Capa o grupo opcional a analizar de forma aislada (vacío analiza la composición visible).
    #[serde(default)]
    pub layer: Option<String>,

    /// Cantidad máxima de colores más utilizados a incluir en el listado (por defecto `16`).
    #[serde(default)]
    pub top: Option<usize>,
}

#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
pub struct LintSpriteParams {
    /// Ruta del archivo `.aseprite` a revisar.
    pub filename: String,

    /// Índice del frame a revisar en base 1 (por defecto `1`).
    #[serde(default)]
    pub frame: Option<usize>,

    /// Capa o grupo opcional a revisar de forma aislada (recomendado cuando el objeto tiene su propia capa sobre un fondo).
    #[serde(default)]
    pub layer: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
pub struct CompareFramesParams {
    /// Ruta del archivo `.aseprite` cuyos frames se van a comparar.
    pub filename: String,

    /// Primer frame a comparar (base 1).
    pub frame_a: usize,

    /// Segundo frame a comparar (base 1).
    pub frame_b: usize,

    /// Comparar únicamente esta capa o grupo (vacío compara todas las capas visibles).
    #[serde(default)]
    pub layer: Option<String>,

    /// Comparar únicamente la subregión `"x,y,ancho,alto"` en píxeles globales (vacío compara todo el lienzo).
    #[serde(default)]
    pub region: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
pub struct AuditAnimationParams {
    /// Ruta del archivo `.aseprite` cuya animación o escena se va a auditar.
    pub filename: String,

    /// Frame inicial del rango a auditar en base 1 (por defecto `1`).
    #[serde(default)]
    pub start_frame: Option<usize>,

    /// Frame final del rango a auditar en base 1 (vacío audita hasta el último frame).
    #[serde(default)]
    pub end_frame: Option<usize>,

    /// Lista opcional de capas obligatorias para validar su existencia y que posean *cels* en todo el rango.
    #[serde(default)]
    pub required_layers: Option<Vec<String>>,

    /// Subconjunto opcional de capas a auditar (vacío audita todas las capas de imagen/tilemap).
    #[serde(default)]
    pub layer_names: Option<Vec<String>>,

    /// Pares de capas `"capaA,capaB"` o `"capaA:capaB"` donde detectar solapamientos reales de píxeles opacos.
    #[serde(default)]
    pub overlap_pairs: Option<Vec<String>>,

    /// Reglas `"capa:1-8,17-24"` para detectar *cels* dibujados fuera de los frames permitidos.
    #[serde(default)]
    pub layer_frame_ranges: Option<Vec<String>>,

    /// Ignorar en las pruebas de solapamiento los *cels* que cubren el lienzo completo como fondos (por defecto `true`).
    #[serde(default)]
    pub ignore_full_canvas_overlaps: Option<bool>,

    /// Incluir en el JSON la lista detallada de *cels* activos por frame (por defecto `false`).
    #[serde(default)]
    pub report_cels: Option<bool>,

    /// Incluir cajas delimitadoras (*bounding boxes*) en solapamientos y *cels* (por defecto `false`).
    #[serde(default)]
    pub report_bounds: Option<bool>,
}

// ============================================================================
// Implementación del enrutador MCP de Inspección y Calidad
// ============================================================================

#[tool_router(router = inspect_router, vis = "pub(crate)")]
impl AsepriteMcpServer {
    #[tool(
        name = "view_sprite",
        description = "Visualiza frames de un sprite .aseprite como una hoja de contacto PNG nítida con fondo checkerboard, cuadrícula de píxeles (reforzada cada 8 px), reglas de coordenadas globales y modo onion-skin opcional. Úsala tras cada pase de dibujo para inspeccionar el resultado real con coordenadas exactas.",
        annotations(read_only_hint = false, destructive_hint = false, idempotent_hint = true)
    )]
    async fn view_sprite(
        &self,
        Parameters(params): Parameters<ViewSpriteParams>,
    ) -> Result<CallToolResult, McpError> {
        if let Some(out_path) = params.output_filename.as_deref()
            && !out_path.trim().is_empty()
            && let Err(msg) = validate_output_path(out_path)
        {
            return tool_error(msg);
        }

        let region = match params.region.as_deref() {
            Some(spec) => match Rect::parse(spec) {
                Ok(r) => r,
                Err(e) => return tool_error(e.to_string()),
            },
            None => None,
        };

        let sprite = match SpriteFile::from_path(&params.filename) {
            Ok(s) => s,
            Err(e) => return tool_error(e.to_string()),
        };

        let opts = ContactSheetOptions {
            frames: params.frames.unwrap_or_default(),
            layer: params.layer.clone(),
            scale: params.scale.unwrap_or(0),
            grid: params.grid.unwrap_or(true),
            rulers: params.rulers.unwrap_or(true),
            region,
            onion_before: params.onion_before.unwrap_or(0),
            onion_after: params.onion_after.unwrap_or(0),
            onion_opacity: params.onion_opacity.unwrap_or(100),
        };

        let output = match sprite.render_contact_sheet(&opts) {
            Ok(o) => o,
            Err(e) => return tool_error(e.to_string()),
        };

        let basename = Path::new(&params.filename)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&params.filename);
        let shown = output
            .shown_frames
            .iter()
            .map(usize::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        let layer_info = opts
            .layer
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|l| format!(" de la capa '{l}'"))
            .unwrap_or_default();
        let region_info = output
            .cropped_region
            .map(|(rx, ry, rw, rh)| format!(", región {rx},{ry} {rw}x{rh}"))
            .unwrap_or_default();
        let onion_info = if opts.onion_before > 0 || opts.onion_after > 0 {
            format!(
                ", onion-skin (-{}/+{} fantasmas al {}/255)",
                opts.onion_before, opts.onion_after, opts.onion_opacity
            )
        } else {
            String::new()
        };

        let mut summary = format!(
            "{basename}: {}x{}, {} frame(s); mostrando frame(s) {shown}{layer_info}{region_info}{onion_info} a escala {}x. Las reglas indican coordenadas globales del sprite (x arriba, y a la izquierda).",
            output.sprite_width, output.sprite_height, output.total_frames, output.scale
        );

        if output.sheet_width.max(output.sheet_height) > MAX_SHEET_PX {
            summary.push_str(&format!(
                " Nota: la hoja mide {}x{} px y el cliente podría reescalarla; pide menos frames si necesitas nitidez píxel a píxel.",
                output.sheet_width, output.sheet_height
            ));
        }

        if let Some(raw_out) = params.output_filename.as_deref() {
            let trimmed = raw_out.trim();
            if !trimmed.is_empty() {
                let final_out = if trimmed.to_ascii_lowercase().ends_with(".png") {
                    trimmed.to_string()
                } else {
                    format!("{trimmed}.png")
                };
                if let Some(parent) = Path::new(&final_out).parent()
                    && !parent.as_os_str().is_empty()
                    && let Err(e) = std::fs::create_dir_all(parent)
                {
                    summary.push_str(&format!(" No se pudo crear el directorio de salida: {e}."));
                } else if let Err(e) = std::fs::write(&final_out, &output.png_bytes) {
                    summary.push_str(&format!(" No se pudo guardar en '{final_out}': {e}."));
                } else {
                    summary.push_str(&format!(" Guardado en '{final_out}'."));
                }
            }
        }

        let b64 = BASE64_STANDARD.encode(&output.png_bytes);
        Ok(CallToolResult::success(vec![
            ContentBlock::text(summary),
            ContentBlock::image(b64, "image/png"),
        ]))
    }

    #[tool(
        name = "read_pixels",
        description = "Lee píxeles de un frame .aseprite (composición visible, capa/grupo aislado o cel crudo) sobre todo el lienzo, una región 'x,y,ancho,alto' o un punto 'x,y'. Soporta formato compacto 'rows' (matriz de caracteres + leyenda hexadecimal compatible con draw_rows) y formato detallado 'rgba'.",
        annotations(read_only_hint = true, idempotent_hint = true)
    )]
    async fn read_pixels(
        &self,
        Parameters(params): Parameters<ReadPixelsParams>,
    ) -> Result<CallToolResult, McpError> {
        let format = match params
            .format
            .as_deref()
            .unwrap_or("rows")
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "" | "rows" => PixelReadFormat::Rows,
            "rgba" => PixelReadFormat::Rgba,
            other => {
                return tool_error(format!(
                    "Formato inválido '{other}': usa \"rows\" o \"rgba\""
                ));
            }
        };

        let region = match params.region.as_deref() {
            Some(spec) => match Rect::parse(spec) {
                Ok(r) => r,
                Err(e) => return tool_error(e.to_string()),
            },
            None => None,
        };

        let sprite = match SpriteFile::from_path(&params.filename) {
            Ok(s) => s,
            Err(e) => return tool_error(e.to_string()),
        };

        let frame = params.frame.unwrap_or(1);
        let raw_cel = params.raw_cel.unwrap_or(false);

        match sprite.read_pixels(frame, params.layer.as_deref(), raw_cel, region, format) {
            Ok(res) => tool_json(&res),
            Err(e) => tool_error(e.to_string()),
        }
    }

    #[tool(
        name = "get_sprite_info",
        description = "Devuelve en JSON los metadatos completos de un archivo .aseprite (dimensiones, modo de color, duraciones de frames en ms, árbol de capas y grupos con opacidad/visibilidad/blend_mode, etiquetas de animación, slices, tilesets y, opcionalmente, bounding boxes de píxeles dibujados por frame).",
        annotations(read_only_hint = true, idempotent_hint = true)
    )]
    async fn get_sprite_info(
        &self,
        Parameters(params): Parameters<GetSpriteInfoParams>,
    ) -> Result<CallToolResult, McpError> {
        let sprite = match SpriteFile::from_path(&params.filename) {
            Ok(s) => s,
            Err(e) => return tool_error(e.to_string()),
        };

        let include_bounds = params.include_bounds.unwrap_or(false);
        let frames_spec = params.frames.as_deref().unwrap_or("");
        match sprite.info_report(include_bounds, frames_spec, params.layer.as_deref()) {
            Ok(report) => tool_json(&report),
            Err(e) => tool_error(e.to_string()),
        }
    }

    #[tool(
        name = "color_stats",
        description = "Analiza la paleta efectiva utilizada en uno o varios frames: total de colores únicos, píxeles opacos/transparentes, histograma de colores principales y detección de pares de colores casi duplicados.",
        annotations(read_only_hint = true, idempotent_hint = true)
    )]
    async fn color_stats(
        &self,
        Parameters(params): Parameters<ColorStatsParams>,
    ) -> Result<CallToolResult, McpError> {
        let sprite = match SpriteFile::from_path(&params.filename) {
            Ok(s) => s,
            Err(e) => return tool_error(e.to_string()),
        };

        let frames = params.frames.as_deref().unwrap_or("1");
        let top = params.top.unwrap_or(16);
        match sprite.color_stats(frames, params.layer.as_deref(), top) {
            Ok(report) => tool_json(&report),
            Err(e) => tool_error(e.to_string()),
        }
    }

    #[tool(
        name = "lint_sprite",
        description = "Detecta defectos sutiles de Pixel Art con coordenadas exactas: islas desconectadas de la figura principal (detached), píxeles solitarios aislados (lone_pixels) y píxeles huérfanos cuyo color no coincide con ninguno de sus 8 vecinos (orphan_pixels).",
        annotations(read_only_hint = true, idempotent_hint = true)
    )]
    async fn lint_sprite(
        &self,
        Parameters(params): Parameters<LintSpriteParams>,
    ) -> Result<CallToolResult, McpError> {
        let sprite = match SpriteFile::from_path(&params.filename) {
            Ok(s) => s,
            Err(e) => return tool_error(e.to_string()),
        };

        let frame = params.frame.unwrap_or(1);
        match sprite.lint_frame(frame, params.layer.as_deref()) {
            Ok(report) => tool_json(&report),
            Err(e) => tool_error(e.to_string()),
        }
    }

    #[tool(
        name = "compare_frames",
        description = "Compara dos frames píxel a píxel (opcionalmente acotando a una capa/grupo o subregión) y reporta cantidad de píxeles modificados, porcentaje de cambio y bounding box exacta del área que cambió.",
        annotations(read_only_hint = true, idempotent_hint = true)
    )]
    async fn compare_frames(
        &self,
        Parameters(params): Parameters<CompareFramesParams>,
    ) -> Result<CallToolResult, McpError> {
        let region = match params.region.as_deref() {
            Some(spec) => match Rect::parse(spec) {
                Ok(r) => r,
                Err(e) => return tool_error(e.to_string()),
            },
            None => None,
        };

        let sprite = match SpriteFile::from_path(&params.filename) {
            Ok(s) => s,
            Err(e) => return tool_error(e.to_string()),
        };

        match sprite.compare_frames(
            params.frame_a,
            params.frame_b,
            params.layer.as_deref(),
            region,
        ) {
            Ok(report) => tool_json(&report),
            Err(e) => tool_error(e.to_string()),
        }
    }

    #[tool(
        name = "audit_animation",
        description = "Audita la consistencia de una animación o escena a lo largo de un rango de frames: verifica capas obligatorias y cels faltantes, detecta actividad fuera de los rangos de frames permitidos por capa y calcula solapamientos reales de píxeles entre pares de capas.",
        annotations(read_only_hint = true, idempotent_hint = true)
    )]
    async fn audit_animation(
        &self,
        Parameters(params): Parameters<AuditAnimationParams>,
    ) -> Result<CallToolResult, McpError> {
        let sprite = match SpriteFile::from_path(&params.filename) {
            Ok(s) => s,
            Err(e) => return tool_error(e.to_string()),
        };

        let opts = AuditAnimationOptions {
            start_frame: params.start_frame.unwrap_or(1),
            end_frame: params.end_frame,
            required_layers: params.required_layers.unwrap_or_default(),
            layer_names: params.layer_names.unwrap_or_default(),
            overlap_pairs: params.overlap_pairs.unwrap_or_default(),
            layer_frame_ranges: params.layer_frame_ranges.unwrap_or_default(),
            ignore_full_canvas_overlaps: params.ignore_full_canvas_overlaps.unwrap_or(true),
            report_cels: params.report_cels.unwrap_or(false),
            report_bounds: params.report_bounds.unwrap_or(false),
            max_overlaps: 200,
            max_out_of_range: 200,
        };

        match sprite.audit_animation(&opts) {
            Ok(report) => tool_json(&report),
            Err(e) => tool_error(e.to_string()),
        }
    }
}
