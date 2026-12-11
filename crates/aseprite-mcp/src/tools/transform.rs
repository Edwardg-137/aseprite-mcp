//! Módulo 3: regiones y transformación.
//!
//! Mover, copiar y borrar usan coordenadas globales del sprite. Voltear y
//! girar sin región actúan sobre la imagen del cel y conservan su posición.
//! Con región, el cambio queda dentro de ese rectángulo.

use aseprite_batch::{drawing_prelude, lua_escape};
use aseprite_format::Rect;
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
use crate::tools::tool_error;

const MAX_SIDE: u32 = 8_192;
const MAX_AREA: u64 = 1_048_576;

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct LayerFileParams {
    /// Ruta del archivo `.aseprite` a modificar.
    pub filename: String,
    /// Capa, por nombre o ruta `grupo/capa`. Vacío: la primera capa de imagen.
    #[serde(default)]
    pub layer: Option<String>,
    /// Frame en base 1. Vacío: el frame 1.
    #[serde(default)]
    pub frame: Option<u32>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct MoveRegionParams {
    #[serde(flatten)]
    pub scope: LayerFileParams,
    /// Columna izquierda de la región de origen.
    pub x: i32,
    /// Fila superior de la región de origen.
    pub y: i32,
    /// Ancho de la región, en píxeles.
    pub width: u32,
    /// Alto de la región, en píxeles.
    pub height: u32,
    /// Columna izquierda del destino.
    pub dest_x: i32,
    /// Fila superior del destino.
    pub dest_y: i32,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct CopyRegionParams {
    #[serde(flatten)]
    pub scope: LayerFileParams,
    /// Columna izquierda de la región de origen.
    pub x: i32,
    /// Fila superior de la región de origen.
    pub y: i32,
    /// Ancho de la región, en píxeles.
    pub width: u32,
    /// Alto de la región, en píxeles.
    pub height: u32,
    /// Columna izquierda del destino.
    pub dest_x: i32,
    /// Fila superior del destino.
    pub dest_y: i32,
    /// Capa de destino. Vacío: la misma que el origen.
    #[serde(default)]
    pub target_layer: Option<String>,
    /// Frame de destino en base 1. Vacío: el mismo que el origen.
    #[serde(default)]
    pub target_frame: Option<u32>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct EraseRegionParams {
    #[serde(flatten)]
    pub scope: LayerFileParams,
    /// Columna izquierda. Junto con `y`, `width` y `height` define el rectángulo.
    #[serde(default)]
    pub x: Option<i32>,
    /// Fila superior del rectángulo.
    #[serde(default)]
    pub y: Option<i32>,
    /// Ancho del rectángulo.
    #[serde(default)]
    pub width: Option<u32>,
    /// Alto del rectángulo.
    #[serde(default)]
    pub height: Option<u32>,
    /// Si está presente, borra ese color en vez de vaciar todo el rectángulo.
    #[serde(default)]
    pub color: Option<String>,
    /// Tolerancia por canal, de 0 a 255. Solo al borrar un color. Por defecto 0.
    #[serde(default)]
    pub tolerance: Option<u32>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct FlipParams {
    #[serde(flatten)]
    pub scope: LayerFileParams,
    /// `horizontal` o `vertical`.
    pub direction: String,
    /// Rectángulo `x,y,ancho,alto` que se voltea en su sitio. Vacío: el cel entero.
    #[serde(default)]
    pub region: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct RotateParams {
    #[serde(flatten)]
    pub scope: LayerFileParams,
    /// Grados en sentido horario: 90, 180 o 270.
    pub angle: i32,
    /// Rectángulo `x,y,ancho,alto`. En 90° y 270° tiene que ser cuadrado. Vacío: el cel entero.
    #[serde(default)]
    pub region: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct ResizeCanvasParams {
    /// Ruta del archivo `.aseprite` a modificar.
    pub filename: String,
    /// Ancho nuevo del lienzo. El contenido se escala.
    pub width: u32,
    /// Alto nuevo del lienzo. El contenido se escala.
    pub height: u32,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct CropCanvasParams {
    /// Ruta del archivo `.aseprite` a modificar.
    pub filename: String,
    /// Columna izquierda del recorte.
    pub x: i32,
    /// Fila superior del recorte.
    pub y: i32,
    /// Ancho del recorte, en píxeles.
    pub width: u32,
    /// Alto del recorte, en píxeles.
    pub height: u32,
}

struct Bounds {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

#[tool_router(router = transform_router, vis = "pub(crate)")]
impl AsepriteMcpServer {
    #[tool(
        name = "move_region",
        description = "Corta un rectángulo de píxeles y lo pega en otra posición de la misma capa y frame. El origen queda transparente. Los píxeles de origen totalmente transparentes no tapan el destino. Las coordenadas son globales del sprite.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn move_region(
        &self,
        Parameters(params): Parameters<MoveRegionParams>,
    ) -> Result<CallToolResult, McpError> {
        let frame = match frame_index(params.scope.frame) {
            Ok(frame) => frame,
            Err(message) => return tool_error(message),
        };
        let script = match move_script(
            layer_name(params.scope.layer.as_deref()),
            frame,
            Bounds {
                x: params.x,
                y: params.y,
                width: params.width,
                height: params.height,
            },
            params.dest_x,
            params.dest_y,
        ) {
            Ok(script) => script,
            Err(message) => return tool_error(message),
        };
        self.run_lua(
            &params.scope.filename,
            "move_region",
            &format!(
                "({},{}) -> ({},{})",
                params.x, params.y, params.dest_x, params.dest_y
            ),
            script,
            true,
            format!(
                "Región de {}x{} movida a ({}, {}) en '{}'",
                params.width, params.height, params.dest_x, params.dest_y, params.scope.filename
            ),
        )
        .await
    }

    #[tool(
        name = "copy_region",
        description = "Copia un rectángulo de píxeles a otra posición. Puede ser otra capa u otro frame. El origen no se modifica. Los píxeles totalmente transparentes no tapan el destino. Si el cel de destino no existe, se crea.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn copy_region(
        &self,
        Parameters(params): Parameters<CopyRegionParams>,
    ) -> Result<CallToolResult, McpError> {
        let frame = match frame_index(params.scope.frame) {
            Ok(frame) => frame,
            Err(message) => return tool_error(message),
        };
        let target_frame = match params.target_frame {
            Some(value) => match frame_index(Some(value)) {
                Ok(value) => value,
                Err(message) => return tool_error(message),
            },
            None => frame,
        };
        let script = match copy_script(
            layer_name(params.scope.layer.as_deref()),
            frame,
            Bounds {
                x: params.x,
                y: params.y,
                width: params.width,
                height: params.height,
            },
            params.dest_x,
            params.dest_y,
            layer_name(params.target_layer.as_deref()),
            target_frame,
        ) {
            Ok(script) => script,
            Err(message) => return tool_error(message),
        };
        self.run_lua(
            &params.scope.filename,
            "copy_region",
            &format!(
                "({},{}) -> ({},{})",
                params.x, params.y, params.dest_x, params.dest_y
            ),
            script,
            true,
            format!(
                "Región de {}x{} copiada a ({}, {}) en '{}'",
                params.width, params.height, params.dest_x, params.dest_y, params.scope.filename
            ),
        )
        .await
    }

    #[tool(
        name = "erase_region",
        description = "Borra píxeles de una capa. Con x, y, ancho y alto vacía ese rectángulo. Con color, vuelve transparentes los píxeles de ese color (RGB, con tolerancia por canal). Si indicas las dos cosas, el color solo se borra dentro del rectángulo.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn erase_region(
        &self,
        Parameters(params): Parameters<EraseRegionParams>,
    ) -> Result<CallToolResult, McpError> {
        let frame = match frame_index(params.scope.frame) {
            Ok(frame) => frame,
            Err(message) => return tool_error(message),
        };
        let script = match erase_script(
            layer_name(params.scope.layer.as_deref()),
            frame,
            optional_bounds(params.x, params.y, params.width, params.height),
            params.color.as_deref(),
            params.tolerance,
        ) {
            Ok(script) => script,
            Err(message) => return tool_error(message),
        };
        let detail = if params.color.is_some() {
            "color"
        } else {
            "rectángulo"
        };
        self.run_lua(
            &params.scope.filename,
            "erase_region",
            detail,
            script,
            true,
            format!("Borrado aplicado en '{}'", params.scope.filename),
        )
        .await
    }

    #[tool(
        name = "flip",
        description = "Voltea la imagen en horizontal o en vertical. Sin región voltea el cel y mantiene su posición en el lienzo. Con region (x,y,ancho,alto) espeja solo ese rectángulo, en coordenadas globales del sprite.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn flip(
        &self,
        Parameters(params): Parameters<FlipParams>,
    ) -> Result<CallToolResult, McpError> {
        let frame = match frame_index(params.scope.frame) {
            Ok(frame) => frame,
            Err(message) => return tool_error(message),
        };
        let script = match flip_script(
            layer_name(params.scope.layer.as_deref()),
            frame,
            &params.direction,
            params.region.as_deref(),
        ) {
            Ok(script) => script,
            Err(message) => return tool_error(message),
        };
        self.run_lua(
            &params.scope.filename,
            "flip",
            &params.direction,
            script,
            true,
            format!("Imagen volteada en '{}'", params.scope.filename),
        )
        .await
    }

    #[tool(
        name = "rotate",
        description = "Gira la imagen 90, 180 o 270 grados en sentido horario. Sin región gira el cel y conserva su esquina superior izquierda; en 90° y 270° cambian su ancho y su alto. Con region gira ese rectángulo en su sitio, y en 90° o 270° el rectángulo tiene que ser cuadrado.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn rotate(
        &self,
        Parameters(params): Parameters<RotateParams>,
    ) -> Result<CallToolResult, McpError> {
        let frame = match frame_index(params.scope.frame) {
            Ok(frame) => frame,
            Err(message) => return tool_error(message),
        };
        let script = match rotate_script(
            layer_name(params.scope.layer.as_deref()),
            frame,
            params.angle,
            params.region.as_deref(),
        ) {
            Ok(script) => script,
            Err(message) => return tool_error(message),
        };
        self.run_lua(
            &params.scope.filename,
            "rotate",
            &format!("{}°", params.angle),
            script,
            true,
            format!("Imagen girada en '{}'", params.scope.filename),
        )
        .await
    }

    #[tool(
        name = "resize_canvas",
        description = "Escala el lienzo y todo su contenido al ancho y alto nuevos. No añade margen vacío: los píxeles se redimensionan. El ancho y el alto van de 1 a 65535.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn resize_canvas(
        &self,
        Parameters(params): Parameters<ResizeCanvasParams>,
    ) -> Result<CallToolResult, McpError> {
        let script = match resize_script(params.width, params.height) {
            Ok(script) => script,
            Err(message) => return tool_error(message),
        };
        self.run_lua(
            &params.filename,
            "resize_canvas",
            &format!("{}x{}", params.width, params.height),
            script,
            true,
            format!(
                "Lienzo escalado a {}x{} en '{}'",
                params.width, params.height, params.filename
            ),
        )
        .await
    }

    #[tool(
        name = "crop_canvas",
        description = "Recorta el lienzo al rectángulo indicado y descarta lo que queda fuera. Si el rectángulo cae por completo fuera del sprite, no modifica el archivo.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn crop_canvas(
        &self,
        Parameters(params): Parameters<CropCanvasParams>,
    ) -> Result<CallToolResult, McpError> {
        let script = match crop_script(Bounds {
            x: params.x,
            y: params.y,
            width: params.width,
            height: params.height,
        }) {
            Ok(script) => script,
            Err(message) => return tool_error(message),
        };
        self.run_lua(
            &params.filename,
            "crop_canvas",
            &format!(
                "{}x{} en ({},{})",
                params.width, params.height, params.x, params.y
            ),
            script,
            true,
            format!(
                "Lienzo recortado a {}x{} en '{}'",
                params.width, params.height, params.filename
            ),
        )
        .await
    }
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

fn rect_area(width: u32, height: u32) -> Result<(), String> {
    if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
        return Err(format!(
            "El ancho y el alto deben estar entre 1 y {MAX_SIDE}"
        ));
    }
    if u64::from(width) * u64::from(height) > MAX_AREA {
        return Err(format!(
            "La región cubre demasiados píxeles; el máximo es {MAX_AREA}"
        ));
    }
    Ok(())
}

fn canvas_side(width: u32, height: u32) -> Result<(), String> {
    if width == 0 || height == 0 || width > 65_535 || height > 65_535 {
        return Err("El ancho y el alto deben estar entre 1 y 65535".to_string());
    }
    Ok(())
}

fn optional_bounds(
    x: Option<i32>,
    y: Option<i32>,
    width: Option<u32>,
    height: Option<u32>,
) -> Result<Option<Bounds>, String> {
    match (x, y, width, height) {
        (None, None, None, None) => Ok(None),
        (Some(x), Some(y), Some(width), Some(height)) => {
            rect_area(width, height)?;
            Ok(Some(Bounds {
                x,
                y,
                width,
                height,
            }))
        }
        _ => Err("La región necesita x, y, ancho y alto, o ninguno de los cuatro".to_string()),
    }
}

fn parse_region(spec: Option<&str>) -> Result<Option<Bounds>, String> {
    let Some(spec) = spec.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    let rect = Rect::parse(spec).map_err(|error| error.to_string())?;
    let Some(rect) = rect else {
        return Ok(None);
    };
    rect_area(rect.width, rect.height)?;
    Ok(Some(Bounds {
        x: rect.x,
        y: rect.y,
        width: rect.width,
        height: rect.height,
    }))
}

fn layer_header(layer: &str, frame: u32) -> String {
    format!(
        "{prelude}\
local spr = app.activeSprite\n\
if not spr then print(\"ERROR:No hay un sprite activo\") return end\n\
local idx = {frame}\n\
if idx < 1 or idx > #spr.frames then print(\"ERROR:El frame está fuera de rango\") return end\n\
{lookup}\
local target = image_layer(\"{layer}\", \"No se encontró la capa\")\n\
if not target then return end\n",
        prelude = drawing_prelude(),
        lookup = image_layer_fn(),
        layer = lua_escape(layer),
    )
}

fn image_layer_fn() -> &'static str {
    "\
local function first_image(parent)\n\
    for _, lyr in ipairs(parent.layers) do\n\
        if lyr.isGroup then\n\
            local found = first_image(lyr)\n\
            if found then return found end\n\
        else\n\
            return lyr\n\
        end\n\
    end\n\
    return nil\n\
end\n\
local function image_layer(name, missing)\n\
    if name ~= \"\" then\n\
        local found = find_layer(spr, name)\n\
        if not found then print(\"ERROR:\" .. missing) return nil end\n\
        if found.isGroup then print(\"ERROR:No se puede transformar un grupo\") return nil end\n\
        return found\n\
    end\n\
    local found = first_image(spr)\n\
    if not found then print(\"ERROR:No hay una capa de imagen\") return nil end\n\
    return found\n\
end\n"
}

fn finish_cel(header: &str, body: &str) -> String {
    format!(
        "{header}\
local failed = false\n\
app.transaction(function()\n\
    app.activeLayer = target\n\
    app.activeFrame = spr.frames[idx]\n\
    local cel = target:cel(spr.frames[idx])\n\
    if not cel then failed = true return end\n\
    local img = cel.image\n\
{body}\
end)\n\
if failed then print(\"ERROR:No hay cel en esa capa y frame\") return end\n\
spr:saveAs(spr.filename)\n\
print(\"OK\")\n"
    )
}

fn finish(header: &str, body: &str, create: bool) -> String {
    let flag = if create { "true" } else { "false" };
    format!(
        "{header}\
local failed = false\n\
app.transaction(function()\n\
    app.activeLayer = target\n\
    app.activeFrame = spr.frames[idx]\n\
    local cel = normalize_cel(spr, target, spr.frames[idx], {flag})\n\
    if not cel then failed = true return end\n\
    local img = cel.image\n\
{body}\
end)\n\
if failed then print(\"ERROR:No hay cel en esa capa y frame\") return end\n\
spr:saveAs(spr.filename)\n\
print(\"OK\")\n"
    )
}

fn sprite_only(body: &str) -> String {
    format!(
        "local spr = app.activeSprite\n\
if not spr then print(\"ERROR:No hay un sprite activo\") return end\n\
app.transaction(function()\n\
{body}\
end)\n\
spr:saveAs(spr.filename)\n\
print(\"OK\")\n"
    )
}

fn move_script(
    layer: &str,
    frame: u32,
    bounds: Bounds,
    dest_x: i32,
    dest_y: i32,
) -> Result<String, String> {
    rect_area(bounds.width, bounds.height)?;
    let body = format!(
        "    local clear = Color{{ r = 0, g = 0, b = 0, a = 0 }}\n\
    local buf = {{}}\n\
    for ry = 0, {height} - 1 do\n\
        buf[ry] = {{}}\n\
        for rx = 0, {width} - 1 do\n\
            local sx = {x} + rx\n\
            local sy = {y} + ry\n\
            if sx >= 0 and sy >= 0 and sx < img.width and sy < img.height then\n\
                buf[ry][rx] = img:getPixel(sx, sy)\n\
                img:putPixel(sx, sy, clear)\n\
            else\n\
                buf[ry][rx] = 0\n\
            end\n\
        end\n\
    end\n\
    for ry = 0, {height} - 1 do\n\
        for rx = 0, {width} - 1 do\n\
            local v = buf[ry][rx]\n\
            if app.pixelColor.rgbaA(v) > 0 then\n\
                pset(img, {dest_x} + rx, {dest_y} + ry, v)\n\
            end\n\
        end\n\
    end\n",
        x = bounds.x,
        y = bounds.y,
        width = bounds.width,
        height = bounds.height,
    );
    Ok(finish(&layer_header(layer, frame), &body, false))
}

fn copy_script(
    layer: &str,
    frame: u32,
    bounds: Bounds,
    dest_x: i32,
    dest_y: i32,
    target_layer: &str,
    target_frame: u32,
) -> Result<String, String> {
    rect_area(bounds.width, bounds.height)?;
    let header = format!(
        "{prelude}\
local spr = app.activeSprite\n\
if not spr then print(\"ERROR:No hay un sprite activo\") return end\n\
local src_idx = {frame}\n\
local dst_idx = {target_frame}\n\
if src_idx < 1 or src_idx > #spr.frames then print(\"ERROR:El frame de origen está fuera de rango\") return end\n\
if dst_idx < 1 or dst_idx > #spr.frames then print(\"ERROR:El frame de destino está fuera de rango\") return end\n\
{lookup}\
local src_layer = image_layer(\"{layer}\", \"No se encontró la capa de origen\")\n\
if not src_layer then return end\n\
local dst_layer = image_layer(\"{target_layer}\", \"No se encontró la capa de destino\")\n\
if not dst_layer then return end\n",
        prelude = drawing_prelude(),
        lookup = image_layer_fn(),
        layer = lua_escape(layer),
        target_layer = lua_escape(target_layer),
    );
    let body = format!(
        "    local src_cel = normalize_cel(spr, src_layer, spr.frames[src_idx], false)\n\
    if not src_cel then failed = true return end\n\
    local src_img = src_cel.image\n\
    local buf = {{}}\n\
    for ry = 0, {height} - 1 do\n\
        buf[ry] = {{}}\n\
        for rx = 0, {width} - 1 do\n\
            local sx = {x} + rx\n\
            local sy = {y} + ry\n\
            if sx >= 0 and sy >= 0 and sx < src_img.width and sy < src_img.height then\n\
                buf[ry][rx] = src_img:getPixel(sx, sy)\n\
            else\n\
                buf[ry][rx] = 0\n\
            end\n\
        end\n\
    end\n\
    local dst_cel = normalize_cel(spr, dst_layer, spr.frames[dst_idx], true)\n\
    if not dst_cel then failed = true return end\n\
    local dst_img = dst_cel.image\n\
    for ry = 0, {height} - 1 do\n\
        for rx = 0, {width} - 1 do\n\
            local v = buf[ry][rx]\n\
            if app.pixelColor.rgbaA(v) > 0 then\n\
                pset(dst_img, {dest_x} + rx, {dest_y} + ry, v)\n\
            end\n\
        end\n\
    end\n",
        x = bounds.x,
        y = bounds.y,
        width = bounds.width,
        height = bounds.height,
    );
    Ok(format!(
        "{header}\
local failed = false\n\
app.transaction(function()\n\
{body}\
end)\n\
if failed then print(\"ERROR:No hay cel en esa capa y frame\") return end\n\
spr:saveAs(spr.filename)\n\
print(\"OK\")\n"
    ))
}

fn erase_script(
    layer: &str,
    frame: u32,
    bounds: Result<Option<Bounds>, String>,
    color: Option<&str>,
    tolerance: Option<u32>,
) -> Result<String, String> {
    let bounds = bounds?;
    let tolerance = tolerance.unwrap_or(0);
    if tolerance > 255 {
        return Err("La tolerancia debe estar entre 0 y 255".to_string());
    }
    if color.is_none() && tolerance != 0 {
        return Err("La tolerancia solo aplica al borrar un color".to_string());
    }
    let body = match color {
        Some(color) => {
            let rgba = parse_color(color)?;
            let scan = match &bounds {
                Some(bounds) => format!(
                    "for py = math.max(0, {y}), math.min(img.height - 1, {y} + {height} - 1) do\n\
        for px = math.max(0, {x}), math.min(img.width - 1, {x} + {width} - 1) do\n",
                    x = bounds.x,
                    y = bounds.y,
                    width = bounds.width,
                    height = bounds.height,
                ),
                None => "for py = 0, img.height - 1 do\n        for px = 0, img.width - 1 do\n"
                    .to_string(),
            };
            format!(
                "    local clear = Color{{ r = 0, g = 0, b = 0, a = 0 }}\n\
    {scan}\
            local v = img:getPixel(px, py)\n\
            if app.pixelColor.rgbaA(v) > 0 then\n\
                local dr = math.abs(app.pixelColor.rgbaR(v) - {r})\n\
                local dg = math.abs(app.pixelColor.rgbaG(v) - {g})\n\
                local db = math.abs(app.pixelColor.rgbaB(v) - {b})\n\
                if dr <= {tolerance} and dg <= {tolerance} and db <= {tolerance} then\n\
                    img:putPixel(px, py, clear)\n\
                end\n\
            end\n\
        end\n\
    end\n",
                r = rgba.r,
                g = rgba.g,
                b = rgba.b,
            )
        }
        None => {
            let Some(bounds) = bounds else {
                return Err("Indica una región o un color para borrar".to_string());
            };
            format!(
                "    local clear = Color{{ r = 0, g = 0, b = 0, a = 0 }}\n\
    for py = math.max(0, {y}), math.min(img.height - 1, {y} + {height} - 1) do\n\
        for px = math.max(0, {x}), math.min(img.width - 1, {x} + {width} - 1) do\n\
            img:putPixel(px, py, clear)\n\
        end\n\
    end\n",
                x = bounds.x,
                y = bounds.y,
                width = bounds.width,
                height = bounds.height,
            )
        }
    };
    Ok(finish(&layer_header(layer, frame), &body, false))
}

fn flip_direction(direction: &str) -> Result<bool, String> {
    match direction.trim().to_ascii_lowercase().as_str() {
        "horizontal" | "h" | "x" => Ok(true),
        "vertical" | "v" | "y" => Ok(false),
        other => Err(format!(
            "Dirección desconocida '{other}'. Usa horizontal o vertical"
        )),
    }
}

fn flip_script(
    layer: &str,
    frame: u32,
    direction: &str,
    region: Option<&str>,
) -> Result<String, String> {
    let horizontal = flip_direction(direction)?;
    let region = parse_region(region)?;
    let in_region = region.is_some();
    let flag = if horizontal { "true" } else { "false" };
    let body = match region {
        Some(bounds) => format!(
            "    local x0 = {x}\n\
    local y0 = {y}\n\
    local rw = {width}\n\
    local rh = {height}\n\
    local horizontal = {flag}\n\
    local pixels = {{}}\n\
    for ry = 0, rh - 1 do\n\
        pixels[ry] = {{}}\n\
        for rx = 0, rw - 1 do\n\
            local sx = x0 + rx\n\
            local sy = y0 + ry\n\
            if sx >= 0 and sy >= 0 and sx < img.width and sy < img.height then\n\
                pixels[ry][rx] = img:getPixel(sx, sy)\n\
            else\n\
                pixels[ry][rx] = 0\n\
            end\n\
        end\n\
    end\n\
    for ry = 0, rh - 1 do\n\
        for rx = 0, rw - 1 do\n\
            local sx = x0 + rx\n\
            local sy = y0 + ry\n\
            if sx >= 0 and sy >= 0 and sx < img.width and sy < img.height then\n\
                local v = horizontal and pixels[ry][rw - 1 - rx] or pixels[rh - 1 - ry][rx]\n\
                img:putPixel(sx, sy, v)\n\
            end\n\
        end\n\
    end\n",
            x = bounds.x,
            y = bounds.y,
            width = bounds.width,
            height = bounds.height,
        ),
        None => format!(
            "    local w = img.width\n\
    local h = img.height\n\
    local horizontal = {flag}\n\
    local pixels = {{}}\n\
    for py = 0, h - 1 do\n\
        pixels[py] = {{}}\n\
        for px = 0, w - 1 do\n\
            pixels[py][px] = img:getPixel(px, py)\n\
        end\n\
    end\n\
    for py = 0, h - 1 do\n\
        for px = 0, w - 1 do\n\
            local v = horizontal and pixels[py][w - 1 - px] or pixels[h - 1 - py][px]\n\
            img:putPixel(px, py, v)\n\
        end\n\
    end\n"
        ),
    };
    if in_region {
        Ok(finish(&layer_header(layer, frame), &body, false))
    } else {
        Ok(finish_cel(&cel_header(layer, frame), &body))
    }
}

fn rotate_script(
    layer: &str,
    frame: u32,
    angle: i32,
    region: Option<&str>,
) -> Result<String, String> {
    if !matches!(angle, 90 | 180 | 270) {
        return Err("El ángulo debe ser 90, 180 o 270".to_string());
    }
    let region = parse_region(region)?;
    if let Some(bounds) = &region
        && matches!(angle, 90 | 270)
        && bounds.width != bounds.height
    {
        return Err(
            "Para girar 90° o 270° una región, el rectángulo debe ser cuadrado".to_string(),
        );
    }
    let body = match &region {
        Some(bounds) => rotate_region_body(bounds, angle),
        None => rotate_cel_body(angle),
    };
    if region.is_some() {
        Ok(finish(&layer_header(layer, frame), &body, false))
    } else {
        Ok(finish_cel(&cel_header(layer, frame), &body))
    }
}

fn rotate_region_body(bounds: &Bounds, angle: i32) -> String {
    let mapping = match angle {
        90 => "local dx = side - 1 - ry\n                local dy = rx",
        270 => "local dx = ry\n                local dy = side - 1 - rx",
        _ => "local dx = rw - 1 - rx\n                local dy = rh - 1 - ry",
    };
    format!(
        "    local x0 = {x}\n\
    local y0 = {y}\n\
    local rw = {width}\n\
    local rh = {height}\n\
    local side = rw\n\
    local pixels = {{}}\n\
    for ry = 0, rh - 1 do\n\
        pixels[ry] = {{}}\n\
        for rx = 0, rw - 1 do\n\
            local sx = x0 + rx\n\
            local sy = y0 + ry\n\
            if sx >= 0 and sy >= 0 and sx < img.width and sy < img.height then\n\
                pixels[ry][rx] = img:getPixel(sx, sy)\n\
            else\n\
                pixels[ry][rx] = 0\n\
            end\n\
        end\n\
    end\n\
    for ry = 0, rh - 1 do\n\
        for rx = 0, rw - 1 do\n\
            {mapping}\n\
            local sx = x0 + dx\n\
            local sy = y0 + dy\n\
            if sx >= 0 and sy >= 0 and sx < img.width and sy < img.height then\n\
                img:putPixel(sx, sy, pixels[ry][rx])\n\
            end\n\
        end\n\
    end\n",
        x = bounds.x,
        y = bounds.y,
        width = bounds.width,
        height = bounds.height,
    )
}

fn rotate_cel_body(angle: i32) -> String {
    match angle {
        180 => "\
    local w = img.width\n\
    local h = img.height\n\
    local pixels = {}\n\
    for py = 0, h - 1 do\n\
        pixels[py] = {}\n\
        for px = 0, w - 1 do\n\
            pixels[py][px] = img:getPixel(px, py)\n\
        end\n\
    end\n\
    for py = 0, h - 1 do\n\
        for px = 0, w - 1 do\n\
            img:putPixel(px, py, pixels[h - 1 - py][w - 1 - px])\n\
        end\n\
    end\n"
            .to_string(),
        90 => "\
    local old_w = img.width\n\
    local old_h = img.height\n\
    local new_img = Image(old_h, old_w, img.colorMode)\n\
    for py = 0, old_h - 1 do\n\
        for px = 0, old_w - 1 do\n\
            new_img:putPixel(old_h - 1 - py, px, img:getPixel(px, py))\n\
        end\n\
    end\n\
    cel.image = new_img\n"
            .to_string(),
        _ => "\
    local old_w = img.width\n\
    local old_h = img.height\n\
    local new_img = Image(old_h, old_w, img.colorMode)\n\
    for py = 0, old_h - 1 do\n\
        for px = 0, old_w - 1 do\n\
            new_img:putPixel(py, old_w - 1 - px, img:getPixel(px, py))\n\
        end\n\
    end\n\
    cel.image = new_img\n"
            .to_string(),
    }
}

/// Abre el cel sin expandirlo al lienzo, para voltear o girar su propia imagen.
fn cel_header(layer: &str, frame: u32) -> String {
    format!(
        "{FIND}\
local spr = app.activeSprite\n\
if not spr then print(\"ERROR:No hay un sprite activo\") return end\n\
local idx = {frame}\n\
if idx < 1 or idx > #spr.frames then print(\"ERROR:El frame está fuera de rango\") return end\n\
{lookup}\
local target = image_layer(\"{layer}\", \"No se encontró la capa\")\n\
if not target then return end\n",
        FIND = aseprite_batch::FIND_LAYER,
        lookup = image_layer_fn(),
        layer = lua_escape(layer),
    )
}

fn resize_script(width: u32, height: u32) -> Result<String, String> {
    canvas_side(width, height)?;
    Ok(sprite_only(&format!("    spr:resize({width}, {height})\n")))
}

fn crop_script(bounds: Bounds) -> Result<String, String> {
    canvas_side(bounds.width, bounds.height)?;
    Ok(format!(
        "local spr = app.activeSprite\n\
if not spr then print(\"ERROR:No hay un sprite activo\") return end\n\
if {x} >= spr.width or {y} >= spr.height or {x} + {width} <= 0 or {y} + {height} <= 0 then\n\
    print(\"ERROR:El recorte cae por completo fuera del lienzo\")\n\
    return\n\
end\n\
app.transaction(function()\n\
    spr:crop({x}, {y}, {width}, {height})\n\
end)\n\
spr:saveAs(spr.filename)\n\
print(\"OK\")\n",
        x = bounds.x,
        y = bounds.y,
        width = bounds.width,
        height = bounds.height,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mover_escapa_la_capa_y_rechaza_region_vacia() {
        let script = move_script(
            "Capa \"A\"",
            2,
            Bounds {
                x: 1,
                y: 2,
                width: 3,
                height: 4,
            },
            8,
            9,
        )
        .unwrap();
        assert!(script.contains("Capa \\\"A\\\""));
        assert!(script.contains("pset(img, 8 + rx, 9 + ry, v)"));
        assert!(script.contains("normalize_cel"));
        assert!(
            move_script(
                "A",
                1,
                Bounds {
                    x: 0,
                    y: 0,
                    width: 0,
                    height: 2
                },
                0,
                0
            )
            .is_err()
        );
    }

    #[test]
    fn borrar_exige_region_o_color_y_limita_la_tolerancia() {
        assert!(
            erase_script("A", 1, Ok(None), None, None)
                .unwrap_err()
                .contains("región o un color")
        );
        let by_color = erase_script("A", 1, Ok(None), Some("#f00"), Some(2)).unwrap();
        assert!(by_color.contains("255"));
        assert!(by_color.contains("<= 2"));
        assert!(!by_color.contains("#f00"));
        assert!(erase_script("A", 1, Ok(None), Some("rojo"), None).is_err());
        assert!(erase_script("A", 1, Ok(None), Some("#fff"), Some(300)).is_err());
        assert!(
            erase_script(
                "A",
                1,
                optional_bounds(Some(0), None, None, None),
                None,
                None
            )
            .is_err()
        );
    }

    #[test]
    fn voltear_y_girar_distinguen_region_y_cel() {
        let whole = flip_script("Heroe", 1, "horizontal", None).unwrap();
        assert!(whole.contains("pixels[py][w - 1 - px]"));
        assert!(!whole.contains("normalize_cel"));
        let region = flip_script("Heroe", 1, "vertical", Some("1,2,3,4")).unwrap();
        assert!(region.contains("normalize_cel"));
        assert!(region.contains("rh - 1 - ry"));
        assert!(flip_script("Heroe", 1, "diagonal", None).is_err());

        let cel = rotate_script("Heroe", 1, 90, None).unwrap();
        assert!(cel.contains("new_img:putPixel(old_h - 1 - py, px"));
        assert!(rotate_script("Heroe", 1, 45, None).is_err());
        assert!(rotate_script("Heroe", 1, 90, Some("0,0,2,3")).is_err());
        let square = rotate_script("Heroe", 1, 90, Some("0,0,4,4")).unwrap();
        assert!(square.contains("side - 1 - ry"));
    }

    #[test]
    fn escalar_y_recortar_validan_el_tamano() {
        let resized = resize_script(16, 32).unwrap();
        assert!(resized.contains("spr:resize(16, 32)"));
        assert!(resize_script(0, 8).is_err());
        let cropped = crop_script(Bounds {
            x: -2,
            y: 3,
            width: 10,
            height: 12,
        })
        .unwrap();
        assert!(cropped.contains("spr:crop(-2, 3, 10, 12)"));
        assert!(cropped.contains("fuera del lienzo"));
    }
}
