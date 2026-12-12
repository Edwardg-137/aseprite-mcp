//! Inspección de una referencia visual: hoja de contacto y datos técnicos.
//!
//! `.aseprite` y `.ase` se leen con el parser nativo. `.png` y `.gif` con el
//! decodificador de imagen. El vídeo delega en `ffmpeg` si está instalado.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};

use aseprite_format::{
    CanvasRgba, ColorMode, ContactSheetOptions, ContactSheetOutput, SpriteFile, fit_frame_size,
    render_frames_contact_sheet,
};
use image::{AnimationDecoder, ImageDecoder};

use crate::error::{KnowledgeError, Result, io_error};
use crate::model::MediaKind;
use crate::path::{is_absolute_text, keeps_parent_dir, read_sorted, resolve_inside};
use crate::store::KnowledgeStore;
use crate::video::{self, VideoSample};

const PIXEL_ART_MAX: u32 = 320;
const MAX_REF_FRAMES: i64 = 16;
const MAX_COLORS: usize = 24;
const MAX_VIDEO_COLORS: usize = 16;

const ASEPRITE_EXT: &[&str] = &["aseprite", "ase"];
const IMAGE_EXT: &[&str] = &["png", "gif"];
const VIDEO_EXT: &[&str] = &["mp4", "webm", "mov", "avi", "mkv", "m4v"];

/// Parámetros de `view_reference`. Los rangos se comprueban aquí.
#[derive(Debug, Clone)]
pub struct ReferenceQuery {
    /// Ruta directa o relativa al proyecto / knowledge.
    pub reference_path: String,
    /// Proyecto que ayuda a resolver una ruta relativa. Vacío: no se usa.
    pub project: String,
    /// Máximo de frames en la hoja, de 1 a 16.
    pub max_frames: i64,
    /// Segundo inicial. Solo afecta al vídeo.
    pub start_sec: f64,
    /// Segundo final. `0` significa hasta el final del vídeo.
    pub end_sec: f64,
    /// Zoom entero. `0` elige la escala para que la hoja quepa.
    pub scale: i64,
}

/// Etiqueta de animación de un `.aseprite`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReferenceTag {
    pub name: String,
    pub from_frame: usize,
    pub to_frame: usize,
    pub direction: String,
}

/// Capa visible en el informe de un `.aseprite`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReferenceLayer {
    pub path: String,
    pub visible: bool,
    pub group: bool,
}

/// Caja de los píxeles opacos de un frame mostrado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReferenceBound {
    pub frame: usize,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// Hoja de contacto y metadatos de una referencia.
#[derive(Debug, Clone)]
pub struct ReferenceView {
    pub kind: MediaKind,
    pub format: String,
    pub name: String,
    pub path: PathBuf,
    pub width: u32,
    pub height: u32,
    pub mode: Option<String>,
    pub frame_count: usize,
    pub shown: usize,
    pub scale: f64,
    pub durations_ms: Vec<u32>,
    pub tags: Vec<ReferenceTag>,
    pub layers: Vec<ReferenceLayer>,
    pub color_count: usize,
    pub colors: Vec<String>,
    pub bounds: Vec<ReferenceBound>,
    pub sheet_width: u32,
    pub sheet_height: u32,
    pub png: Vec<u8>,
    pub duration_s: Option<f64>,
    pub fps: Option<f64>,
    pub start_s: Option<f64>,
    pub end_s: Option<f64>,
    pub marks_s: Vec<f64>,
}

impl KnowledgeStore {
    /// Localiza la referencia y arma la hoja de contacto.
    pub fn view_reference(&self, query: &ReferenceQuery) -> Result<ReferenceView> {
        validate(query)?;
        let path = self.resolve_reference(&query.reference_path, &query.project)?;
        let extension = extension_of(&path).unwrap_or_default();
        let max_frames = query.max_frames as usize;
        let scale = query.scale as u32;
        if ASEPRITE_EXT.contains(&extension.as_str()) {
            inspect_aseprite(&path, max_frames, scale)
        } else if IMAGE_EXT.contains(&extension.as_str()) {
            inspect_image(&path, &extension, max_frames, scale)
        } else if VIDEO_EXT.contains(&extension.as_str()) {
            inspect_video(&path, max_frames, query.start_sec, query.end_sec, scale)
        } else {
            Err(KnowledgeError::message(format!(
                "La extensión '.{extension}' no se puede inspeccionar. Sirven .aseprite, .ase, .png, .gif, .mp4, .webm, .mov, .avi, .mkv y .m4v."
            )))
        }
    }

    fn resolve_reference(&self, reference_path: &str, project: &str) -> Result<PathBuf> {
        let cleaned = reference_path.trim();
        if cleaned.is_empty() {
            return Err(KnowledgeError::message("La ruta no puede estar vacía"));
        }
        if cleaned.contains('\0') {
            return Err(KnowledgeError::message("La ruta contiene un byte nulo"));
        }
        if keeps_parent_dir(cleaned) {
            return Err(KnowledgeError::message(format!(
                "La ruta '{cleaned}' no puede contener '..'"
            )));
        }
        self.ensure_initialized()?;

        let mut candidates = Vec::new();
        let direct = PathBuf::from(cleaned);
        if direct.is_file() {
            candidates.push(direct);
        }

        let project = project.trim();
        if !project.is_empty() {
            let proj_dir = resolve_inside(&self.projects_dir(), project)?;
            push_joined(&mut candidates, &proj_dir, cleaned);
            push_joined(&mut candidates, &proj_dir.join("refs"), cleaned);
            if proj_dir.is_dir()
                && let Some(base) = Path::new(cleaned).file_name()
            {
                let base = base.to_string_lossy();
                if !base.is_empty() {
                    let mut found = Vec::new();
                    walk_basename(&proj_dir, &base, &mut found)?;
                    found.sort();
                    candidates.extend(found);
                }
            }
        }

        let norm = cleaned.replace('\\', "/");
        if !is_absolute_text(&norm) {
            push_joined(&mut candidates, self.root(), cleaned);
            push_joined(&mut candidates, &self.skills_dir(), cleaned);
            push_joined(&mut candidates, &self.skills_dir().join("refs"), cleaned);
        }

        candidates
            .into_iter()
            .find(|path| path.is_file())
            .ok_or_else(|| {
                KnowledgeError::message(format!("No se encontró la referencia '{cleaned}'"))
            })
    }
}

fn validate(query: &ReferenceQuery) -> Result<()> {
    if !(1..=MAX_REF_FRAMES).contains(&query.max_frames) {
        return Err(KnowledgeError::message(
            "max_frames debe estar entre 1 y 16".to_string(),
        ));
    }
    if !(0..=64).contains(&query.scale) {
        return Err(KnowledgeError::message(
            "scale debe estar entre 0 y 64".to_string(),
        ));
    }
    if !query.start_sec.is_finite()
        || query.start_sec < 0.0
        || !query.end_sec.is_finite()
        || query.end_sec < 0.0
    {
        return Err(KnowledgeError::message(
            "start_sec y end_sec deben ser números mayores o iguales que 0".to_string(),
        ));
    }
    Ok(())
}

fn push_joined(out: &mut Vec<PathBuf>, base: &Path, rel: &str) {
    let norm = rel.replace('\\', "/");
    if is_absolute_text(&norm) {
        return;
    }
    let Ok(cleaned) = lexical_relative(&norm) else {
        return;
    };
    if let Ok(path) = resolve_inside(base, &cleaned) {
        out.push(path);
    }
}

fn lexical_relative(norm: &str) -> std::result::Result<String, ()> {
    let mut stack = Vec::new();
    for part in norm.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            if stack.is_empty() {
                return Err(());
            }
            stack.pop();
        } else {
            stack.push(part);
        }
    }
    if stack.is_empty() {
        Err(())
    } else {
        Ok(stack.join("/"))
    }
}

fn walk_basename(dir: &Path, target: &str, out: &mut Vec<PathBuf>) -> Result<()> {
    let mut queue = VecDeque::from([dir.to_path_buf()]);
    while let Some(current) = queue.pop_front() {
        if !current.is_dir() {
            continue;
        }
        for entry in read_sorted(&current)? {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with('.') {
                continue;
            }
            let file_type = entry
                .file_type()
                .map_err(|source| io_error("leer", &current, source))?;
            if file_type.is_symlink() {
                continue;
            }
            let path = entry.path();
            if file_type.is_dir() {
                queue.push_back(path);
            } else if file_type.is_file() && name.eq_ignore_ascii_case(target) {
                out.push(path);
            }
        }
    }
    Ok(())
}

fn inspect_aseprite(path: &Path, max_frames: usize, scale: u32) -> Result<ReferenceView> {
    let sprite =
        SpriteFile::from_path(path).map_err(|error| KnowledgeError::message(error.to_string()))?;
    if sprite.frames.is_empty() {
        return Err(KnowledgeError::message(format!(
            "El sprite '{}' no tiene frames",
            path.display()
        )));
    }
    let picked = even_indices(sprite.frames.len(), max_frames);
    let mut samples = Vec::with_capacity(picked.len());
    for index in picked {
        let frame_no = index + 1;
        let canvas = sprite
            .render_frame(frame_no, None)
            .map_err(|error| KnowledgeError::message(error.to_string()))?;
        let duration = sprite.frames[index].duration_ms;
        samples.push((frame_no, duration, canvas));
    }
    let (color_count, colors) = dominant(&samples, MAX_COLORS);
    let bounds = bounds_of(&samples);
    let durations: Vec<u32> = sprite
        .frames
        .iter()
        .map(|frame| frame.duration_ms)
        .collect();
    let tags = sprite
        .tags
        .iter()
        .map(|tag| ReferenceTag {
            name: tag.name.clone(),
            from_frame: tag.from_frame,
            to_frame: tag.to_frame,
            direction: tag.direction.as_str().to_string(),
        })
        .collect();
    let layers = sprite
        .layers
        .iter()
        .map(|layer| ReferenceLayer {
            path: layer.full_path.clone(),
            visible: layer.flags.visible,
            group: layer.is_group(),
        })
        .collect();
    let frame_count = sprite.frames.len();
    let (sheet, used_scale) = present_sheet(samples, scale, None, frame_count)?;
    let mut view = pack(
        MediaKind::Aseprite,
        path,
        sprite.width as u32,
        sprite.height as u32,
        frame_count,
        used_scale,
        sheet,
    );
    view.mode = Some(modo(sprite.color_mode).to_string());
    view.durations_ms = durations;
    view.tags = tags;
    view.layers = layers;
    view.color_count = color_count;
    view.colors = colors;
    view.bounds = bounds;
    Ok(view)
}

fn inspect_image(
    path: &Path,
    extension: &str,
    max_frames: usize,
    scale: u32,
) -> Result<ReferenceView> {
    let decoded = if extension == "gif" {
        read_gif(path)?
    } else {
        let canvas = read_png(path)?;
        DecodedImage {
            width: canvas.width,
            height: canvas.height,
            frames: vec![TimedFrame {
                duration_ms: 0,
                canvas,
            }],
        }
    };
    if decoded.frames.is_empty() {
        return Err(KnowledgeError::message(format!(
            "No se pudieron leer frames de '{}'",
            path.display()
        )));
    }
    let picked = even_indices(decoded.frames.len(), max_frames);
    let samples = picked
        .into_iter()
        .map(|index| {
            let frame = &decoded.frames[index];
            (index + 1, frame.duration_ms, frame.canvas.clone())
        })
        .collect::<Vec<_>>();
    let pixel = decoded.width.max(decoded.height) <= PIXEL_ART_MAX;
    let (color_count, colors) = dominant(&samples, MAX_COLORS);
    let bounds = if pixel {
        bounds_of(&samples)
    } else {
        Vec::new()
    };
    let durations: Vec<u32> = decoded
        .frames
        .iter()
        .map(|frame| frame.duration_ms)
        .filter(|ms| *ms > 0)
        .collect();
    let frame_count = decoded.frames.len();
    let (sheet, used_scale) = present_sheet(samples, scale, None, frame_count)?;
    let mut view = pack(
        MediaKind::Image,
        path,
        decoded.width,
        decoded.height,
        frame_count,
        used_scale,
        sheet,
    );
    view.durations_ms = durations;
    view.color_count = color_count;
    view.colors = colors;
    view.bounds = bounds;
    Ok(view)
}

fn inspect_video(
    path: &Path,
    max_frames: usize,
    start_sec: f64,
    end_sec: f64,
    scale: u32,
) -> Result<ReferenceView> {
    let sample = video::sample_video(path, max_frames, start_sec, end_sec)?;
    finish_video(path, sample, scale)
}

fn finish_video(path: &Path, sample: VideoSample, scale: u32) -> Result<ReferenceView> {
    if sample.frames.is_empty() {
        return Err(KnowledgeError::message(format!(
            "No se pudieron extraer fotogramas de '{}'",
            path.display()
        )));
    }
    let labels = sample
        .frames
        .iter()
        .enumerate()
        .map(|(index, (stamp, _))| format!("f{} · {stamp:.2}s", index + 1))
        .collect::<Vec<_>>();
    let samples = sample
        .frames
        .iter()
        .enumerate()
        .map(|(index, (_, canvas))| (index + 1, 0, canvas.clone()))
        .collect::<Vec<_>>();
    let (color_count, colors) = dominant(&samples, MAX_VIDEO_COLORS);
    let frame_count = samples.len();
    let (sheet, used_scale) = present_sheet(samples, scale, Some(labels), frame_count)?;
    let mut view = pack(
        MediaKind::Video,
        path,
        sample.width,
        sample.height,
        frame_count,
        used_scale,
        sheet,
    );
    view.color_count = color_count;
    view.colors = colors;
    view.duration_s = Some(sample.duration_s);
    view.fps = (sample.fps > 0.0).then_some(sample.fps);
    view.start_s = Some(sample.start_s);
    view.end_s = Some(sample.end_s);
    view.marks_s = sample.frames.iter().map(|(stamp, _)| *stamp).collect();
    Ok(view)
}

fn present_sheet(
    samples: Vec<(usize, u32, CanvasRgba)>,
    explicit_scale: u32,
    labels: Option<Vec<String>>,
    file_frames: usize,
) -> Result<(ContactSheetOutput, f64)> {
    if samples.is_empty() {
        return Err(KnowledgeError::message(
            "No hay frames para la hoja de contacto".to_string(),
        ));
    }
    let fw = samples[0].2.width.max(1);
    let fh = samples[0].2.height.max(1);
    let pixel = fw.max(fh) <= PIXEL_ART_MAX;
    let (samples, sheet_scale, rulers, reported) = if explicit_scale > 0 {
        (samples, explicit_scale, pixel, Some(explicit_scale as f64))
    } else {
        let (dw, dh) = fit_frame_size(fw, fh, samples.len(), pixel);
        if dw != fw || dh != fh {
            let shrunk = samples
                .into_iter()
                .map(|(frame, duration, canvas)| (frame, duration, reducir(&canvas, dw, dh)))
                .collect();
            (shrunk, 1, false, Some(round_scale(dw as f64 / fw as f64)))
        } else {
            (samples, 0, pixel, None)
        }
    };
    let labels = labels.or_else(|| static_labels(&samples));
    let sheet = render_frames_contact_sheet(
        &samples,
        file_frames,
        &ContactSheetOptions {
            scale: sheet_scale,
            grid: rulers,
            rulers,
            labels,
            ..Default::default()
        },
    )
    .map_err(|error| KnowledgeError::message(error.to_string()))?;
    let scale = reported.unwrap_or(sheet.scale as f64);
    Ok((sheet, scale))
}

fn static_labels(samples: &[(usize, u32, CanvasRgba)]) -> Option<Vec<String>> {
    if samples.iter().all(|(_, duration, _)| *duration == 0) {
        Some(
            samples
                .iter()
                .map(|(frame, _, _)| format!("frame {frame}"))
                .collect(),
        )
    } else {
        None
    }
}

fn reducir(src: &CanvasRgba, dw: u32, dh: u32) -> CanvasRgba {
    if src.width == dw && src.height == dh {
        return src.clone();
    }
    let dw = dw.max(1);
    let dh = dh.max(1);
    let mut out = CanvasRgba::new_transparent(dw, dh);
    for y in 0..dh {
        let y0 = (y as u64 * src.height as u64) / dh as u64;
        let y1 = (((y as u64 + 1) * src.height as u64) / dh as u64).max(y0 + 1);
        for x in 0..dw {
            let x0 = (x as u64 * src.width as u64) / dw as u64;
            let x1 = (((x as u64 + 1) * src.width as u64) / dw as u64).max(x0 + 1);
            let mut red = 0u64;
            let mut green = 0u64;
            let mut blue = 0u64;
            let mut alpha = 0u64;
            let mut count = 0u64;
            for sy in y0..y1.min(src.height as u64) {
                for sx in x0..x1.min(src.width as u64) {
                    let pixel = src.get(sx as u32, sy as u32);
                    red += pixel.r as u64;
                    green += pixel.g as u64;
                    blue += pixel.b as u64;
                    alpha += pixel.a as u64;
                    count += 1;
                }
            }
            if let (Some(red), Some(green), Some(blue), Some(alpha)) = (
                red.checked_div(count),
                green.checked_div(count),
                blue.checked_div(count),
                alpha.checked_div(count),
            ) {
                out.set(
                    x,
                    y,
                    aseprite_format::Rgba::new(red as u8, green as u8, blue as u8, alpha as u8),
                );
            }
        }
    }
    out
}

fn dominant(samples: &[(usize, u32, CanvasRgba)], limit: usize) -> (usize, Vec<String>) {
    let mut counts: HashMap<(u8, u8, u8), usize> = HashMap::new();
    for (_, _, frame) in samples {
        let step = if frame.width.max(frame.height) > 256 {
            (frame.width.max(frame.height) / 128).max(1)
        } else {
            1
        };
        let mut y = 0;
        while y < frame.height {
            let mut x = 0;
            while x < frame.width {
                let pixel = frame.get(x, y);
                if pixel.a > 0 {
                    *counts.entry((pixel.r, pixel.g, pixel.b)).or_insert(0) += 1;
                }
                x += step;
            }
            y += step;
        }
    }
    let total = counts.len();
    let mut ranked: Vec<_> = counts.into_iter().collect();
    ranked.sort_by(|left, right| right.1.cmp(&left.1).then(left.0.cmp(&right.0)));
    let colors = ranked
        .into_iter()
        .take(limit)
        .map(|((red, green, blue), _)| format!("#{red:02X}{green:02X}{blue:02X}"))
        .collect();
    (total, colors)
}

fn bounds_of(samples: &[(usize, u32, CanvasRgba)]) -> Vec<ReferenceBound> {
    samples
        .iter()
        .filter_map(|(frame, _, canvas)| {
            canvas.shrink_bounds().map(|rect| ReferenceBound {
                frame: *frame,
                x: rect.x,
                y: rect.y,
                width: rect.width,
                height: rect.height,
            })
        })
        .collect()
}

fn even_indices(total: usize, max_frames: usize) -> Vec<usize> {
    if total == 0 {
        return Vec::new();
    }
    if total <= max_frames {
        return (0..total).collect();
    }
    if max_frames <= 1 {
        return vec![0];
    }
    (0..max_frames)
        .map(|index| {
            let value = (index as f64) * (total - 1) as f64 / (max_frames - 1) as f64;
            value.round() as usize
        })
        .collect()
}

fn read_png(path: &Path) -> Result<CanvasRgba> {
    let image = open_rgba(path)?;
    Ok(rgba_to_canvas(&image))
}

struct TimedFrame {
    duration_ms: u32,
    canvas: CanvasRgba,
}

struct DecodedImage {
    width: u32,
    height: u32,
    frames: Vec<TimedFrame>,
}

fn read_gif(path: &Path) -> Result<DecodedImage> {
    let file = std::fs::File::open(path).map_err(|source| io_error("abrir", path, source))?;
    let decoder =
        image::codecs::gif::GifDecoder::new(std::io::BufReader::new(file)).map_err(|error| {
            KnowledgeError::message(format!("No se pudo abrir '{}': {error}", path.display()))
        })?;
    let (width, height) = decoder.dimensions();
    let frames = decoder.into_frames().collect_frames().map_err(|error| {
        KnowledgeError::message(format!("No se pudo abrir '{}': {error}", path.display()))
    })?;
    let mut decoded = Vec::with_capacity(frames.len());
    for frame in frames {
        let left = frame.left();
        let top = frame.top();
        let (numer, denom) = frame.delay().numer_denom_ms();
        let canvas = normalizar(rgba_to_canvas(frame.buffer()), width, height, left, top);
        decoded.push(TimedFrame {
            duration_ms: numer.checked_div(denom).unwrap_or(0),
            canvas,
        });
    }
    Ok(DecodedImage {
        width,
        height,
        frames: decoded,
    })
}

fn open_rgba(path: &Path) -> Result<image::RgbaImage> {
    image::ImageReader::open(path)
        .map_err(|error| {
            KnowledgeError::message(format!("No se pudo abrir '{}': {error}", path.display()))
        })?
        .with_guessed_format()
        .map_err(|error| {
            KnowledgeError::message(format!("No se pudo abrir '{}': {error}", path.display()))
        })?
        .decode()
        .map_err(|error| {
            KnowledgeError::message(format!("No se pudo abrir '{}': {error}", path.display()))
        })
        .map(|image| image.into_rgba8())
}

pub(crate) fn rgba_to_canvas(image: &image::RgbaImage) -> CanvasRgba {
    let mut canvas = CanvasRgba::new_transparent(image.width(), image.height());
    for (x, y, pixel) in image.enumerate_pixels() {
        canvas.set(
            x,
            y,
            aseprite_format::Rgba::new(pixel[0], pixel[1], pixel[2], pixel[3]),
        );
    }
    canvas
}

fn normalizar(canvas: CanvasRgba, width: u32, height: u32, left: u32, top: u32) -> CanvasRgba {
    if canvas.width == width && canvas.height == height && left == 0 && top == 0 {
        return canvas;
    }
    let mut full = CanvasRgba::new_transparent(width, height);
    for y in 0..canvas.height {
        for x in 0..canvas.width {
            let dx = left.saturating_add(x);
            let dy = top.saturating_add(y);
            if dx < width && dy < height {
                full.set(dx, dy, canvas.get(x, y));
            }
        }
    }
    full
}

fn pack(
    kind: MediaKind,
    path: &Path,
    width: u32,
    height: u32,
    frame_count: usize,
    scale: f64,
    sheet: ContactSheetOutput,
) -> ReferenceView {
    ReferenceView {
        kind,
        format: extension_of(path).unwrap_or_default(),
        name: path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default(),
        path: path.to_path_buf(),
        width,
        height,
        mode: None,
        frame_count,
        shown: sheet.shown_frames.len(),
        scale,
        durations_ms: Vec::new(),
        tags: Vec::new(),
        layers: Vec::new(),
        color_count: 0,
        colors: Vec::new(),
        bounds: Vec::new(),
        sheet_width: sheet.sheet_width,
        sheet_height: sheet.sheet_height,
        png: sheet.png_bytes,
        duration_s: None,
        fps: None,
        start_s: None,
        end_s: None,
        marks_s: Vec::new(),
    }
}

fn modo(mode: ColorMode) -> &'static str {
    match mode {
        ColorMode::Rgba => "rgba",
        ColorMode::Grayscale => "gris",
        ColorMode::Indexed => "indexado",
    }
}

fn extension_of(path: &Path) -> Option<String> {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_ascii_lowercase)
}

fn round_scale(scale: f64) -> f64 {
    (scale * 10_000.0).round() / 10_000.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use aseprite_format::{LayerSpec, SpriteBuilder, TagDirection};
    use std::time::{SystemTime, UNIX_EPOCH};

    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "aseprite-mcp-ref-test-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .expect("reloj")
                    .as_nanos()
            ));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn query(path: &str, project: &str) -> ReferenceQuery {
        ReferenceQuery {
            reference_path: path.to_string(),
            project: project.to_string(),
            max_frames: 12,
            start_sec: 0.0,
            end_sec: 0.0,
            scale: 0,
        }
    }

    #[test]
    fn png_gif_y_aseprite_devuelven_hoja_y_datos() {
        let scratch = Scratch::new();
        let store = KnowledgeStore::new(&scratch.0).unwrap();
        let png = scratch.0.join("pose.PNG");
        image::RgbaImage::from_pixel(4, 4, image::Rgba([0, 255, 0, 255]))
            .save(&png)
            .unwrap();
        let view = store
            .view_reference(&query(png.to_str().unwrap(), ""))
            .unwrap();
        assert_eq!(view.kind, MediaKind::Image);
        assert_eq!(view.format, "png");
        assert_eq!(view.width, 4);
        assert_eq!(view.frame_count, 1);
        assert!(view.scale >= 1.0);
        assert!(view.colors.iter().any(|color| color == "#00FF00"));
        assert!(view.png.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert_eq!(view.bounds[0].width, 4);

        let gif = scratch.0.join("loop.gif");
        write_gif(&gif);
        let view = store
            .view_reference(&query(gif.to_str().unwrap(), ""))
            .unwrap();
        assert_eq!(view.frame_count, 2);
        assert_eq!(view.durations_ms.len(), 2);
        assert!(view.durations_ms.iter().all(|ms| *ms > 0));

        let ase = scratch.0.join("actor.aseprite");
        std::fs::write(&ase, sprite_rojo()).unwrap();
        let view = store
            .view_reference(&query(ase.to_str().unwrap(), ""))
            .unwrap();
        assert_eq!(view.kind, MediaKind::Aseprite);
        assert_eq!(view.mode.as_deref(), Some("rgba"));
        assert_eq!(view.frame_count, 2);
        assert_eq!(view.durations_ms, vec![100, 140]);
        assert_eq!(view.tags[0].name, "idle");
        assert_eq!(view.tags[0].direction, "forward");
        assert!(view.layers.iter().any(|layer| layer.path == "Cuerpo"));
        assert!(view.sheet_width <= 1568 && view.sheet_height <= 1568);

        let wide = scratch.0.join("wide.png");
        image::RgbaImage::from_pixel(1800, 20, image::Rgba([10, 20, 30, 255]))
            .save(&wide)
            .unwrap();
        let view = store
            .view_reference(&query(wide.to_str().unwrap(), ""))
            .unwrap();
        assert!(view.scale < 1.0, "{}", view.scale);
        assert!(view.sheet_width <= 1568 && view.sheet_height <= 1568);
        assert!(view.bounds.is_empty());
    }

    #[test]
    fn la_ruta_del_proyecto_el_padre_y_los_rangos() {
        let scratch = Scratch::new();
        let store = KnowledgeStore::new(&scratch.0).unwrap();
        let refs = scratch
            .0
            .join("projects")
            .join("Juego")
            .join("hero")
            .join("refs");
        std::fs::create_dir_all(&refs).unwrap();
        let pose = refs.join("pose.png");
        image::RgbaImage::from_pixel(2, 2, image::Rgba([255, 0, 0, 255]))
            .save(&pose)
            .unwrap();
        let view = store.view_reference(&query("pose.png", "Juego")).unwrap();
        assert_eq!(view.name, "pose.png");
        assert!(view.path.ends_with(pose.file_name().unwrap()));

        let missing = store.view_reference(&query("no-esta.png", "")).unwrap_err();
        assert!(missing.to_string().contains("No se encontró"));
        let parent = store
            .view_reference(&query(r"..\fuera.png", ""))
            .unwrap_err();
        assert!(parent.to_string().contains(".."));
        let empty = store.view_reference(&query("  ", "")).unwrap_err();
        assert!(empty.to_string().contains("vacía"));
        let mut bad = query("pose.png", "Juego");
        bad.max_frames = -1;
        assert!(
            store
                .view_reference(&bad)
                .unwrap_err()
                .to_string()
                .contains("max_frames")
        );
        bad.max_frames = 12;
        bad.scale = 65;
        assert!(
            store
                .view_reference(&bad)
                .unwrap_err()
                .to_string()
                .contains("scale")
        );
        bad.scale = 0;
        bad.start_sec = -0.1;
        assert!(
            store
                .view_reference(&bad)
                .unwrap_err()
                .to_string()
                .contains("start_sec")
        );

        let jpg = scratch.0.join("foto.jpg");
        std::fs::write(&jpg, b"no").unwrap();
        let err = store
            .view_reference(&query(jpg.to_str().unwrap(), ""))
            .unwrap_err();
        assert!(err.to_string().contains(".png"));
    }

    #[test]
    fn el_video_usa_ffmpeg_si_esta() {
        let Some(exe) = crate::video::resolve_ffmpeg_from_env() else {
            let scratch = Scratch::new();
            let store = KnowledgeStore::new(&scratch.0).unwrap();
            let fake = scratch.0.join("clip.mp4");
            std::fs::write(&fake, b"no-es-video").unwrap();
            let err = store
                .view_reference(&query(fake.to_str().unwrap(), ""))
                .unwrap_err();
            assert!(err.to_string().contains("ffmpeg"), "{err}");
            return;
        };
        let scratch = Scratch::new();
        let store = KnowledgeStore::new(&scratch.0).unwrap();
        let still = scratch.0.join("rojo.png");
        image::RgbaImage::from_pixel(16, 16, image::Rgba([255, 0, 0, 255]))
            .save(&still)
            .unwrap();
        let clip = scratch.0.join("clip.mp4");
        let status = std::process::Command::new(&exe)
            .args([
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-loop",
                "1",
                "-framerate",
                "10",
                "-t",
                "0.4",
                "-i",
            ])
            .arg(&still)
            .args(["-pix_fmt", "yuv420p"])
            .arg(&clip)
            .stdin(std::process::Stdio::null())
            .status()
            .expect("lanzar ffmpeg");
        assert!(status.success(), "ffmpeg no creó el clip");
        let view = store
            .view_reference(&query(clip.to_str().unwrap(), ""))
            .expect("ver vídeo");
        assert_eq!(view.kind, MediaKind::Video);
        assert_eq!(view.width, 16);
        assert_eq!(view.height, 16);
        assert!(!view.marks_s.is_empty());
        assert!(view.png.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert!(view.duration_s.unwrap_or(0.0) > 0.0);
    }

    fn write_gif(path: &Path) {
        let mut file = std::fs::File::create(path).unwrap();
        let mut encoder = image::codecs::gif::GifEncoder::new(&mut file);
        encoder
            .set_repeat(image::codecs::gif::Repeat::Infinite)
            .unwrap();
        let red = image::RgbaImage::from_pixel(4, 4, image::Rgba([255, 0, 0, 255]));
        let blue = image::RgbaImage::from_pixel(4, 4, image::Rgba([0, 0, 255, 255]));
        encoder
            .encode_frame(image::Frame::from_parts(
                red,
                0,
                0,
                image::Delay::from_numer_denom_ms(80, 1),
            ))
            .unwrap();
        encoder
            .encode_frame(image::Frame::from_parts(
                blue,
                0,
                0,
                image::Delay::from_numer_denom_ms(120, 1),
            ))
            .unwrap();
    }

    fn sprite_rojo() -> Vec<u8> {
        let mut builder = SpriteBuilder::new(4, 4, ColorMode::Rgba);
        let layer = builder.add_layer(LayerSpec::image("Cuerpo"));
        builder.add_tag("idle", 1, 2, TagDirection::Forward);
        let red: Vec<u8> = [255, 0, 0, 255].into_iter().cycle().take(16).collect();
        let blue: Vec<u8> = [0, 0, 255, 255].into_iter().cycle().take(16).collect();
        let first = builder.add_frame(100);
        builder.add_compressed_cel(first, layer, 1, 1, 2, 2, 255, 0, &red);
        let second = builder.add_frame(140);
        builder.add_compressed_cel(second, layer, 0, 1, 2, 2, 255, 0, &blue);
        builder.build()
    }
}
