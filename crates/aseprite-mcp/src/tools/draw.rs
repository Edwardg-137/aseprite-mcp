//! Módulo 2: dibujo de pixel art.
//!
//! Las formas simples se rasterizan en Lua. Los píxeles sueltos, las filas,
//! la caja isométrica y el texto se calculan aquí y se envían como tramos
//! horizontales. `draw_text` usa la fuente 5×7 integrada.

use std::collections::{BTreeMap, HashSet};

use aseprite_batch::{drawing_prelude, lua_escape};
use aseprite_format::{Rect, Rgba};
use rmcp::{
    ErrorData as McpError,
    handler::server::wrapper::Parameters,
    model::CallToolResult,
    schemars::{self, JsonSchema},
    tool, tool_router,
};
use serde::Deserialize;

use crate::server::AsepriteMcpServer;
use crate::tools::pixel_font;
use crate::tools::tool_error;

type Pixels = BTreeMap<(i32, i32), Rgba>;

const MAX_PIXELS: usize = 8_192;
const MAX_POINTS: usize = 256;
const MAX_TEXT_CHARS: usize = 96;

const LINE_RASTER: &str = "\
local function draw_line(img, x0, y0, x1, y1, color, size)
    local function stamp(x, y)
        if size <= 1 then
            ink(img, x, y, color)
            return
        end
        local rad = math.floor(size / 2)
        for oy = -rad, rad do
            for ox = -rad, rad do
                ink(img, x + ox, y + oy, color)
            end
        end
    end
    local dx = math.abs(x1 - x0)
    local sx = x0 < x1 and 1 or -1
    local dy = -math.abs(y1 - y0)
    local sy = y0 < y1 and 1 or -1
    local err = dx + dy
    while true do
        stamp(x0, y0)
        if x0 == x1 and y0 == y1 then break end
        local e2 = 2 * err
        if e2 >= dy then err = err + dy; x0 = x0 + sx end
        if e2 <= dx then err = err + dx; y0 = y0 + sy end
    end
end
";

const POLYGON_FILL: &str = "\
local function fill_polygon(img, pts, color)
    local min_y = pts[1].y
    local max_y = pts[1].y
    for i = 2, #pts do
        if pts[i].y < min_y then min_y = pts[i].y end
        if pts[i].y > max_y then max_y = pts[i].y end
    end
    for y = min_y, max_y do
        local nodes = {}
        local j = #pts
        for i = 1, #pts do
            local yi = pts[i].y
            local yj = pts[j].y
            if (yi < y and yj >= y) or (yj < y and yi >= y) then
                local xi = pts[i].x
                local xj = pts[j].x
                local x = xi + (y - yi) * (xj - xi) / (yj - yi)
                table.insert(nodes, x)
            end
            j = i
        end
        table.sort(nodes)
        local k = 1
        while k < #nodes do
            local x_start = math.floor(nodes[k] + 0.5)
            local x_end = math.floor(nodes[k + 1] + 0.5)
            for x = x_start, x_end do
                ink(img, x, y, color)
            end
            k = k + 2
        end
    end
end
";

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct DrawScopeParams {
    /// Ruta del archivo `.aseprite` a modificar.
    pub filename: String,
    /// Capa de destino, por nombre o ruta `grupo/capa`. Vacío: la primera capa de imagen.
    #[serde(default)]
    pub layer: Option<String>,
    /// Frame en base 1. Vacío: el frame 1.
    #[serde(default)]
    pub frame: Option<u32>,
    /// Recorte `x,y,ancho,alto`. Vacío: el lienzo entero.
    #[serde(default)]
    pub region: Option<String>,
    /// Crea el cel si la capa no tiene imagen en ese frame (por defecto `true`).
    #[serde(default)]
    pub create_if_missing: Option<bool>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct DrawPixel {
    /// Columna, en píxeles del sprite.
    pub x: i32,
    /// Fila, en píxeles del sprite.
    pub y: i32,
    /// Color `#RGB`, `#RRGGBB` o `#RRGGBBAA`.
    pub color: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct DrawPoint {
    /// Columna, en píxeles del sprite.
    pub x: i32,
    /// Fila, en píxeles del sprite.
    pub y: i32,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct DrawPixelsParams {
    #[serde(flatten)]
    pub scope: DrawScopeParams,
    /// Píxeles sueltos. El último color gana si dos caen en la misma celda.
    pub pixels: Vec<DrawPixel>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct DrawRowsParams {
    #[serde(flatten)]
    pub scope: DrawScopeParams,
    /// Columna del primer carácter de la primera fila.
    pub x: i32,
    /// Fila del primer carácter.
    pub y: i32,
    /// Filas de igual ancho, de arriba abajo. Un carácter es un píxel.
    pub rows: Vec<String>,
    /// Carácter de un solo símbolo hacia color hex. `.` y espacio no pintan si no están en la leyenda.
    pub legend: BTreeMap<String, String>,
    /// Contorno de 1 px por los lados, fuera de los píxeles pintados.
    #[serde(default)]
    pub outline: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct DrawLineParams {
    #[serde(flatten)]
    pub scope: DrawScopeParams,
    /// Columna del primer extremo.
    pub x1: i32,
    /// Fila del primer extremo.
    pub y1: i32,
    /// Columna del segundo extremo.
    pub x2: i32,
    /// Fila del segundo extremo.
    pub y2: i32,
    /// Color hex. Por defecto negro opaco.
    #[serde(default)]
    pub color: Option<String>,
    /// Grosor en píxeles, de 1 a 32. Por defecto 1.
    #[serde(default)]
    pub thickness: Option<u32>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct DrawPathParams {
    #[serde(flatten)]
    pub scope: DrawScopeParams,
    /// Vértices de la polilínea, en orden. Hacen falta al menos dos.
    pub points: Vec<DrawPoint>,
    /// Color hex. Por defecto negro opaco.
    #[serde(default)]
    pub color: Option<String>,
    /// Grosor en píxeles, de 1 a 32. Por defecto 1.
    #[serde(default)]
    pub thickness: Option<u32>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct DrawRectParams {
    #[serde(flatten)]
    pub scope: DrawScopeParams,
    /// Columna de la esquina superior izquierda.
    pub x: i32,
    /// Fila de la esquina superior izquierda.
    pub y: i32,
    /// Ancho en píxeles, mayor que 0.
    pub width: u32,
    /// Alto en píxeles, mayor que 0.
    pub height: u32,
    /// Color hex. Por defecto negro opaco.
    #[serde(default)]
    pub color: Option<String>,
    /// Si es `true`, rellena el rectángulo. Por defecto solo el contorno.
    #[serde(default)]
    pub fill: Option<bool>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct DrawEllipseParams {
    #[serde(flatten)]
    pub scope: DrawScopeParams,
    /// Columna del centro.
    pub center_x: i32,
    /// Fila del centro.
    pub center_y: i32,
    /// Radio horizontal en píxeles, mayor que 0.
    pub radius_x: i32,
    /// Radio vertical en píxeles, mayor que 0.
    pub radius_y: i32,
    /// Color hex. Por defecto negro opaco.
    #[serde(default)]
    pub color: Option<String>,
    /// Si es `true`, rellena la elipse. Por defecto solo el contorno.
    #[serde(default)]
    pub fill: Option<bool>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct DrawPolygonParams {
    #[serde(flatten)]
    pub scope: DrawScopeParams,
    /// Vértices del polígono, en orden. Hacen falta al menos tres.
    pub points: Vec<DrawPoint>,
    /// Color hex. Por defecto negro opaco.
    #[serde(default)]
    pub color: Option<String>,
    /// Si es `true`, rellena el polígono y luego traza el contorno.
    #[serde(default)]
    pub fill: Option<bool>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct FillAreaParams {
    #[serde(flatten)]
    pub scope: DrawScopeParams,
    /// Columna donde empieza el cubo de pintura.
    pub x: i32,
    /// Fila donde empieza el cubo de pintura.
    pub y: i32,
    /// Color hex. Por defecto negro opaco.
    #[serde(default)]
    pub color: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct DrawGradientParams {
    #[serde(flatten)]
    pub scope: DrawScopeParams,
    /// Columna de la esquina superior izquierda.
    pub x: i32,
    /// Fila de la esquina superior izquierda.
    pub y: i32,
    /// Ancho en píxeles, mayor que 0.
    pub width: u32,
    /// Alto en píxeles, mayor que 0.
    pub height: u32,
    /// Color del extremo inicial.
    pub color_start: String,
    /// Color del extremo final.
    pub color_end: String,
    /// Si es `true` (por defecto), el degradado avanza en horizontal.
    #[serde(default)]
    pub horizontal: Option<bool>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct DrawIsoBoxParams {
    #[serde(flatten)]
    pub scope: DrawScopeParams,
    /// Columna de la esquina trasera de la planta.
    pub x: i32,
    /// Fila de la esquina trasera, a ras de suelo.
    pub y: i32,
    /// Elevación en píxeles. `0` apoya la caja en el suelo.
    pub z: i32,
    /// Unidades del eje que baja hacia la derecha. Cada unidad son 2 px a la derecha y 1 px abajo.
    pub w: u32,
    /// Unidades del eje que baja hacia la izquierda.
    pub d: u32,
    /// Altura en píxeles. `0` dibuja solo la tapa.
    pub h: u32,
    /// Color de la tapa.
    pub top: String,
    /// Color de la cara frontal izquierda.
    pub left: String,
    /// Color de la cara frontal derecha.
    pub right: String,
    /// Contorno de 1 px alrededor de la caja. Vacío: sin contorno.
    #[serde(default)]
    pub outline: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct DrawTextParams {
    #[serde(flatten)]
    pub scope: DrawScopeParams,
    /// Texto en ASCII imprimible. La fuente integrada es de 5×7 píxeles.
    pub text: String,
    /// Columna del ancla.
    pub x: i32,
    /// Fila del ancla.
    pub y: i32,
    /// Color hex. Por defecto blanco opaco.
    #[serde(default)]
    pub color: Option<String>,
    /// Escala entera del glifo, de 1 a 8. Por defecto 1.
    #[serde(default)]
    pub scale: Option<u32>,
    /// Píxeles extra entre glifos, de 0 a 16. Por defecto 0.
    #[serde(default)]
    pub letter_spacing: Option<i32>,
    /// Punto del texto que cae en `(x, y)`: `topleft`, `top`, `topright`, `left`, `center`, `right`, `bottomleft`, `bottom` o `bottomright`.
    #[serde(default)]
    pub anchor: Option<String>,
}

struct Scope<'a> {
    layer: &'a str,
    frame: u32,
    create: bool,
    region: Option<Rect>,
}

struct Run {
    y: i32,
    x0: i32,
    x1: i32,
    color: usize,
}

#[tool_router(router = draw_router, vis = "pub(crate)")]
impl AsepriteMcpServer {
    #[tool(
        name = "draw_pixels",
        description = "Pinta píxeles sueltos en coordenadas globales del sprite. Cada entrada lleva x, y y un color hex. Sirve para retoques de pocos píxeles; para un motivo pequeño usa draw_rows.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn draw_pixels(
        &self,
        Parameters(params): Parameters<DrawPixelsParams>,
    ) -> Result<CallToolResult, McpError> {
        let scope = match resolve_scope(&params.scope) {
            Ok(scope) => scope,
            Err(message) => return tool_error(message),
        };
        let pixels = match pixels_from_list(&params.pixels, scope.region) {
            Ok(pixels) => pixels,
            Err(message) => return tool_error(message),
        };
        let script = match paint_script(&scope, &pixels) {
            Ok(script) => script,
            Err(message) => return tool_error(message),
        };
        self.run_lua(
            &params.scope.filename,
            "draw_pixels",
            &summary(&scope, format!("{} px", pixels.len())),
            script,
            true,
            format!(
                "Se pintaron {} píxeles en '{}'",
                pixels.len(),
                params.scope.filename
            ),
        )
        .await
    }

    #[tool(
        name = "draw_rows",
        description = "Pinta un motivo a partir de filas de caracteres, como ASCII art: un carácter es un píxel. La leyenda asigna cada carácter a un color. '.' y el espacio no pintan si no están en la leyenda. Úsala para caras, manos y detalles de menos de unos 12 px.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn draw_rows(
        &self,
        Parameters(params): Parameters<DrawRowsParams>,
    ) -> Result<CallToolResult, McpError> {
        let scope = match resolve_scope(&params.scope) {
            Ok(scope) => scope,
            Err(message) => return tool_error(message),
        };
        let (pixels, note) = match pixels_from_rows(
            params.x,
            params.y,
            &params.rows,
            &params.legend,
            params.outline.as_deref(),
            scope.region,
        ) {
            Ok(painted) => painted,
            Err(message) => return tool_error(message),
        };
        let count = pixels.len();
        let script = match paint_script(&scope, &pixels) {
            Ok(script) => script,
            Err(message) => return tool_error(message),
        };
        self.run_lua(
            &params.scope.filename,
            "draw_rows",
            &summary(&scope, format!("{count} px")),
            script,
            true,
            format!("{note} en '{}'", params.scope.filename),
        )
        .await
    }

    #[tool(
        name = "draw_line",
        description = "Traza una línea recta entre dos puntos con el algoritmo de Bresenham. El grosor es un sello cuadrado centrado en cada píxel de la línea. Las coordenadas son globales del sprite.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn draw_line(
        &self,
        Parameters(params): Parameters<DrawLineParams>,
    ) -> Result<CallToolResult, McpError> {
        let scope = match resolve_scope(&params.scope) {
            Ok(scope) => scope,
            Err(message) => return tool_error(message),
        };
        let script = match line_script(
            &scope,
            params.x1,
            params.y1,
            params.x2,
            params.y2,
            params.color.as_deref(),
            params.thickness,
        ) {
            Ok(script) => script,
            Err(message) => return tool_error(message),
        };
        self.run_lua(
            &params.scope.filename,
            "draw_line",
            &summary(
                &scope,
                format!(
                    "({},{})-({},{})",
                    params.x1, params.y1, params.x2, params.y2
                ),
            ),
            script,
            true,
            format!("Línea trazada en '{}'", params.scope.filename),
        )
        .await
    }

    #[tool(
        name = "draw_path",
        description = "Traza una polilínea por los puntos dados, en orden y sin cerrarla. Hacen falta al menos dos puntos. El grosor es el mismo sello cuadrado que en draw_line.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn draw_path(
        &self,
        Parameters(params): Parameters<DrawPathParams>,
    ) -> Result<CallToolResult, McpError> {
        let scope = match resolve_scope(&params.scope) {
            Ok(scope) => scope,
            Err(message) => return tool_error(message),
        };
        let script = match path_script(
            &scope,
            &params.points,
            params.color.as_deref(),
            params.thickness,
        ) {
            Ok(script) => script,
            Err(message) => return tool_error(message),
        };
        self.run_lua(
            &params.scope.filename,
            "draw_path",
            &summary(&scope, format!("{} puntos", params.points.len())),
            script,
            true,
            format!("Trazo dibujado en '{}'", params.scope.filename),
        )
        .await
    }

    #[tool(
        name = "draw_rect",
        description = "Dibuja un rectángulo. x e y son la esquina superior izquierda; el ancho y el alto cuentan píxeles, así que la esquina opuesta es inclusiva. Con fill pinta el interior.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn draw_rect(
        &self,
        Parameters(params): Parameters<DrawRectParams>,
    ) -> Result<CallToolResult, McpError> {
        let scope = match resolve_scope(&params.scope) {
            Ok(scope) => scope,
            Err(message) => return tool_error(message),
        };
        let script = match rect_script(
            &scope,
            params.x,
            params.y,
            params.width,
            params.height,
            params.color.as_deref(),
            params.fill.unwrap_or(false),
        ) {
            Ok(script) => script,
            Err(message) => return tool_error(message),
        };
        self.run_lua(
            &params.scope.filename,
            "draw_rect",
            &summary(
                &scope,
                format!(
                    "{}x{} en ({},{})",
                    params.width, params.height, params.x, params.y
                ),
            ),
            script,
            true,
            format!("Rectángulo dibujado en '{}'", params.scope.filename),
        )
        .await
    }

    #[tool(
        name = "draw_ellipse",
        description = "Dibuja una elipse a partir del centro y de los dos radios. Un círculo es el caso en que ambos radios coinciden. Con fill pinta el interior.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn draw_ellipse(
        &self,
        Parameters(params): Parameters<DrawEllipseParams>,
    ) -> Result<CallToolResult, McpError> {
        let scope = match resolve_scope(&params.scope) {
            Ok(scope) => scope,
            Err(message) => return tool_error(message),
        };
        let script = match ellipse_script(
            &scope,
            params.center_x,
            params.center_y,
            params.radius_x,
            params.radius_y,
            params.color.as_deref(),
            params.fill.unwrap_or(false),
        ) {
            Ok(script) => script,
            Err(message) => return tool_error(message),
        };
        self.run_lua(
            &params.scope.filename,
            "draw_ellipse",
            &summary(
                &scope,
                format!("centro ({},{})", params.center_x, params.center_y),
            ),
            script,
            true,
            format!("Elipse dibujada en '{}'", params.scope.filename),
        )
        .await
    }

    #[tool(
        name = "draw_polygon",
        description = "Dibuja un polígono cerrado de al menos tres vértices. Sin fill solo traza las aristas. Con fill rellena por scanline y después cierra el contorno con el mismo color.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn draw_polygon(
        &self,
        Parameters(params): Parameters<DrawPolygonParams>,
    ) -> Result<CallToolResult, McpError> {
        let scope = match resolve_scope(&params.scope) {
            Ok(scope) => scope,
            Err(message) => return tool_error(message),
        };
        let script = match polygon_script(
            &scope,
            &params.points,
            params.color.as_deref(),
            params.fill.unwrap_or(false),
        ) {
            Ok(script) => script,
            Err(message) => return tool_error(message),
        };
        self.run_lua(
            &params.scope.filename,
            "draw_polygon",
            &summary(&scope, format!("{} vértices", params.points.len())),
            script,
            true,
            format!("Polígono dibujado en '{}'", params.scope.filename),
        )
        .await
    }

    #[tool(
        name = "fill_area",
        description = "Rellena el área conexa del color que haya bajo el punto, con el cubo de pintura de Aseprite. El punto está en coordenadas globales del sprite.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn fill_area(
        &self,
        Parameters(params): Parameters<FillAreaParams>,
    ) -> Result<CallToolResult, McpError> {
        let scope = match resolve_scope(&params.scope) {
            Ok(scope) => scope,
            Err(message) => return tool_error(message),
        };
        let script = match fill_script(&scope, params.x, params.y, params.color.as_deref()) {
            Ok(script) => script,
            Err(message) => return tool_error(message),
        };
        self.run_lua(
            &params.scope.filename,
            "fill_area",
            &summary(&scope, format!("({},{})", params.x, params.y)),
            script,
            true,
            format!("Área rellena en '{}'", params.scope.filename),
        )
        .await
    }

    #[tool(
        name = "draw_gradient",
        description = "Rellena un rectángulo con un degradado lineal entre dos colores. Por defecto avanza de izquierda a derecha. Con horizontal en false avanza de arriba abajo.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn draw_gradient(
        &self,
        Parameters(params): Parameters<DrawGradientParams>,
    ) -> Result<CallToolResult, McpError> {
        let scope = match resolve_scope(&params.scope) {
            Ok(scope) => scope,
            Err(message) => return tool_error(message),
        };
        let script = match gradient_script(
            &scope,
            &GradientSpec {
                x: params.x,
                y: params.y,
                width: params.width,
                height: params.height,
                color_start: &params.color_start,
                color_end: &params.color_end,
                horizontal: params.horizontal.unwrap_or(true),
            },
        ) {
            Ok(script) => script,
            Err(message) => return tool_error(message),
        };
        self.run_lua(
            &params.scope.filename,
            "draw_gradient",
            &summary(&scope, format!("{}x{}", params.width, params.height)),
            script,
            true,
            format!("Degradado aplicado en '{}'", params.scope.filename),
        )
        .await
    }

    #[tool(
        name = "draw_iso_box",
        description = "Dibuja una caja sólida en proyección isométrica 2:1, con aristas de paso 2-1. (x, y) es la esquina trasera de la planta, w baja a la derecha, d baja a la izquierda, h es la altura y z la eleva. Las tres caras llevan color propio.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn draw_iso_box(
        &self,
        Parameters(params): Parameters<DrawIsoBoxParams>,
    ) -> Result<CallToolResult, McpError> {
        let scope = match resolve_scope(&params.scope) {
            Ok(scope) => scope,
            Err(message) => return tool_error(message),
        };
        let pixels = match iso_pixels(&IsoSpec {
            x: params.x,
            y: params.y,
            z: params.z,
            w: params.w,
            d: params.d,
            h: params.h,
            top: &params.top,
            left: &params.left,
            right: &params.right,
            outline: params.outline.as_deref(),
            region: scope.region,
        }) {
            Ok(pixels) => pixels,
            Err(message) => return tool_error(message),
        };
        let count = pixels.len();
        let script = match paint_script(&scope, &pixels) {
            Ok(script) => script,
            Err(message) => return tool_error(message),
        };
        self.run_lua(
            &params.scope.filename,
            "draw_iso_box",
            &summary(&scope, format!("w{} d{} h{}", params.w, params.d, params.h)),
            script,
            true,
            format!(
                "Caja isométrica de {count} píxeles en '{}'",
                params.scope.filename
            ),
        )
        .await
    }

    #[tool(
        name = "draw_text",
        description = "Escribe texto con la fuente de píxeles 5×7 integrada. Solo acepta ASCII imprimible. scale agranda cada píxel del glifo por un entero. El ancla dice qué punto del bloque cae en (x, y); por defecto es la esquina superior izquierda.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn draw_text(
        &self,
        Parameters(params): Parameters<DrawTextParams>,
    ) -> Result<CallToolResult, McpError> {
        let scope = match resolve_scope(&params.scope) {
            Ok(scope) => scope,
            Err(message) => return tool_error(message),
        };
        let pixels = match text_pixels(&TextSpec {
            text: &params.text,
            x: params.x,
            y: params.y,
            color: params.color.as_deref().unwrap_or("#FFFFFF"),
            scale: params.scale.unwrap_or(1),
            spacing: params.letter_spacing.unwrap_or(0),
            anchor: params.anchor.as_deref().unwrap_or("topleft"),
            region: scope.region,
        }) {
            Ok(pixels) => pixels,
            Err(message) => return tool_error(message),
        };
        let count = pixels.len();
        let script = match paint_script(&scope, &pixels) {
            Ok(script) => script,
            Err(message) => return tool_error(message),
        };
        self.run_lua(
            &params.scope.filename,
            "draw_text",
            &summary(
                &scope,
                format!("'{}'", params.text.chars().take(24).collect::<String>()),
            ),
            script,
            true,
            format!("Texto de {count} píxeles en '{}'", params.scope.filename),
        )
        .await
    }
}

fn resolve_scope(params: &DrawScopeParams) -> Result<Scope<'_>, String> {
    if params.frame == Some(0) {
        return Err("El frame empieza en 1".to_string());
    }
    let region = match params.region.as_deref() {
        Some(spec) => Rect::parse(spec).map_err(|error| error.to_string())?,
        None => None,
    };
    Ok(Scope {
        layer: params.layer.as_deref().unwrap_or("").trim(),
        frame: params.frame.unwrap_or(1),
        create: params.create_if_missing.unwrap_or(true),
        region,
    })
}

fn summary(scope: &Scope<'_>, detail: String) -> String {
    format!("frame {} capa '{}' {detail}", scope.frame, scope.layer)
}

pub(crate) fn parse_color(value: &str) -> Result<Rgba, String> {
    let hex = value.trim().trim_start_matches('#');
    let expanded;
    let digits = if hex.len() == 3 || hex.len() == 4 {
        expanded = hex.chars().flat_map(|ch| [ch, ch]).collect::<String>();
        expanded.as_str()
    } else {
        hex
    };
    if digits.len() != 6 && digits.len() != 8 {
        return Err(format!(
            "Color inválido '{value}'. Usa #RGB, #RRGGBB o #RRGGBBAA"
        ));
    }
    let channel = |start: usize| {
        u8::from_str_radix(&digits[start..start + 2], 16)
            .map_err(|_| format!("Color inválido '{value}'. Usa #RGB, #RRGGBB o #RRGGBBAA"))
    };
    let r = channel(0)?;
    let g = channel(2)?;
    let b = channel(4)?;
    let a = if digits.len() == 8 { channel(6)? } else { 255 };
    Ok(Rgba::new(r, g, b, a))
}

fn default_color(value: Option<&str>) -> Result<Rgba, String> {
    parse_color(value.unwrap_or("#000000"))
}

fn contains(region: Option<Rect>, x: i32, y: i32) -> bool {
    let Some(rect) = region else {
        return true;
    };
    let x2 = rect.x as i64 + rect.width as i64;
    let y2 = rect.y as i64 + rect.height as i64;
    (x as i64) >= rect.x as i64 && (x as i64) < x2 && (y as i64) >= rect.y as i64 && (y as i64) < y2
}

fn retain_region(
    pixels: BTreeMap<(i32, i32), Rgba>,
    region: Option<Rect>,
) -> Result<BTreeMap<(i32, i32), Rgba>, String> {
    if region.is_none() {
        return Ok(pixels);
    }
    let kept = pixels
        .into_iter()
        .filter(|((x, y), _)| contains(region, *x, *y))
        .collect::<BTreeMap<_, _>>();
    if kept.is_empty() {
        return Err("No hay píxeles dentro de la región".to_string());
    }
    Ok(kept)
}

fn pixels_from_list(
    list: &[DrawPixel],
    region: Option<Rect>,
) -> Result<BTreeMap<(i32, i32), Rgba>, String> {
    if list.is_empty() {
        return Err("La lista de píxeles está vacía".to_string());
    }
    if list.len() > MAX_PIXELS {
        return Err(format!(
            "Demasiados píxeles ({}); el máximo es {MAX_PIXELS}",
            list.len()
        ));
    }
    let mut pixels = BTreeMap::new();
    for pixel in list {
        pixels.insert((pixel.x, pixel.y), parse_color(&pixel.color)?);
    }
    retain_region(pixels, region)
}

fn pixels_from_rows(
    x: i32,
    y: i32,
    rows: &[String],
    legend: &BTreeMap<String, String>,
    outline: Option<&str>,
    region: Option<Rect>,
) -> Result<(Pixels, String), String> {
    if rows.is_empty() {
        return Err("Hace falta al menos una fila".to_string());
    }
    let width = rows[0].chars().count();
    if width == 0 {
        return Err("La primera fila está vacía".to_string());
    }
    for (index, row) in rows.iter().enumerate() {
        let row_width = row.chars().count();
        if row_width != width {
            return Err(format!(
                "La fila {} mide {row_width} caracteres y la primera mide {width}",
                index + 1
            ));
        }
    }
    if width.saturating_mul(rows.len()) > 16_384 {
        return Err("Las filas cubren demasiados caracteres".to_string());
    }
    let mut colors = BTreeMap::new();
    for (key, value) in legend {
        let mut chars = key.chars();
        let Some(ch) = chars.next() else {
            return Err("La leyenda tiene una clave vacía".to_string());
        };
        if chars.next().is_some() {
            return Err(format!("La clave '{key}' debe ser un solo carácter"));
        }
        if value.trim().is_empty() {
            continue;
        }
        colors.insert(ch, parse_color(value)?);
    }
    let mut pixels = BTreeMap::new();
    let mut unknown = BTreeMap::new();
    for (row_index, row) in rows.iter().enumerate() {
        for (col_index, ch) in row.chars().enumerate() {
            if let Some(color) = colors.get(&ch) {
                let px = x + i32::try_from(col_index)
                    .map_err(|_| "La fila es demasiado ancha".to_string())?;
                let py =
                    y + i32::try_from(row_index).map_err(|_| "Hay demasiadas filas".to_string())?;
                pixels.insert((px, py), *color);
            } else if ch != '.' && ch != ' ' {
                *unknown.entry(ch).or_insert(0u32) += 1;
            }
        }
    }
    if pixels.is_empty() {
        return Err(
            "No hay nada que pintar: cada carácter es '.' o no está en la leyenda".to_string(),
        );
    }
    if let Some(outline_color) = outline.filter(|value| !value.trim().is_empty()) {
        let color = parse_color(outline_color)?;
        for (pos, edge) in outline_of(&pixels, color) {
            pixels.entry(pos).or_insert(edge);
        }
    }
    let pixels = retain_region(pixels, region)?;
    if pixels.len() > MAX_PIXELS {
        return Err(format!(
            "Demasiados píxeles ({}); el máximo es {MAX_PIXELS}",
            pixels.len()
        ));
    }
    let mut note = format!("Se pintaron {} píxeles", pixels.len());
    if !unknown.is_empty() {
        let listed = unknown
            .iter()
            .map(|(ch, count)| format!("'{ch}' ({count})"))
            .collect::<Vec<_>>()
            .join(", ");
        note.push_str(&format!(". Caracteres fuera de la leyenda: {listed}"));
    }
    Ok((pixels, note))
}

fn outline_of(pixels: &BTreeMap<(i32, i32), Rgba>, color: Rgba) -> BTreeMap<(i32, i32), Rgba> {
    let mut edge = BTreeMap::new();
    for (&(x, y), pixel) in pixels {
        if pixel.a == 0 {
            continue;
        }
        for (nx, ny) in [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)] {
            if !pixels.contains_key(&(nx, ny)) {
                edge.insert((nx, ny), color);
            }
        }
    }
    edge
}

#[derive(Clone, Copy)]
struct IsoSpec<'a> {
    x: i32,
    y: i32,
    z: i32,
    w: u32,
    d: u32,
    h: u32,
    top: &'a str,
    left: &'a str,
    right: &'a str,
    outline: Option<&'a str>,
    region: Option<Rect>,
}

fn iso_pixels(spec: &IsoSpec<'_>) -> Result<Pixels, String> {
    let IsoSpec {
        x,
        y,
        z,
        w,
        d,
        h,
        top,
        left,
        right,
        outline,
        region,
    } = *spec;
    if !(1..=32).contains(&w) || !(1..=32).contains(&d) || h > 64 {
        return Err("w y d deben estar entre 1 y 32, y h entre 0 y 64".to_string());
    }
    if !(-10_000..=10_000).contains(&x)
        || !(-10_000..=10_000).contains(&y)
        || !(-10_000..=10_000).contains(&z)
    {
        return Err("x, y y z deben estar entre -10000 y 10000".to_string());
    }
    let top_color = parse_color(top)?;
    let left_color = parse_color(left)?;
    let right_color = parse_color(right)?;
    let (w, d, h) = (w as i32, d as i32, h as i32);
    let mut pixels = BTreeMap::new();
    for (px, py) in iso_top(x, y, z, w, d, h) {
        pixels.insert((px, py), top_color);
    }
    for (px, py) in iso_left(x, y, z, w, d, h) {
        pixels.insert((px, py), left_color);
    }
    for (px, py) in iso_right(x, y, z, w, d, h) {
        pixels.insert((px, py), right_color);
    }
    if let Some(outline_color) = outline.filter(|value| !value.trim().is_empty()) {
        let color = parse_color(outline_color)?;
        for (pos, edge) in outline_of(&pixels, color) {
            pixels.entry(pos).or_insert(edge);
        }
    }
    if pixels.len() > MAX_PIXELS {
        return Err(format!(
            "La caja cubre demasiados píxeles ({}); el máximo es {MAX_PIXELS}",
            pixels.len()
        ));
    }
    retain_region(pixels, region)
}

fn iso_top(x: i32, y: i32, z: i32, w: i32, d: i32, h: i32) -> HashSet<(i32, i32)> {
    let ty = y - z - h;
    let mut top = HashSet::new();
    for k in 0..=(w + d) {
        let left = if k <= d {
            x - 2 * k
        } else {
            x - 2 * d + 2 * (k - d)
        };
        let right = if k <= w {
            x + 1 + 2 * k
        } else {
            x + 1 + 2 * w - 2 * (k - w)
        };
        if left <= right {
            for px in left..=right {
                top.insert((px, ty + k));
            }
        }
    }
    top
}

fn iso_left(x: i32, y: i32, z: i32, w: i32, d: i32, h: i32) -> HashSet<(i32, i32)> {
    let ty = y - z - h;
    let split = x + 2 * w - 2 * d;
    let origin = x - 2 * d;
    let mut face = HashSet::new();
    for column in origin..=split {
        let below = ty + d + (column - origin).div_euclid(2);
        for step in 1..=h {
            face.insert((column, below + step));
        }
    }
    face
}

fn iso_right(x: i32, y: i32, z: i32, w: i32, d: i32, h: i32) -> HashSet<(i32, i32)> {
    let ty = y - z - h;
    let split = x + 2 * w - 2 * d;
    let mut face = HashSet::new();
    for column in (split + 1)..(x + 2 * w + 2) {
        let below = ty + w + d - (column - split).div_euclid(2);
        for step in 1..=h {
            face.insert((column, below + step));
        }
    }
    face
}

#[derive(Clone, Copy)]
struct TextSpec<'a> {
    text: &'a str,
    x: i32,
    y: i32,
    color: &'a str,
    scale: u32,
    spacing: i32,
    anchor: &'a str,
    region: Option<Rect>,
}

fn text_pixels(spec: &TextSpec<'_>) -> Result<Pixels, String> {
    let TextSpec {
        text,
        x,
        y,
        color,
        scale,
        spacing,
        anchor,
        region,
    } = *spec;
    if text.is_empty() {
        return Err("El texto está vacío".to_string());
    }
    if text.chars().count() > MAX_TEXT_CHARS {
        return Err(format!("El texto supera los {MAX_TEXT_CHARS} caracteres"));
    }
    if !(1..=8).contains(&scale) {
        return Err("La escala debe estar entre 1 y 8".to_string());
    }
    if !(0..=16).contains(&spacing) {
        return Err("El espaciado debe estar entre 0 y 16".to_string());
    }
    let ink = parse_color(color)?;
    let scale_i = scale as i32;
    let count = text.chars().count() as i32;
    let width = count * 5 * scale_i + (count - 1) * spacing;
    let height = 7 * scale_i;
    let (origin_x, origin_y) = anchor_origin(anchor, x, y, width, height)?;
    let mut pixels = BTreeMap::new();
    let mut pen = origin_x;
    for ch in text.chars() {
        let rows = pixel_font::glyph(ch)
            .ok_or_else(|| format!("La fuente de píxeles no incluye el carácter '{ch}'"))?;
        for (row_index, bits) in rows.iter().enumerate() {
            for col in 0..5 {
                if bits & (1 << (4 - col)) == 0 {
                    continue;
                }
                for sy in 0..scale_i {
                    for sx in 0..scale_i {
                        let px = pen + col * scale_i + sx;
                        let py = origin_y + row_index as i32 * scale_i + sy;
                        pixels.insert((px, py), ink);
                    }
                }
            }
        }
        pen += 5 * scale_i + spacing;
    }
    if pixels.is_empty() {
        return Err("El texto no tiene píxeles visibles".to_string());
    }
    retain_region(pixels, region)
}

fn anchor_origin(
    anchor: &str,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
) -> Result<(i32, i32), String> {
    let (dx, dy) = match anchor.trim() {
        "" | "topleft" => (0, 0),
        "top" => (width / 2, 0),
        "topright" => (width, 0),
        "left" => (0, height / 2),
        "center" => (width / 2, height / 2),
        "right" => (width, height / 2),
        "bottomleft" => (0, height),
        "bottom" => (width / 2, height),
        "bottomright" => (width, height),
        other => {
            return Err(format!(
                "Ancla desconocida '{other}'. Usa topleft, top, topright, left, center, right, bottomleft, bottom o bottomright"
            ));
        }
    };
    Ok((x - dx, y - dy))
}

fn target_setup(scope: &Scope<'_>) -> String {
    let layer = lua_escape(scope.layer);
    format!(
        "{prelude}\
local spr = app.activeSprite\n\
if not spr then print(\"ERROR:No hay un sprite activo\") return end\n\
local idx = {frame}\n\
if idx < 1 or idx > #spr.frames then print(\"ERROR:El frame está fuera de rango\") return end\n\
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
local target\n\
if \"{layer}\" ~= \"\" then\n\
    target = find_layer(spr, \"{layer}\")\n\
    if not target then print(\"ERROR:No se encontró la capa\") return end\n\
    if target.isGroup then print(\"ERROR:No se puede dibujar sobre un grupo\") return end\n\
else\n\
    target = first_image(spr)\n\
    if not target then print(\"ERROR:No hay una capa de imagen\") return end\n\
end\n",
        prelude = drawing_prelude(),
        frame = scope.frame,
        layer = layer,
    )
}

fn ink_fn(region: Option<Rect>) -> String {
    let Some(rect) = region else {
        return "local function ink(img, x, y, color)\n    pset(img, x, y, color)\nend\n"
            .to_string();
    };
    let x2 = rect.x as i64 + rect.width as i64;
    let y2 = rect.y as i64 + rect.height as i64;
    format!(
        "local function ink(img, x, y, color)\n\
    if x < {x} or y < {y} or x >= {x2} or y >= {y2} then return end\n\
    pset(img, x, y, color)\n\
end\n",
        x = rect.x,
        y = rect.y,
        x2 = x2,
        y2 = y2,
    )
}

fn activate_cel(create: bool) -> String {
    let flag = if create { "true" } else { "false" };
    format!(
        "    app.activeLayer = target\n\
    app.activeFrame = spr.frames[idx]\n\
    local cel = normalize_cel(spr, target, spr.frames[idx], {flag})\n\
    if not cel then failed = true return end\n\
    local img = cel.image\n"
    )
}

fn selection_block(region: Option<Rect>, inner: &str) -> String {
    let Some(rect) = region else {
        return inner.to_string();
    };
    format!(
        "    spr.selection = Selection(Rectangle({x}, {y}, {width}, {height}))\n\
{inner}\
    spr.selection:deselect()\n",
        x = rect.x,
        y = rect.y,
        width = rect.width,
        height = rect.height,
    )
}

fn wrap_draw(setup: &str, body: &str) -> String {
    format!(
        "{setup}\
local failed = false\n\
app.transaction(function()\n\
{body}\
end)\n\
if failed then print(\"ERROR:No hay cel en esa capa y frame\") return end\n\
spr:saveAs(spr.filename)\n\
print(\"OK\")\n"
    )
}

fn paint_script(scope: &Scope<'_>, pixels: &BTreeMap<(i32, i32), Rgba>) -> Result<String, String> {
    if pixels.is_empty() {
        return Err("No hay píxeles que pintar".to_string());
    }
    if pixels.len() > MAX_PIXELS {
        return Err(format!(
            "Demasiados píxeles ({}); el máximo es {MAX_PIXELS}",
            pixels.len()
        ));
    }
    let (palette, runs) = pack_runs(pixels);
    let mut palette_lua = String::new();
    for color in &palette {
        palette_lua.push_str(&format!(
            "Color({}, {}, {}, {}), ",
            color.r, color.g, color.b, color.a
        ));
    }
    let mut runs_lua = String::new();
    for run in &runs {
        runs_lua.push_str(&format!(
            "{{{y}, {x0}, {x1}, {idx}}},\n",
            y = run.y,
            x0 = run.x0,
            x1 = run.x1,
            idx = run.color + 1
        ));
    }
    let body = format!(
        "{cel}\
    local palette = {{ {palette_lua} }}\n\
    local runs = {{\n{runs_lua}    }}\n\
    for _, run in ipairs(runs) do\n\
        local color = palette[run[4]]\n\
        for px = run[2], run[3] do\n\
            pset(img, px, run[1], color)\n\
        end\n\
    end\n",
        cel = activate_cel(scope.create),
    );
    Ok(wrap_draw(&target_setup(scope), &body))
}

fn pack_runs(pixels: &BTreeMap<(i32, i32), Rgba>) -> (Vec<Rgba>, Vec<Run>) {
    let mut ordered = pixels
        .iter()
        .map(|(&(x, y), &color)| (x, y, color))
        .collect::<Vec<_>>();
    ordered.sort_by_key(|pixel| (pixel.1, pixel.0));
    let mut palette = Vec::new();
    let mut runs: Vec<Run> = Vec::new();
    for (x, y, color) in ordered {
        let index = if let Some(found) = palette.iter().position(|item| *item == color) {
            found
        } else {
            palette.push(color);
            palette.len() - 1
        };
        if let Some(run) = runs.last_mut()
            && run.y == y
            && run.x1 + 1 == x
            && run.color == index
        {
            run.x1 = x;
        } else {
            runs.push(Run {
                y,
                x0: x,
                x1: x,
                color: index,
            });
        }
    }
    (palette, runs)
}

fn thickness_of(value: Option<u32>) -> Result<u32, String> {
    let thickness = value.unwrap_or(1);
    if !(1..=32).contains(&thickness) {
        return Err("El grosor debe estar entre 1 y 32".to_string());
    }
    Ok(thickness)
}

fn line_script(
    scope: &Scope<'_>,
    x1: i32,
    y1: i32,
    x2: i32,
    y2: i32,
    color: Option<&str>,
    thickness: Option<u32>,
) -> Result<String, String> {
    let color = default_color(color)?;
    let size = thickness_of(thickness)?;
    let body = format!(
        "{ink}{LINE_RASTER}{cel}\
    local color = Color({r}, {g}, {b}, {a})\n\
    draw_line(img, {x1}, {y1}, {x2}, {y2}, color, {size})\n",
        ink = ink_fn(scope.region),
        cel = activate_cel(scope.create),
        r = color.r,
        g = color.g,
        b = color.b,
        a = color.a,
    );
    Ok(wrap_draw(&target_setup(scope), &body))
}

fn points_lua(points: &[DrawPoint]) -> String {
    points
        .iter()
        .map(|point| format!("{{x={}, y={}}}", point.x, point.y))
        .collect::<Vec<_>>()
        .join(", ")
}

fn path_script(
    scope: &Scope<'_>,
    points: &[DrawPoint],
    color: Option<&str>,
    thickness: Option<u32>,
) -> Result<String, String> {
    if points.len() < 2 {
        return Err("El trazo necesita al menos 2 puntos".to_string());
    }
    if points.len() > MAX_POINTS {
        return Err(format!(
            "Demasiados puntos ({}); el máximo es {MAX_POINTS}",
            points.len()
        ));
    }
    let color = default_color(color)?;
    let size = thickness_of(thickness)?;
    let body = format!(
        "{ink}{LINE_RASTER}{cel}\
    local color = Color({r}, {g}, {b}, {a})\n\
    local pts = {{ {pts} }}\n\
    for i = 1, #pts - 1 do\n\
        draw_line(img, pts[i].x, pts[i].y, pts[i + 1].x, pts[i + 1].y, color, {size})\n\
    end\n",
        ink = ink_fn(scope.region),
        cel = activate_cel(scope.create),
        r = color.r,
        g = color.g,
        b = color.b,
        a = color.a,
        pts = points_lua(points),
    );
    Ok(wrap_draw(&target_setup(scope), &body))
}

fn polygon_script(
    scope: &Scope<'_>,
    points: &[DrawPoint],
    color: Option<&str>,
    fill: bool,
) -> Result<String, String> {
    if points.len() < 3 {
        return Err("El polígono necesita al menos 3 puntos".to_string());
    }
    if points.len() > MAX_POINTS {
        return Err(format!(
            "Demasiados puntos ({}); el máximo es {MAX_POINTS}",
            points.len()
        ));
    }
    let color = default_color(color)?;
    let fill_flag = if fill { "true" } else { "false" };
    let body = format!(
        "{ink}{LINE_RASTER}{POLYGON_FILL}{cel}\
    local color = Color({r}, {g}, {b}, {a})\n\
    local pts = {{ {pts} }}\n\
    if {fill_flag} then fill_polygon(img, pts, color) end\n\
    for i = 1, #pts do\n\
        local n = i + 1\n\
        if n > #pts then n = 1 end\n\
        draw_line(img, pts[i].x, pts[i].y, pts[n].x, pts[n].y, color, 1)\n\
    end\n",
        ink = ink_fn(scope.region),
        cel = activate_cel(scope.create),
        r = color.r,
        g = color.g,
        b = color.b,
        a = color.a,
        pts = points_lua(points),
    );
    Ok(wrap_draw(&target_setup(scope), &body))
}

fn positive_size(width: u32, height: u32) -> Result<(), String> {
    if width == 0 || height == 0 || width > 4096 || height > 4096 {
        return Err("El ancho y el alto deben estar entre 1 y 4096".to_string());
    }
    Ok(())
}

fn use_tool(tool: &str, color: Rgba, points: &[(i32, i32)]) -> String {
    let pts = points
        .iter()
        .map(|(x, y)| format!("Point({x}, {y})"))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "    local color = Color({}, {}, {}, {})\n\
    app.useTool{{\n\
        tool = \"{tool}\",\n\
        color = color,\n\
        points = {{ {pts} }}\n\
    }}\n",
        color.r, color.g, color.b, color.a
    )
}

fn rect_script(
    scope: &Scope<'_>,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    color: Option<&str>,
    fill: bool,
) -> Result<String, String> {
    positive_size(width, height)?;
    let color = default_color(color)?;
    let x2 = x
        .checked_add(i32::try_from(width - 1).map_err(|_| "El ancho se sale de rango".to_string())?)
        .ok_or_else(|| "La esquina del rectángulo se sale de rango".to_string())?;
    let y2 = y
        .checked_add(i32::try_from(height - 1).map_err(|_| "El alto se sale de rango".to_string())?)
        .ok_or_else(|| "La esquina del rectángulo se sale de rango".to_string())?;
    let tool = if fill {
        "filled_rectangle"
    } else {
        "rectangle"
    };
    let inner = use_tool(tool, color, &[(x, y), (x2, y2)]);
    let body = format!(
        "{cel}{}",
        selection_block(scope.region, &inner),
        cel = activate_cel(scope.create)
    );
    Ok(wrap_draw(&target_setup(scope), &body))
}

fn ellipse_script(
    scope: &Scope<'_>,
    center_x: i32,
    center_y: i32,
    radius_x: i32,
    radius_y: i32,
    color: Option<&str>,
    fill: bool,
) -> Result<String, String> {
    if radius_x <= 0 || radius_y <= 0 || radius_x > 4096 || radius_y > 4096 {
        return Err("Los radios deben estar entre 1 y 4096".to_string());
    }
    let color = default_color(color)?;
    let x0 = center_x
        .checked_sub(radius_x)
        .ok_or_else(|| "La elipse se sale de rango".to_string())?;
    let y0 = center_y
        .checked_sub(radius_y)
        .ok_or_else(|| "La elipse se sale de rango".to_string())?;
    let x1 = center_x
        .checked_add(radius_x)
        .ok_or_else(|| "La elipse se sale de rango".to_string())?;
    let y1 = center_y
        .checked_add(radius_y)
        .ok_or_else(|| "La elipse se sale de rango".to_string())?;
    let tool = if fill { "filled_ellipse" } else { "ellipse" };
    let inner = use_tool(tool, color, &[(x0, y0), (x1, y1)]);
    let body = format!(
        "{cel}{}",
        selection_block(scope.region, &inner),
        cel = activate_cel(scope.create)
    );
    Ok(wrap_draw(&target_setup(scope), &body))
}

fn fill_script(scope: &Scope<'_>, x: i32, y: i32, color: Option<&str>) -> Result<String, String> {
    let color = default_color(color)?;
    let inner = use_tool("paint_bucket", color, &[(x, y)]);
    let body = format!(
        "{cel}{}",
        selection_block(scope.region, &inner),
        cel = activate_cel(scope.create)
    );
    Ok(wrap_draw(&target_setup(scope), &body))
}

#[derive(Clone, Copy)]
struct GradientSpec<'a> {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    color_start: &'a str,
    color_end: &'a str,
    horizontal: bool,
}

fn gradient_script(scope: &Scope<'_>, spec: &GradientSpec<'_>) -> Result<String, String> {
    let GradientSpec {
        x,
        y,
        width,
        height,
        color_start,
        color_end,
        horizontal,
    } = *spec;
    positive_size(width, height)?;
    let area = (width as u64).saturating_mul(height as u64);
    if area > 65_536 {
        return Err("El degradado cubre demasiados píxeles; el máximo es 65536".to_string());
    }
    let start = parse_color(color_start)
        .map_err(|message| message.replacen("Color inválido", "Color inicial inválido", 1))?;
    let end = parse_color(color_end)
        .map_err(|message| message.replacen("Color inválido", "Color final inválido", 1))?;
    let horizontal_flag = if horizontal { "true" } else { "false" };
    let body = format!(
        "{ink}{cel}\
    local w = {width}\n\
    local h = {height}\n\
    for iy = 0, h - 1 do\n\
        for ix = 0, w - 1 do\n\
            local t = 0\n\
            if {horizontal_flag} then\n\
                t = (w > 1) and (ix / (w - 1)) or 0\n\
            else\n\
                t = (h > 1) and (iy / (h - 1)) or 0\n\
            end\n\
            local r = math.floor({sr} + ({er} - {sr}) * t + 0.5)\n\
            local g = math.floor({sg} + ({eg} - {sg}) * t + 0.5)\n\
            local b = math.floor({sb} + ({eb} - {sb}) * t + 0.5)\n\
            local a = math.floor({sa} + ({ea} - {sa}) * t + 0.5)\n\
            ink(img, {x} + ix, {y} + iy, Color(r, g, b, a))\n\
        end\n\
    end\n",
        ink = ink_fn(scope.region),
        cel = activate_cel(scope.create),
        sr = start.r,
        sg = start.g,
        sb = start.b,
        sa = start.a,
        er = end.r,
        eg = end.g,
        eb = end.b,
        ea = end.a,
    );
    Ok(wrap_draw(&target_setup(scope), &body))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scope() -> Scope<'static> {
        Scope {
            layer: "Heroe",
            frame: 1,
            create: true,
            region: None,
        }
    }

    fn text_at(text: &str, x: i32, y: i32, anchor: &str) -> Result<Pixels, String> {
        text_pixels(&TextSpec {
            text,
            x,
            y,
            color: "#fff",
            scale: 1,
            spacing: 0,
            anchor,
            region: None,
        })
    }

    fn gradient_at(
        x: i32,
        y: i32,
        width: u32,
        height: u32,
        color_start: &str,
        color_end: &str,
        horizontal: bool,
    ) -> Result<String, String> {
        let scoped = scope();
        gradient_script(
            &scoped,
            &GradientSpec {
                x,
                y,
                width,
                height,
                color_start,
                color_end,
                horizontal,
            },
        )
    }

    #[test]
    fn colores_cortos_y_con_alfa() {
        assert_eq!(parse_color("#F00").unwrap(), Rgba::new(255, 0, 0, 255));
        assert_eq!(parse_color("00ff00aa").unwrap(), Rgba::new(0, 255, 0, 170));
        assert!(parse_color("rojo").is_err());
    }

    #[test]
    fn filas_leyenda_contorno_y_recorte() {
        let mut legend = BTreeMap::new();
        legend.insert("#".to_string(), "#FF0000".to_string());
        let (pixels, note) = pixels_from_rows(
            0,
            0,
            &["#.".into(), ".#".into()],
            &legend,
            Some("#000000"),
            None,
        )
        .unwrap();
        assert_eq!(
            pixels.get(&(0, 0)).copied(),
            Some(Rgba::new(255, 0, 0, 255))
        );
        assert_eq!(
            pixels.get(&(1, 1)).copied(),
            Some(Rgba::new(255, 0, 0, 255))
        );
        assert!(pixels.contains_key(&(-1, 0)));
        assert!(!note.contains("fuera de la leyenda"));

        let clipped = pixels_from_list(
            &[
                DrawPixel {
                    x: 0,
                    y: 0,
                    color: "#fff".into(),
                },
                DrawPixel {
                    x: 3,
                    y: 3,
                    color: "#fff".into(),
                },
            ],
            Some(Rect::new(0, 0, 1, 1)),
        )
        .unwrap();
        assert_eq!(clipped.len(), 1);
        assert!(clipped.contains_key(&(0, 0)));
    }

    #[test]
    fn caja_isometrica_1x1x1() {
        let pixels = iso_pixels(&IsoSpec {
            x: 0,
            y: 10,
            z: 0,
            w: 1,
            d: 1,
            h: 1,
            top: "#fff",
            left: "#888",
            right: "#444",
            outline: None,
            region: None,
        })
        .unwrap();
        assert!(pixels.contains_key(&(0, 9)));
        assert!(pixels.contains_key(&(-2, 10)));
        assert_eq!(
            pixels.get(&(-2, 11)).copied(),
            Some(Rgba::new(136, 136, 136, 255))
        );
        assert_eq!(
            pixels.get(&(1, 12)).copied(),
            Some(Rgba::new(68, 68, 68, 255))
        );
        assert_eq!(pixels.len(), 16);
    }

    #[test]
    fn texto_a_y_ancla() {
        let pixels = text_at("A", 0, 0, "topleft").unwrap();
        assert!(pixels.contains_key(&(1, 0)));
        assert!(pixels.contains_key(&(0, 3)));
        assert!(pixels.contains_key(&(4, 3)));
        let centered = text_at("A", 10, 10, "center").unwrap();
        assert!(
            centered
                .keys()
                .all(|(x, y)| (8..=12).contains(x) && (7..=13).contains(y))
        );
        assert!(text_at("ñ", 0, 0, "topleft").is_err());
    }

    #[test]
    fn linea_escapa_la_capa_y_el_color() {
        let mut scoped = scope();
        scoped.layer = "Capa \"A\"";
        let script = line_script(&scoped, 0, 0, 4, 1, Some("#ff00aa"), Some(2)).unwrap();
        assert!(script.contains("Capa \\\"A\\\""));
        assert!(script.contains("Color(255, 0, 170, 255)"));
        assert!(script.contains("draw_line(img, 0, 0, 4, 1, color, 2)"));
        assert!(path_script(&scope(), &[DrawPoint { x: 0, y: 0 }], None, None).is_err());
        assert!(
            polygon_script(
                &scope(),
                &[DrawPoint { x: 0, y: 0 }, DrawPoint { x: 1, y: 0 }],
                None,
                false
            )
            .is_err()
        );
    }

    #[test]
    fn degradado_no_incrusta_el_hex() {
        let script = gradient_at(1, 2, 4, 2, "#ff00aa", "#000000", true).unwrap();
        assert!(script.contains("255"));
        assert!(script.contains("170"));
        assert!(!script.contains("#ff00aa"));
        assert!(!script.contains("#000000"));
        assert!(gradient_at(0, 0, 0, 2, "#fff", "#000", true).is_err());
    }
}
