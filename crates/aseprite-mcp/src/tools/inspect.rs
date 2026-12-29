use std::path::Path;

use aseprite_format::{
    AuditAnimationOptions, ContactSheetOptions, MAX_SHEET_PX, PixelReadFormat, Rect,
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
use serde::Deserialize;

use crate::AsepriteMcpServer;
use crate::tools::{export::ensure_extension, read_sprite, tool_error, tool_json};

#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ViewSpriteParams {
    /// Path to the .aseprite file to display.
    pub filename: String,

    /// 1-based frames to display, such as `"3"`, `"1-4"`, or `"1,3,6-8"`. Up to 16 frames. Defaults to the first 16 or fewer.
    #[serde(default)]
    pub frames: Option<String>,

    /// Display only this layer or group by exact name or path such as `"group/layer"`. It can be hidden.
    #[serde(default)]
    pub layer: Option<String>,

    /// Subregion in `"x,y,width,height"` format in sprite coordinates. Rulers retain their original coordinates when zoomed.
    #[serde(default)]
    pub region: Option<String>,

    /// Integer zoom factor from 1 to 64. Use 0 or omit to select the largest crisp scale targeting 1568 pixels.
    #[serde(default)]
    pub scale: Option<u32>,

    /// Draw a pixel grid with stronger lines every 8 pixels at 4x scale or above. Defaults to `true`.
    #[serde(default)]
    pub grid: Option<bool>,

    /// Draw numbered coordinate rulers for `x` at the top and `y` on the left. Defaults to `true`.
    #[serde(default)]
    pub rulers: Option<bool>,

    /// Number of previous frames to overlay as translucent onion skins. Defaults to 0.
    #[serde(default)]
    pub onion_before: Option<usize>,

    /// Number of subsequent frames to overlay as translucent onion skins. Defaults to 0.
    #[serde(default)]
    pub onion_after: Option<usize>,

    /// Onion-skin opacity from 0 to 255 when `onion_before` or `onion_after` is positive. Defaults to 100.
    #[serde(default)]
    pub onion_opacity: Option<u8>,

    /// Optional PNG path for saving the same view sent to the client.
    #[serde(default)]
    pub output_filename: Option<String>,

    /// Authorize replacing an existing destination after backing it up.
    #[serde(default)]
    pub overwrite: Option<bool>,
}

#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
pub struct ReadPixelsParams {
    /// Path to the .aseprite file to read.
    pub filename: String,

    /// 1-based frame index. Defaults to 1.
    #[serde(default)]
    pub frame: Option<usize>,

    /// Layer or group to read. Omit to read the visible composite of all layers.
    #[serde(default)]
    pub layer: Option<String>,

    /// Region in `"x,y,width,height"` format or point in `"x,y"` format, in sprite coordinates. Omit to read the entire canvas.
    #[serde(default)]
    pub region: Option<String>,

    /// Use `"rows"` for a character grid and hexadecimal legend compatible with `draw_rows`, or `"rgba"` for a detailed pixel list. Defaults to `"rows"`.
    #[serde(default)]
    pub format: Option<String>,

    /// When `true` and `layer` is supplied, read raw cel pixels without applying layer opacity or blending. Defaults to `false`.
    #[serde(default)]
    pub raw_cel: Option<bool>,
}

#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
pub struct GetSpriteInfoParams {
    /// Path to the .aseprite file to inspect.
    pub filename: String,

    /// Include the bounding box of drawn pixels per frame when `true`. Defaults to `false`.
    #[serde(default)]
    pub include_bounds: Option<bool>,

    /// 1-based frame selection for `include_bounds=true`, such as `"3"`, `"1-4"`, or `"1,3,6-8"`. Omit to measure all frames.
    #[serde(default)]
    pub frames: Option<String>,

    /// Optional layer or group to measure when `include_bounds=true`. Omit to measure all visible layers.
    #[serde(default)]
    pub layer: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
pub struct ColorStatsParams {
    /// Path to the .aseprite file to analyze.
    pub filename: String,

    /// 1-based frame or frame selection, such as `"1-4"` for multiple frames. Defaults to `"1"`.
    #[serde(default)]
    pub frames: Option<String>,

    /// Optional layer or group to analyze in isolation. Omit to analyze the visible composite.
    #[serde(default)]
    pub layer: Option<String>,

    /// Maximum number of most-used colors to list. Defaults to 16.
    #[serde(default)]
    pub top: Option<usize>,
}

#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
pub struct LintSpriteParams {
    /// Path to the .aseprite file to review.
    pub filename: String,

    /// 1-based frame index. Defaults to 1.
    #[serde(default)]
    pub frame: Option<usize>,

    /// Optional layer or group to review in isolation. Useful when the subject is on its own layer above a background.
    #[serde(default)]
    pub layer: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
pub struct CompareFramesParams {
    /// Path to the .aseprite file containing the frames to compare.
    pub filename: String,

    /// First frame to compare, counted from 1.
    pub frame_a: usize,

    /// Second frame to compare, counted from 1.
    pub frame_b: usize,

    /// Compare only this layer or group. Omit to compare all visible layers in the composite.
    #[serde(default)]
    pub layer: Option<String>,

    /// Compare only the subregion in `"x,y,width,height"` format, in sprite coordinates. Omit to compare the entire canvas.
    #[serde(default)]
    pub region: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
pub struct AuditAnimationParams {
    /// Path to the .aseprite file containing the animation or scene to audit.
    pub filename: String,

    /// 1-based start of the frame range. Defaults to 1.
    #[serde(default)]
    pub start_frame: Option<usize>,

    /// 1-based end of the frame range. Omit to audit through the final frame.
    #[serde(default)]
    pub end_frame: Option<usize>,

    /// Optional list of required layers to check for existence and for cels in each frame of the range.
    #[serde(default)]
    pub required_layers: Option<Vec<String>>,

    /// Optional subset of layers to audit. Omit to audit all image and tilemap layers.
    #[serde(default)]
    pub layer_names: Option<Vec<String>>,

    /// Layer pairs in `"layerA,layerB"` or `"layerA:layerB"` format for detecting overlap of opaque pixels.
    #[serde(default)]
    pub overlap_pairs: Option<Vec<String>>,

    /// Rules in `"layer:1-8,17-24"` format for detecting cels outside the permitted frames.
    #[serde(default)]
    pub layer_frame_ranges: Option<Vec<String>>,

    /// Ignore cels covering the entire canvas when checking overlaps. Defaults to `true`.
    #[serde(default)]
    pub ignore_full_canvas_overlaps: Option<bool>,

    /// Include a detailed list of active cels per frame in the JSON. Defaults to `false`.
    #[serde(default)]
    pub report_cels: Option<bool>,

    /// Include bounding boxes for overlaps and cels. Defaults to `false`.
    #[serde(default)]
    pub report_bounds: Option<bool>,
}

// Implementación del enrutador MCP de Inspección y Calidad

#[tool_router(router = inspect_router, vis = "pub(crate)")]
impl AsepriteMcpServer {
    #[tool(
        name = "view_sprite",
        description = "Return a PNG contact sheet with a checkerboard background, grid, coordinate rulers, and optional onion skinning. To save the same view, pass output_filename. Replacing an existing file requires overwrite.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn view_sprite(
        &self,
        Parameters(params): Parameters<ViewSpriteParams>,
    ) -> Result<CallToolResult, McpError> {
        let region = match params.region.as_deref() {
            Some(spec) => match Rect::parse(spec) {
                Ok(r) => r,
                Err(e) => return tool_error(e.to_string()),
            },
            None => None,
        };

        let sprite = match read_sprite(&params.filename) {
            Ok(s) => s,
            Err(e) => return tool_error(e),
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
            labels: None,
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
            .map(|l| format!(" from layer '{l}'"))
            .unwrap_or_default();
        let region_info = output
            .cropped_region
            .map(|(rx, ry, rw, rh)| format!(", region {rx},{ry} {rw}x{rh}"))
            .unwrap_or_default();
        let onion_info = if opts.onion_before > 0 || opts.onion_after > 0 {
            format!(
                ", onion skins (-{}/+{} frames at {}/255 opacity)",
                opts.onion_before, opts.onion_after, opts.onion_opacity
            )
        } else {
            String::new()
        };

        let mut summary = format!(
            "{basename} ({}x{}, {} total frames). Showing frames {shown}{layer_info}{region_info}{onion_info} at {}x scale. The rulers show sprite coordinates (x at the top and y on the left).",
            output.sprite_width, output.sprite_height, output.total_frames, output.scale
        );

        if output.sheet_width.max(output.sheet_height) > MAX_SHEET_PX {
            summary.push_str(&format!(
                " The sheet is {}x{} px and the client may rescale it. Request fewer frames if you need a pixel-sharp view.",
                output.sheet_width, output.sheet_height
            ));
        }

        let b64 = BASE64_STANDARD.encode(&output.png_bytes);
        let mut content = vec![
            ContentBlock::text(summary),
            ContentBlock::image(b64, "image/png"),
        ];
        if let Some(filename) = params.output_filename.as_deref() {
            let path = match ensure_extension(filename, "png") {
                Ok(path) => path,
                Err(error) => return tool_error(error),
            };
            let report = tokio::task::spawn_blocking(move || {
                aseprite_batch::publish_derivatives(
                    Path::new(&params.filename),
                    &path,
                    vec![(path.clone(), output.png_bytes)],
                    params.overwrite == Some(true),
                )
            })
            .await;
            match report {
                Ok(Ok(report)) => content.push(ContentBlock::text(report.to_string())),
                Ok(Err(error)) => return tool_error(error.to_string()),
                Err(error) => return tool_error(format!("Se interrumpió el guardado: {error}")),
            }
        }
        Ok(CallToolResult::success(content))
    }

    #[tool(
        name = "read_pixels",
        description = "Read pixels from a sprite frame using the visible composite, an isolated layer or group, or raw cel pixels. Read the full canvas, a region in x,y,width,height format, or one point in x,y format. Use rows for a compact character grid and hexadecimal legend compatible with draw_rows, or rgba for detailed pixel values.",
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

        let sprite = match read_sprite(&params.filename) {
            Ok(s) => s,
            Err(e) => return tool_error(e),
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
        description = "Return .aseprite metadata as JSON, including dimensions, color mode, frame durations in milliseconds, layer and group hierarchy with editing permissions, opacity, visibility, blend modes, tags, slices, and tilesets. You can also request bounds of drawn pixels per frame.",
        annotations(read_only_hint = true, idempotent_hint = true)
    )]
    async fn get_sprite_info(
        &self,
        Parameters(params): Parameters<GetSpriteInfoParams>,
    ) -> Result<CallToolResult, McpError> {
        let sprite = match read_sprite(&params.filename) {
            Ok(s) => s,
            Err(e) => return tool_error(e),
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
        description = "Analyze the palette used across one or more frames. Return unique color counts, opaque and transparent pixel counts, a histogram of common colors, and pairs of nearly identical colors.",
        annotations(read_only_hint = true, idempotent_hint = true)
    )]
    async fn color_stats(
        &self,
        Parameters(params): Parameters<ColorStatsParams>,
    ) -> Result<CallToolResult, McpError> {
        let sprite = match read_sprite(&params.filename) {
            Ok(s) => s,
            Err(e) => return tool_error(e),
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
        description = "Find pixel patterns to review against the brief. Report disconnected islands (detached), isolated pixels (lone_pixels), and pixels whose color matches none of their eight neighbors (orphan_pixels).",
        annotations(read_only_hint = true, idempotent_hint = true)
    )]
    async fn lint_sprite(
        &self,
        Parameters(params): Parameters<LintSpriteParams>,
    ) -> Result<CallToolResult, McpError> {
        let sprite = match read_sprite(&params.filename) {
            Ok(s) => s,
            Err(e) => return tool_error(e),
        };

        let frame = params.frame.unwrap_or(1);
        match sprite.lint_frame(frame, params.layer.as_deref()) {
            Ok(report) => tool_json(&report),
            Err(e) => tool_error(e.to_string()),
        }
    }

    #[tool(
        name = "compare_frames",
        description = "Compare two frames pixel by pixel, optionally within a layer, group, or region. Report the number and percentage of changed pixels and the exact bounds of the changes.",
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

        let sprite = match read_sprite(&params.filename) {
            Ok(s) => s,
            Err(e) => return tool_error(e),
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
        description = "Audit an animation or scene over a frame range. Check required layers and missing cels, detect activity outside allowed frame ranges per layer, and measure pixel overlaps between layer pairs. Set report_cels to include the source frame of each link.",
        annotations(read_only_hint = true, idempotent_hint = true)
    )]
    async fn audit_animation(
        &self,
        Parameters(params): Parameters<AuditAnimationParams>,
    ) -> Result<CallToolResult, McpError> {
        let sprite = match read_sprite(&params.filename) {
            Ok(s) => s,
            Err(e) => return tool_error(e),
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
