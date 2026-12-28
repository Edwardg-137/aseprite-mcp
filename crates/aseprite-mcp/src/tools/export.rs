//! Codificación de derivados en memoria y herramientas de importación y exportación.

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

use aseprite_batch::{publish_derivatives, read_sprite_for_export};
use aseprite_format::{
    BlendMode, CanvasRgba, Rgba, SpriteFile, Tag, TagDirection, blend::blend_pixel,
};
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
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{design::run, managed, palette::rgb_of};
use crate::AsepriteMcpServer;

const MAX_SCALE: u32 = 8;
const MAX_SIDE: u32 = 4_096;
const MAX_PIXELS: u64 = 8_388_608;
const MAX_PADDING: u32 = 32;
const MAX_COLUMNS: u32 = 256;

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportSpriteParams {
    /// Ruta del archivo `.aseprite`.
    pub filename: String,
    /// Ruta del PNG o del GIF de salida.
    pub output: String,
    /// `png` exporta un frame. `gif` exporta la animación. Si se omite, usa la extensión de salida o PNG.
    #[serde(default)]
    pub kind: Option<String>,
    /// Frame en base 1. En un PNG, vacío significa el frame 1. En un GIF se ignora si hay una etiqueta.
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
    /// Autoriza sustituir destinos existentes, con respaldo.
    #[serde(default)]
    pub overwrite: Option<bool>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportSheetParams {
    /// Ruta del archivo `.aseprite`.
    pub filename: String,
    /// PNG de la hoja, o carpeta existente si `layout` es `layers`.
    pub output: String,
    /// `horizontal`, `vertical`, `rows`, `columns`, `packed` o `layers`. Por defecto `horizontal`.
    #[serde(default)]
    pub layout: Option<String>,
    /// Fotograma en base 1. Vacío: todos para una hoja o el primero para capas.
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
    /// Ruta de un JSON con la posición de cada fotograma, en el mismo directorio que la hoja.
    #[serde(default)]
    pub data: Option<String>,
    /// Con `layers`, incluye también las capas ocultas.
    #[serde(default)]
    pub include_hidden: Option<bool>,
    /// Autoriza sustituir destinos existentes, con respaldo.
    #[serde(default)]
    pub overwrite: Option<bool>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema, Serialize)]
#[serde(deny_unknown_fields)]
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
    /// Autoriza sustituir las celdas ocupadas por la importación.
    #[serde(default)]
    pub overwrite: Option<bool>,
    /// Autoriza añadir fotogramas al final si la importación los necesita.
    #[serde(default)]
    pub extend_frames: Option<bool>,
}

#[tool_router(router = export_router, vis = "pub(crate)")]
impl AsepriteMcpServer {
    #[tool(
        name = "export_sprite",
        description = "Exporta PNG o GIF con escala entera y fondo opcional. Una etiqueta en PNG genera un archivo por fotograma. El GIF respeta el orden de reproducción de la etiqueta. Excluye la guía enlazada y requiere overwrite para sustituir destinos.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn export_sprite(
        &self,
        Parameters(params): Parameters<ExportSpriteParams>,
    ) -> Result<CallToolResult, McpError> {
        run(move || Ok(export_sprite_files(&params)?)).await
    }

    #[tool(
        name = "export_sheet",
        description = "Crea una hoja de sprites PNG con JSON opcional de posiciones, o un PNG por capa. Excluye la guía enlazada y requiere overwrite para sustituir destinos.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn export_sheet(
        &self,
        Parameters(params): Parameters<ExportSheetParams>,
    ) -> Result<CallToolResult, McpError> {
        run(move || Ok(export_sheet_files(&params)?)).await
    }

    #[tool(
        name = "import_layer",
        description = "Coloca un PNG o GIF en la capa y posición indicadas, preservando el modo de color y la paleta. Una capa nueva se crea si hace falta. Extender la línea de tiempo o sustituir celdas ocupadas requiere autorización explícita.",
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
        run(move || managed("import_layer", &params.filename, &params)).await
    }
}

fn export_sprite_files(params: &ExportSpriteParams) -> Result<Value, String> {
    let kind = params
        .kind
        .as_deref()
        .unwrap_or_else(|| {
            Path::new(&params.output)
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("png")
        })
        .trim()
        .to_ascii_lowercase();
    if !matches!(kind.as_str(), "png" | "gif") {
        return Err(format!("Formato desconocido '{kind}'. Usa png o gif"));
    }
    let source = Path::new(&params.filename);
    let anchor = ensure_extension(&params.output, &kind)?;
    let (sprite, _) = load_sprite(source)?;
    let tag = find_tag(&sprite, params.tag.as_deref())?;
    let scale = scale_of(params.scale)?;
    let size = scaled_dimensions(&sprite, scale);
    let (frames, repeat) = if kind == "gif" {
        match tag {
            Some(tag) => playback_order(tag, size)?,
            None => (select_frames(&sprite, params.frame, None)?, 0),
        }
    } else {
        (
            select_frames(
                &sprite,
                params.frame.or_else(|| tag.is_none().then_some(1)),
                tag,
            )?,
            0,
        )
    };
    if kind == "png" {
        check_output_count(frames.len())?;
    }
    let background = optional_color(params.background.as_deref())?;
    let canvases = render_frames(&sprite, &frames, scale, background)?;
    let outputs = if kind == "gif" {
        let durations = frames
            .iter()
            .map(|frame| sprite.frames[frame - 1].duration_ms);
        vec![(anchor.clone(), encode_gif(&canvases, durations, repeat)?)]
    } else {
        frames
            .iter()
            .zip(&canvases)
            .map(|(frame, canvas)| {
                let path = if frames.len() == 1 {
                    anchor.clone()
                } else {
                    numbered_png(&anchor, *frame)
                };
                Ok((path, encode_png(canvas)?))
            })
            .collect::<Result<Vec<_>, String>>()?
    };
    publish(
        source,
        &anchor,
        outputs,
        params.overwrite,
        (canvases[0].width, canvases[0].height),
        scale,
    )
}

fn export_sheet_files(params: &ExportSheetParams) -> Result<Value, String> {
    let source = Path::new(&params.filename);
    let (sprite, excluded) = load_sprite(source)?;
    let scale = scale_of(params.scale)?;
    let background = optional_color(params.background.as_deref())?;
    let layout = sheet_layout(params.layout.as_deref().unwrap_or("horizontal"))?;
    let padding = params.padding.unwrap_or(0);
    if layout == "layers" {
        if has_text(params.tag.as_deref()).is_some()
            || padding > 0
            || params.data.is_some()
            || params.columns.is_some()
        {
            return Err("tag, padding, columns y data solo aplican a la hoja de fotogramas".into());
        }
        return export_layers(&sprite, &excluded, params, scale, background);
    }
    if padding > MAX_PADDING {
        return Err(format!("padding debe estar entre 0 y {MAX_PADDING}"));
    }
    if params.include_hidden == Some(true) {
        return Err("include_hidden solo aplica cuando layout es layers".into());
    }
    let anchor = ensure_extension(&params.output, "png")?;
    let data = has_text(params.data.as_deref())
        .map(|path| ensure_extension(path, "json"))
        .transpose()?;
    let tag = find_tag(&sprite, params.tag.as_deref())?;
    let frames = select_frames(&sprite, params.frame, tag)?;
    let canvases = render_frames(&sprite, &frames, scale, background)?;
    let (canvas, cells) = pack_sheet(&canvases, layout, padding, params.columns)?;
    let mut outputs = vec![(anchor.clone(), encode_png(&canvas)?)];
    if let Some(data) = data {
        outputs.push((
            data,
            sheet_json(&sprite, &frames, &cells, canvas.width, canvas.height)?,
        ));
    }
    publish(
        source,
        &anchor,
        outputs,
        params.overwrite,
        (canvas.width, canvas.height),
        scale,
    )
}

fn export_layers(
    sprite: &SpriteFile,
    excluded: &[usize],
    params: &ExportSheetParams,
    scale: u32,
    background: Option<Rgba>,
) -> Result<Value, String> {
    let source = Path::new(&params.filename);
    let dir = checked_output(&params.output)?;
    if !dir.is_dir() {
        return Err("Indica una carpeta existente para exportar las capas".into());
    }
    let name = source
        .file_stem()
        .and_then(|name| name.to_str())
        .ok_or("Falta el nombre del sprite")?;
    let anchor = dir.join(format!("{name}-layers.png"));
    let frame = frame_number(params.frame.unwrap_or(1), sprite.frames.len())?;
    let excluded: HashSet<_> = excluded.iter().copied().collect();
    let mut visible = Vec::with_capacity(sprite.layers.len());
    let mut layers = Vec::new();
    for layer in &sprite.layers {
        let layer_visible =
            layer.flags.visible && layer.parent_index.is_none_or(|idx| visible[idx]);
        visible.push(layer_visible);
        if !layer.is_group()
            && !excluded.contains(&layer.index)
            && (layer_visible || params.include_hidden == Some(true))
        {
            layers.push(layer);
        }
    }
    if layers.is_empty() {
        return Err("No hay capas para exportar".into());
    }
    check_output_count(layers.len())?;
    let (width, height) = scaled_dimensions(sprite, scale);
    check_pixels(width, height, layers.len())?;
    let mut used = HashSet::new();
    let mut outputs = Vec::with_capacity(layers.len());
    for layer in layers {
        let stem = unique_stem(&file_stem(&layer.name), &mut used);
        let canvas = prepare_frame(sprite, frame, Some(&layer.full_path), scale, background)?;
        outputs.push((dir.join(format!("{stem}.png")), encode_png(&canvas)?));
    }
    publish(
        source,
        &anchor,
        outputs,
        params.overwrite,
        (width, height),
        scale,
    )
}

fn load_sprite(path: &Path) -> Result<(SpriteFile, Vec<usize>), String> {
    let (mut sprite, guide) = read_sprite_for_export(path).map_err(|error| error.to_string())?;
    let excluded = if let Some(guide) = guide {
        let index = sprite
            .find_layer(&guide)
            .map_err(|error| error.to_string())?;
        sprite.subtree_indices(index)
    } else {
        Vec::new()
    };
    for index in &excluded {
        sprite.layers[*index].flags.visible = false;
    }
    Ok((sprite, excluded))
}

fn scale_of(scale: Option<u32>) -> Result<u32, String> {
    let scale = scale.unwrap_or(1);
    if (1..=MAX_SCALE).contains(&scale) {
        Ok(scale)
    } else {
        Err(format!("La escala debe estar entre 1 y {MAX_SCALE}"))
    }
}

fn has_text(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|text| !text.is_empty())
}

fn optional_color(value: Option<&str>) -> Result<Option<Rgba>, String> {
    has_text(value).map(rgb_of).transpose()
}

fn frame_number(frame: u32, total: usize) -> Result<usize, String> {
    let frame = usize::try_from(frame).unwrap_or(usize::MAX);
    if frame == 0 || frame > total {
        Err(format!(
            "El fotograma {frame} está fuera de rango. El sprite tiene {total} fotograma(s)"
        ))
    } else {
        Ok(frame)
    }
}

fn find_tag<'a>(sprite: &'a SpriteFile, name: Option<&str>) -> Result<Option<&'a Tag>, String> {
    let Some(name) = has_text(name) else {
        return Ok(None);
    };
    let mut matches = sprite.tags.iter().filter(|tag| tag.name == name);
    let tag = matches
        .next()
        .ok_or_else(|| format!("No se encontró la etiqueta '{name}'"))?;
    if matches.next().is_some() {
        return Err(format!("La etiqueta '{name}' es ambigua"));
    }
    if tag.from_frame == 0 || tag.to_frame < tag.from_frame || tag.to_frame > sprite.frames.len() {
        return Err("El rango de la etiqueta está fuera de los fotogramas".into());
    }
    Ok(Some(tag))
}

fn select_frames(
    sprite: &SpriteFile,
    frame: Option<u32>,
    tag: Option<&Tag>,
) -> Result<Vec<usize>, String> {
    match (frame, tag) {
        (Some(_), Some(_)) => Err("Indica un fotograma o una etiqueta".into()),
        (Some(frame), None) => Ok(vec![frame_number(frame, sprite.frames.len())?]),
        (None, Some(tag)) => Ok((tag.from_frame..=tag.to_frame).collect()),
        (None, None) if sprite.frames.is_empty() => Err("No hay fotogramas para exportar".into()),
        (None, None) => Ok((1..=sprite.frames.len()).collect()),
    }
}

fn playback_order(tag: &Tag, (width, height): (u32, u32)) -> Result<(Vec<usize>, u16), String> {
    let from = tag.from_frame;
    let to = tag.to_frame;
    let mut reverse = matches!(
        tag.direction,
        TagDirection::Reverse | TagDirection::PingPongReverse
    );
    let ping_pong = matches!(
        tag.direction,
        TagDirection::PingPong | TagDirection::PingPongReverse
    );
    let count = if ping_pong && from < to {
        if tag.repeat == 0 {
            2 * (to - from)
        } else {
            1 + (to - from) * usize::from(tag.repeat)
        }
    } else {
        to - from + 1
    };
    if count > 2 * usize::from(u16::MAX) {
        return Err("El GIF supera el límite de fotogramas después de aplicar la etiqueta".into());
    }
    check_pixels(width, height, count)?;
    let mut frames: Vec<_> = (from..=to).collect();
    if reverse {
        frames.reverse();
    }
    if !ping_pong || from == to {
        return Ok((frames, tag.repeat));
    }
    if tag.repeat == 0 {
        if reverse {
            frames.extend(from + 1..to);
        } else {
            frames.extend((from + 1..to).rev());
        }
        return Ok((frames, 0));
    }
    for _ in 1..tag.repeat {
        reverse = !reverse;
        if reverse {
            frames.extend((from..to).rev());
        } else {
            frames.extend(from + 1..=to);
        }
    }
    Ok((frames, 1))
}

fn render_frames(
    sprite: &SpriteFile,
    frames: &[usize],
    scale: u32,
    background: Option<Rgba>,
) -> Result<Vec<CanvasRgba>, String> {
    let (width, height) = scaled_dimensions(sprite, scale);
    check_pixels(width, height, frames.len())?;
    frames
        .iter()
        .map(|&frame| prepare_frame(sprite, frame, None, scale, background))
        .collect()
}

fn scaled_dimensions(sprite: &SpriteFile, scale: u32) -> (u32, u32) {
    (
        u32::from(sprite.width) * scale,
        u32::from(sprite.height) * scale,
    )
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
        for pixel in &mut canvas.pixels {
            *pixel = blend_pixel(background, *pixel, 255, BlendMode::Normal);
        }
    }
    if scale == 1 {
        return Ok(canvas);
    }
    let mut out = CanvasRgba::new_transparent(canvas.width * scale, canvas.height * scale);
    for y in 0..out.height {
        for x in 0..out.width {
            out.set(x, y, canvas.get(x / scale, y / scale));
        }
    }
    Ok(out)
}

fn check_pixels(width: u32, height: u32, frames: usize) -> Result<(), String> {
    let area = u64::from(width) * u64::from(height) * frames as u64;
    if width > MAX_SIDE || height > MAX_SIDE || area > MAX_PIXELS {
        Err("La exportación supera 4096 píxeles de lado o 8388608 píxeles totales".into())
    } else {
        Ok(())
    }
}

fn check_output_count(count: usize) -> Result<(), String> {
    if count > 512 {
        Err("La exportación supera el límite de 512 archivos por llamada".into())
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
        // shortcut: packed conserva una rejilla de celdas completas, revisar si se añade recorte.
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

fn sheet_json(
    sprite: &SpriteFile,
    frames: &[usize],
    cells: &[Cell],
    width: u32,
    height: u32,
) -> Result<Vec<u8>, String> {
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
        .filter(|tag| tag.from_frame.max(frames[0]) <= tag.to_frame.min(frames[frames.len() - 1]))
        .map(|tag| json!({ "nombre": tag.name, "desde": tag.from_frame, "hasta": tag.to_frame }))
        .collect::<Vec<_>>();
    let body = json!({ "ancho": width, "alto": height, "frames": entries, "etiquetas": labels });
    serde_json::to_vec_pretty(&body).map_err(|error| error.to_string())
}

fn rgba_bytes(canvas: &CanvasRgba) -> Vec<u8> {
    canvas
        .pixels
        .iter()
        .flat_map(|pixel| pixel.to_array())
        .collect()
}

fn encode_png(canvas: &CanvasRgba) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    PngEncoder::new(&mut bytes)
        .write_image(
            &rgba_bytes(canvas),
            canvas.width,
            canvas.height,
            ExtendedColorType::Rgba8,
        )
        .map_err(|error| format!("No se pudo codificar el PNG: {error}"))?;
    Ok(bytes)
}

fn encode_gif(
    canvases: &[CanvasRgba],
    durations: impl Iterator<Item = u32>,
    repeat: u16,
) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    {
        let mut encoder = GifEncoder::new(&mut bytes);
        encoder
            .set_repeat(if repeat == 0 {
                Repeat::Infinite
            } else {
                Repeat::Finite(repeat - 1)
            })
            .map_err(|error| format!("No se pudo codificar el GIF: {error}"))?;
        for (canvas, duration_ms) in canvases.iter().zip(durations) {
            let image = RgbaImage::from_raw(canvas.width, canvas.height, rgba_bytes(canvas))
                .ok_or("No se pudo preparar el fotograma del GIF")?;
            let delay = Delay::from_numer_denom_ms(((duration_ms + 5) / 10).max(1) * 10, 1);
            encoder
                .encode_frame(Frame::from_parts(image, 0, 0, delay))
                .map_err(|error| format!("No se pudo codificar el GIF: {error}"))?;
        }
    }
    Ok(bytes)
}

pub(super) fn ensure_extension(path: &str, extension: &str) -> Result<PathBuf, String> {
    let path = checked_output(path)?;
    if path.file_name().is_none() {
        return Err("Falta el nombre del archivo de salida".into());
    }
    match path.extension() {
        Some(current) if current.eq_ignore_ascii_case(extension) => Ok(path),
        None => Ok(path.with_extension(extension)),
        _ => Err(format!("La salida debe terminar en .{extension}")),
    }
}

fn checked_output(path: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(path);
    if path.as_os_str().is_empty() || path.components().any(|part| part == Component::ParentDir) {
        return Err("Indica una ruta de salida sin segmentos '..'".into());
    }
    Ok(path)
}

fn numbered_png(path: &Path, frame: usize) -> PathBuf {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    path.with_file_name(format!("{stem}-{frame}.png"))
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
    let upper = stem.to_ascii_uppercase();
    let reserved = matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (upper.len() == 4
            && (upper.starts_with("COM") || upper.starts_with("LPT"))
            && matches!(upper.as_bytes()[3], b'1'..=b'9'));
    if stem.is_empty() || reserved {
        "capa".to_owned()
    } else {
        stem.to_owned()
    }
}

fn unique_stem(stem: &str, used: &mut HashSet<String>) -> String {
    let mut candidate = stem.to_owned();
    let mut suffix = 2;
    while !used.insert(candidate.to_ascii_lowercase()) {
        candidate = format!("{stem}-{suffix}");
        suffix += 1;
    }
    candidate
}

fn publish(
    source: &Path,
    anchor: &Path,
    outputs: Vec<(PathBuf, Vec<u8>)>,
    overwrite: Option<bool>,
    (width, height): (u32, u32),
    scale: u32,
) -> Result<Value, String> {
    let paths: Vec<_> = outputs
        .iter()
        .map(|(path, _)| path.display().to_string())
        .collect();
    let mut result = publish_derivatives(source, anchor, outputs, overwrite == Some(true))
        .map_err(|error| error.to_string())?;
    result["archivos"] = json!(paths);
    result["ancho"] = json!(width);
    result["alto"] = json!(height);
    result["escala"] = json!(scale);
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pingpong_cuenta_tramos_y_conserva_los_extremos() {
        let mut tag = Tag {
            name: "ida".into(),
            from_frame: 2,
            to_frame: 4,
            direction: TagDirection::PingPongReverse,
            repeat: 3,
            color: [0; 3],
            user_data: Default::default(),
        };
        let size = (1, 1);
        assert_eq!(
            playback_order(&tag, size).unwrap(),
            (vec![4, 3, 2, 3, 4, 3, 2], 1)
        );
        tag.repeat = 0;
        assert_eq!(playback_order(&tag, size).unwrap(), (vec![4, 3, 2, 3], 0));
        tag.direction = TagDirection::PingPong;
        tag.repeat = 2;
        assert_eq!(
            playback_order(&tag, size).unwrap(),
            (vec![2, 3, 4, 3, 2], 1)
        );
        tag.repeat = u16::MAX;
        tag.to_frame = 6;
        assert!(playback_order(&tag, size).is_err());
    }
}
