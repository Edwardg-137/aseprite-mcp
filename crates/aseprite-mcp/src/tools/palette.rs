//! Módulo 4: paleta y efectos.
//!
//! La lectura de la paleta y la rampa de color no abren Aseprite. El resto
//! muta el archivo: la paleta y el tramado en Lua, y el ajuste de color y
//! la convolución con los filtros nativos.

use std::path::Path;

use aseprite_batch::{
    FIND_LAYER, LuaRegion, drawing_prelude, lua_escape, validate_sprite_path, wrap_native_command,
};
use aseprite_format::{ColorMode, Rect, Rgba, SpriteFile};
use rmcp::{
    ErrorData as McpError,
    handler::server::wrapper::Parameters,
    model::CallToolResult,
    schemars::{self, JsonSchema},
    tool, tool_router,
};
use serde::Deserialize;

use crate::server::AsepriteMcpServer;
use crate::tools::draw::parse_color;
use crate::tools::{tool_error, tool_json};

const PRESETS: &[(&str, &[&str])] = &[
    ("c64", C64),
    ("cga", &["#000000", "#55FFFF", "#FF55FF", "#FFFFFF"]),
    ("dawnbringer16", DAWNBRINGER16),
    ("dawnbringer32", DAWNBRINGER32),
    ("gameboy", &["#0F380F", "#306230", "#8BAC0F", "#9BBC0F"]),
    ("grayscale_4", &["#000000", "#555555", "#AAAAAA", "#FFFFFF"]),
    ("monochrome", &["#000000", "#FFFFFF"]),
    ("pico8", PICO8),
];

const PICO8: &[&str] = &[
    "#000000", "#1D2B53", "#7E2553", "#008751", "#AB5236", "#5F574F", "#C2C3C7", "#FFF1E8",
    "#FF004D", "#FFA300", "#FFEC27", "#00E436", "#29ADFF", "#83769C", "#FF77A8", "#FFCCAA",
];
const C64: &[&str] = &[
    "#000000", "#FFFFFF", "#880000", "#AAFFEE", "#CC44CC", "#00CC55", "#0000AA", "#EEEE77",
    "#DD8855", "#664400", "#FF7777", "#333333", "#777777", "#AAFF66", "#0088FF", "#BBBBBB",
];
const DAWNBRINGER16: &[&str] = &[
    "#140C1C", "#442434", "#30346D", "#4E4A4E", "#854C30", "#346524", "#D04648", "#757161",
    "#597DCE", "#D27D2C", "#8595A1", "#6DAA2C", "#D2AA99", "#6DC2CA", "#DAD45E", "#DEEED6",
];
const DAWNBRINGER32: &[&str] = &[
    "#000000", "#222034", "#45283C", "#663931", "#8F563B", "#DF7126", "#D9A066", "#EEC39A",
    "#FBF236", "#99E550", "#6ABE30", "#37946E", "#4B692F", "#524B24", "#323C39", "#3F3F74",
    "#306082", "#5B6EE1", "#639BFF", "#5FCDE4", "#CBDBFC", "#FFFFFF", "#9BADB7", "#847E87",
    "#696A6A", "#595652", "#76428A", "#AC3232", "#D95763", "#D77BBA", "#8F974A", "#8A6F30",
];

const MATRICES: &[&str] = &[
    "blur-17x17",
    "blur-17x3-left",
    "blur-3x17-top",
    "blur-3x3",
    "blur-3x3-hard",
    "blur-5x3-left",
    "blur-5x5",
    "blur-5x5-diagonal(/)",
    "blur-5x5-diagonal(\\)",
    "blur-7x7",
    "blur-9x9",
    "brightness",
    "contrast",
    "drunk-17x17_+",
    "drunk-17x17_o",
    "drunk-17x17_x",
    "drunk-3x3_+",
    "drunk-3x3_x",
    "drunk-5x5_+",
    "drunk-5x5_x",
    "drunk-7x7_+",
    "drunk-7x7_x",
    "drunk-9x9_+",
    "drunk-9x9_x",
    "edges-find",
    "edges-find-horizontal",
    "edges-find-vertical",
    "misc-contour",
    "misc-emboss",
    "misc-marmolize",
    "misc-rock",
    "misc-rock-edges",
    "misc-texturize",
    "negative",
    "outline-transparent-layer-(cross)",
    "outline-transparent-layer-(square)",
    "sharpen-3x3",
    "sharpen-5x5",
    "sharpen-7x7",
];

const BAYER: &str = "\
local bayer = {\n\
    { 0,  8,  2, 10},\n\
    {12,  4, 14,  6},\n\
    { 3, 11,  1,  9},\n\
    {15,  7, 13,  5},\n\
}\n";

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct FileParams {
    /// Ruta del archivo `.aseprite`.
    pub filename: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct LayerFileParams {
    /// Ruta del archivo `.aseprite` a modificar.
    pub filename: String,
    /// Capa, por nombre o ruta. Vacío: la primera capa de imagen, o todas si la herramienta lo dice.
    #[serde(default)]
    pub layer: Option<String>,
    /// Frame inicial en base 1. Vacío: el frame 1.
    #[serde(default)]
    pub frame: Option<u32>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct SetPaletteParams {
    /// Ruta del archivo `.aseprite` a modificar.
    pub filename: String,
    /// Colores `#RGB` o `#RRGGBB`, hasta 256. No lo combines con `preset`.
    #[serde(default)]
    pub colors: Option<Vec<String>>,
    /// Preset retro: `gameboy`, `pico8`, `c64`, `cga`, `monochrome`, `grayscale_4`, `dawnbringer16` o `dawnbringer32`.
    #[serde(default)]
    pub preset: Option<String>,
    /// Convierte el modo: `rgba`, `gris` o `indexado`.
    #[serde(default)]
    pub color_mode: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct ColorRampParams {
    /// Color alrededor del cual se construye la rampa.
    pub base_color: String,
    /// Cantidad de colores, de 2 a 16. Por defecto 5. El paso central de una rampa impar es el color base.
    #[serde(default)]
    pub steps: Option<u32>,
    /// Giro de tono de un extremo al otro, en grados. Por defecto 20. Los tonos oscuros se enfrían y los claros se calientan.
    #[serde(default)]
    pub hue_shift_degrees: Option<f64>,
    /// Amplitud de luminosidad, de 0 a 1. Por defecto 0.5.
    #[serde(default)]
    pub lightness_range: Option<f64>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct QuantizeParams {
    #[serde(flatten)]
    pub scope: LayerFileParams,
    /// `snap` acerca los píxeles a la paleta actual. `extract` crea una paleta nueva desde el dibujo.
    pub action: String,
    /// Último frame del rango. Vacío: solo `frame`. `0`: hasta el último frame.
    #[serde(default)]
    pub end_frame: Option<u32>,
    /// Tope de colores al extraer, de 1 a 256. Por defecto 16.
    #[serde(default)]
    pub max_colors: Option<u32>,
    /// Tiene en cuenta el alfa al extraer la paleta.
    #[serde(default)]
    pub with_alpha: Option<bool>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct ColorSwap {
    /// Color que se busca.
    pub from: String,
    /// Color que lo sustituye. El alfa del píxel se conserva.
    pub to: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct ReplaceColorParams {
    #[serde(flatten)]
    pub scope: LayerFileParams,
    /// Color de origen, si solo cambias un par.
    #[serde(default)]
    pub from_color: Option<String>,
    /// Color de destino de ese par.
    #[serde(default)]
    pub to_color: Option<String>,
    /// Pares extra `{from, to}`.
    #[serde(default)]
    pub mappings: Option<Vec<ColorSwap>>,
    /// Diferencia admitida por canal, de 0 a 255. Por defecto 0.
    #[serde(default)]
    pub tolerance: Option<u32>,
    /// Último frame. Vacío: solo `frame`. `0`: hasta el último.
    #[serde(default)]
    pub end_frame: Option<u32>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct OutlineParams {
    #[serde(flatten)]
    pub scope: LayerFileParams,
    /// Color del contorno. Por defecto negro.
    #[serde(default)]
    pub color: Option<String>,
    /// Si es `true`, el contorno también cubre las diagonales.
    #[serde(default)]
    pub diagonals: Option<bool>,
    /// Limita las formas a `x,y,ancho,alto`. El trazo puede salir 1 px de ese rectángulo.
    #[serde(default)]
    pub region: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct DitherParams {
    #[serde(flatten)]
    pub scope: LayerFileParams,
    /// `gradient` funde dos colores. `pattern` los mezcla con una densidad fija.
    pub kind: String,
    /// Columna izquierda del rectángulo.
    pub x: i32,
    /// Fila superior del rectángulo.
    pub y: i32,
    /// Ancho en píxeles.
    pub width: u32,
    /// Alto en píxeles.
    pub height: u32,
    /// Color del extremo inicial del degradado.
    #[serde(default)]
    pub color_start: Option<String>,
    /// Color del extremo final del degradado.
    #[serde(default)]
    pub color_end: Option<String>,
    /// Si es `true`, el degradado avanza de izquierda a derecha. Por defecto, de arriba abajo.
    #[serde(default)]
    pub horizontal: Option<bool>,
    /// Primer color de la trama.
    #[serde(default)]
    pub color_a: Option<String>,
    /// Segundo color de la trama.
    #[serde(default)]
    pub color_b: Option<String>,
    /// Fracción del segundo color, de 0 a 1. Por defecto 0.5.
    #[serde(default)]
    pub density: Option<f64>,
    /// Crea el cel si no existe. Por defecto `true`.
    #[serde(default)]
    pub create_if_missing: Option<bool>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct AdjustColorParams {
    #[serde(flatten)]
    pub scope: LayerFileParams,
    /// `hsl`, `brightness` o `invert`.
    pub kind: String,
    /// Giro de tono en grados, de -180 a 180. Solo con `hsl`.
    #[serde(default)]
    pub hue: Option<i32>,
    /// Saturación, de -100 a 100. Solo con `hsl`.
    #[serde(default)]
    pub saturation: Option<i32>,
    /// Luminosidad, de -100 a 100. Solo con `hsl`.
    #[serde(default)]
    pub lightness: Option<i32>,
    /// Brillo, de -100 a 100. Solo con `brightness`.
    #[serde(default)]
    pub brightness: Option<i32>,
    /// Contraste, de -100 a 100. Solo con `brightness`.
    #[serde(default)]
    pub contrast: Option<i32>,
    /// Recorte `x,y,ancho,alto`. Vacío: el cel activo.
    #[serde(default)]
    pub region: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct ConvolutionParams {
    #[serde(flatten)]
    pub scope: LayerFileParams,
    /// Nombre de la matriz, por ejemplo `blur-3x3`, `sharpen-3x3`, `edges-find` o `misc-emboss`.
    pub matrix: String,
    /// Recorte `x,y,ancho,alto`. Vacío: el cel activo.
    #[serde(default)]
    pub region: Option<String>,
}

#[tool_router(router = palette_router, vis = "pub(crate)")]
impl AsepriteMcpServer {
    #[tool(
        name = "get_palette",
        description = "Lee la paleta del archivo .aseprite en memoria, sin abrir Aseprite. Devuelve el modo de color y los colores en hexadecimal.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true
        )
    )]
    async fn get_palette(
        &self,
        Parameters(params): Parameters<FileParams>,
    ) -> Result<CallToolResult, McpError> {
        if let Err(message) = aseprite_file(&params.filename) {
            return tool_error(message);
        }
        let sprite = match SpriteFile::from_path(&params.filename) {
            Ok(sprite) => sprite,
            Err(error) => return tool_error(error.to_string()),
        };
        let colors = sprite
            .palette
            .iter()
            .map(|entry| hex_of(entry.color))
            .collect::<Vec<_>>();
        tool_json(&serde_json::json!({
            "modo": mode_label(sprite.color_mode),
            "cantidad": colors.len(),
            "colores": colors,
        }))
    }

    #[tool(
        name = "set_palette",
        description = "Sustituye la paleta por una lista de colores o por un preset retro: gameboy, pico8, c64, cga, monochrome, grayscale_4, dawnbringer16 o dawnbringer32. color_mode convierte el sprite a rgba, gris o indexado. Hace falta al menos uno de los tres.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn set_palette(
        &self,
        Parameters(params): Parameters<SetPaletteParams>,
    ) -> Result<CallToolResult, McpError> {
        let script = match set_palette_script(
            params.colors.as_deref(),
            params.preset.as_deref(),
            params.color_mode.as_deref(),
        ) {
            Ok(script) => script,
            Err(message) => return tool_error(message),
        };
        self.run_lua(
            &params.filename,
            "set_palette",
            params.preset.as_deref().unwrap_or("colores"),
            script,
            true,
            format!("Paleta actualizada en '{}'", params.filename),
        )
        .await
    }

    #[tool(
        name = "generate_color_ramp",
        description = "Calcula una rampa de sombreado, de oscuro a claro, con desplazamiento de tono. No modifica ningún archivo. En una rampa de pasos impares, el color central es el color base.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true
        )
    )]
    async fn generate_color_ramp(
        &self,
        Parameters(params): Parameters<ColorRampParams>,
    ) -> Result<CallToolResult, McpError> {
        match color_ramp(
            &params.base_color,
            params.steps.unwrap_or(5),
            params.hue_shift_degrees.unwrap_or(20.0),
            params.lightness_range.unwrap_or(0.5),
        ) {
            Ok(colors) => tool_json(&serde_json::json!({ "colores": colors })),
            Err(message) => tool_error(message),
        }
    }

    #[tool(
        name = "quantize_palette",
        description = "Con action=snap acerca cada píxel opaco al color más cercano de la paleta actual. Con action=extract crea una paleta nueva a partir del dibujo. Si no indicas capa, snap recorre todas las capas de imagen. end_frame en 0 llega hasta el último frame.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn quantize_palette(
        &self,
        Parameters(params): Parameters<QuantizeParams>,
    ) -> Result<CallToolResult, McpError> {
        let frame = match frame_index(params.scope.frame) {
            Ok(frame) => frame,
            Err(message) => return tool_error(message),
        };
        let script = match quantize_script(
            &params.action,
            layer_name(params.scope.layer.as_deref()),
            frame,
            params.end_frame,
            params.max_colors.unwrap_or(16),
            params.with_alpha.unwrap_or(false),
        ) {
            Ok(script) => script,
            Err(message) => return tool_error(message),
        };
        self.run_lua(
            &params.scope.filename,
            "quantize_palette",
            &params.action,
            script,
            true,
            format!("Paleta cuantizada en '{}'", params.scope.filename),
        )
        .await
    }

    #[tool(
        name = "replace_color",
        description = "Sustituye uno o varios colores y conserva el alfa de cada píxel. Usa from_color y to_color para un par, o mappings con objetos {from, to}. tolerance admite una diferencia por canal. end_frame en 0 llega hasta el último frame.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn replace_color(
        &self,
        Parameters(params): Parameters<ReplaceColorParams>,
    ) -> Result<CallToolResult, McpError> {
        let frame = match frame_index(params.scope.frame) {
            Ok(frame) => frame,
            Err(message) => return tool_error(message),
        };
        let script = match replace_script(
            layer_name(params.scope.layer.as_deref()),
            frame,
            params.end_frame,
            params.from_color.as_deref(),
            params.to_color.as_deref(),
            params.mappings.as_deref().unwrap_or(&[]),
            params.tolerance.unwrap_or(0),
        ) {
            Ok(script) => script,
            Err(message) => return tool_error(message),
        };
        self.run_lua(
            &params.scope.filename,
            "replace_color",
            "mapeo",
            script,
            true,
            format!("Colores sustituidos en '{}'", params.scope.filename),
        )
        .await
    }

    #[tool(
        name = "outline",
        description = "Dibuja un contorno de 1 px alrededor de los píxeles opacos. Con diagonals el contorno incluye las esquinas. region limita qué formas se contornean; el trazo puede caer 1 px fuera de ese rectángulo.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn outline(
        &self,
        Parameters(params): Parameters<OutlineParams>,
    ) -> Result<CallToolResult, McpError> {
        let frame = match frame_index(params.scope.frame) {
            Ok(frame) => frame,
            Err(message) => return tool_error(message),
        };
        let script = match outline_script(
            layer_name(params.scope.layer.as_deref()),
            frame,
            params.color.as_deref().unwrap_or("#000000"),
            params.diagonals.unwrap_or(false),
            params.region.as_deref(),
        ) {
            Ok(script) => script,
            Err(message) => return tool_error(message),
        };
        self.run_lua(
            &params.scope.filename,
            "outline",
            "1 px",
            script,
            true,
            format!("Contorno aplicado en '{}'", params.scope.filename),
        )
        .await
    }

    #[tool(
        name = "dither",
        description = "Rellena un rectángulo con tramado ordenado de Bayer 4×4, sin inventar colores intermedios. kind=gradient funde color_start y color_end. kind=pattern mezcla color_a y color_b según density, de 0 a 1.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn dither(
        &self,
        Parameters(params): Parameters<DitherParams>,
    ) -> Result<CallToolResult, McpError> {
        let frame = match frame_index(params.scope.frame) {
            Ok(frame) => frame,
            Err(message) => return tool_error(message),
        };
        let script = match dither_script(&DitherSpec {
            layer: layer_name(params.scope.layer.as_deref()),
            frame,
            kind: &params.kind,
            x: params.x,
            y: params.y,
            width: params.width,
            height: params.height,
            color_start: params.color_start.as_deref(),
            color_end: params.color_end.as_deref(),
            horizontal: params.horizontal.unwrap_or(false),
            color_a: params.color_a.as_deref(),
            color_b: params.color_b.as_deref(),
            density: params.density.unwrap_or(0.5),
            create: params.create_if_missing.unwrap_or(true),
        }) {
            Ok(script) => script,
            Err(message) => return tool_error(message),
        };
        self.run_lua(
            &params.scope.filename,
            "dither",
            &params.kind,
            script,
            true,
            format!("Tramado aplicado en '{}'", params.scope.filename),
        )
        .await
    }

    #[tool(
        name = "adjust_color",
        description = "Aplica un filtro nativo de Aseprite. kind=hsl cambia tono (-180 a 180), saturación y luminosidad (-100 a 100). kind=brightness cambia brillo y contraste. kind=invert invierte los colores. region recorta con x,y,ancho,alto.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn adjust_color(
        &self,
        Parameters(params): Parameters<AdjustColorParams>,
    ) -> Result<CallToolResult, McpError> {
        let frame = match frame_index(params.scope.frame) {
            Ok(frame) => frame,
            Err(message) => return tool_error(message),
        };
        let script = match adjust_script(&AdjustSpec {
            layer: layer_name(params.scope.layer.as_deref()),
            frame,
            kind: &params.kind,
            hue: params.hue.unwrap_or(0),
            saturation: params.saturation.unwrap_or(0),
            lightness: params.lightness.unwrap_or(0),
            brightness: params.brightness.unwrap_or(0),
            contrast: params.contrast.unwrap_or(0),
            region: params.region.as_deref(),
        }) {
            Ok(script) => script,
            Err(message) => return tool_error(message),
        };
        self.run_lua(
            &params.scope.filename,
            "adjust_color",
            &params.kind,
            script,
            true,
            format!("Color ajustado en '{}'", params.scope.filename),
        )
        .await
    }

    #[tool(
        name = "apply_convolution",
        description = "Aplica una matriz de convolución nativa. Sirven, entre otras, blur-3x3, sharpen-3x3, edges-find y misc-emboss. Si el nombre no está en el catálogo, la respuesta enumera las matrices válidas.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn apply_convolution(
        &self,
        Parameters(params): Parameters<ConvolutionParams>,
    ) -> Result<CallToolResult, McpError> {
        let frame = match frame_index(params.scope.frame) {
            Ok(frame) => frame,
            Err(message) => return tool_error(message),
        };
        let script = match convolution_script(
            layer_name(params.scope.layer.as_deref()),
            frame,
            &params.matrix,
            params.region.as_deref(),
        ) {
            Ok(script) => script,
            Err(message) => return tool_error(message),
        };
        self.run_lua(
            &params.scope.filename,
            "apply_convolution",
            &params.matrix,
            script,
            true,
            format!("Convolución aplicada en '{}'", params.scope.filename),
        )
        .await
    }
}

struct DitherSpec<'a> {
    layer: &'a str,
    frame: u32,
    kind: &'a str,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    color_start: Option<&'a str>,
    color_end: Option<&'a str>,
    horizontal: bool,
    color_a: Option<&'a str>,
    color_b: Option<&'a str>,
    density: f64,
    create: bool,
}

struct AdjustSpec<'a> {
    layer: &'a str,
    frame: u32,
    kind: &'a str,
    hue: i32,
    saturation: i32,
    lightness: i32,
    brightness: i32,
    contrast: i32,
    region: Option<&'a str>,
}

struct Rgb {
    r: u8,
    g: u8,
    b: u8,
}

fn aseprite_file(path: &str) -> Result<(), String> {
    validate_sprite_path(path).map_err(|error| error.to_string())?;
    let extension = Path::new(path.trim())
        .extension()
        .and_then(|ext| ext.to_str());
    if !extension.is_some_and(|ext| ext.eq_ignore_ascii_case("aseprite")) {
        return Err("La ruta debe terminar en .aseprite".to_string());
    }
    Ok(())
}

fn frame_index(frame: Option<u32>) -> Result<u32, String> {
    match frame {
        Some(0) => Err("El frame empieza en 1".to_string()),
        Some(value) => Ok(value),
        None => Ok(1),
    }
}

fn layer_name(layer: Option<&str>) -> &str {
    layer.unwrap_or("").trim()
}

fn hex_of(color: Rgba) -> String {
    if color.a == 255 {
        format!("#{:02X}{:02X}{:02X}", color.r, color.g, color.b)
    } else {
        format!(
            "#{:02X}{:02X}{:02X}{:02X}",
            color.r, color.g, color.b, color.a
        )
    }
}

fn mode_label(mode: ColorMode) -> &'static str {
    match mode {
        ColorMode::Rgba => "rgba",
        ColorMode::Grayscale => "gris",
        ColorMode::Indexed => "indexado",
    }
}

fn rgb_of(value: &str) -> Result<Rgb, String> {
    let color = parse_color(value)?;
    Ok(Rgb {
        r: color.r,
        g: color.g,
        b: color.b,
    })
}

fn preset_colors(name: &str) -> Result<Vec<Rgb>, String> {
    let key = name.trim().to_ascii_lowercase();
    let Some((_, colors)) = PRESETS.iter().find(|(preset, _)| *preset == key) else {
        let names = PRESETS
            .iter()
            .map(|(preset, _)| *preset)
            .collect::<Vec<_>>()
            .join(", ");
        return Err(format!("Preset desconocido '{name}'. Presets: {names}"));
    };
    colors.iter().map(|color| rgb_of(color)).collect()
}

fn color_mode_token(mode: &str) -> Result<&'static str, String> {
    match mode.trim().to_ascii_lowercase().as_str() {
        "rgb" | "rgba" => Ok("rgb"),
        "gris" | "gray" | "grayscale" => Ok("grayscale"),
        "indexado" | "indexed" => Ok("indexed"),
        other => Err(format!(
            "Modo de color desconocido '{other}'. Usa rgba, gris o indexado"
        )),
    }
}

fn set_palette_script(
    colors: Option<&[String]>,
    preset: Option<&str>,
    color_mode: Option<&str>,
) -> Result<String, String> {
    let preset = preset.map(str::trim).filter(|value| !value.is_empty());
    let listed = match (colors, preset) {
        (Some(_), Some(_)) => {
            return Err("Indica una lista de colores o un preset, no los dos".to_string());
        }
        (Some([]), None) => {
            return Err("La lista de colores está vacía".to_string());
        }
        (Some(colors), None) => Some(
            colors
                .iter()
                .map(|color| rgb_of(color))
                .collect::<Result<Vec<_>, _>>()?,
        ),
        (None, Some(name)) => Some(preset_colors(name)?),
        (None, None) => None,
    };
    let mode = match color_mode.map(str::trim).filter(|value| !value.is_empty()) {
        Some(mode) => Some(color_mode_token(mode)?),
        None => None,
    };
    if listed.is_none() && mode.is_none() {
        return Err("Indica colores, un preset o un modo de color".to_string());
    }
    let mut body = String::new();
    if let Some(colors) = &listed {
        if colors.len() > 256 {
            return Err("La paleta admite como máximo 256 colores".to_string());
        }
        body.push_str(&format!("    local pal = Palette({})\n", colors.len()));
        for (index, color) in colors.iter().enumerate() {
            body.push_str(&format!(
                "    pal:setColor({index}, Color({}, {}, {}))\n",
                color.r, color.g, color.b
            ));
        }
        body.push_str("    spr:setPalette(pal)\n");
    }
    if let Some(mode) = mode {
        body.push_str(&format!(
            "    app.command.ChangePixelFormat{{ ui = false, format = \"{mode}\" }}\n"
        ));
    }
    Ok(format!(
        "local spr = app.activeSprite\n\
if not spr then print(\"ERROR:No hay un sprite activo\") return end\n\
app.transaction(function()\n\
{body}\
end)\n\
spr:saveAs(spr.filename)\n\
print(\"OK\")\n"
    ))
}

fn color_ramp(
    base: &str,
    steps: u32,
    hue_shift: f64,
    lightness_range: f64,
) -> Result<Vec<String>, String> {
    if !(2..=16).contains(&steps) {
        return Err("La rampa necesita entre 2 y 16 pasos".to_string());
    }
    if !hue_shift.is_finite() {
        return Err("El desplazamiento de tono tiene que ser un número".to_string());
    }
    if !lightness_range.is_finite() || !(0.0..=1.0).contains(&lightness_range) {
        return Err("La amplitud de luminosidad debe estar entre 0 y 1".to_string());
    }
    let color = rgb_of(base)?;
    let (hue, lightness, saturation) = rgb_to_hls(color.r, color.g, color.b);
    let mid = f64::from(steps - 1) / 2.0;
    let mut colors = Vec::with_capacity(steps as usize);
    for index in 0..steps {
        let t = (f64::from(index) - mid) / f64::from(steps - 1);
        if t == 0.0 {
            colors.push(format!("#{:02X}{:02X}{:02X}", color.r, color.g, color.b));
            continue;
        }
        let next_h = (hue - t * (hue_shift / 360.0)).rem_euclid(1.0);
        let next_l = (lightness + t * lightness_range).clamp(0.0, 1.0);
        let next_s = (saturation - t * 0.15).clamp(0.0, 1.0);
        let (r, g, b) = hls_to_rgb(next_h, next_l, next_s);
        colors.push(format!("#{r:02X}{g:02X}{b:02X}"));
    }
    Ok(colors)
}

fn rgb_to_hls(r: u8, g: u8, b: u8) -> (f64, f64, f64) {
    let r = f64::from(r) / 255.0;
    let g = f64::from(g) / 255.0;
    let b = f64::from(b) / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let lightness = (max + min) / 2.0;
    if (max - min).abs() < f64::EPSILON {
        return (0.0, lightness, 0.0);
    }
    let range = max - min;
    let saturation = if lightness <= 0.5 {
        range / (max + min)
    } else {
        range / (2.0 - max - min)
    };
    // Misma convención que `colorsys.rgb_to_hls`: el tono sale en [0, 1).
    let hue = if r == max {
        (g - b) / range
    } else if g == max {
        2.0 + (b - r) / range
    } else {
        4.0 + (r - g) / range
    };
    ((hue / 6.0).rem_euclid(1.0), lightness, saturation)
}

fn hls_channel(m1: f64, m2: f64, mut hue: f64) -> f64 {
    hue = hue.rem_euclid(1.0);
    if hue < 1.0 / 6.0 {
        m1 + (m2 - m1) * hue * 6.0
    } else if hue < 0.5 {
        m2
    } else if hue < 2.0 / 3.0 {
        m1 + (m2 - m1) * (2.0 / 3.0 - hue) * 6.0
    } else {
        m1
    }
}

fn hls_to_rgb(hue: f64, lightness: f64, saturation: f64) -> (u8, u8, u8) {
    let channel = |value: f64| (value * 255.0).round().clamp(0.0, 255.0) as u8;
    if saturation <= f64::EPSILON {
        let gray = channel(lightness);
        return (gray, gray, gray);
    }
    let m2 = if lightness <= 0.5 {
        lightness * (1.0 + saturation)
    } else {
        lightness + saturation - lightness * saturation
    };
    let m1 = 2.0 * lightness - m2;
    (
        channel(hls_channel(m1, m2, hue + 1.0 / 3.0)),
        channel(hls_channel(m1, m2, hue)),
        channel(hls_channel(m1, m2, hue - 1.0 / 3.0)),
    )
}

fn quantize_script(
    action: &str,
    layer: &str,
    frame: u32,
    end_frame: Option<u32>,
    max_colors: u32,
    with_alpha: bool,
) -> Result<String, String> {
    match action.trim().to_ascii_lowercase().as_str() {
        "extract" | "extraer" => {
            if !(1..=256).contains(&max_colors) {
                return Err("max_colors debe estar entre 1 y 256".to_string());
            }
            let alpha = if with_alpha { "true" } else { "false" };
            Ok(format!(
                "local spr = app.activeSprite\n\
if not spr then print(\"ERROR:No hay un sprite activo\") return end\n\
app.transaction(function()\n\
    app.command.ColorQuantization{{ ui = false, maxColors = {max_colors}, withAlpha = {alpha} }}\n\
end)\n\
spr:saveAs(spr.filename)\n\
print(\"OK\")\n"
            ))
        }
        "snap" | "ajustar" => Ok(snap_script(layer, frame, end_frame)),
        other => Err(format!("Acción desconocida '{other}'. Usa snap o extract")),
    }
}

fn snap_script(layer: &str, frame: u32, end_frame: Option<u32>) -> String {
    let end = end_frame.unwrap_or(frame);
    format!(
        "{FIND_LAYER}\n\
local spr = app.activeSprite\n\
if not spr then print(\"ERROR:No hay un sprite activo\") return end\n\
local pal = spr.palettes[1]\n\
if not pal or #pal == 0 then print(\"ERROR:No hay paleta\") return end\n\
local start_idx = {frame}\n\
local end_idx = {end}\n\
if end_idx < 1 then end_idx = #spr.frames end\n\
if start_idx < 1 or end_idx > #spr.frames or start_idx > end_idx then\n\
    print(\"ERROR:El rango de frames está fuera de rango\")\n\
    return\n\
end\n\
{collect}\
local layers = {{}}\n\
if \"{layer}\" ~= \"\" then\n\
    local target = find_layer(spr, \"{layer}\")\n\
    if not target then print(\"ERROR:No se encontró la capa\") return end\n\
    if target.isGroup then collect_images(target, layers)\n\
    elseif target.isImage then table.insert(layers, target)\n\
    else print(\"ERROR:La capa no es de imagen\") return end\n\
else\n\
    collect_images(spr, layers)\n\
end\n\
if #layers == 0 then print(\"ERROR:No hay una capa de imagen\") return end\n\
local colors = {{}}\n\
for i = 0, #pal - 1 do\n\
    local c = pal:getColor(i)\n\
    table.insert(colors, {{ c.red, c.green, c.blue }})\n\
end\n\
local cache = {{}}\n\
local function nearest(r, g, b)\n\
    local key = r * 65536 + g * 256 + b\n\
    local hit = cache[key]\n\
    if hit then return hit end\n\
    local best, best_d = colors[1], math.huge\n\
    for _, c in ipairs(colors) do\n\
        local dr, dg, db = r - c[1], g - c[2], b - c[3]\n\
        local d = dr * dr + dg * dg + db * db\n\
        if d < best_d then best, best_d = c, d end\n\
    end\n\
    cache[key] = best\n\
    return best\n\
end\n\
app.transaction(function()\n\
    for _, lyr in ipairs(layers) do\n\
        for fi = start_idx, end_idx do\n\
            local cel = lyr:cel(spr.frames[fi])\n\
            if cel then\n\
                local img = cel.image\n\
                for py = 0, img.height - 1 do\n\
                    for px = 0, img.width - 1 do\n\
                        local v = img:getPixel(px, py)\n\
                        local a = app.pixelColor.rgbaA(v)\n\
                        if a > 0 then\n\
                            local r = app.pixelColor.rgbaR(v)\n\
                            local g = app.pixelColor.rgbaG(v)\n\
                            local b = app.pixelColor.rgbaB(v)\n\
                            local c = nearest(r, g, b)\n\
                            if c[1] ~= r or c[2] ~= g or c[3] ~= b then\n\
                                img:putPixel(px, py, app.pixelColor.rgba(c[1], c[2], c[3], a))\n\
                            end\n\
                        end\n\
                    end\n\
                end\n\
            end\n\
        end\n\
    end\n\
end)\n\
spr:saveAs(spr.filename)\n\
print(\"OK\")\n",
        collect = collect_images_fn(),
        layer = lua_escape(layer),
    )
}

fn collect_images_fn() -> &'static str {
    "\
local function collect_images(parent, into)\n\
    for _, lyr in ipairs(parent.layers) do\n\
        if lyr.isGroup then\n\
            collect_images(lyr, into)\n\
        elseif lyr.isImage then\n\
            table.insert(into, lyr)\n\
        end\n\
    end\n\
end\n"
}

fn replace_script(
    layer: &str,
    frame: u32,
    end_frame: Option<u32>,
    from_color: Option<&str>,
    to_color: Option<&str>,
    mappings: &[ColorSwap],
    tolerance: u32,
) -> Result<String, String> {
    if tolerance > 255 {
        return Err("La tolerancia debe estar entre 0 y 255".to_string());
    }
    let mut pairs = Vec::new();
    match (from_color, to_color) {
        (Some(from), Some(to)) => pairs.push((rgb_of(from)?, rgb_of(to)?)),
        (None, None) => {}
        _ => return Err("from_color y to_color tienen que ir juntos".to_string()),
    }
    for mapping in mappings {
        pairs.push((rgb_of(&mapping.from)?, rgb_of(&mapping.to)?));
    }
    if pairs.is_empty() {
        return Err("Indica un par from_color/to_color o una lista mappings".to_string());
    }
    let map = pairs
        .iter()
        .map(|(from, to)| {
            format!(
                "{{{r}, {g}, {b}, {tr}, {tg}, {tb}}}",
                r = from.r,
                g = from.g,
                b = from.b,
                tr = to.r,
                tg = to.g,
                tb = to.b
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    let end = end_frame.unwrap_or(frame);
    Ok(format!(
        "{FIND_LAYER}\n\
local spr = app.activeSprite\n\
if not spr then print(\"ERROR:No hay un sprite activo\") return end\n\
local start_idx = {frame}\n\
local end_idx = {end}\n\
if end_idx < 1 then end_idx = #spr.frames end\n\
if start_idx < 1 or end_idx > #spr.frames or start_idx > end_idx then\n\
    print(\"ERROR:El rango de frames está fuera de rango\")\n\
    return\n\
end\n\
local target = nil\n\
if \"{layer}\" ~= \"\" then\n\
    target = find_layer(spr, \"{layer}\")\n\
    if not target then print(\"ERROR:No se encontró la capa\") return end\n\
    if target.isGroup then print(\"ERROR:No se puede sustituir el color de un grupo\") return end\n\
end\n\
local map = {{ {map} }}\n\
app.transaction(function()\n\
    local layers = {{}}\n\
    if target then table.insert(layers, target) else\n\
        {inline_collect}\
        collect_images(spr, layers)\n\
    end\n\
    for _, lyr in ipairs(layers) do\n\
        for fi = start_idx, end_idx do\n\
            local cel = lyr:cel(spr.frames[fi])\n\
            if cel then\n\
                local img = cel.image\n\
                for py = 0, img.height - 1 do\n\
                    for px = 0, img.width - 1 do\n\
                        local v = img:getPixel(px, py)\n\
                        local a = app.pixelColor.rgbaA(v)\n\
                        if a > 0 then\n\
                            local r = app.pixelColor.rgbaR(v)\n\
                            local g = app.pixelColor.rgbaG(v)\n\
                            local b = app.pixelColor.rgbaB(v)\n\
                            for _, m in ipairs(map) do\n\
                                if math.abs(r - m[1]) <= {tolerance} and math.abs(g - m[2]) <= {tolerance} and math.abs(b - m[3]) <= {tolerance} then\n\
                                    img:putPixel(px, py, app.pixelColor.rgba(m[4], m[5], m[6], a))\n\
                                    break\n\
                                end\n\
                            end\n\
                        end\n\
                    end\n\
                end\n\
            end\n\
        end\n\
    end\n\
end)\n\
spr:saveAs(spr.filename)\n\
print(\"OK\")\n",
        layer = lua_escape(layer),
        inline_collect = collect_images_fn(),
    ))
}

fn outline_script(
    layer: &str,
    frame: u32,
    color: &str,
    diagonals: bool,
    region: Option<&str>,
) -> Result<String, String> {
    let color = rgb_of(color)?;
    let (x, y, width, height) = region_box(region)?;
    let diag = if diagonals { "true" } else { "false" };
    Ok(format!(
        "{prelude}\
local spr = app.activeSprite\n\
if not spr then print(\"ERROR:No hay un sprite activo\") return end\n\
local idx = {frame}\n\
if idx < 1 or idx > #spr.frames then print(\"ERROR:El frame está fuera de rango\") return end\n\
{lookup}\
local target = image_layer(\"{layer}\")\n\
if not target then return end\n\
local failed = false\n\
app.transaction(function()\n\
    local cel = normalize_cel(spr, target, spr.frames[idx], false)\n\
    if not cel then failed = true return end\n\
    local img = cel.image\n\
    local src = img:clone()\n\
    local outline = app.pixelColor.rgba({r}, {g}, {b}, 255)\n\
    local x0, y0, x1, y1 = 0, 0, src.width - 1, src.height - 1\n\
    if {width} > 0 then\n\
        x0, y0, x1, y1 = {x}, {y}, {x} + {width} - 1, {y} + {height} - 1\n\
    end\n\
    local function opaque(px, py)\n\
        if px < x0 or py < y0 or px > x1 or py > y1 then return false end\n\
        if px < 0 or py < 0 or px >= src.width or py >= src.height then return false end\n\
        return app.pixelColor.rgbaA(src:getPixel(px, py)) > 0\n\
    end\n\
    for py = math.max(0, y0 - 1), math.min(img.height - 1, y1 + 1) do\n\
        for px = math.max(0, x0 - 1), math.min(img.width - 1, x1 + 1) do\n\
            if app.pixelColor.rgbaA(src:getPixel(px, py)) == 0 then\n\
                local touch = opaque(px - 1, py) or opaque(px + 1, py) or opaque(px, py - 1) or opaque(px, py + 1)\n\
                if not touch and {diag} then\n\
                    touch = opaque(px - 1, py - 1) or opaque(px + 1, py - 1) or opaque(px - 1, py + 1) or opaque(px + 1, py + 1)\n\
                end\n\
                if touch then img:putPixel(px, py, outline) end\n\
            end\n\
        end\n\
    end\n\
end)\n\
if failed then print(\"ERROR:No hay cel en esa capa y frame\") return end\n\
spr:saveAs(spr.filename)\n\
print(\"OK\")\n",
        prelude = drawing_prelude(),
        lookup = single_layer_fn(),
        layer = lua_escape(layer),
        r = color.r,
        g = color.g,
        b = color.b,
    ))
}

fn single_layer_fn() -> &'static str {
    "\
local function first_image(parent)\n\
    for _, lyr in ipairs(parent.layers) do\n\
        if lyr.isGroup then\n\
            local found = first_image(lyr)\n\
            if found then return found end\n\
        elseif lyr.isImage then\n\
            return lyr\n\
        end\n\
    end\n\
    return nil\n\
end\n\
local function image_layer(name)\n\
    if name ~= \"\" then\n\
        local found = find_layer(spr, name)\n\
        if not found then print(\"ERROR:No se encontró la capa\") return nil end\n\
        if found.isGroup or not found.isImage then print(\"ERROR:La capa no es de imagen\") return nil end\n\
        return found\n\
    end\n\
    local found = first_image(spr)\n\
    if not found then print(\"ERROR:No hay una capa de imagen\") return nil end\n\
    return found\n\
end\n"
}

fn region_box(region: Option<&str>) -> Result<(i32, i32, u32, u32), String> {
    let Some(spec) = region.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok((0, 0, 0, 0));
    };
    let Some(rect) = Rect::parse(spec).map_err(|error| error.to_string())? else {
        return Ok((0, 0, 0, 0));
    };
    if rect.width > 8_192 || rect.height > 8_192 {
        return Err("La región supera los 8192 píxeles de lado".to_string());
    }
    Ok((rect.x, rect.y, rect.width, rect.height))
}

fn dither_script(spec: &DitherSpec<'_>) -> Result<String, String> {
    if spec.width == 0 || spec.height == 0 || spec.width > 8_192 || spec.height > 8_192 {
        return Err("El ancho y el alto deben estar entre 1 y 8192".to_string());
    }
    if u64::from(spec.width) * u64::from(spec.height) > 1_048_576 {
        return Err("El rectángulo cubre demasiados píxeles; el máximo es 1048576".to_string());
    }
    let create = if spec.create { "true" } else { "false" };
    let paint = match spec.kind.trim().to_ascii_lowercase().as_str() {
        "gradient" | "degradado" => {
            let start = rgb_of(spec.color_start.unwrap_or(""))?;
            let end = rgb_of(spec.color_end.unwrap_or(""))?;
            let horizontal = if spec.horizontal { "true" } else { "false" };
            format!(
                "    local c1 = app.pixelColor.rgba({}, {}, {}, 255)\n\
    local c2 = app.pixelColor.rgba({}, {}, {}, 255)\n\
    local horizontal = {horizontal}\n\
    {BAYER}\
    for py = {y}, {y} + {height} - 1 do\n\
        for px = {x}, {x} + {width} - 1 do\n\
            local along = horizontal and (px - {x}) or (py - {y})\n\
            local span = horizontal and {width} or {height}\n\
            local f = along / math.max(1, span - 1)\n\
            local threshold = (bayer[(py % 4) + 1][(px % 4) + 1] + 0.5) / 16\n\
            pset(img, px, py, f >= threshold and c2 or c1)\n\
        end\n\
    end\n",
                start.r,
                start.g,
                start.b,
                end.r,
                end.g,
                end.b,
                y = spec.y,
                x = spec.x,
                height = spec.height,
                width = spec.width,
            )
        }
        "pattern" | "patron" | "patrón" | "trama" => {
            if !spec.density.is_finite() || !(0.0..=1.0).contains(&spec.density) {
                return Err("La densidad debe estar entre 0 y 1".to_string());
            }
            let color_a = rgb_of(spec.color_a.unwrap_or(""))?;
            let color_b = rgb_of(spec.color_b.unwrap_or(""))?;
            format!(
                "    local ca = app.pixelColor.rgba({}, {}, {}, 255)\n\
    local cb = app.pixelColor.rgba({}, {}, {}, 255)\n\
    {BAYER}\
    for py = {y}, {y} + {height} - 1 do\n\
        for px = {x}, {x} + {width} - 1 do\n\
            local threshold = (bayer[(py % 4) + 1][(px % 4) + 1] + 0.5) / 16\n\
            if {density} > threshold then pset(img, px, py, cb) else pset(img, px, py, ca) end\n\
        end\n\
    end\n",
                color_a.r,
                color_a.g,
                color_a.b,
                color_b.r,
                color_b.g,
                color_b.b,
                y = spec.y,
                x = spec.x,
                height = spec.height,
                width = spec.width,
                density = spec.density,
            )
        }
        other => {
            return Err(format!(
                "Tipo de tramado desconocido '{other}'. Usa gradient o pattern"
            ));
        }
    };
    Ok(format!(
        "{prelude}\
local spr = app.activeSprite\n\
if not spr then print(\"ERROR:No hay un sprite activo\") return end\n\
local idx = {frame}\n\
if idx < 1 or idx > #spr.frames then print(\"ERROR:El frame está fuera de rango\") return end\n\
{lookup}\
local target = image_layer(\"{layer}\")\n\
if not target then return end\n\
local failed = false\n\
app.transaction(function()\n\
    local cel = normalize_cel(spr, target, spr.frames[idx], {create})\n\
    if not cel then failed = true return end\n\
    local img = cel.image\n\
{paint}\
end)\n\
if failed then print(\"ERROR:No hay cel en esa capa y frame\") return end\n\
spr:saveAs(spr.filename)\n\
print(\"OK\")\n",
        prelude = drawing_prelude(),
        frame = spec.frame,
        lookup = single_layer_fn(),
        layer = lua_escape(spec.layer),
    ))
}

fn adjust_script(spec: &AdjustSpec<'_>) -> Result<String, String> {
    let region = native_region(spec.region)?;
    let command = match spec.kind.trim().to_ascii_lowercase().as_str() {
        "hsl" => {
            if !(-180..=180).contains(&spec.hue) {
                return Err("El tono debe estar entre -180 y 180".to_string());
            }
            if !(-100..=100).contains(&spec.saturation) || !(-100..=100).contains(&spec.lightness) {
                return Err(
                    "La saturación y la luminosidad deben estar entre -100 y 100".to_string(),
                );
            }
            format!(
                "app.command.HueSaturation{{ ui = false, hue = {hue}, saturation = {saturation}, lightness = {lightness}, alpha = 0 }}",
                hue = spec.hue,
                saturation = spec.saturation,
                lightness = spec.lightness,
            )
        }
        "brightness" | "brillo" => {
            if !(-100..=100).contains(&spec.brightness) || !(-100..=100).contains(&spec.contrast) {
                return Err("El brillo y el contraste deben estar entre -100 y 100".to_string());
            }
            format!(
                "app.command.BrightnessContrast{{ ui = false, brightness = {brightness}, contrast = {contrast} }}",
                brightness = spec.brightness,
                contrast = spec.contrast,
            )
        }
        "invert" | "invertir" => "app.command.InvertColor{ ui = false }".to_string(),
        other => {
            return Err(format!(
                "Filtro desconocido '{other}'. Usa hsl, brightness o invert"
            ));
        }
    };
    Ok(wrap_native_command(
        &command,
        spec.layer,
        i32::try_from(spec.frame).unwrap_or(1),
        region,
    ))
}

fn convolution_script(
    layer: &str,
    frame: u32,
    matrix: &str,
    region: Option<&str>,
) -> Result<String, String> {
    if !MATRICES.contains(&matrix) {
        let names = MATRICES.join(", ");
        return Err(format!("Matriz desconocida '{matrix}'. Matrices: {names}"));
    }
    let region = native_region(region)?;
    let command = format!(
        "app.command.ConvolutionMatrix{{ ui = false, fromResource = \"{}\" }}",
        lua_escape(matrix)
    );
    Ok(wrap_native_command(
        &command,
        layer,
        i32::try_from(frame).unwrap_or(1),
        region,
    ))
}

fn native_region(region: Option<&str>) -> Result<Option<LuaRegion>, String> {
    let Some(spec) = region.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    let Some(rect) = Rect::parse(spec).map_err(|error| error.to_string())? else {
        return Ok(None);
    };
    Ok(Some(LuaRegion {
        x: rect.x,
        y: rect.y,
        width: rect.width,
        height: rect.height,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luma(hex: &str) -> u32 {
        let color = rgb_of(hex).expect("hex");
        u32::from(color.r) + u32::from(color.g) + u32::from(color.b)
    }

    #[test]
    fn la_rampa_impar_conserva_el_color_central_y_aclara() {
        let colors = color_ramp("#FF0000", 5, 20.0, 0.5).unwrap();
        assert_eq!(colors.len(), 5);
        assert_eq!(colors[2], "#FF0000");
        assert!(luma(&colors[0]) < luma(&colors[4]));
        assert!(color_ramp("#FF0000", 1, 0.0, 0.5).is_err());
        assert!(color_ramp("#FF0000", 5, 0.0, 1.5).is_err());
        assert!(color_ramp("rojo", 4, 0.0, 0.5).is_err());
    }

    #[test]
    fn el_preset_gameboy_entra_en_el_script_y_el_nombre_falso_no() {
        let script = set_palette_script(None, Some("gameboy"), None).unwrap();
        assert!(script.contains("Color(15, 56, 15)"));
        assert!(script.contains("Palette(4)"));
        assert!(
            set_palette_script(None, Some("nes"), None)
                .unwrap_err()
                .contains("pico8")
        );
        assert!(set_palette_script(Some(&[]), None, None).is_err());
        assert!(set_palette_script(Some(&["#fff".to_string()]), Some("cga"), None).is_err());
        let mode = set_palette_script(None, None, Some("indexado")).unwrap();
        assert!(mode.contains("format = \"indexed\""));
        assert!(!mode.contains("indexado"));
    }

    #[test]
    fn reemplazar_contornear_y_tramado_rechazan_lo_incompleto() {
        let replaced = replace_script("A", 1, None, Some("#f00"), Some("#0f0"), &[], 0).unwrap();
        assert!(replaced.contains("255, 0, 0"));
        assert!(replaced.contains("0, 255, 0"));
        assert!(!replaced.contains("#f00"));
        assert!(!replaced.contains("#0f0"));
        assert!(replace_script("A", 1, None, None, None, &[], 0).is_err());
        assert!(replace_script("A", 1, None, Some("#fff"), Some("#000"), &[], 300).is_err());

        let outline = outline_script("A", 1, "#000", true, Some("1,2,3,4")).unwrap();
        assert!(outline.contains("normalize_cel"));
        assert!(outline.contains("1, 2, 1 + 3 - 1, 2 + 4 - 1"));
        assert!(
            dither_script(&DitherSpec {
                layer: "A",
                frame: 1,
                kind: "gradient",
                x: 0,
                y: 0,
                width: 0,
                height: 2,
                color_start: Some("#fff"),
                color_end: Some("#000"),
                horizontal: false,
                color_a: None,
                color_b: None,
                density: 0.5,
                create: true,
            })
            .is_err()
        );
    }

    #[test]
    fn los_filtros_nativos_no_dejan_pasar_un_nombre_libre() {
        let hsl = adjust_script(&AdjustSpec {
            layer: "Capa \"A\"",
            frame: 1,
            kind: "hsl",
            hue: 12,
            saturation: -5,
            lightness: 0,
            brightness: 0,
            contrast: 0,
            region: None,
        })
        .unwrap();
        assert!(hsl.contains("Capa \\\"A\\\""));
        assert!(hsl.contains("HueSaturation"));
        assert!(hsl.contains("hue = 12"));
        assert!(
            adjust_script(&AdjustSpec {
                layer: "",
                frame: 1,
                kind: "sepia",
                hue: 0,
                saturation: 0,
                lightness: 0,
                brightness: 0,
                contrast: 0,
                region: None,
            })
            .is_err()
        );
        let matrix = convolution_script("", 1, "blur-3x3", Some("0,0,4,4")).unwrap();
        assert!(matrix.contains("fromResource = \"blur-3x3\""));
        assert!(matrix.contains("Rectangle(0, 0, 4, 4)"));
        let diagonal = convolution_script("", 1, r"blur-5x5-diagonal(\)", None).unwrap();
        assert!(diagonal.contains(r#"fromResource = "blur-5x5-diagonal(\\)""#));
        assert!(
            convolution_script("", 1, "blur-99", None)
                .unwrap_err()
                .contains("sharpen-3x3")
        );
        assert!(
            adjust_script(&AdjustSpec {
                layer: "",
                frame: 1,
                kind: "hsl",
                hue: 200,
                saturation: 0,
                lightness: 0,
                brightness: 0,
                contrast: 0,
                region: None,
            })
            .is_err()
        );
    }
}
