//! Muestreo de vídeo con el `ffmpeg` del sistema.
//!
//! No hay binario embebido. Si `FFMPEG_PATH` y el `PATH` no encuentran `ffmpeg`,
//! la inspección de vídeo falla y el resto del servidor sigue arrancando.

use std::ffi::{OsStr, OsString};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use aseprite_format::CanvasRgba;

use crate::error::{KnowledgeError, Result};
use crate::reference::rgba_to_canvas;

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(60);

pub(crate) struct VideoSample {
    pub width: u32,
    pub height: u32,
    pub duration_s: f64,
    pub fps: f64,
    pub start_s: f64,
    pub end_s: f64,
    pub frames: Vec<(f64, CanvasRgba)>,
}

pub(crate) fn sample_video(
    path: &Path,
    max_frames: usize,
    start_sec: f64,
    end_sec: f64,
) -> Result<VideoSample> {
    let Some(exe) = resolve_ffmpeg_from_env() else {
        return Err(KnowledgeError::message(
            "Inspeccionar un vídeo requiere ffmpeg. Define FFMPEG_PATH o instálalo en el PATH.",
        ));
    };
    let timeout = command_timeout();
    let probe = run_ffmpeg(
        &exe,
        &[
            OsString::from("-hide_banner"),
            OsString::from("-i"),
            path.as_os_str().to_os_string(),
        ],
        timeout,
    )?;
    let info = format!(
        "{}\n{}",
        String::from_utf8_lossy(&probe.stderr),
        String::from_utf8_lossy(&probe.stdout)
    );
    let duration_s = parse_duration(&info);
    let (mut width, mut height) = parse_size(&info);
    let fps = parse_rate(&info);

    let t0 = start_sec.max(0.0);
    let t1 = if end_sec > t0 {
        if duration_s > 0.0 {
            end_sec.min(duration_s)
        } else {
            end_sec
        }
    } else {
        duration_s
    };
    let window = if t1 > t0 { t1 - t0 } else { 0.0 };
    let approx = if window > 0.0 && fps > 0.0 {
        (window * fps).round() as usize
    } else {
        0
    };
    let used_filter = window > 0.0 && (approx == 0 || approx > max_frames);
    let sample_fps = if window > 0.0 {
        (max_frames as f64 / window).max(0.2)
    } else {
        0.2
    };

    let temp = TempDir::new()?;
    let pattern = temp.0.join("frame_%03d.png");
    let first = extract_args(
        path,
        &pattern,
        t0,
        window,
        max_frames,
        used_filter,
        sample_fps,
    );
    let mut ran = run_ffmpeg(&exe, &first, timeout)?;
    let mut files = list_frames(&temp.0);
    let mut filtered = used_filter;
    if files.is_empty() && used_filter {
        let fallback = extract_args(path, &pattern, t0, 0.0, max_frames, false, sample_fps);
        ran = run_ffmpeg(&exe, &fallback, timeout)?;
        files = list_frames(&temp.0);
        filtered = false;
    }
    if files.is_empty() {
        let detail = clip_text(&String::from_utf8_lossy(&ran.stderr));
        return Err(KnowledgeError::message(format!(
            "No se pudieron extraer fotogramas de '{}': {detail}",
            path.display()
        )));
    }

    let mut frames = Vec::with_capacity(files.len());
    for file in &files {
        let canvas = read_png_canvas(file)?;
        if width == 0 || height == 0 {
            width = canvas.width;
            height = canvas.height;
        }
        frames.push(canvas);
    }
    let marks = timestamps(frames.len(), t0, window, fps, filtered);
    let frames = marks.into_iter().zip(frames).collect();
    Ok(VideoSample {
        width,
        height,
        duration_s: round_secs(duration_s),
        fps: round_secs(fps),
        start_s: round_secs(t0),
        end_s: round_secs(t1),
        frames,
    })
}

pub(crate) fn resolve_ffmpeg_from_env() -> Option<PathBuf> {
    let configured = std::env::var_os("FFMPEG_PATH");
    let path_var = std::env::var_os("PATH").unwrap_or_default();
    resolve_ffmpeg(configured.as_deref(), path_var.as_os_str())
}

pub(crate) fn resolve_ffmpeg(configured: Option<&OsStr>, path_var: &OsStr) -> Option<PathBuf> {
    if let Some(raw) = configured.filter(|value| !value.is_empty()) {
        let path = PathBuf::from(raw);
        if path.is_file() {
            return Some(path);
        }
        if let Some(found) = search_path([path.as_os_str()], path_var) {
            return Some(found);
        }
    }
    let names: &[&str] = if cfg!(windows) {
        &["ffmpeg.exe", "ffmpeg.cmd", "ffmpeg.bat", "ffmpeg"]
    } else {
        &["ffmpeg"]
    };
    search_path(names, path_var)
}

fn search_path<I, N>(names: I, path_var: &OsStr) -> Option<PathBuf>
where
    I: IntoIterator<Item = N>,
    N: AsRef<OsStr>,
{
    let names: Vec<OsString> = names
        .into_iter()
        .map(|name| name.as_ref().to_os_string())
        .collect();
    for dir in std::env::split_paths(path_var) {
        if dir.as_os_str().is_empty() {
            continue;
        }
        for name in &names {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

struct Captured {
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

fn run_ffmpeg(exe: &Path, args: &[OsString], timeout: Duration) -> Result<Captured> {
    let mut child = Command::new(exe)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| {
            KnowledgeError::message(format!("No se pudo ejecutar '{}': {error}", exe.display()))
        })?;
    let mut stdout = child.stdout.take().ok_or_else(|| {
        KnowledgeError::message("ffmpeg no expuso la salida estándar".to_string())
    })?;
    let mut stderr = child.stderr.take().ok_or_else(|| {
        KnowledgeError::message("ffmpeg no expuso la salida de error".to_string())
    })?;
    let out_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout.read_to_end(&mut buf);
        buf
    });
    let err_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stderr.read_to_end(&mut buf);
        buf
    });

    let started = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if started.elapsed() > timeout => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = out_handle.join();
                let _ = err_handle.join();
                let seconds = timeout.as_secs_f64();
                return Err(KnowledgeError::message(format!(
                    "ffmpeg no terminó en {seconds:.3} s y fue detenido. Amplía ASEPRITE_TIMEOUT_SECONDS si la operación es legítima"
                )));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = out_handle.join();
                let _ = err_handle.join();
                return Err(KnowledgeError::message(format!(
                    "No se pudo esperar a ffmpeg: {error}"
                )));
            }
        }
    }
    let stdout = out_handle.join().unwrap_or_default();
    let stderr = err_handle.join().unwrap_or_default();
    Ok(Captured { stdout, stderr })
}

fn extract_args(
    path: &Path,
    pattern: &Path,
    t0: f64,
    window: f64,
    max_frames: usize,
    filter: bool,
    sample_fps: f64,
) -> Vec<OsString> {
    let mut args = vec![
        OsString::from("-y"),
        OsString::from("-hide_banner"),
        OsString::from("-loglevel"),
        OsString::from("error"),
    ];
    if t0 > 0.0 {
        args.push(OsString::from("-ss"));
        args.push(OsString::from(format!("{t0:.3}")));
    }
    if window > 0.0 {
        args.push(OsString::from("-t"));
        args.push(OsString::from(format!("{window:.3}")));
    }
    args.push(OsString::from("-i"));
    args.push(path.as_os_str().to_os_string());
    if filter {
        args.push(OsString::from("-vf"));
        args.push(OsString::from(format!("fps={sample_fps:.6}")));
    }
    args.push(OsString::from("-frames:v"));
    args.push(OsString::from(max_frames.to_string()));
    args.push(pattern.as_os_str().to_os_string());
    args
}

fn list_frames(dir: &Path) -> Vec<PathBuf> {
    let mut files = std::fs::read_dir(dir)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| {
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("");
            name.starts_with("frame_") && name.ends_with(".png")
        })
        .collect::<Vec<_>>();
    files.sort();
    files
}

fn read_png_canvas(path: &Path) -> Result<CanvasRgba> {
    let image = image::ImageReader::open(path)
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
        })?
        .into_rgba8();
    Ok(rgba_to_canvas(&image))
}

fn timestamps(count: usize, t0: f64, window: f64, fps: f64, filtered: bool) -> Vec<f64> {
    (0..count)
        .map(|index| {
            let stamp = if filtered && window > 0.0 {
                t0 + (index as f64 + 0.5) * (window / count as f64)
            } else if fps > 0.0 {
                t0 + index as f64 / fps
            } else if window > 0.0 && count > 1 {
                t0 + index as f64 * (window / (count as f64 - 1.0))
            } else {
                t0
            };
            round_secs(stamp)
        })
        .collect()
}

fn parse_duration(text: &str) -> f64 {
    let Some(pos) = text.find("Duration:") else {
        return 0.0;
    };
    let rest = text[pos + "Duration:".len()..].trim_start();
    let token = rest.split([',', ' ', '\n']).next().unwrap_or("");
    let mut parts = token.split(':');
    let Some(hh) = parts.next().and_then(|part| part.parse::<f64>().ok()) else {
        return 0.0;
    };
    let Some(mm) = parts.next().and_then(|part| part.parse::<f64>().ok()) else {
        return 0.0;
    };
    let Some(ss) = parts.next().and_then(|part| part.parse::<f64>().ok()) else {
        return 0.0;
    };
    if parts.next().is_some() {
        return 0.0;
    }
    hh * 3600.0 + mm * 60.0 + ss
}

fn parse_size(text: &str) -> (u32, u32) {
    for line in text.lines() {
        if line.contains("Video:")
            && let Some(size) = first_wxh(line)
        {
            return size;
        }
    }
    (0, 0)
}

fn first_wxh(line: &str) -> Option<(u32, u32)> {
    let bytes = line.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if !bytes[index].is_ascii_digit() {
            index += 1;
            continue;
        }
        let start = index;
        while index < bytes.len() && bytes[index].is_ascii_digit() {
            index += 1;
        }
        if index >= bytes.len() || bytes[index] != b'x' || index - start < 2 {
            continue;
        }
        let width: u32 = line[start..index].parse().ok()?;
        let height_start = index + 1;
        let mut height_end = height_start;
        while height_end < bytes.len() && bytes[height_end].is_ascii_digit() {
            height_end += 1;
        }
        if height_end - height_start < 2 {
            continue;
        }
        let height: u32 = line[height_start..height_end].parse().ok()?;
        return Some((width, height));
    }
    None
}

fn parse_rate(text: &str) -> f64 {
    number_before(text, " fps")
        .or_else(|| number_before(text, " tbr"))
        .unwrap_or(0.0)
}

fn number_before(text: &str, marker: &str) -> Option<f64> {
    let pos = text.find(marker)?;
    let head = text[..pos].trim_end();
    let start = head
        .char_indices()
        .rev()
        .find(|(_, ch)| !(ch.is_ascii_digit() || *ch == '.'))
        .map(|(index, ch)| index + ch.len_utf8())
        .unwrap_or(0);
    head[start..].parse().ok()
}

fn round_secs(value: f64) -> f64 {
    if value == 0.0 {
        0.0
    } else {
        (value * 1000.0).round() / 1000.0
    }
}

fn clip_text(text: &str) -> String {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return "no se decodificó ningún fotograma".to_string();
    }
    let mut chars = trimmed.chars();
    let short: String = chars.by_ref().take(300).collect();
    if chars.next().is_some() {
        format!("{short}…")
    } else {
        short
    }
}

fn command_timeout() -> Duration {
    match std::env::var("ASEPRITE_TIMEOUT_SECONDS") {
        Ok(raw) => parse_timeout(&raw),
        Err(_) => DEFAULT_TIMEOUT,
    }
}

fn parse_timeout(raw: &str) -> Duration {
    let raw = raw.trim();
    if raw.is_empty() {
        return DEFAULT_TIMEOUT;
    }
    match raw.parse::<f64>() {
        Ok(seconds) if seconds.is_finite() && seconds > 0.0 => {
            Duration::try_from_secs_f64(seconds).unwrap_or(DEFAULT_TIMEOUT)
        }
        _ => DEFAULT_TIMEOUT,
    }
}

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Result<Self> {
        let path = std::env::temp_dir().join(format!(
            "aseprite-mcp-ref-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|elapsed| elapsed.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&path)
            .map_err(|source| crate::error::io_error("crear", &path, source))?;
        Ok(Self(path))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_path_vacio_no_encuentra_ffmpeg() {
        assert!(resolve_ffmpeg(None, OsStr::new("")).is_none());
    }

    #[test]
    fn la_ruta_explicita_de_ffmpeg_se_usa_si_el_archivo_existe() {
        let dir = std::env::temp_dir().join(format!(
            "aseprite-mcp-ffmpeg-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("reloj")
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let name = if cfg!(windows) {
            "ffmpeg.exe"
        } else {
            "ffmpeg"
        };
        let exe = dir.join(name);
        std::fs::write(&exe, b"no-es-ffmpeg").unwrap();
        let found = resolve_ffmpeg(Some(exe.as_os_str()), OsStr::new("")).unwrap();
        assert_eq!(found, exe);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn la_cabecera_de_ffmpeg_da_duracion_tamano_y_fps() {
        let text = "Duration: 00:00:01.50, start: 0.000000\nStream #0:0: Video: h264, yuv420p, 320x240, 24 fps, 24 tbr";
        assert_eq!(parse_duration(text), 1.5);
        assert_eq!(parse_size(text), (320, 240));
        assert_eq!(parse_rate(text), 24.0);
    }
}
