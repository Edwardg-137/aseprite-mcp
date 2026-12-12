//! Módulo 8: exportación e importación.
//!
//! PNG, GIF y la hoja de sprites se generan en memoria. Importar una imagen
//! externa abre Aseprite para colocarla en una capa.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use aseprite_batch::{FIND_LAYER, NORMALIZE_CEL, lua_escape, validate_sprite_path};
use aseprite_format::{CanvasRgba, Rgba, SpriteFile};
use image::codecs::gif::{GifEncoder, Repeat};
use image::codecs::png::PngEncoder;
use image::{Delay, ExtendedColorType, Frame, ImageEncoder, RgbaImage};
use rmcp::{
    ErrorData as McpError,
    handler::server::wrapper::Parameters,
    model::CallToolResult,
    schemars::{self, JsonSchema},
    tool, tool_router,
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::server::AsepriteMcpServer;
use crate::tools::draw::parse_color;
use crate::tools::{tool_error, tool_json};

const MAX_SCALE: u32 = 8;
const MAX_SIDE: u32 = 4_096;
const MAX_PIXELS: u64 = 8_388_608;
const MAX_PADDING: u32 = 32;
const MAX_COLUMNS: u32 = 256;

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct ExportSpriteParams {
    /// Ruta del archivo `.aseprite`.
    pub filename: String,
    /// Ruta del PNG o del GIF de salida.
    pub output: String,
    /// `png` exporta un frame. `gif` exporta la animación. Por defecto `png`.
    #[serde(default)]
    pub kind: Option<String>,
    /// Frame en base 1. En un PNG, vacío significa el frame 1. En un GIF se ignora si hay `tag`.
    #[serde(default)]
    pub frame: Option<u32>,
    /// Etiqueta cuyos frames se exportan. En un PNG escribe un archivo por frame.
    #[serde(default)]
    pub tag: Option<String>,
    /// Escala de vecino más cercano, de 1 a 8. Por defecto 1.
    #[serde(default)]
    pub scale: Option<u32>,
    /// Color de fondo `#RGB` o `#RRGGBB`. Vacío: se conserva la transparencia.
    #[serde(default)]
    pub background: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct ExportSheetParams {
    /// Ruta del archivo `.aseprite`.
    pub filename: String,
    /// PNG de la hoja, o carpeta si `layout` es `layers`.
    pub output: String,
    /// `horizontal`, `vertical`, `rows`, `columns`, `packed` o `layers`. Por defecto `horizontal`.
    #[serde(default)]
    pub layout: Option<String>,
    /// Frame en base 1. Solo con `layers`. Vacío: el frame 1.
    #[serde(default)]
    pub frame: Option<u32>,
    /// Limita la hoja a los frames de esta etiqueta.
    #[serde(default)]
    pub tag: Option<String>,
    /// Escala de vecino más cercano, de 1 a 8. Por defecto 1.
    #[serde(default)]
    pub scale: Option<u32>,
    /// Píxeles vacíos entre frames, de 0 a 32. Por defecto 0.
    #[serde(default)]
    pub padding: Option<u32>,
    /// Columnas de la rejilla en `rows`, `columns` y `packed`. Vacío: la raíz cuadrada del número de frames.
    #[serde(default)]
    pub columns: Option<u32>,
    /// Color de fondo `#RGB` o `#RRGGBB`.
    #[serde(default)]
    pub background: Option<String>,
    /// Ruta de un JSON con la posición de cada frame. Solo en la hoja.
    #[serde(default)]
    pub data: Option<String>,
    /// Con `layers`, incluye también las capas ocultas.
    #[serde(default)]
    pub include_hidden: Option<bool>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct ImportLayerParams {
    /// Ruta del archivo `.aseprite` a modificar.
    pub filename: String,
    /// Imagen PNG o GIF que se va a colocar.
    pub image: String,
    /// Capa de destino. Si no existe, se crea.
    pub layer: String,
    /// Frame en base 1. Vacío: el frame 1.
    #[serde(default)]
    pub frame: Option<u32>,
    /// Columna de la esquina superior izquierda. Por defecto 0.
    #[serde(default)]
    pub x: Option<i32>,
    /// Fila de la esquina superior izquierda. Por defecto 0.
    #[serde(default)]
    pub y: Option<i32>,
}

#[tool_router(router = export_router, vis = "pub(crate)")]
impl AsepriteMcpServer {
    #[tool(
        name = "export_sprite",
        description = "Exporta el sprite sin modificar el archivo .aseprite. kind=png escribe un frame, o un PNG por frame si indicas tag. kind=gif escribe la animación completa o la de una etiqueta. scale va de 1 a 8 y background pone un color detrás.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true
        )
    )]
    async fn export_sprite(
        &self,
        Parameters(params): Parameters<ExportSpriteParams>,
    ) -> Result<CallToolResult, McpError> {
        match export_sprite_files(&ExportJob {
            filename: &params.filename,
            output: &params.output,
            kind: params.kind.as_deref().unwrap_or("png"),
            frame: params.frame,
            tag: params.tag.as_deref(),
            scale: params.scale.unwrap_or(1),
            background: params.background.as_deref(),
        }) {
            Ok(value) => tool_json(&value),
            Err(message) => tool_error(message),
        }
    }

    #[tool(
        name = "export_sheet",
        description = "Arma una hoja de sprites en PNG, o guarda cada capa en su propio PNG si layout=layers. Admite horizontal, vertical, rows, columns y packed, con padding, escala y un JSON opcional de posiciones. No modifica el archivo .aseprite.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true
        )
    )]
    async fn export_sheet(
        &self,
        Parameters(params): Parameters<ExportSheetParams>,
    ) -> Result<CallToolResult, McpError> {
        match export_sheet_files(&SheetJob {
            filename: &params.filename,
            output: &params.output,
            layout: params.layout.as_deref().unwrap_or("horizontal"),
            frame: params.frame,
            tag: params.tag.as_deref(),
            scale: params.scale.unwrap_or(1),
            padding: params.padding.unwrap_or(0),
            columns: params.columns,
            background: params.background.as_deref(),
            data: params.data.as_deref(),
            include_hidden: params.include_hidden.unwrap_or(false),
        }) {
            Ok(value) => tool_json(&value),
            Err(message) => tool_error(message),
        }
    }

    #[tool(
        name = "import_layer",
        description = "Coloca un PNG o un GIF en una capa del sprite. Si la capa no existe, la crea. x e y son la esquina superior izquierda. La capa no puede ser un grupo. Funciona mejor si el sprite está en modo RGBA.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn import_layer(
        &self,
        Parameters(params): Parameters<ImportLayerParams>,
    ) -> Result<CallToolResult, McpError> {
        if let Err(message) = inspect_import_image(&params.image) {
            return tool_error(message);
        }
        let script = match import_script(
            &params.image,
            &params.layer,
            params.frame.unwrap_or(1),
            params.x.unwrap_or(0),
            params.y.unwrap_or(0),
        ) {
            Ok(script) => script,
            Err(message) => return tool_error(message),
        };
        self.run_lua(
            &params.filename,
            "import_layer",
            params.layer.trim(),
            script,
            true,
            format!("Imagen importada en '{}'", params.filename),
        )
        .await
    }
}

struct ExportJob<'a> {
    filename: &'a str,
    output: &'a str,
    kind: &'a str,
    frame: Option<u32>,
    tag: Option<&'a str>,
    scale: u32,
    background: Option<&'a str>,
}

struct SheetJob<'a> {
    filename: &'a str,
    output: &'a str,
    layout: &'a str,
    frame: Option<u32>,
    tag: Option<&'a str>,
    scale: u32,
    padding: u32,
    columns: Option<u32>,
    background: Option<&'a str>,
    data: Option<&'a str>,
    include_hidden: bool,
}

fn export_sprite_files(job: &ExportJob<'_>) -> Result<Value, String> {
    let sprite = load_sprite(job.filename)?;
    let scale = scale_of(job.scale)?;
    let background = optional_color(job.background)?;
    let kind = match job.kind.trim().to_ascii_lowercase().as_str() {
        "png" => "png",
        "gif" => "gif",
        other => return Err(format!("Formato desconocido '{other}'. Usa png o gif")),
    };
    if kind == "png" && job.frame.is_some() && job.tag.is_some() {
        return Err("Indica un frame o una etiqueta, no los dos".to_string());
    }
    let frames = if kind == "png" && job.tag.is_none() {
        vec![frame_number(job.frame.unwrap_or(1), sprite.frames.len())?]
    } else {
        selected_frames(&sprite, job.tag, job.frame)?
    };
    let rendered = render_frames(&sprite, &frames, scale, background)?;
    if kind == "gif" {
        let path = ensure_extension(job.output, "gif")?;
        reject_same_file(job.filename, &path)?;
        let timed = rendered
            .iter()
            .zip(frames.iter())
            .map(|(canvas, frame)| (canvas, sprite.frames[frame - 1].duration_ms))
            .collect::<Vec<_>>();
        write_gif(&path, &timed)?;
        return Ok(export_json(
            "Animación exportada",
            &[path],
            rendered[0].width,
            rendered[0].height,
            scale,
        ));
    }
    if rendered.len() == 1 {
        let path = ensure_extension(job.output, "png")?;
        reject_same_file(job.filename, &path)?;
        write_png(&path, &rendered[0])?;
        return Ok(export_json(
            "Imagen exportada",
            &[path],
            rendered[0].width,
            rendered[0].height,
            scale,
        ));
    }
    let mut paths = Vec::new();
    for (canvas, frame) in rendered.iter().zip(frames.iter()) {
        let path = numbered_png(job.output, *frame)?;
        reject_same_file(job.filename, &path)?;
        write_png(&path, canvas)?;
        paths.push(path);
    }
    let width = rendered[0].width;
    let height = rendered[0].height;
    Ok(export_json(
        "Imágenes exportadas",
        &paths,
        width,
        height,
        scale,
    ))
}

fn export_sheet_files(job: &SheetJob<'_>) -> Result<Value, String> {
    let sprite = load_sprite(job.filename)?;
    let scale = scale_of(job.scale)?;
    let background = optional_color(job.background)?;
    let layout = sheet_layout(job.layout)?;
    if layout == "layers" {
        if job.tag.is_some() {
            return Err("La exportación por capas usa un frame, no una etiqueta".to_string());
        }
        if job.padding > 0 || job.data.is_some() || job.columns.is_some() {
            return Err("padding, columns y data solo aplican a la hoja de sprites".to_string());
        }
        return export_layers(&sprite, job, scale, background);
    }
    if job.include_hidden {
        return Err("include_hidden solo aplica cuando layout es layers".to_string());
    }
    if job.padding > MAX_PADDING {
        return Err(format!("padding debe estar entre 0 y {MAX_PADDING}"));
    }
    let frames = if let Some(frame) = job.frame {
        if job.tag.is_some() {
            return Err("Indica un frame o una etiqueta, no los dos".to_string());
        }
        vec![frame_number(frame, sprite.frames.len())?]
    } else {
        selected_frames(&sprite, job.tag, None)?
    };
    let rendered = render_frames(&sprite, &frames, scale, background)?;
    let (canvas, cells) = pack_sheet(&rendered, layout, job.padding, job.columns)?;
    let path = ensure_extension(job.output, "png")?;
    reject_same_file(job.filename, &path)?;
    write_png(&path, &canvas)?;
    let mut files = vec![path.clone()];
    if let Some(data) = job.data.map(str::trim).filter(|value| !value.is_empty()) {
        let data_path = ensure_extension(data, "json")?;
        reject_same_file(job.filename, &data_path)?;
        write_sheet_json(
            &data_path,
            &sprite,
            &frames,
            &cells,
            canvas.width,
            canvas.height,
        )?;
        files.push(data_path);
    }
    Ok(export_json(
        "Hoja de sprites exportada",
        &files,
        canvas.width,
        canvas.height,
        scale,
    ))
}

fn export_layers(
    sprite: &SpriteFile,
    job: &SheetJob<'_>,
    scale: u32,
    background: Option<Rgba>,
) -> Result<Value, String> {
    let frame = frame_number(job.frame.unwrap_or(1), sprite.frames.len())?;
    let dir = output_dir(job.output)?;
    let mut used = Vec::new();
    let mut files = Vec::new();
    for layer in &sprite.layers {
        if layer.is_group() || (!layer.flags.visible && !job.include_hidden) {
            continue;
        }
        let stem = unique_stem(&file_stem(&layer.name), &mut used);
        let canvas = prepare_frame(
            sprite,
            frame,
            Some(layer.full_path.as_str()),
            scale,
            background,
        )?;
        let path = dir.join(format!("{stem}.png"));
        write_png(&path, &canvas)?;
        files.push(path);
    }
    if files.is_empty() {
        return Err("No hay capas de imagen para exportar".to_string());
    }
    let first = image::image_dimensions(&files[0]).map_err(|error| error.to_string())?;
    Ok(export_json(
        "Capas exportadas",
        &files,
        first.0,
        first.1,
        scale,
    ))
}

fn load_sprite(path: &str) -> Result<SpriteFile, String> {
    validate_sprite_path(path).map_err(|error| error.to_string())?;
    if !path.trim().to_ascii_lowercase().ends_with(".aseprite") {
        return Err("La ruta debe terminar en .aseprite".to_string());
    }
    SpriteFile::from_path(path).map_err(|error| error.to_string())
}

fn scale_of(scale: u32) -> Result<u32, String> {
    if (1..=MAX_SCALE).contains(&scale) {
        Ok(scale)
    } else {
        Err(format!("La escala debe estar entre 1 y {MAX_SCALE}"))
    }
}

fn optional_color(value: Option<&str>) -> Result<Option<Rgba>, String> {
    let Some(value) = value.map(str::trim).filter(|text| !text.is_empty()) else {
        return Ok(None);
    };
    let mut color = parse_color(value)?;
    if color.a == 0 {
        color.a = 255;
    }
    Ok(Some(color))
}

fn frame_number(frame: u32, total: usize) -> Result<usize, String> {
    let frame = usize::try_from(frame).unwrap_or(usize::MAX);
    if frame == 0 || frame > total {
        Err(format!(
            "El frame {frame} está fuera de rango (el sprite tiene {total} frame(s))"
        ))
    } else {
        Ok(frame)
    }
}

fn selected_frames(
    sprite: &SpriteFile,
    tag: Option<&str>,
    only: Option<u32>,
) -> Result<Vec<usize>, String> {
    if let Some(frame) = only {
        return Ok(vec![frame_number(frame, sprite.frames.len())?]);
    }
    let Some(name) = tag.map(str::trim).filter(|text| !text.is_empty()) else {
        if sprite.frames.is_empty() {
            return Err("No hay frames para exportar".to_string());
        }
        return Ok((1..=sprite.frames.len()).collect());
    };
    let tag = sprite
        .tags
        .iter()
        .find(|tag| tag.name == name)
        .ok_or_else(|| format!("No se encontró la etiqueta '{name}'"))?;
    if tag.from_frame == 0 || tag.to_frame < tag.from_frame || tag.to_frame > sprite.frames.len() {
        return Err("El rango de la etiqueta está fuera de los frames".to_string());
    }
    Ok((tag.from_frame..=tag.to_frame).collect())
}

fn render_frames(
    sprite: &SpriteFile,
    frames: &[usize],
    scale: u32,
    background: Option<Rgba>,
) -> Result<Vec<CanvasRgba>, String> {
    let mut rendered = Vec::with_capacity(frames.len());
    for frame in frames {
        rendered.push(prepare_frame(sprite, *frame, None, scale, background)?);
    }
    let width = rendered.first().map(|canvas| canvas.width).unwrap_or(0);
    let height = rendered.first().map(|canvas| canvas.height).unwrap_or(0);
    check_pixels(width, height, rendered.len())?;
    Ok(rendered)
}

fn prepare_frame(
    sprite: &SpriteFile,
    frame: usize,
    layer: Option<&str>,
    scale: u32,
    background: Option<Rgba>,
) -> Result<CanvasRgba, String> {
    let mut canvas = sprite
        .render_frame(frame, layer)
        .map_err(|error| error.to_string())?;
    if let Some(background) = background {
        flatten(&mut canvas, background);
    }
    scale_canvas(&canvas, scale)
}

fn flatten(canvas: &mut CanvasRgba, background: Rgba) {
    for pixel in &mut canvas.pixels {
        *pixel = over(background, *pixel);
    }
}

fn over(background: Rgba, foreground: Rgba) -> Rgba {
    if foreground.a == 255 {
        return foreground;
    }
    if foreground.a == 0 {
        return background;
    }
    let alpha = u32::from(foreground.a);
    let inverse = 255 - alpha;
    let mix = |fg: u8, bg: u8| ((u32::from(fg) * alpha + u32::from(bg) * inverse) / 255) as u8;
    let out_a = alpha + u32::from(background.a) * inverse / 255;
    Rgba::new(
        mix(foreground.r, background.r),
        mix(foreground.g, background.g),
        mix(foreground.b, background.b),
        out_a as u8,
    )
}

fn scale_canvas(source: &CanvasRgba, scale: u32) -> Result<CanvasRgba, String> {
    if scale == 1 {
        return Ok(source.clone());
    }
    let width = source
        .width
        .checked_mul(scale)
        .ok_or_else(|| "La escala desborda el ancho".to_string())?;
    let height = source
        .height
        .checked_mul(scale)
        .ok_or_else(|| "La escala desborda el alto".to_string())?;
    check_pixels(width, height, 1)?;
    let mut out = CanvasRgba::new_transparent(width, height);
    for y in 0..source.height {
        for x in 0..source.width {
            let color = source.get(x, y);
            for dy in 0..scale {
                for dx in 0..scale {
                    out.set(x * scale + dx, y * scale + dy, color);
                }
            }
        }
    }
    Ok(out)
}

fn check_pixels(width: u32, height: u32, frames: usize) -> Result<(), String> {
    let area = u64::from(width) * u64::from(height) * frames as u64;
    if width > MAX_SIDE || height > MAX_SIDE || area > MAX_PIXELS {
        Err(
            "La exportación supera el tamaño permitido (4096 px de lado o 8388608 píxeles)"
                .to_string(),
        )
    } else {
        Ok(())
    }
}

fn sheet_layout(layout: &str) -> Result<&'static str, String> {
    match layout.trim().to_ascii_lowercase().as_str() {
        "horizontal" => Ok("horizontal"),
        "vertical" => Ok("vertical"),
        "rows" | "filas" => Ok("rows"),
        "columns" | "columnas" => Ok("columns"),
        "packed" | "empaquetada" => Ok("packed"),
        "layers" | "capas" => Ok("layers"),
        other => Err(format!(
            "Disposición desconocida '{other}'. Usa horizontal, vertical, rows, columns, packed o layers"
        )),
    }
}

struct Cell {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

fn pack_sheet(
    frames: &[CanvasRgba],
    layout: &str,
    padding: u32,
    columns: Option<u32>,
) -> Result<(CanvasRgba, Vec<Cell>), String> {
    let count = frames.len();
    if count == 0 {
        return Err("No hay frames para exportar".to_string());
    }
    let frame_w = frames[0].width;
    let frame_h = frames[0].height;
    let (cols, rows, column_major) = match layout {
        "horizontal" => (count, 1, false),
        "vertical" => (1, count, false),
        "columns" => {
            let cols = grid_count(columns, count)?;
            (cols, count.div_ceil(cols), true)
        }
        _ => {
            let cols = grid_count(columns, count)?;
            (cols, count.div_ceil(cols), false)
        }
    };
    let width = grid_span(frame_w, cols, padding)?;
    let height = grid_span(frame_h, rows, padding)?;
    check_pixels(width, height, 1)?;
    let mut sheet = CanvasRgba::new_transparent(width, height);
    let mut cells = Vec::with_capacity(count);
    for (index, frame) in frames.iter().enumerate() {
        let (col, row) = if column_major {
            (index / rows, index % rows)
        } else {
            (index % cols, index / cols)
        };
        let x = col as u32 * (frame_w + padding);
        let y = row as u32 * (frame_h + padding);
        blit(&mut sheet, frame, x, y);
        cells.push(Cell {
            x,
            y,
            width: frame_w,
            height: frame_h,
        });
    }
    Ok((sheet, cells))
}

fn grid_count(columns: Option<u32>, frames: usize) -> Result<usize, String> {
    let count = match columns {
        Some(0) => return Err(format!("columns debe estar entre 1 y {MAX_COLUMNS}")),
        Some(value) if value > MAX_COLUMNS => {
            return Err(format!("columns debe estar entre 1 y {MAX_COLUMNS}"));
        }
        Some(value) => value as usize,
        None => frames.isqrt().max(1),
    };
    Ok(count.min(frames).max(1))
}

fn grid_span(frame: u32, cells: usize, padding: u32) -> Result<u32, String> {
    let cells = u32::try_from(cells).unwrap_or(u32::MAX);
    let gaps = cells.saturating_sub(1);
    frame
        .checked_mul(cells)
        .and_then(|size| size.checked_add(padding.saturating_mul(gaps)))
        .ok_or_else(|| "La hoja desborda el tamaño permitido".to_string())
}

fn blit(destination: &mut CanvasRgba, source: &CanvasRgba, origin_x: u32, origin_y: u32) {
    for y in 0..source.height {
        for x in 0..source.width {
            destination.set(origin_x + x, origin_y + y, source.get(x, y));
        }
    }
}

fn write_sheet_json(
    path: &Path,
    sprite: &SpriteFile,
    frames: &[usize],
    cells: &[Cell],
    width: u32,
    height: u32,
) -> Result<(), String> {
    let entries = cells
        .iter()
        .zip(frames.iter())
        .map(|(cell, frame)| {
            json!({
                "frame": frame,
                "x": cell.x,
                "y": cell.y,
                "ancho": cell.width,
                "alto": cell.height,
                "duracion_ms": sprite.frames[frame - 1].duration_ms,
            })
        })
        .collect::<Vec<_>>();
    let labels = sprite
        .tags
        .iter()
        .filter(|tag| {
            frames
                .iter()
                .any(|frame| *frame >= tag.from_frame && *frame <= tag.to_frame)
        })
        .map(|tag| json!({ "nombre": tag.name, "desde": tag.from_frame, "hasta": tag.to_frame }))
        .collect::<Vec<_>>();
    let body = json!({ "ancho": width, "alto": height, "frames": entries, "etiquetas": labels });
    write_bytes(
        path,
        serde_json::to_vec_pretty(&body)
            .map_err(|error| error.to_string())?
            .as_slice(),
    )
}

fn rgba_bytes(canvas: &CanvasRgba) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(canvas.pixels.len() * 4);
    for pixel in &canvas.pixels {
        bytes.extend_from_slice(&[pixel.r, pixel.g, pixel.b, pixel.a]);
    }
    bytes
}

fn write_png(path: &Path, canvas: &CanvasRgba) -> Result<(), String> {
    let mut bytes = Vec::new();
    PngEncoder::new(&mut bytes)
        .write_image(
            &rgba_bytes(canvas),
            canvas.width,
            canvas.height,
            ExtendedColorType::Rgba8,
        )
        .map_err(|error| format!("No se pudo codificar el PNG: {error}"))?;
    write_bytes(path, &bytes)
}

fn write_gif(path: &Path, frames: &[(&CanvasRgba, u32)]) -> Result<(), String> {
    let mut bytes = Vec::new();
    {
        let mut encoder = GifEncoder::new(&mut bytes);
        encoder
            .set_repeat(Repeat::Infinite)
            .map_err(|error| format!("No se pudo codificar el GIF: {error}"))?;
        for (canvas, duration_ms) in frames {
            let image = RgbaImage::from_raw(canvas.width, canvas.height, rgba_bytes(canvas))
                .ok_or_else(|| "No se pudo preparar el frame del GIF".to_string())?;
            let delay = Delay::from_saturating_duration(Duration::from_millis(u64::from(
                (*duration_ms).max(20),
            )));
            encoder
                .encode_frame(Frame::from_parts(image, 0, 0, delay))
                .map_err(|error| format!("No se pudo codificar el GIF: {error}"))?;
        }
    }
    write_bytes(path, &bytes)
}

fn write_bytes(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|error| format!("No se pudo crear la carpeta de salida: {error}"))?;
    }
    fs::write(path, bytes)
        .map_err(|error| format!("No se pudo escribir '{}': {error}", path.display()))
}

fn ensure_extension(path: &str, extension: &str) -> Result<PathBuf, String> {
    let path = checked_output(path)?;
    let current = path.extension().and_then(|ext| ext.to_str()).unwrap_or("");
    if current.is_empty() {
        return Ok(path.with_extension(extension));
    }
    if current.eq_ignore_ascii_case(extension) {
        Ok(path)
    } else {
        Err(format!("La salida debe terminar en .{extension}"))
    }
}

fn numbered_png(path: &str, frame: usize) -> Result<PathBuf, String> {
    let path = ensure_extension(path, "png")?;
    let parent = path.parent().unwrap_or_else(|| Path::new(""));
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("frame");
    Ok(parent.join(format!("{stem}-{frame}.png")))
}

fn output_dir(path: &str) -> Result<PathBuf, String> {
    let path = checked_output(path)?;
    if path.is_file() {
        return Err("La ruta de las capas es un archivo; indica una carpeta".to_string());
    }
    fs::create_dir_all(&path)
        .map_err(|error| format!("No se pudo crear la carpeta de salida: {error}"))?;
    Ok(path)
}

fn checked_output(path: &str) -> Result<PathBuf, String> {
    validate_sprite_path(path).map_err(|error| error.to_string())?;
    Ok(PathBuf::from(path.trim()))
}

fn reject_same_file(source: &str, output: &Path) -> Result<(), String> {
    if Path::new(source.trim()) == output {
        Err("La salida no puede ser el propio archivo .aseprite".to_string())
    } else {
        Ok(())
    }
}

fn file_stem(name: &str) -> String {
    let mut stem = String::new();
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            stem.push(ch);
        } else if !stem.ends_with('_') {
            stem.push('_');
        }
    }
    let stem = stem.trim_matches('_');
    if stem.is_empty() || is_reserved_windows_name(stem) {
        "capa".to_string()
    } else {
        stem.to_string()
    }
}

fn is_reserved_windows_name(name: &str) -> bool {
    let base = name.split('.').next().unwrap_or(name);
    matches!(
        base.to_ascii_uppercase().as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "COM1" | "COM2" | "LPT1" | "LPT2"
    )
}

fn unique_stem(stem: &str, used: &mut Vec<String>) -> String {
    let mut candidate = stem.to_string();
    let mut suffix = 2u32;
    while used
        .iter()
        .any(|item| item.eq_ignore_ascii_case(&candidate))
    {
        candidate = format!("{stem}-{suffix}");
        suffix += 1;
    }
    used.push(candidate.clone());
    candidate
}

fn export_json(message: &str, files: &[PathBuf], width: u32, height: u32, scale: u32) -> Value {
    json!({
        "mensaje": message,
        "archivos": files.iter().map(|path| path.display().to_string()).collect::<Vec<_>>(),
        "ancho": width,
        "alto": height,
        "escala": scale,
    })
}

fn inspect_import_image(path: &str) -> Result<(u32, u32), String> {
    validate_sprite_path(path).map_err(|error| error.to_string())?;
    let lower = path.trim().to_ascii_lowercase();
    if !lower.ends_with(".png") && !lower.ends_with(".gif") {
        return Err("La imagen debe ser PNG o GIF".to_string());
    }
    if !Path::new(path.trim()).is_file() {
        return Err(format!("No existe la imagen '{path}'"));
    }
    let image = image::open(path.trim())
        .map_err(|_| "No se pudo leer la imagen. Usa un PNG o un GIF válido".to_string())?;
    let (width, height) = (image.width(), image.height());
    if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
        return Err("La imagen debe medir entre 1 y 4096 píxeles de lado".to_string());
    }
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err("La imagen supera los 8388608 píxeles".to_string());
    }
    Ok((width, height))
}

fn import_script(image: &str, layer: &str, frame: u32, x: i32, y: i32) -> Result<String, String> {
    let layer = layer.trim();
    if layer.is_empty() {
        return Err("Indica el nombre de la capa".to_string());
    }
    if frame == 0 {
        return Err("El frame empieza en 1".to_string());
    }
    let absolute = std::path::absolute(image.trim())
        .map_err(|error| format!("No se pudo resolver la imagen: {error}"))?;
    let image = lua_escape(&absolute.display().to_string().replace('\\', "/"));
    let layer = lua_escape(layer);
    let frame = frame.to_string();
    let x = x.to_string();
    let y = y.to_string();
    Ok(fill(
        r#"@@FIND@@
@@NORM@@
local spr = app.activeSprite
if not spr then print("ERROR:No hay un sprite activo") return end
local idx = @@FRAME@@
if idx < 1 or idx > #spr.frames then print("ERROR:El frame está fuera de rango") return end
local ok_img, src = pcall(function() return Image{ fromFile = "@@IMAGE@@" } end)
if not ok_img or not src then print("ERROR:No se pudo leer la imagen") return end
local target = find_layer(spr, "@@LAYER@@")
if target and target.isGroup then print("ERROR:No se puede importar sobre un grupo") return end
local failed = false
app.transaction(function()
    if not target then
        target = spr:newLayer()
        target.name = "@@LAYER@@"
    end
    local cel = normalize_cel(spr, target, spr.frames[idx], true)
    if not cel then failed = true return end
    cel.image:drawImage(src, Point(@@X@@, @@Y@@))
end)
if failed then print("ERROR:No se pudo crear el cel") return end
spr:saveAs(spr.filename)
print("OK")
"#,
        &[
            ("FIND", FIND_LAYER),
            ("NORM", NORMALIZE_CEL),
            ("FRAME", frame.as_str()),
            ("IMAGE", image.as_str()),
            ("LAYER", layer.as_str()),
            ("X", x.as_str()),
            ("Y", y.as_str()),
        ],
    ))
}

fn fill(template: &str, pairs: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find("@@") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        if let Some(end) = after.find("@@") {
            let key = &after[..end];
            if let Some((_, value)) = pairs.iter().find(|(name, _)| *name == key) {
                out.push_str(value);
                rest = &after[end + 2..];
                continue;
            }
        }
        out.push_str("@@");
        rest = after;
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use aseprite_format::{ColorMode, LayerSpec, SpriteBuilder, TagDirection};

    fn sample() -> Vec<u8> {
        let mut builder = SpriteBuilder::new(2, 2, ColorMode::Rgba);
        let fondo = builder.add_layer(LayerSpec::image("Fondo"));
        let heroe = builder.add_layer(LayerSpec::image("Heroe"));
        let _oculta = builder.add_layer(LayerSpec::image("Oculta").with_visible(false));
        let first = builder.add_frame(100);
        let second = builder.add_frame(80);
        builder.add_compressed_cel(first, fondo, 0, 0, 1, 1, 255, 0, &[0, 0, 255, 255]);
        builder.add_compressed_cel(first, heroe, 1, 0, 1, 1, 255, 0, &[255, 0, 0, 255]);
        builder.add_compressed_cel(second, heroe, 0, 1, 1, 1, 255, 0, &[0, 255, 0, 255]);
        builder.add_tag("run", 1, 2, TagDirection::Forward);
        builder.build()
    }

    fn temp_sprite(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("aseprite-mcp-export-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("sprite.aseprite");
        fs::write(&path, sample()).unwrap();
        path
    }

    #[test]
    fn el_png_escalado_conserva_el_pixel_y_el_fondo() {
        let sprite = temp_sprite("png");
        let png = sprite.with_file_name("frame.png");
        let value = export_sprite_files(&ExportJob {
            filename: &sprite.to_string_lossy(),
            output: &png.to_string_lossy(),
            kind: "png",
            frame: Some(1),
            tag: None,
            scale: 2,
            background: Some("#112233"),
        })
        .unwrap();
        assert_eq!(value["ancho"], 4);
        let image = image::open(&png).unwrap().to_rgba8();
        assert_eq!(image.get_pixel(2, 0).0, [255, 0, 0, 255]);
        assert_eq!(image.get_pixel(0, 2).0, [0x11, 0x22, 0x33, 255]);
        assert!(
            export_sprite_files(&ExportJob {
                filename: &sprite.to_string_lossy(),
                output: "fuera.png",
                kind: "png",
                frame: None,
                tag: None,
                scale: 9,
                background: None,
            })
            .is_err()
        );
    }

    #[test]
    fn el_gif_la_hoja_y_las_capas_se_escriben_sin_aseprite() {
        let sprite = temp_sprite("gif");
        let gif = sprite.with_file_name("run.gif");
        export_sprite_files(&ExportJob {
            filename: &sprite.to_string_lossy(),
            output: &gif.to_string_lossy(),
            kind: "gif",
            frame: None,
            tag: Some("run"),
            scale: 1,
            background: None,
        })
        .unwrap();
        let header = fs::read(&gif).unwrap();
        assert!(header.starts_with(b"GIF89a"));

        let sheet = sprite.with_file_name("sheet.png");
        let data = sprite.with_file_name("sheet.json");
        let value = export_sheet_files(&SheetJob {
            filename: &sprite.to_string_lossy(),
            output: &sheet.to_string_lossy(),
            layout: "horizontal",
            frame: None,
            tag: Some("run"),
            scale: 1,
            padding: 1,
            columns: None,
            background: None,
            data: Some(&data.to_string_lossy()),
            include_hidden: false,
        })
        .unwrap();
        assert_eq!(value["ancho"], 5);
        assert_eq!(value["alto"], 2);
        let meta: Value = serde_json::from_slice(&fs::read(&data).unwrap()).unwrap();
        assert_eq!(meta["frames"][1]["x"], 3);

        let layers = sprite.with_file_name("capas");
        let exported = export_sheet_files(&SheetJob {
            filename: &sprite.to_string_lossy(),
            output: &layers.to_string_lossy(),
            layout: "layers",
            frame: Some(1),
            tag: None,
            scale: 1,
            padding: 0,
            columns: None,
            background: None,
            data: None,
            include_hidden: false,
        })
        .unwrap();
        let names = exported["archivos"].as_array().unwrap();
        assert_eq!(names.len(), 2);
        assert!(
            names
                .iter()
                .all(|name| !name.as_str().unwrap().contains("Oculta"))
        );
    }

    #[test]
    fn importar_valida_la_imagen_y_escapa_la_ruta() {
        assert!(inspect_import_image("../secreto.png").is_err());
        assert!(inspect_import_image("foto.jpg").is_err());
        let script = import_script("arte/hero.png", "Capa \"A\"", 2, 3, 4).unwrap();
        assert!(script.contains("fromFile"));
        assert!(script.contains("Capa \\\"A\\\""));
        assert!(script.contains("Point(3, 4)"));
        assert!(!script.contains("@@"));
        assert!(import_script("arte/hero.png", "  ", 1, 0, 0).is_err());
    }
}
