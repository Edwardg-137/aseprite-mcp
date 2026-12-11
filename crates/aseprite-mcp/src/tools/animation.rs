//! Módulo 5: animación.
//!
//! Frames, duraciones, etiquetas y cels se mutan con Lua. La visibilidad y
//! la opacidad de la capa siguen en `set_layer_props`. La piel de cebolla es
//! un ajuste de la interfaz y este módulo no la toca.

use aseprite_batch::{FIND_LAYER, lua_escape};
use rmcp::{
    ErrorData as McpError,
    handler::server::wrapper::Parameters,
    model::CallToolResult,
    schemars::{self, JsonSchema},
    tool, tool_router,
};
use serde::Deserialize;

use crate::server::AsepriteMcpServer;
use crate::tools::tool_error;

const MAX_NEW_FRAMES: u32 = 512;
const MAX_DUPLICATES: u32 = 32;
const MAX_DURATION_MS: u32 = 600_000;
const MAX_CYCLES: f64 = 64.0;
const MAX_SCALE: f64 = 16.0;

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct AddFramesParams {
    /// Ruta del archivo `.aseprite` a modificar.
    pub filename: String,
    /// Cuántos frames se añaden al final, de 1 a 512.
    pub count: u32,
    /// Duración de cada frame nuevo, en milisegundos. Vacío: la que pone Aseprite.
    #[serde(default)]
    pub duration_ms: Option<u32>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct DeleteFramesParams {
    /// Ruta del archivo `.aseprite` a modificar.
    pub filename: String,
    /// Primer frame a borrar, en base 1.
    pub start_frame: u32,
    /// Último frame del rango. Vacío: solo `start_frame`. `0`: hasta el último. Siempre queda al menos un frame.
    #[serde(default)]
    pub end_frame: Option<u32>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct FrameDurationParams {
    /// Ruta del archivo `.aseprite` a modificar.
    pub filename: String,
    /// Duración en milisegundos, de 1 a 600000.
    pub duration_ms: u32,
    /// Primer frame del rango. Vacío, junto con `end_frame`: todos los frames.
    #[serde(default)]
    pub start_frame: Option<u32>,
    /// Último frame. Vacío: solo `start_frame`, o todos si ese también falta. `0`: hasta el último.
    #[serde(default)]
    pub end_frame: Option<u32>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct DuplicateFramesParams {
    /// Ruta del archivo `.aseprite` a modificar.
    pub filename: String,
    /// Primer frame del rango que se copia, en base 1.
    pub start_frame: u32,
    /// Último frame del rango. Vacío: solo `start_frame`. `0`: hasta el último.
    #[serde(default)]
    pub end_frame: Option<u32>,
    /// Cuántas veces se añade el rango al final. Por defecto 1, como máximo 32.
    #[serde(default)]
    pub times: Option<u32>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct CopyFramesParams {
    /// Ruta del archivo `.aseprite` a modificar.
    pub filename: String,
    /// Frame del que se copian los cels, en base 1.
    pub source_frame: u32,
    /// Frame de destino. Vacío: se añade un frame nuevo al final.
    #[serde(default)]
    pub target_frame: Option<u32>,
    /// Si se indica, el destino es el rango `target_frame`..=`end_frame`. `0`: hasta el último.
    #[serde(default)]
    pub end_frame: Option<u32>,
    /// Capas a copiar. Vacío: todas las que no son grupos, también las anidadas.
    #[serde(default)]
    pub layers: Option<Vec<String>>,
    /// Si es `true`, sustituye el cel de destino. Por defecto `true`.
    #[serde(default)]
    pub overwrite: Option<bool>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct SetTagParams {
    /// Ruta del archivo `.aseprite` a modificar.
    pub filename: String,
    /// Nombre de la etiqueta. Si ya existe, se actualiza.
    pub name: String,
    /// Primer frame de la etiqueta. Obligatorio salvo al borrar.
    #[serde(default)]
    pub from_frame: Option<u32>,
    /// Último frame. Vacío: solo `from_frame`. `0`: hasta el último.
    #[serde(default)]
    pub to_frame: Option<u32>,
    /// `forward`, `reverse`, `pingpong` o `pingpong_reverse`. Por defecto `forward`.
    #[serde(default)]
    pub direction: Option<String>,
    /// Si es `true`, borra la etiqueta y no usa el rango.
    #[serde(default)]
    pub delete: Option<bool>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct PlaceCelParams {
    /// Ruta del archivo `.aseprite` a modificar.
    pub filename: String,
    /// Capa del cel. No puede ser un grupo.
    pub layer: String,
    /// Frame en base 1.
    pub frame: u32,
    /// Columna del cel. Tiene que ir con `y`.
    #[serde(default)]
    pub x: Option<i32>,
    /// Fila del cel. Tiene que ir con `x`.
    #[serde(default)]
    pub y: Option<i32>,
    /// Opacidad del cel, de 0 a 255. No es la opacidad de la capa.
    #[serde(default)]
    pub opacity: Option<u32>,
    /// Crea el cel si no existe, copiándolo de `source_frame` o vacío.
    #[serde(default)]
    pub create: Option<bool>,
    /// Borra el cel. No lo combines con posición, opacidad ni `create`.
    #[serde(default)]
    pub clear: Option<bool>,
    /// Frame del que se copia la imagen al crear el cel.
    #[serde(default)]
    pub source_frame: Option<u32>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct OffsetCelsParams {
    /// Ruta del archivo `.aseprite` a modificar.
    pub filename: String,
    /// Capa cuyos cels se desplazan.
    pub layer: String,
    /// Primer frame del rango, en base 1.
    pub start_frame: u32,
    /// Último frame. Vacío: solo `start_frame`. `0`: hasta el último.
    #[serde(default)]
    pub end_frame: Option<u32>,
    /// Desplazamiento horizontal, en píxeles. Se suma a la posición actual.
    pub dx: i32,
    /// Desplazamiento vertical, en píxeles. Se suma a la posición actual.
    pub dy: i32,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct TweenCelsParams {
    /// Ruta del archivo `.aseprite` a modificar.
    pub filename: String,
    /// Capa del cel.
    pub layer: String,
    /// `position`, `opacity` o `scale`.
    pub kind: String,
    /// Primer frame del rango, en base 1.
    pub start_frame: u32,
    /// Último frame. `0`: hasta el último.
    pub end_frame: u32,
    /// Curva: `linear`, `ease_in`, `ease_out`, `ease_in_out` o `smoothstep`. Por defecto `smoothstep`.
    #[serde(default)]
    pub easing: Option<String>,
    /// Columna inicial. Solo con `position`.
    #[serde(default)]
    pub start_x: Option<i32>,
    /// Fila inicial. Solo con `position`.
    #[serde(default)]
    pub start_y: Option<i32>,
    /// Columna final. Solo con `position`.
    #[serde(default)]
    pub end_x: Option<i32>,
    /// Fila final. Solo con `position`.
    #[serde(default)]
    pub end_y: Option<i32>,
    /// Opacidad inicial, de 0 a 255. Solo con `opacity`.
    #[serde(default)]
    pub start_opacity: Option<u32>,
    /// Opacidad final, de 0 a 255. Solo con `opacity`.
    #[serde(default)]
    pub end_opacity: Option<u32>,
    /// Escala inicial, mayor que 0 y como máximo 16. Solo con `scale`.
    #[serde(default)]
    pub start_scale: Option<f64>,
    /// Escala final, mayor que 0 y como máximo 16. Solo con `scale`.
    #[serde(default)]
    pub end_scale: Option<f64>,
    /// `center` mantiene el centro. `topleft` mantiene la esquina. Por defecto `center`.
    #[serde(default)]
    pub anchor: Option<String>,
    /// Crea los cels que falten copiando `source_frame`. Por defecto `false`.
    #[serde(default)]
    pub create: Option<bool>,
    /// Frame del que se copia la imagen al crear un cel. Vacío: `start_frame`.
    #[serde(default)]
    pub source_frame: Option<u32>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct OscillateCelsParams {
    /// Ruta del archivo `.aseprite` a modificar.
    pub filename: String,
    /// Capa del cel.
    pub layer: String,
    /// Primer frame del rango, en base 1.
    pub start_frame: u32,
    /// Último frame. `0`: hasta el último.
    pub end_frame: u32,
    /// Amplitud horizontal de la onda, en píxeles.
    #[serde(default)]
    pub amplitude_x: Option<i32>,
    /// Amplitud vertical de la onda, en píxeles.
    #[serde(default)]
    pub amplitude_y: Option<i32>,
    /// Vueltas a lo largo del rango. Por defecto 1.
    #[serde(default)]
    pub cycles: Option<f64>,
    /// Fase inicial, en grados. Por defecto 0.
    #[serde(default)]
    pub phase_deg: Option<f64>,
    /// Crea los cels que falten. Por defecto `false`.
    #[serde(default)]
    pub create: Option<bool>,
    /// Frame del que se copia la imagen al crear un cel. Vacío: `start_frame`.
    #[serde(default)]
    pub source_frame: Option<u32>,
}

#[tool_router(router = animation_router, vis = "pub(crate)")]
impl AsepriteMcpServer {
    #[tool(
        name = "add_frames",
        description = "Añade frames al final del sprite. count va de 1 a 512. duration_ms fija la duración de los frames nuevos; si falta, se queda la que asigna Aseprite.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn add_frames(
        &self,
        Parameters(params): Parameters<AddFramesParams>,
    ) -> Result<CallToolResult, McpError> {
        let script = match add_frames_script(params.count, params.duration_ms) {
            Ok(script) => script,
            Err(message) => return tool_error(message),
        };
        self.run_lua(
            &params.filename,
            "add_frames",
            &params.count.to_string(),
            script,
            true,
            format!("Frames añadidos en '{}'", params.filename),
        )
        .await
    }

    #[tool(
        name = "delete_frames",
        description = "Borra un frame o un rango inclusivo. end_frame vacío borra solo start_frame, y 0 llega hasta el último. El sprite conserva al menos un frame.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn delete_frames(
        &self,
        Parameters(params): Parameters<DeleteFramesParams>,
    ) -> Result<CallToolResult, McpError> {
        let script = match delete_frames_script(params.start_frame, params.end_frame) {
            Ok(script) => script,
            Err(message) => return tool_error(message),
        };
        self.run_lua(
            &params.filename,
            "delete_frames",
            &params.start_frame.to_string(),
            script,
            true,
            format!("Frames borrados en '{}'", params.filename),
        )
        .await
    }

    #[tool(
        name = "set_frame_duration",
        description = "Cambia la duración de los frames, en milisegundos. Sin start_frame ni end_frame afecta a todos. end_frame en 0 llega hasta el último frame.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true
        )
    )]
    async fn set_frame_duration(
        &self,
        Parameters(params): Parameters<FrameDurationParams>,
    ) -> Result<CallToolResult, McpError> {
        let script = match duration_script(params.duration_ms, params.start_frame, params.end_frame)
        {
            Ok(script) => script,
            Err(message) => return tool_error(message),
        };
        self.run_lua(
            &params.filename,
            "set_frame_duration",
            &params.duration_ms.to_string(),
            script,
            true,
            format!("Duración actualizada en '{}'", params.filename),
        )
        .await
    }

    #[tool(
        name = "duplicate_frames",
        description = "Copia un rango de frames y lo añade al final, las veces que indique times (1 a 32). El contenido copiado es el del rango, no una mezcla con el último frame.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn duplicate_frames(
        &self,
        Parameters(params): Parameters<DuplicateFramesParams>,
    ) -> Result<CallToolResult, McpError> {
        let script = match duplicate_script(
            params.start_frame,
            params.end_frame,
            params.times.unwrap_or(1),
        ) {
            Ok(script) => script,
            Err(message) => return tool_error(message),
        };
        self.run_lua(
            &params.filename,
            "duplicate_frames",
            &params.start_frame.to_string(),
            script,
            true,
            format!("Frames duplicados en '{}'", params.filename),
        )
        .await
    }

    #[tool(
        name = "copy_frames",
        description = "Copia los cels de un frame. Sin target_frame añade un frame al final. Con target_frame y end_frame rellena ese rango. layers limita las capas; si falta, copia todas, también las que están dentro de un grupo.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn copy_frames(
        &self,
        Parameters(params): Parameters<CopyFramesParams>,
    ) -> Result<CallToolResult, McpError> {
        let script = match copy_script(&CopySpec {
            source: params.source_frame,
            target: params.target_frame,
            end: params.end_frame,
            layers: params.layers.as_deref().unwrap_or(&[]),
            overwrite: params.overwrite.unwrap_or(true),
        }) {
            Ok(script) => script,
            Err(message) => return tool_error(message),
        };
        self.run_lua(
            &params.filename,
            "copy_frames",
            &params.source_frame.to_string(),
            script,
            true,
            format!("Frames copiados en '{}'", params.filename),
        )
        .await
    }

    #[tool(
        name = "set_tag",
        description = "Crea o actualiza una etiqueta de animación. direction admite forward, reverse, pingpong y pingpong_reverse. Con delete borra la etiqueta por nombre y no usa el rango.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true
        )
    )]
    async fn set_tag(
        &self,
        Parameters(params): Parameters<SetTagParams>,
    ) -> Result<CallToolResult, McpError> {
        let script = match tag_script(&TagSpec {
            name: &params.name,
            from_frame: params.from_frame,
            to_frame: params.to_frame,
            direction: params.direction.as_deref(),
            delete: params.delete.unwrap_or(false),
        }) {
            Ok(script) => script,
            Err(message) => return tool_error(message),
        };
        self.run_lua(
            &params.filename,
            "set_tag",
            params.name.trim(),
            script,
            true,
            format!("Etiqueta actualizada en '{}'", params.filename),
        )
        .await
    }

    #[tool(
        name = "place_cel",
        description = "Coloca un cel: x e y cambian su posición, opacity su opacidad (0 a 255) y create lo crea si falta. clear lo borra. La opacidad de la capa se cambia con set_layer_props, no aquí.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true
        )
    )]
    async fn place_cel(
        &self,
        Parameters(params): Parameters<PlaceCelParams>,
    ) -> Result<CallToolResult, McpError> {
        let script = match place_script(&PlaceSpec {
            layer: &params.layer,
            frame: params.frame,
            x: params.x,
            y: params.y,
            opacity: params.opacity,
            create: params.create.unwrap_or(false),
            clear: params.clear.unwrap_or(false),
            source: params.source_frame,
        }) {
            Ok(script) => script,
            Err(message) => return tool_error(message),
        };
        self.run_lua(
            &params.filename,
            "place_cel",
            params.layer.trim(),
            script,
            true,
            format!("Cel actualizado en '{}'", params.filename),
        )
        .await
    }

    #[tool(
        name = "offset_cels",
        description = "Suma dx y dy a la posición de los cels de una capa en un rango de frames. Los cels que no existen se saltan. Volver a llamarla acumula el desplazamiento.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn offset_cels(
        &self,
        Parameters(params): Parameters<OffsetCelsParams>,
    ) -> Result<CallToolResult, McpError> {
        let script = match offset_script(
            &params.layer,
            params.start_frame,
            params.end_frame,
            params.dx,
            params.dy,
        ) {
            Ok(script) => script,
            Err(message) => return tool_error(message),
        };
        self.run_lua(
            &params.filename,
            "offset_cels",
            params.layer.trim(),
            script,
            true,
            format!("Cels desplazados en '{}'", params.filename),
        )
        .await
    }

    #[tool(
        name = "tween_cels",
        description = "Interpola un cel entre dos frames. kind=position mueve de una esquina a otra, kind=opacity funde la opacidad y kind=scale cambia el tamaño. easing acepta linear, ease_in, ease_out, ease_in_out y smoothstep.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true
        )
    )]
    async fn tween_cels(
        &self,
        Parameters(params): Parameters<TweenCelsParams>,
    ) -> Result<CallToolResult, McpError> {
        let script = match tween_script(&TweenSpec {
            layer: &params.layer,
            kind: &params.kind,
            start_frame: params.start_frame,
            end_frame: params.end_frame,
            easing: params.easing.as_deref(),
            start_x: params.start_x,
            start_y: params.start_y,
            end_x: params.end_x,
            end_y: params.end_y,
            start_opacity: params.start_opacity,
            end_opacity: params.end_opacity,
            start_scale: params.start_scale,
            end_scale: params.end_scale,
            anchor: params.anchor.as_deref(),
            create: params.create.unwrap_or(false),
            source: params.source_frame,
        }) {
            Ok(script) => script,
            Err(message) => return tool_error(message),
        };
        self.run_lua(
            &params.filename,
            "tween_cels",
            params.kind.trim(),
            script,
            true,
            format!("Interpolación aplicada en '{}'", params.filename),
        )
        .await
    }

    #[tool(
        name = "oscillate_cels",
        description = "Mueve el cel con una onda seno a lo largo del rango. amplitude_x y amplitude_y son píxeles, cycles las vueltas y phase_deg la fase. El desplazamiento se suma a la posición actual.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn oscillate_cels(
        &self,
        Parameters(params): Parameters<OscillateCelsParams>,
    ) -> Result<CallToolResult, McpError> {
        let script = match oscillate_script(&OscillateSpec {
            layer: &params.layer,
            start_frame: params.start_frame,
            end_frame: params.end_frame,
            amplitude_x: params.amplitude_x.unwrap_or(0),
            amplitude_y: params.amplitude_y.unwrap_or(0),
            cycles: params.cycles.unwrap_or(1.0),
            phase_deg: params.phase_deg.unwrap_or(0.0),
            create: params.create.unwrap_or(false),
            source: params.source_frame,
        }) {
            Ok(script) => script,
            Err(message) => return tool_error(message),
        };
        self.run_lua(
            &params.filename,
            "oscillate_cels",
            params.layer.trim(),
            script,
            true,
            format!("Oscilación aplicada en '{}'", params.filename),
        )
        .await
    }
}

struct CopySpec<'a> {
    source: u32,
    target: Option<u32>,
    end: Option<u32>,
    layers: &'a [String],
    overwrite: bool,
}

struct TagSpec<'a> {
    name: &'a str,
    from_frame: Option<u32>,
    to_frame: Option<u32>,
    direction: Option<&'a str>,
    delete: bool,
}

struct PlaceSpec<'a> {
    layer: &'a str,
    frame: u32,
    x: Option<i32>,
    y: Option<i32>,
    opacity: Option<u32>,
    create: bool,
    clear: bool,
    source: Option<u32>,
}

struct TweenSpec<'a> {
    layer: &'a str,
    kind: &'a str,
    start_frame: u32,
    end_frame: u32,
    easing: Option<&'a str>,
    start_x: Option<i32>,
    start_y: Option<i32>,
    end_x: Option<i32>,
    end_y: Option<i32>,
    start_opacity: Option<u32>,
    end_opacity: Option<u32>,
    start_scale: Option<f64>,
    end_scale: Option<f64>,
    anchor: Option<&'a str>,
    create: bool,
    source: Option<u32>,
}

struct OscillateSpec<'a> {
    layer: &'a str,
    start_frame: u32,
    end_frame: u32,
    amplitude_x: i32,
    amplitude_y: i32,
    cycles: f64,
    phase_deg: f64,
    create: bool,
    source: Option<u32>,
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

fn frame_start(frame: u32) -> Result<u32, String> {
    if frame == 0 {
        Err("El frame empieza en 1".to_string())
    } else {
        Ok(frame)
    }
}

fn inclusive_range(start: u32, end: Option<u32>) -> Result<(u32, u32), String> {
    let start = frame_start(start)?;
    match end {
        None => Ok((start, start)),
        Some(0) => Ok((start, 0)),
        Some(end) if end < start => Err("El rango de frames está invertido".to_string()),
        Some(end) => Ok((start, end)),
    }
}

fn duration_bounds(start: Option<u32>, end: Option<u32>) -> Result<(u32, u32), String> {
    match (start, end) {
        (None, None) => Ok((1, 0)),
        (None, Some(_)) => Err("Indica el frame inicial del rango".to_string()),
        (Some(start), end) => inclusive_range(start, end),
    }
}

fn require_layer(layer: &str) -> Result<&str, String> {
    let layer = layer.trim();
    if layer.is_empty() {
        Err("Indica la capa".to_string())
    } else {
        Ok(layer)
    }
}

fn require_name(name: &str) -> Result<&str, String> {
    let name = name.trim();
    if name.is_empty() {
        Err("Indica el nombre de la etiqueta".to_string())
    } else {
        Ok(name)
    }
}

fn opacity_of(value: u32) -> Result<u32, String> {
    if value > 255 {
        Err("La opacidad debe estar entre 0 y 255".to_string())
    } else {
        Ok(value)
    }
}

fn finite_number(value: f64, label: &str) -> Result<f64, String> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(format!("{label} tiene que ser un número finito"))
    }
}

fn lua_bool(value: bool) -> &'static str {
    if value { "true" } else { "false" }
}

fn save_script(body: &str) -> String {
    format!(
        "{body}\n\
spr:saveAs(spr.filename)\n\
print(\"OK\")\n"
    )
}

fn add_frames_script(count: u32, duration_ms: Option<u32>) -> Result<String, String> {
    if !(1..=MAX_NEW_FRAMES).contains(&count) {
        return Err(format!("count debe estar entre 1 y {MAX_NEW_FRAMES}"));
    }
    let duration = match duration_ms {
        None => String::new(),
        Some(0) => return Err("La duración debe estar entre 1 y 600000 milisegundos".to_string()),
        Some(ms) if ms > MAX_DURATION_MS => {
            return Err("La duración debe estar entre 1 y 600000 milisegundos".to_string());
        }
        Some(ms) => format!("spr.frames[#spr.frames].duration = {ms} / 1000.0"),
    };
    let count = count.to_string();
    Ok(save_script(&fill(
        "local spr = app.activeSprite\n\
if not spr then print(\"ERROR:No hay un sprite activo\") return end\n\
app.transaction(function()\n\
    for _ = 1, @@COUNT@@ do\n\
        spr:newFrame()\n\
        @@DURATION@@\n\
    end\n\
end)",
        &[("COUNT", count.as_str()), ("DURATION", duration.as_str())],
    )))
}

fn delete_frames_script(start: u32, end: Option<u32>) -> Result<String, String> {
    let (start, end) = inclusive_range(start, end)?;
    let start = start.to_string();
    let end = end.to_string();
    Ok(save_script(&fill(
        "local spr = app.activeSprite\n\
if not spr then print(\"ERROR:No hay un sprite activo\") return end\n\
local start_idx = @@START@@\n\
local end_idx = @@END@@\n\
if end_idx < 1 then end_idx = #spr.frames end\n\
if start_idx < 1 or end_idx > #spr.frames or start_idx > end_idx then\n\
    print(\"ERROR:El rango de frames está fuera de rango\")\n\
    return\n\
end\n\
if end_idx - start_idx + 1 >= #spr.frames then\n\
    print(\"ERROR:Tiene que quedar al menos un frame\")\n\
    return\n\
end\n\
app.transaction(function()\n\
    for i = end_idx, start_idx, -1 do\n\
        spr:deleteFrame(spr.frames[i])\n\
    end\n\
end)",
        &[("START", start.as_str()), ("END", end.as_str())],
    )))
}

fn duration_script(
    duration_ms: u32,
    start: Option<u32>,
    end: Option<u32>,
) -> Result<String, String> {
    if !(1..=MAX_DURATION_MS).contains(&duration_ms) {
        return Err("La duración debe estar entre 1 y 600000 milisegundos".to_string());
    }
    let (start, end) = duration_bounds(start, end)?;
    let start = start.to_string();
    let end = end.to_string();
    let ms = duration_ms.to_string();
    Ok(save_script(&fill(
        "local spr = app.activeSprite\n\
if not spr then print(\"ERROR:No hay un sprite activo\") return end\n\
local start_idx = @@START@@\n\
local end_idx = @@END@@\n\
if end_idx < 1 then end_idx = #spr.frames end\n\
if start_idx < 1 or end_idx > #spr.frames or start_idx > end_idx then\n\
    print(\"ERROR:El rango de frames está fuera de rango\")\n\
    return\n\
end\n\
app.transaction(function()\n\
    for i = start_idx, end_idx do\n\
        spr.frames[i].duration = @@MS@@ / 1000.0\n\
    end\n\
end)",
        &[
            ("START", start.as_str()),
            ("END", end.as_str()),
            ("MS", ms.as_str()),
        ],
    )))
}

fn duplicate_script(start: u32, end: Option<u32>, times: u32) -> Result<String, String> {
    if !(1..=MAX_DUPLICATES).contains(&times) {
        return Err(format!("times debe estar entre 1 y {MAX_DUPLICATES}"));
    }
    let (start, end) = inclusive_range(start, end)?;
    let start = start.to_string();
    let end = end.to_string();
    let times = times.to_string();
    Ok(save_script(&fill(
        "local spr = app.activeSprite\n\
if not spr then print(\"ERROR:No hay un sprite activo\") return end\n\
local start_idx = @@START@@\n\
local end_idx = @@END@@\n\
if end_idx < 1 then end_idx = #spr.frames end\n\
if start_idx < 1 or end_idx > #spr.frames or start_idx > end_idx then\n\
    print(\"ERROR:El rango de frames está fuera de rango\")\n\
    return\n\
end\n\
local function wipe(frame)\n\
    local function walk(parent)\n\
        for _, lyr in ipairs(parent.layers) do\n\
            if lyr.isGroup then walk(lyr)\n\
            else\n\
                local cel = lyr:cel(frame)\n\
                if cel then spr:deleteCel(cel) end\n\
            end\n\
        end\n\
    end\n\
    walk(spr)\n\
end\n\
local function copy_onto(src, dst)\n\
    local function walk(parent)\n\
        for _, lyr in ipairs(parent.layers) do\n\
            if lyr.isGroup then walk(lyr)\n\
            else\n\
                local cel = lyr:cel(src)\n\
                if cel then spr:newCel(lyr, dst, cel.image:clone(), cel.position) end\n\
            end\n\
        end\n\
    end\n\
    walk(spr)\n\
end\n\
app.transaction(function()\n\
    for _ = 1, @@TIMES@@ do\n\
        for fi = start_idx, end_idx do\n\
            local src = spr.frames[fi]\n\
            spr:newFrame()\n\
            local dst = spr.frames[#spr.frames]\n\
            wipe(dst)\n\
            copy_onto(src, dst)\n\
        end\n\
    end\n\
end)",
        &[
            ("START", start.as_str()),
            ("END", end.as_str()),
            ("TIMES", times.as_str()),
        ],
    )))
}

fn copy_script(spec: &CopySpec<'_>) -> Result<String, String> {
    let source = frame_start(spec.source)?;
    let (mode, target, end) = match (spec.target, spec.end) {
        (None, Some(_)) => {
            return Err("Indica target_frame para copiar sobre un rango".to_string());
        }
        (None, None) => ("append", 0, 0),
        (Some(target), end) => {
            let (target, end) = inclusive_range(target, end)?;
            ("range", target, end)
        }
    };
    for layer in spec.layers {
        require_layer(layer)?;
    }
    let names = lua_name_list(spec.layers);
    let source = source.to_string();
    let target = target.to_string();
    let end = end.to_string();
    let overwrite = lua_bool(spec.overwrite);
    Ok(save_script(&fill(
        "@@FIND@@\n\
local spr = app.activeSprite\n\
if not spr then print(\"ERROR:No hay un sprite activo\") return end\n\
local src_idx = @@SOURCE@@\n\
if src_idx < 1 or src_idx > #spr.frames then\n\
    print(\"ERROR:El frame de origen está fuera de rango\")\n\
    return\n\
end\n\
local mode = \"@@MODE@@\"\n\
local start_idx = @@TARGET@@\n\
local end_idx = @@END@@\n\
if mode == \"range\" then\n\
    if end_idx < 1 then end_idx = #spr.frames end\n\
    if start_idx < 1 or end_idx > #spr.frames or start_idx > end_idx then\n\
        print(\"ERROR:El rango de frames está fuera de rango\")\n\
        return\n\
    end\n\
end\n\
local function add_layer(layer, into)\n\
    if layer.isGroup then\n\
        for _, child in ipairs(layer.layers) do add_layer(child, into) end\n\
    else\n\
        table.insert(into, layer)\n\
    end\n\
end\n\
local targets = {}\n\
@@SELECT@@\n\
if #targets == 0 then print(\"ERROR:No hay una capa de imagen\") return end\n\
local function put(layer, src_frame, dst_frame)\n\
    local src = layer:cel(src_frame)\n\
    local dst = layer:cel(dst_frame)\n\
    if dst and not @@OVERWRITE@@ then return end\n\
    if dst then spr:deleteCel(dst) end\n\
    if src then spr:newCel(layer, dst_frame, src.image:clone(), src.position) end\n\
end\n\
app.transaction(function()\n\
    local src_frame = spr.frames[src_idx]\n\
    if mode == \"append\" then\n\
        spr:newFrame()\n\
        local dst = spr.frames[#spr.frames]\n\
        for _, layer in ipairs(targets) do\n\
            local cel = layer:cel(dst)\n\
            if cel then spr:deleteCel(cel) end\n\
            put(layer, src_frame, dst)\n\
        end\n\
    else\n\
        for fi = start_idx, end_idx do\n\
            if fi ~= src_idx then\n\
                local dst = spr.frames[fi]\n\
                for _, layer in ipairs(targets) do put(layer, src_frame, dst) end\n\
            end\n\
        end\n\
    end\n\
end)",
        &[
            ("FIND", FIND_LAYER),
            ("SOURCE", source.as_str()),
            ("MODE", mode),
            ("TARGET", target.as_str()),
            ("END", end.as_str()),
            ("SELECT", names.as_str()),
            ("OVERWRITE", overwrite),
        ],
    )))
}

fn lua_name_list(layers: &[String]) -> String {
    if layers.is_empty() {
        return "for _, layer in ipairs(spr.layers) do add_layer(layer, targets) end".to_string();
    }
    let names = layers
        .iter()
        .map(|name| format!("\"{}\"", lua_escape(name.trim())))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "local names = {{ {names} }}\n\
for _, name in ipairs(names) do\n\
    local found = find_layer(spr, name)\n\
    if not found then print(\"ERROR:No se encontró la capa\") return end\n\
    add_layer(found, targets)\n\
end"
    )
}

fn direction_constant(direction: Option<&str>) -> Result<&'static str, String> {
    match direction
        .unwrap_or("forward")
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "forward" | "adelante" | "normal" => Ok("AniDir.FORWARD"),
        "reverse" | "reversa" | "atras" | "atrás" => Ok("AniDir.REVERSE"),
        "pingpong" | "ping-pong" | "ping_pong" => Ok("AniDir.PING_PONG"),
        "pingpong_reverse" | "ping-pong-reverse" | "pingpong inverso" | "inverso" => {
            Ok("AniDir.PING_PONG_REVERSE")
        }
        other => Err(format!(
            "Dirección desconocida '{other}'. Usa forward, reverse, pingpong o pingpong_reverse"
        )),
    }
}

fn tag_script(spec: &TagSpec<'_>) -> Result<String, String> {
    let name = require_name(spec.name)?;
    let escaped = lua_escape(name);
    if spec.delete {
        return Ok(save_script(&fill(
            "local spr = app.activeSprite\n\
if not spr then print(\"ERROR:No hay un sprite activo\") return end\n\
local target = nil\n\
for _, tag in ipairs(spr.tags) do\n\
    if tag.name == \"@@NAME@@\" then target = tag break end\n\
end\n\
if not target then print(\"ERROR:No se encontró la etiqueta\") return end\n\
app.transaction(function()\n\
    spr:deleteTag(target)\n\
end)",
            &[("NAME", escaped.as_str())],
        )));
    }
    let from = spec
        .from_frame
        .ok_or_else(|| "Indica from_frame para crear la etiqueta".to_string())?;
    let (from, to) = inclusive_range(from, spec.to_frame)?;
    let direction = direction_constant(spec.direction)?;
    let from = from.to_string();
    let to = to.to_string();
    Ok(save_script(&fill(
        "local spr = app.activeSprite\n\
if not spr then print(\"ERROR:No hay un sprite activo\") return end\n\
local start_idx = @@FROM@@\n\
local end_idx = @@TO@@\n\
if end_idx < 1 then end_idx = #spr.frames end\n\
if start_idx < 1 or end_idx > #spr.frames or start_idx > end_idx then\n\
    print(\"ERROR:El rango de frames está fuera de rango\")\n\
    return\n\
end\n\
app.transaction(function()\n\
    local tag = nil\n\
    for _, item in ipairs(spr.tags) do\n\
        if item.name == \"@@NAME@@\" then tag = item break end\n\
    end\n\
    if not tag then\n\
        tag = spr:newTag(start_idx, end_idx)\n\
    else\n\
        tag.fromFrame = spr.frames[start_idx]\n\
        tag.toFrame = spr.frames[end_idx]\n\
    end\n\
    tag.name = \"@@NAME@@\"\n\
    tag.aniDir = @@DIR@@\n\
end)",
        &[
            ("FROM", from.as_str()),
            ("TO", to.as_str()),
            ("NAME", escaped.as_str()),
            ("DIR", direction),
        ],
    )))
}

fn place_script(spec: &PlaceSpec<'_>) -> Result<String, String> {
    let layer = require_layer(spec.layer)?;
    let frame = frame_start(spec.frame)?;
    if let Some(source) = spec.source {
        frame_start(source)?;
    }
    if spec.clear && (spec.x.is_some() || spec.y.is_some() || spec.opacity.is_some() || spec.create)
    {
        return Err("Para borrar el cel no indiques posición, opacidad ni create".to_string());
    }
    if spec.x.is_some() != spec.y.is_some() {
        return Err("x e y tienen que ir juntos".to_string());
    }
    if let Some(opacity) = spec.opacity {
        opacity_of(opacity)?;
    }
    if !spec.clear && spec.x.is_none() && spec.opacity.is_none() && !spec.create {
        return Err("Indica una posición, una opacidad o create".to_string());
    }
    let escaped = lua_escape(layer);
    let frame = frame.to_string();
    if spec.clear {
        return Ok(save_script(&fill(
            "@@FIND@@\n\
local spr = app.activeSprite\n\
if not spr then print(\"ERROR:No hay un sprite activo\") return end\n\
local idx = @@FRAME@@\n\
if idx < 1 or idx > #spr.frames then print(\"ERROR:El frame está fuera de rango\") return end\n\
local target = find_layer(spr, \"@@LAYER@@\")\n\
if not target then print(\"ERROR:No se encontró la capa\") return end\n\
if target.isGroup then print(\"ERROR:No se puede animar un grupo\") return end\n\
app.transaction(function()\n\
    local cel = target:cel(spr.frames[idx])\n\
    if cel then spr:deleteCel(cel) end\n\
end)",
            &[
                ("FIND", FIND_LAYER),
                ("FRAME", frame.as_str()),
                ("LAYER", escaped.as_str()),
            ],
        )));
    }
    let set_pos = lua_bool(spec.x.is_some());
    let x = spec.x.unwrap_or(0).to_string();
    let y = spec.y.unwrap_or(0).to_string();
    let set_opacity = lua_bool(spec.opacity.is_some());
    let opacity = spec.opacity.unwrap_or(255).to_string();
    let create = lua_bool(spec.create);
    let source = match spec.source {
        Some(frame) => frame.to_string(),
        None => "nil".to_string(),
    };
    Ok(save_script(&fill(
        "@@FIND@@\n\
local spr = app.activeSprite\n\
if not spr then print(\"ERROR:No hay un sprite activo\") return end\n\
local idx = @@FRAME@@\n\
if idx < 1 or idx > #spr.frames then print(\"ERROR:El frame está fuera de rango\") return end\n\
local source_idx = @@SOURCE@@\n\
if source_idx and (source_idx < 1 or source_idx > #spr.frames) then\n\
    print(\"ERROR:El frame de origen está fuera de rango\")\n\
    return\n\
end\n\
local target = find_layer(spr, \"@@LAYER@@\")\n\
if not target then print(\"ERROR:No se encontró la capa\") return end\n\
if target.isGroup then print(\"ERROR:No se puede animar un grupo\") return end\n\
local frame = spr.frames[idx]\n\
local cel = target:cel(frame)\n\
if not cel and not @@CREATE@@ then print(\"ERROR:No hay cel en esa capa y frame\") return end\n\
local failed = false\n\
app.transaction(function()\n\
    if not cel then\n\
        local img = nil\n\
        local pos = Point(0, 0)\n\
        if source_idx then\n\
            local src = target:cel(spr.frames[source_idx])\n\
            if src then\n\
                img = src.image:clone()\n\
                pos = src.position\n\
            end\n\
        end\n\
        if not img then\n\
            if target.isTilemap then failed = true return end\n\
            img = Image(spr.width, spr.height, spr.colorMode)\n\
        end\n\
        cel = spr:newCel(target, frame, img, pos)\n\
    end\n\
    if @@SET_POS@@ then cel.position = Point(@@X@@, @@Y@@) end\n\
    if @@SET_OP@@ then cel.opacity = @@OPACITY@@ end\n\
end)\n\
if failed then print(\"ERROR:No se puede crear un cel vacío en un tilemap\") return end",
        &[
            ("FIND", FIND_LAYER),
            ("FRAME", frame.as_str()),
            ("SOURCE", source.as_str()),
            ("LAYER", escaped.as_str()),
            ("CREATE", create),
            ("SET_POS", set_pos),
            ("X", x.as_str()),
            ("Y", y.as_str()),
            ("SET_OP", set_opacity),
            ("OPACITY", opacity.as_str()),
        ],
    )))
}

fn offset_script(
    layer: &str,
    start: u32,
    end: Option<u32>,
    dx: i32,
    dy: i32,
) -> Result<String, String> {
    let layer = require_layer(layer)?;
    if dx == 0 && dy == 0 {
        return Err("El desplazamiento no puede ser 0 en los dos ejes".to_string());
    }
    let (start, end) = inclusive_range(start, end)?;
    let escaped = lua_escape(layer);
    let start = start.to_string();
    let end = end.to_string();
    let dx = dx.to_string();
    let dy = dy.to_string();
    Ok(save_script(&fill(
        "@@FIND@@\n\
local spr = app.activeSprite\n\
if not spr then print(\"ERROR:No hay un sprite activo\") return end\n\
local target = find_layer(spr, \"@@LAYER@@\")\n\
if not target then print(\"ERROR:No se encontró la capa\") return end\n\
if target.isGroup then print(\"ERROR:No se puede animar un grupo\") return end\n\
local start_idx = @@START@@\n\
local end_idx = @@END@@\n\
if end_idx < 1 then end_idx = #spr.frames end\n\
if start_idx < 1 or end_idx > #spr.frames or start_idx > end_idx then\n\
    print(\"ERROR:El rango de frames está fuera de rango\")\n\
    return\n\
end\n\
app.transaction(function()\n\
    for fi = start_idx, end_idx do\n\
        local cel = target:cel(spr.frames[fi])\n\
        if cel then\n\
            local pos = cel.position\n\
            cel.position = Point(pos.x + @@DX@@, pos.y + @@DY@@)\n\
        end\n\
    end\n\
end)",
        &[
            ("FIND", FIND_LAYER),
            ("LAYER", escaped.as_str()),
            ("START", start.as_str()),
            ("END", end.as_str()),
            ("DX", dx.as_str()),
            ("DY", dy.as_str()),
        ],
    )))
}

fn easing_body(easing: Option<&str>) -> Result<&'static str, String> {
    match easing
        .unwrap_or("smoothstep")
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "linear" | "lineal" => Ok("return t"),
        "ease_in" | "ease-in" | "entrada" => Ok("return t * t"),
        "ease_out" | "ease-out" | "salida" => Ok("return 1 - (1 - t) * (1 - t)"),
        "ease_in_out" | "ease-in-out" | "suave" => Ok(
            "if t < 0.5 then return 2 * t * t end\n    local u = -2 * t + 2\n    return 1 - (u * u) / 2",
        ),
        "smoothstep" => Ok("return t * t * (3 - 2 * t)"),
        other => Err(format!(
            "Curva desconocida '{other}'. Usa linear, ease_in, ease_out, ease_in_out o smoothstep"
        )),
    }
}

fn tween_kind(kind: &str) -> Result<&'static str, String> {
    match kind.trim().to_ascii_lowercase().as_str() {
        "position" | "posicion" | "posición" => Ok("position"),
        "opacity" | "opacidad" => Ok("opacity"),
        "scale" | "escala" => Ok("scale"),
        other => Err(format!(
            "Tipo de interpolación desconocido '{other}'. Usa position, opacity o scale"
        )),
    }
}

fn scale_of(value: f64) -> Result<f64, String> {
    let value = finite_number(value, "La escala")?;
    if value <= 0.0 || value > MAX_SCALE {
        Err(format!(
            "La escala debe ser mayor que 0 y como máximo {MAX_SCALE}"
        ))
    } else {
        Ok(value)
    }
}

fn anchor_center(anchor: Option<&str>) -> Result<bool, String> {
    match anchor
        .unwrap_or("center")
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "center" | "centro" => Ok(true),
        "topleft" | "esquina" | "arriba-izquierda" => Ok(false),
        other => Err(format!("Ancla desconocida '{other}'. Usa center o topleft")),
    }
}

fn tween_script(spec: &TweenSpec<'_>) -> Result<String, String> {
    let layer = require_layer(spec.layer)?;
    let kind = tween_kind(spec.kind)?;
    let (start, end) = inclusive_range(spec.start_frame, Some(spec.end_frame))?;
    if let Some(source) = spec.source {
        frame_start(source)?;
    }
    let ease = easing_body(spec.easing)?;
    let (apply, scale_guard) = match kind {
        "position" => {
            let (Some(x0), Some(y0), Some(x1), Some(y1)) =
                (spec.start_x, spec.start_y, spec.end_x, spec.end_y)
            else {
                return Err("position necesita start_x, start_y, end_x y end_y".to_string());
            };
            (
                format!(
                    "local x = math.floor({x0} + ({x1} - {x0}) * e + 0.5)\n\
            local y = math.floor({y0} + ({y1} - {y0}) * e + 0.5)\n\
            if cel then cel.position = Point(x, y) end"
                ),
                String::new(),
            )
        }
        "opacity" => {
            let start = opacity_of(
                spec.start_opacity
                    .ok_or_else(|| "opacity necesita start_opacity y end_opacity".to_string())?,
            )?;
            let end = opacity_of(
                spec.end_opacity
                    .ok_or_else(|| "opacity necesita start_opacity y end_opacity".to_string())?,
            )?;
            (
                format!(
                    "local op = math.floor({start} + ({end} - {start}) * e + 0.5)\n\
            if op < 0 then op = 0 end\n\
            if op > 255 then op = 255 end\n\
            if cel then cel.opacity = op end"
                ),
                String::new(),
            )
        }
        "scale" => {
            let start = scale_of(
                spec.start_scale
                    .ok_or_else(|| "scale necesita start_scale y end_scale".to_string())?,
            )?;
            let end = scale_of(
                spec.end_scale
                    .ok_or_else(|| "scale necesita start_scale y end_scale".to_string())?,
            )?;
            let center = lua_bool(anchor_center(spec.anchor)?);
            (
                format!(
                    "local scale = {start} + ({end} - {start}) * e\n\
            local new_w = math.max(1, math.floor(base_w * scale + 0.5))\n\
            local new_h = math.max(1, math.floor(base_h * scale + 0.5))\n\
            if new_w * new_h > 1048576 then failed = true return end\n\
            if cel then spr:deleteCel(cel) cel = nil end\n\
            local img = base_img:clone()\n\
            img:resize(new_w, new_h)\n\
            local pos_x, pos_y = base_pos.x, base_pos.y\n\
            if {center} then\n\
                local cx = base_pos.x + base_w / 2\n\
                local cy = base_pos.y + base_h / 2\n\
                pos_x = math.floor(cx - new_w / 2 + 0.5)\n\
                pos_y = math.floor(cy - new_h / 2 + 0.5)\n\
            end\n\
            cel = spr:newCel(target, frame, img, Point(pos_x, pos_y))"
                ),
                "if not target.isImage then print(\"ERROR:La escala solo aplica a una capa de imagen\") return end\n\
local base_cel = target:cel(spr.frames[source_idx])\n\
if not base_cel then print(\"ERROR:No hay cel de origen\") return end\n\
local base_img = base_cel.image:clone()\n\
local base_w, base_h = base_img.width, base_img.height\n\
local base_pos = base_cel.position\n"
                    .to_string(),
            )
        }
        _ => unreachable!("tween_kind solo devuelve position, opacity o scale"),
    };
    let escaped = lua_escape(layer);
    let start = start.to_string();
    let end = end.to_string();
    let create = lua_bool(spec.create);
    let source = spec.source.unwrap_or(spec.start_frame).to_string();
    Ok(save_script(&fill(
        "@@FIND@@\n\
local spr = app.activeSprite\n\
if not spr then print(\"ERROR:No hay un sprite activo\") return end\n\
local target = find_layer(spr, \"@@LAYER@@\")\n\
if not target then print(\"ERROR:No se encontró la capa\") return end\n\
if target.isGroup then print(\"ERROR:No se puede animar un grupo\") return end\n\
local start_idx = @@START@@\n\
local end_idx = @@END@@\n\
if end_idx < 1 then end_idx = #spr.frames end\n\
if start_idx < 1 or end_idx > #spr.frames or start_idx > end_idx then\n\
    print(\"ERROR:El rango de frames está fuera de rango\")\n\
    return\n\
end\n\
local source_idx = @@SOURCE@@\n\
if source_idx < 1 or source_idx > #spr.frames then\n\
    print(\"ERROR:El frame de origen está fuera de rango\")\n\
    return\n\
end\n\
@@SCALE@@\
local function ease(t)\n\
    @@EASE@@\n\
end\n\
local failed = false\n\
local span = end_idx - start_idx\n\
app.transaction(function()\n\
    for fi = start_idx, end_idx do\n\
        local t = 0\n\
        if span > 0 then t = (fi - start_idx) / span end\n\
        local e = ease(t)\n\
        local frame = spr.frames[fi]\n\
        local cel = target:cel(frame)\n\
        if not cel and @@CREATE@@ then\n\
            local src = target:cel(spr.frames[source_idx])\n\
            if src then\n\
                cel = spr:newCel(target, frame, src.image:clone(), src.position)\n\
            elseif not target.isTilemap then\n\
                local img = Image(spr.width, spr.height, spr.colorMode)\n\
                cel = spr:newCel(target, frame, img, Point(0, 0))\n\
            end\n\
        end\n\
        @@APPLY@@\n\
    end\n\
end)\n\
if failed then print(\"ERROR:El cel escalado cubre demasiados píxeles\") return end",
        &[
            ("FIND", FIND_LAYER),
            ("LAYER", escaped.as_str()),
            ("START", start.as_str()),
            ("END", end.as_str()),
            ("SOURCE", source.as_str()),
            ("SCALE", scale_guard.as_str()),
            ("EASE", ease),
            ("CREATE", create),
            ("APPLY", apply.as_str()),
        ],
    )))
}

fn oscillate_script(spec: &OscillateSpec<'_>) -> Result<String, String> {
    let layer = require_layer(spec.layer)?;
    let (start, end) = inclusive_range(spec.start_frame, Some(spec.end_frame))?;
    if let Some(source) = spec.source {
        frame_start(source)?;
    }
    if spec.amplitude_x == 0 && spec.amplitude_y == 0 {
        return Err("Indica amplitude_x o amplitude_y distintos de 0".to_string());
    }
    let cycles = finite_number(spec.cycles, "cycles")?;
    if cycles == 0.0 || cycles.abs() > MAX_CYCLES {
        return Err(format!(
            "cycles debe ser distinto de 0 y como máximo {MAX_CYCLES}"
        ));
    }
    let phase = finite_number(spec.phase_deg, "phase_deg")?;
    let escaped = lua_escape(layer);
    let start = start.to_string();
    let end = end.to_string();
    let ax = spec.amplitude_x.to_string();
    let ay = spec.amplitude_y.to_string();
    let cycles = cycles.to_string();
    let phase = phase.to_string();
    let create = lua_bool(spec.create);
    let source = spec.source.unwrap_or(spec.start_frame).to_string();
    Ok(save_script(&fill(
        "@@FIND@@\n\
local spr = app.activeSprite\n\
if not spr then print(\"ERROR:No hay un sprite activo\") return end\n\
local target = find_layer(spr, \"@@LAYER@@\")\n\
if not target then print(\"ERROR:No se encontró la capa\") return end\n\
if target.isGroup then print(\"ERROR:No se puede animar un grupo\") return end\n\
local start_idx = @@START@@\n\
local end_idx = @@END@@\n\
if end_idx < 1 then end_idx = #spr.frames end\n\
if start_idx < 1 or end_idx > #spr.frames or start_idx > end_idx then\n\
    print(\"ERROR:El rango de frames está fuera de rango\")\n\
    return\n\
end\n\
local source_idx = @@SOURCE@@\n\
local phase = (@@PHASE@@) * math.pi / 180\n\
local span = end_idx - start_idx\n\
app.transaction(function()\n\
    for fi = start_idx, end_idx do\n\
        local t = 0\n\
        if span > 0 then t = (fi - start_idx) / span end\n\
        local angle = 2 * math.pi * @@CYCLES@@ * t + phase\n\
        local dx = math.floor(@@AX@@ * math.sin(angle) + 0.5)\n\
        local dy = math.floor(@@AY@@ * math.cos(angle) + 0.5)\n\
        local frame = spr.frames[fi]\n\
        local cel = target:cel(frame)\n\
        if not cel and @@CREATE@@ then\n\
            local src = target:cel(spr.frames[source_idx])\n\
            if src then\n\
                cel = spr:newCel(target, frame, src.image:clone(), src.position)\n\
            elseif not target.isTilemap then\n\
                local img = Image(spr.width, spr.height, spr.colorMode)\n\
                cel = spr:newCel(target, frame, img, Point(0, 0))\n\
            end\n\
        end\n\
        if cel then\n\
            local pos = cel.position\n\
            cel.position = Point(pos.x + dx, pos.y + dy)\n\
        end\n\
    end\n\
end)",
        &[
            ("FIND", FIND_LAYER),
            ("LAYER", escaped.as_str()),
            ("START", start.as_str()),
            ("END", end.as_str()),
            ("SOURCE", source.as_str()),
            ("PHASE", phase.as_str()),
            ("CYCLES", cycles.as_str()),
            ("AX", ax.as_str()),
            ("AY", ay.as_str()),
            ("CREATE", create),
        ],
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn closed(script: &str) {
        assert!(!script.contains("@@"), "{script}");
    }

    #[test]
    fn anadir_y_borrar_frames_rechaza_los_limites() {
        assert!(add_frames_script(0, None).is_err());
        let added = add_frames_script(2, Some(100)).unwrap();
        closed(&added);
        assert!(added.contains("newFrame()"));
        assert!(added.contains("100 / 1000.0"));
        assert!(delete_frames_script(0, None).is_err());
        let deleted = delete_frames_script(2, Some(4)).unwrap();
        closed(&deleted);
        assert!(deleted.contains("deleteFrame"));
        assert!(deleted.contains("al menos un frame"));
    }

    #[test]
    fn la_duracion_y_la_duplicacion_cubren_el_rango() {
        assert!(duration_script(0, None, None).is_err());
        let all = duration_script(80, None, None).unwrap();
        closed(&all);
        assert!(all.contains("end_idx < 1"));
        assert!(all.contains("80 / 1000.0"));
        assert!(duplicate_script(1, None, 0).is_err());
        let copied = duplicate_script(1, Some(2), 3).unwrap();
        closed(&copied);
        assert!(copied.contains("wipe(dst)"));
        assert!(copied.contains("for _ = 1, 3 do"));
    }

    #[test]
    fn copiar_y_etiquetar_no_dejan_el_texto_del_usuario_suelto() {
        assert!(
            copy_script(&CopySpec {
                source: 1,
                target: None,
                end: Some(3),
                layers: &[],
                overwrite: true,
            })
            .is_err()
        );
        let appended = copy_script(&CopySpec {
            source: 2,
            target: None,
            end: None,
            layers: &["Capa \"A\"".to_string()],
            overwrite: true,
        })
        .unwrap();
        closed(&appended);
        assert!(appended.contains("mode = \"append\""));
        assert!(appended.contains("Capa \\\"A\\\""));
        let removed = tag_script(&TagSpec {
            name: "idle",
            from_frame: None,
            to_frame: None,
            direction: None,
            delete: true,
        })
        .unwrap();
        closed(&removed);
        assert!(removed.contains("deleteTag"));
        assert!(!removed.contains("newTag"));
        let tagged = tag_script(&TagSpec {
            name: "run",
            from_frame: Some(1),
            to_frame: Some(4),
            direction: Some("ping-pong"),
            delete: false,
        })
        .unwrap();
        closed(&tagged);
        assert!(tagged.contains("AniDir.PING_PONG"));
        assert!(!tagged.contains("ping-pong"));
        assert!(direction_constant(Some("lado")).is_err());
    }

    #[test]
    fn colocar_desplazar_interpolar_y_oscilar_validan_antes_del_script() {
        assert!(
            place_script(&PlaceSpec {
                layer: "Heroe",
                frame: 1,
                x: Some(1),
                y: None,
                opacity: None,
                create: false,
                clear: false,
                source: None,
            })
            .is_err()
        );
        let cleared = place_script(&PlaceSpec {
            layer: "Heroe",
            frame: 2,
            x: None,
            y: None,
            opacity: None,
            create: false,
            clear: true,
            source: None,
        })
        .unwrap();
        closed(&cleared);
        assert!(cleared.contains("deleteCel"));
        assert!(!cleared.contains("Point("));
        assert!(offset_script("Heroe", 1, None, 0, 0).is_err());
        let moved = offset_script("Heroe", 1, Some(0), 3, -1).unwrap();
        closed(&moved);
        assert!(moved.contains("pos.x + 3"));
        assert!(
            tween_script(&TweenSpec {
                layer: "Heroe",
                kind: "position",
                start_frame: 1,
                end_frame: 4,
                easing: Some("no-existe"),
                start_x: Some(0),
                start_y: Some(0),
                end_x: Some(8),
                end_y: Some(0),
                start_opacity: None,
                end_opacity: None,
                start_scale: None,
                end_scale: None,
                anchor: None,
                create: false,
                source: None,
            })
            .is_err()
        );
        let tweened = tween_script(&TweenSpec {
            layer: "Heroe",
            kind: "posición",
            start_frame: 1,
            end_frame: 4,
            easing: Some("lineal"),
            start_x: Some(0),
            start_y: Some(1),
            end_x: Some(8),
            end_y: Some(1),
            start_opacity: None,
            end_opacity: None,
            start_scale: None,
            end_scale: None,
            anchor: None,
            create: false,
            source: None,
        })
        .unwrap();
        closed(&tweened);
        assert!(tweened.contains("return t"));
        assert!(tweened.contains("Point(x, y)"));
        assert!(
            oscillate_script(&OscillateSpec {
                layer: "Heroe",
                start_frame: 1,
                end_frame: 6,
                amplitude_x: 0,
                amplitude_y: 0,
                cycles: 1.0,
                phase_deg: 0.0,
                create: false,
                source: None,
            })
            .is_err()
        );
        let wave = oscillate_script(&OscillateSpec {
            layer: "Heroe",
            start_frame: 1,
            end_frame: 0,
            amplitude_x: 2,
            amplitude_y: 0,
            cycles: 1.0,
            phase_deg: 0.0,
            create: false,
            source: None,
        })
        .unwrap();
        closed(&wave);
        assert!(wave.contains("math.sin"));
        assert!(wave.contains("pos.x + dx"));
    }
}
