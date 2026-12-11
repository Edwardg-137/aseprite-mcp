//! Módulo 6: tilemaps y slices.
//!
//! Crear la capa, pintar el tileset y colocar índices pasa por Lua. Leer el
//! mapa y listar los slices se hace en memoria, sin abrir Aseprite.

use std::path::Path;

use aseprite_batch::{FIND_LAYER, lua_escape, validate_sprite_path};
use aseprite_format::{CelContent, LayerKind, SpriteFile, TilemapData};
use rmcp::{
    ErrorData as McpError,
    handler::server::wrapper::Parameters,
    model::CallToolResult,
    schemars::{self, JsonSchema},
    tool, tool_router,
};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::server::AsepriteMcpServer;
use crate::tools::draw::parse_color;
use crate::tools::{tool_error, tool_json};

const MAX_EDITS: usize = 8_192;
const MAX_TILE_SIDE: u32 = 1_024;
const MAX_SLICE_SIDE: u32 = 65_535;

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct CreateTilemapParams {
    /// Ruta del archivo `.aseprite` a modificar.
    pub filename: String,
    /// Nombre de la capa de tilemap. Se crea en la raíz del sprite.
    pub layer: String,
    /// Ancho de cada tile, en píxeles. De 1 a 1024.
    pub tile_width: u32,
    /// Alto de cada tile, en píxeles. De 1 a 1024.
    pub tile_height: u32,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct TilePixel {
    /// Columna dentro del tile. 0 es el borde izquierdo.
    pub x: i32,
    /// Fila dentro del tile. 0 es el borde superior.
    pub y: i32,
    /// Color `#RGB`, `#RRGGBB` o `#RRGGBBAA`.
    pub color: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct TilePlacement {
    /// Columna de la rejilla, desde 0.
    pub col: i32,
    /// Fila de la rejilla, desde 0.
    pub row: i32,
    /// Índice del tile. 0 deja la celda vacía.
    pub tile_index: u32,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct EditTilesParams {
    /// Ruta del archivo `.aseprite` a modificar.
    pub filename: String,
    /// Capa de tilemap.
    pub layer: String,
    /// `paint` dibuja píxeles en un tile del tileset. `place` coloca índices en el mapa.
    pub kind: String,
    /// Tile del tileset que se pinta. 0 está reservado y no se puede dibujar. Si el índice es el siguiente libre, se añade un tile.
    #[serde(default)]
    pub tile_index: Option<u32>,
    /// Píxeles locales del tile. Solo con `paint`.
    #[serde(default)]
    pub pixels: Option<Vec<TilePixel>>,
    /// Frame en base 1. Solo con `place`. Vacío: el frame 1.
    #[serde(default)]
    pub frame: Option<u32>,
    /// Celdas `{col, row, tile_index}`. Solo con `place`.
    #[serde(default)]
    pub tiles: Option<Vec<TilePlacement>>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct GetTilemapParams {
    /// Ruta del archivo `.aseprite`.
    pub filename: String,
    /// Capa de tilemap.
    pub layer: String,
    /// Frame en base 1. Vacío: el frame 1. Hace falta para leer una celda.
    #[serde(default)]
    pub frame: Option<u32>,
    /// Columna de la rejilla. Tiene que ir con `row`.
    #[serde(default)]
    pub col: Option<i32>,
    /// Fila de la rejilla. Tiene que ir con `col`.
    #[serde(default)]
    pub row: Option<i32>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct SetSliceParams {
    /// Ruta del archivo `.aseprite` a modificar.
    pub filename: String,
    /// Nombre del slice. Si ya existe, se actualiza.
    pub name: String,
    /// Borra el slice. No lo combines con límites, centro ni pivote.
    #[serde(default)]
    pub delete: Option<bool>,
    /// Borde izquierdo del slice.
    #[serde(default)]
    pub x: Option<i32>,
    /// Borde superior del slice.
    #[serde(default)]
    pub y: Option<i32>,
    /// Ancho del slice, en píxeles.
    #[serde(default)]
    pub width: Option<u32>,
    /// Alto del slice, en píxeles.
    #[serde(default)]
    pub height: Option<u32>,
    /// Borde izquierdo del centro 9-patch, relativo al slice.
    #[serde(default)]
    pub center_x: Option<i32>,
    /// Borde superior del centro 9-patch, relativo al slice.
    #[serde(default)]
    pub center_y: Option<i32>,
    /// Ancho del centro 9-patch.
    #[serde(default)]
    pub center_width: Option<u32>,
    /// Alto del centro 9-patch.
    #[serde(default)]
    pub center_height: Option<u32>,
    /// Pivote horizontal, relativo al slice.
    #[serde(default)]
    pub pivot_x: Option<i32>,
    /// Pivote vertical, relativo al slice.
    #[serde(default)]
    pub pivot_y: Option<i32>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct FileParams {
    /// Ruta del archivo `.aseprite`.
    pub filename: String,
}

#[tool_router(router = tiles_router, vis = "pub(crate)")]
impl AsepriteMcpServer {
    #[tool(
        name = "create_tilemap",
        description = "Crea una capa de tilemap en la raíz del sprite y fija la rejilla al tamaño del tile. El índice 0 queda reservado como tile vacío. El tile mide entre 1 y 1024 píxeles de lado.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn create_tilemap(
        &self,
        Parameters(params): Parameters<CreateTilemapParams>,
    ) -> Result<CallToolResult, McpError> {
        let script =
            match create_tilemap_script(&params.layer, params.tile_width, params.tile_height) {
                Ok(script) => script,
                Err(message) => return tool_error(message),
            };
        self.run_lua(
            &params.filename,
            "create_tilemap",
            params.layer.trim(),
            script,
            true,
            format!("Tilemap creado en '{}'", params.filename),
        )
        .await
    }

    #[tool(
        name = "edit_tiles",
        description = "Con kind=paint dibuja píxeles dentro de un tile del tileset; el índice 0 no se puede pintar, y el siguiente índice libre añade un tile. Con kind=place coloca índices en la rejilla de un frame; el índice 0 vacía la celda.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true
        )
    )]
    async fn edit_tiles(
        &self,
        Parameters(params): Parameters<EditTilesParams>,
    ) -> Result<CallToolResult, McpError> {
        let script = match edit_script(&EditSpec {
            layer: &params.layer,
            kind: &params.kind,
            tile_index: params.tile_index,
            pixels: params.pixels.as_deref().unwrap_or(&[]),
            frame: params.frame,
            tiles: params.tiles.as_deref().unwrap_or(&[]),
        }) {
            Ok(script) => script,
            Err(message) => return tool_error(message),
        };
        self.run_lua(
            &params.filename,
            "edit_tiles",
            params.kind.trim(),
            script,
            true,
            format!("Tiles actualizados en '{}'", params.filename),
        )
        .await
    }

    #[tool(
        name = "get_tilemap",
        description = "Lee en memoria el tamaño del tile, cuántos tiles reales hay y las columnas y filas del mapa. Si indicas col y row, también devuelve el índice de esa celda y si está volteada. No abre Aseprite.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true
        )
    )]
    async fn get_tilemap(
        &self,
        Parameters(params): Parameters<GetTilemapParams>,
    ) -> Result<CallToolResult, McpError> {
        match tilemap_report(
            &params.filename,
            &params.layer,
            params.frame.unwrap_or(1),
            params.col,
            params.row,
        ) {
            Ok(value) => tool_json(&value),
            Err(message) => tool_error(message),
        }
    }

    #[tool(
        name = "set_slice",
        description = "Crea o actualiza un slice. x, y, width y height marcan el rectángulo. center_x, center_y, center_width y center_height definen el centro 9-patch, relativo al slice. pivot_x y pivot_y marcan el pivote. delete lo borra.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true
        )
    )]
    async fn set_slice(
        &self,
        Parameters(params): Parameters<SetSliceParams>,
    ) -> Result<CallToolResult, McpError> {
        let script = match slice_script(&SliceSpec {
            name: &params.name,
            delete: params.delete.unwrap_or(false),
            x: params.x,
            y: params.y,
            width: params.width,
            height: params.height,
            center_x: params.center_x,
            center_y: params.center_y,
            center_width: params.center_width,
            center_height: params.center_height,
            pivot_x: params.pivot_x,
            pivot_y: params.pivot_y,
        }) {
            Ok(script) => script,
            Err(message) => return tool_error(message),
        };
        self.run_lua(
            &params.filename,
            "set_slice",
            params.name.trim(),
            script,
            true,
            format!("Slice actualizado en '{}'", params.filename),
        )
        .await
    }

    #[tool(
        name = "list_slices",
        description = "Lista los slices del archivo en memoria, con sus límites, el centro 9-patch y el pivote de cada clave de frame. No abre Aseprite.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true
        )
    )]
    async fn list_slices(
        &self,
        Parameters(params): Parameters<FileParams>,
    ) -> Result<CallToolResult, McpError> {
        match slices_report(&params.filename) {
            Ok(value) => tool_json(&value),
            Err(message) => tool_error(message),
        }
    }
}

struct EditSpec<'a> {
    layer: &'a str,
    kind: &'a str,
    tile_index: Option<u32>,
    pixels: &'a [TilePixel],
    frame: Option<u32>,
    tiles: &'a [TilePlacement],
}

struct SliceSpec<'a> {
    name: &'a str,
    delete: bool,
    x: Option<i32>,
    y: Option<i32>,
    width: Option<u32>,
    height: Option<u32>,
    center_x: Option<i32>,
    center_y: Option<i32>,
    center_width: Option<u32>,
    center_height: Option<u32>,
    pivot_x: Option<i32>,
    pivot_y: Option<i32>,
}

struct Bounds {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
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

fn save_script(body: &str) -> String {
    format!(
        "{body}\n\
spr:saveAs(spr.filename)\n\
print(\"OK\")\n"
    )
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

fn require_text<'a>(value: &'a str, empty: &str) -> Result<&'a str, String> {
    let value = value.trim();
    if value.is_empty() {
        Err(empty.to_string())
    } else {
        Ok(value)
    }
}

fn tile_side(value: u32) -> Result<u32, String> {
    if (1..=MAX_TILE_SIDE).contains(&value) {
        Ok(value)
    } else {
        Err(format!(
            "El lado del tile debe estar entre 1 y {MAX_TILE_SIDE}"
        ))
    }
}

fn slice_side(value: u32) -> Result<u32, String> {
    if value == 0 || value > MAX_SLICE_SIDE {
        Err(format!(
            "El ancho y el alto deben estar entre 1 y {MAX_SLICE_SIDE}"
        ))
    } else {
        Ok(value)
    }
}

fn frame_index(frame: u32) -> Result<u32, String> {
    if frame == 0 {
        Err("El frame empieza en 1".to_string())
    } else {
        Ok(frame)
    }
}

fn quad(
    x: Option<i32>,
    y: Option<i32>,
    width: Option<u32>,
    height: Option<u32>,
    label: &str,
) -> Result<Option<Bounds>, String> {
    let present = [x.is_some(), y.is_some(), width.is_some(), height.is_some()]
        .into_iter()
        .filter(|flag| *flag)
        .count();
    if present == 0 {
        return Ok(None);
    }
    if present != 4 {
        return Err(format!("{label} necesita x, y, ancho y alto juntos"));
    }
    Ok(Some(Bounds {
        x: x.unwrap_or(0),
        y: y.unwrap_or(0),
        width: slice_side(width.unwrap_or(0))?,
        height: slice_side(height.unwrap_or(0))?,
    }))
}

fn create_tilemap_script(layer: &str, tile_width: u32, tile_height: u32) -> Result<String, String> {
    let layer = require_text(layer, "Indica el nombre de la capa")?;
    let tile_width = tile_side(tile_width)?;
    let tile_height = tile_side(tile_height)?;
    let escaped = lua_escape(layer);
    let tile_width = tile_width.to_string();
    let tile_height = tile_height.to_string();
    Ok(save_script(&fill(
        r#"@@FIND@@
local spr = app.activeSprite
if not spr then print("ERROR:No hay un sprite activo") return end
local name_taken = false
for _, layer in ipairs(spr.layers) do
    if layer.name == "@@LAYER@@" then name_taken = true break end
end
if name_taken then print("ERROR:Ya existe una capa con ese nombre") return end
app.transaction(function()
    spr.gridBounds = Rectangle(0, 0, @@TW@@, @@TH@@)
    app.command.NewLayer{ tilemap = true }
    app.activeLayer.name = "@@LAYER@@"
end)"#,
        &[
            ("FIND", FIND_LAYER),
            ("LAYER", escaped.as_str()),
            ("TW", tile_width.as_str()),
            ("TH", tile_height.as_str()),
        ],
    )))
}

fn edit_kind(kind: &str) -> Result<&'static str, String> {
    match kind.trim().to_ascii_lowercase().as_str() {
        "paint" | "pintar" | "dibujar" => Ok("paint"),
        "place" | "colocar" | "poner" => Ok("place"),
        other => Err(format!("Acción desconocida '{other}'. Usa paint o place")),
    }
}

fn edit_script(spec: &EditSpec<'_>) -> Result<String, String> {
    let layer = require_text(spec.layer, "Indica el nombre de la capa")?;
    match edit_kind(spec.kind)? {
        "paint" => paint_script(layer, spec.tile_index, spec.pixels),
        "place" => place_script(layer, spec.frame.unwrap_or(1), spec.tiles),
        _ => unreachable!("edit_kind solo devuelve paint o place"),
    }
}

fn paint_script(
    layer: &str,
    tile_index: Option<u32>,
    pixels: &[TilePixel],
) -> Result<String, String> {
    let Some(tile_index) = tile_index else {
        return Err("paint necesita tile_index".to_string());
    };
    if tile_index < 1 {
        return Err("tile_index empieza en 1; el 0 es el tile vacío".to_string());
    }
    if pixels.is_empty() {
        return Err("La lista de píxeles está vacía".to_string());
    }
    if pixels.len() > MAX_EDITS {
        return Err(format!(
            "Demasiados píxeles ({}); el máximo es {MAX_EDITS}",
            pixels.len()
        ));
    }
    let mut puts = String::new();
    for pixel in pixels {
        let color = parse_color(&pixel.color)?;
        puts.push_str(&format!(
            "        put(img, {}, {}, app.pixelColor.rgba({}, {}, {}, {}))\n",
            pixel.x, pixel.y, color.r, color.g, color.b, color.a
        ));
    }
    let escaped = lua_escape(layer);
    let tile_index = tile_index.to_string();
    Ok(save_script(&fill(
        r#"@@FIND@@
local spr = app.activeSprite
if not spr then print("ERROR:No hay un sprite activo") return end
local target = find_layer(spr, "@@LAYER@@")
if not target then print("ERROR:No se encontró la capa") return end
if not target.isTilemap then print("ERROR:La capa no es un tilemap") return end
local ts = target.tileset
if not ts then print("ERROR:La capa no tiene tileset") return end
local idx = @@INDEX@@
if idx > #ts then
    print("ERROR:tile_index fuera de rango")
    return
end
app.transaction(function()
    if idx == #ts then spr:newTile(ts) end
    local tile = ts:tile(idx)
    local img = tile.image:clone()
    local function put(im, x, y, color)
        if x >= 0 and y >= 0 and x < im.width and y < im.height then
            im:putPixel(x, y, color)
        end
    end
@@PUTS@@
    tile.image = img
end)"#,
        &[
            ("FIND", FIND_LAYER),
            ("LAYER", escaped.as_str()),
            ("INDEX", tile_index.as_str()),
            ("PUTS", puts.as_str()),
        ],
    )))
}

fn place_script(layer: &str, frame: u32, tiles: &[TilePlacement]) -> Result<String, String> {
    let frame = frame_index(frame)?;
    if tiles.is_empty() {
        return Err("La lista de tiles está vacía".to_string());
    }
    if tiles.len() > MAX_EDITS {
        return Err(format!(
            "Demasiados tiles ({}); el máximo es {MAX_EDITS}",
            tiles.len()
        ));
    }
    for tile in tiles {
        if tile.col < 0 || tile.row < 0 {
            return Err("La columna y la fila empiezan en 0".to_string());
        }
    }
    let entries = tiles
        .iter()
        .map(|tile| format!("{{{}, {}, {}}}", tile.col, tile.row, tile.tile_index))
        .collect::<Vec<_>>()
        .join(", ");
    let escaped = lua_escape(layer);
    let frame = frame.to_string();
    Ok(save_script(&fill(
        r#"@@FIND@@
local spr = app.activeSprite
if not spr then print("ERROR:No hay un sprite activo") return end
local idx = @@FRAME@@
if idx < 1 or idx > #spr.frames then print("ERROR:El frame está fuera de rango") return end
local target = find_layer(spr, "@@LAYER@@")
if not target then print("ERROR:No se encontró la capa") return end
if not target.isTilemap then print("ERROR:La capa no es un tilemap") return end
local ts = target.tileset
local grid = spr.gridBounds
local tw, th = grid.width, grid.height
if tw < 1 or th < 1 then print("ERROR:La rejilla del sprite no tiene tamaño") return end
local cols = math.ceil(spr.width / tw)
local rows = math.ceil(spr.height / th)
local tiles = { @@TILES@@ }
for _, t in ipairs(tiles) do
    if t[1] < 0 or t[1] >= cols or t[2] < 0 or t[2] >= rows then
        print("ERROR:La celda queda fuera del mapa")
        return
    end
    if t[3] < 0 or t[3] >= #ts then
        print("ERROR:tile_index fuera de rango")
        return
    end
end
app.transaction(function()
    local frame = spr.frames[idx]
    local cel = target:cel(frame)
    local img
    if cel and cel.image.width == cols and cel.image.height == rows and cel.position.x == 0 and cel.position.y == 0 then
        img = cel.image
    else
        img = Image(cols, rows, ColorMode.TILEMAP)
        if cel then
            local old = cel.image
            local ox = cel.position.x // tw
            local oy = cel.position.y // th
            for y = 0, old.height - 1 do
                for x = 0, old.width - 1 do
                    local nx, ny = x + ox, y + oy
                    if nx >= 0 and ny >= 0 and nx < cols and ny < rows then
                        img:putPixel(nx, ny, old:getPixel(x, y))
                    end
                end
            end
        end
        cel = spr:newCel(target, frame, img, Point(0, 0))
    end
    for _, t in ipairs(tiles) do
        img:putPixel(t[1], t[2], t[3])
    end
    cel.image = img
end)"#,
        &[
            ("FIND", FIND_LAYER),
            ("LAYER", escaped.as_str()),
            ("FRAME", frame.as_str()),
            ("TILES", entries.as_str()),
        ],
    )))
}

fn slice_script(spec: &SliceSpec<'_>) -> Result<String, String> {
    let name = require_text(spec.name, "Indica el nombre del slice")?;
    let bounds = quad(spec.x, spec.y, spec.width, spec.height, "El rectángulo")?;
    let center = quad(
        spec.center_x,
        spec.center_y,
        spec.center_width,
        spec.center_height,
        "El centro 9-patch",
    )?;
    let pivot = match (spec.pivot_x, spec.pivot_y) {
        (None, None) => None,
        (Some(x), Some(y)) => Some((x, y)),
        _ => return Err("pivot_x y pivot_y tienen que ir juntos".to_string()),
    };
    if spec.delete && (bounds.is_some() || center.is_some() || pivot.is_some()) {
        return Err("Para borrar el slice no indiques límites, centro ni pivote".to_string());
    }
    let escaped = lua_escape(name);
    if spec.delete {
        return Ok(save_script(&fill(
            r#"local function find_slice(spr, name)
    for _, slice in ipairs(spr.slices) do
        if slice.name == name then return slice end
    end
    return nil
end
local spr = app.activeSprite
if not spr then print("ERROR:No hay un sprite activo") return end
local slice = find_slice(spr, "@@NAME@@")
if not slice then print("ERROR:No se encontró el slice") return end
app.transaction(function()
    spr:deleteSlice(slice)
end)"#,
            &[("NAME", escaped.as_str())],
        )));
    }
    if bounds.is_none() && center.is_none() && pivot.is_none() {
        return Err("Indica los límites, el centro 9-patch o el pivote".to_string());
    }
    let bounds = bounds.unwrap_or(Bounds {
        x: 0,
        y: 0,
        width: 1,
        height: 1,
    });
    let center = center.unwrap_or(Bounds {
        x: 0,
        y: 0,
        width: 1,
        height: 1,
    });
    let (pivot_x, pivot_y) = pivot.unwrap_or((0, 0));
    let has_bounds = if spec.x.is_some() { "true" } else { "false" };
    let has_center = if spec.center_x.is_some() {
        "true"
    } else {
        "false"
    };
    let has_pivot = if spec.pivot_x.is_some() {
        "true"
    } else {
        "false"
    };
    let x = bounds.x.to_string();
    let y = bounds.y.to_string();
    let width = bounds.width.to_string();
    let height = bounds.height.to_string();
    let cx = center.x.to_string();
    let cy = center.y.to_string();
    let cw = center.width.to_string();
    let ch = center.height.to_string();
    let px = pivot_x.to_string();
    let py = pivot_y.to_string();
    Ok(save_script(&fill(
        r#"local function find_slice(spr, name)
    for _, slice in ipairs(spr.slices) do
        if slice.name == name then return slice end
    end
    return nil
end
local spr = app.activeSprite
if not spr then print("ERROR:No hay un sprite activo") return end
local slice = find_slice(spr, "@@NAME@@")
if not slice and not @@HAS_BOUNDS@@ then
    print("ERROR:El slice no existe; indica x, y, ancho y alto para crearlo")
    return
end
app.transaction(function()
    if not slice then
        slice = spr:newSlice(Rectangle(@@X@@, @@Y@@, @@W@@, @@H@@))
        slice.name = "@@NAME@@"
    elseif @@HAS_BOUNDS@@ then
        slice.bounds = Rectangle(@@X@@, @@Y@@, @@W@@, @@H@@)
    end
    if @@HAS_CENTER@@ then slice.center = Rectangle(@@CX@@, @@CY@@, @@CW@@, @@CH@@) end
    if @@HAS_PIVOT@@ then slice.pivot = Point(@@PX@@, @@PY@@) end
end)"#,
        &[
            ("NAME", escaped.as_str()),
            ("HAS_BOUNDS", has_bounds),
            ("HAS_CENTER", has_center),
            ("HAS_PIVOT", has_pivot),
            ("X", x.as_str()),
            ("Y", y.as_str()),
            ("W", width.as_str()),
            ("H", height.as_str()),
            ("CX", cx.as_str()),
            ("CY", cy.as_str()),
            ("CW", cw.as_str()),
            ("CH", ch.as_str()),
            ("PX", px.as_str()),
            ("PY", py.as_str()),
        ],
    )))
}

fn tilemap_report(
    path: &str,
    layer_name: &str,
    frame: u32,
    col: Option<i32>,
    row: Option<i32>,
) -> Result<Value, String> {
    let frame = frame_index(frame)?;
    let layer_name = require_text(layer_name, "Indica el nombre de la capa")?;
    let cell = match (col, row) {
        (None, None) => None,
        (Some(col), Some(row)) => Some((col, row)),
        _ => return Err("col y row tienen que ir juntos".to_string()),
    };
    aseprite_file(path)?;
    let sprite = SpriteFile::from_path(path).map_err(|error| error.to_string())?;
    let layer_index = sprite
        .find_layer(layer_name)
        .ok_or_else(|| "No se encontró la capa".to_string())?;
    let layer = &sprite.layers[layer_index];
    let LayerKind::Tilemap { tileset_index } = layer.kind else {
        return Err("La capa no es un tilemap".to_string());
    };
    let tileset = sprite
        .tilesets
        .get(tileset_index as usize)
        .or_else(|| {
            sprite
                .tilesets
                .iter()
                .find(|tileset| tileset.id == tileset_index)
        })
        .ok_or_else(|| "La capa no tiene tileset".to_string())?;
    if tileset.tile_width == 0 || tileset.tile_height == 0 {
        return Err("El tileset no tiene tamaño".to_string());
    }
    let frame_index = usize::try_from(frame)
        .ok()
        .filter(|index| *index >= 1 && *index <= sprite.frames.len())
        .ok_or_else(|| "El frame está fuera de rango".to_string())?;
    let placed = resolve_tilemap(&sprite, layer.index, frame_index)?;
    let (columns, rows) = match &placed {
        Some((_, _, tiles)) => (u32::from(tiles.width_tiles), u32::from(tiles.height_tiles)),
        None => (
            tile_span(sprite.width, tileset.tile_width),
            tile_span(sprite.height, tileset.tile_height),
        ),
    };
    let real_tiles = if tileset.empty_zero {
        tileset.tile_count.saturating_sub(1)
    } else {
        tileset.tile_count
    };
    let mut body = Map::new();
    body.insert("capa".to_string(), json!(layer.name));
    body.insert("ancho_tile".to_string(), json!(tileset.tile_width));
    body.insert("alto_tile".to_string(), json!(tileset.tile_height));
    body.insert("cantidad".to_string(), json!(real_tiles));
    body.insert("columnas".to_string(), json!(columns));
    body.insert("filas".to_string(), json!(rows));
    if let Some((col, row)) = cell {
        let (index, flip_x, flip_y, flip_d) = match &placed {
            Some((origin_x, origin_y, tiles)) => read_cell(
                tiles,
                col,
                row,
                *origin_x,
                *origin_y,
                i32::from(tileset.tile_width),
                i32::from(tileset.tile_height),
            ),
            None => (0, false, false, false),
        };
        body.insert("columna".to_string(), json!(col));
        body.insert("fila".to_string(), json!(row));
        body.insert("indice".to_string(), json!(index));
        body.insert("voltear_x".to_string(), json!(flip_x));
        body.insert("voltear_y".to_string(), json!(flip_y));
        body.insert("voltear_diagonal".to_string(), json!(flip_d));
    }
    Ok(Value::Object(body))
}

fn tile_span(pixels: u16, tile: u16) -> u32 {
    u32::from(pixels).div_ceil(u32::from(tile.max(1)))
}

fn resolve_tilemap(
    sprite: &SpriteFile,
    layer_index: usize,
    frame_1: usize,
) -> Result<Option<(i32, i32, &TilemapData)>, String> {
    let Some(cel) = sprite.frames[frame_1 - 1]
        .cels
        .iter()
        .find(|cel| cel.layer_index as usize == layer_index)
    else {
        return Ok(None);
    };
    let origin = (i32::from(cel.x), i32::from(cel.y));
    let content = match &cel.content {
        CelContent::Linked { target_frame } => {
            let target = sprite
                .frames
                .get(*target_frame as usize)
                .ok_or_else(|| "El cel enlazado apunta a un frame que no existe".to_string())?;
            target
                .cels
                .iter()
                .find(|candidate| candidate.layer_index as usize == layer_index)
                .map(|candidate| &candidate.content)
        }
        other => Some(other),
    };
    match content {
        Some(CelContent::Tilemap(tiles)) => Ok(Some((origin.0, origin.1, tiles))),
        Some(_) => Err("El cel de esa capa no es un tilemap".to_string()),
        None => Ok(None),
    }
}

fn read_cell(
    tiles: &TilemapData,
    col: i32,
    row: i32,
    origin_x: i32,
    origin_y: i32,
    tile_w: i32,
    tile_h: i32,
) -> (u32, bool, bool, bool) {
    if tile_w <= 0 || tile_h <= 0 {
        return (0, false, false, false);
    }
    let local_x = col - origin_x.div_euclid(tile_w);
    let local_y = row - origin_y.div_euclid(tile_h);
    if local_x < 0
        || local_y < 0
        || local_x >= i32::from(tiles.width_tiles)
        || local_y >= i32::from(tiles.height_tiles)
    {
        return (0, false, false, false);
    }
    let index = local_y as usize * tiles.width_tiles as usize + local_x as usize;
    let raw = tiles.tiles.get(index).copied().unwrap_or(0);
    let id = if tiles.tile_id_mask != 0 {
        raw & tiles.tile_id_mask
    } else {
        raw
    };
    let flip = |mask: u32| mask != 0 && raw & mask != 0;
    (
        id,
        flip(tiles.x_flip_mask),
        flip(tiles.y_flip_mask),
        flip(tiles.diag_flip_mask),
    )
}

fn slices_report(path: &str) -> Result<Value, String> {
    aseprite_file(path)?;
    let sprite = SpriteFile::from_path(path).map_err(|error| error.to_string())?;
    let mut entries = Vec::new();
    for slice in &sprite.slices {
        if slice.keys.is_empty() {
            entries.push(json!({ "nombre": slice.name }));
            continue;
        }
        for key in &slice.keys {
            let mut item = Map::new();
            item.insert("nombre".to_string(), json!(slice.name));
            item.insert("frame".to_string(), json!(key.frame));
            item.insert("x".to_string(), json!(key.bounds.x));
            item.insert("y".to_string(), json!(key.bounds.y));
            item.insert("ancho".to_string(), json!(key.bounds.width));
            item.insert("alto".to_string(), json!(key.bounds.height));
            if let Some(center) = key.center {
                item.insert(
                    "centro".to_string(),
                    json!({
                        "x": center.x,
                        "y": center.y,
                        "ancho": center.width,
                        "alto": center.height,
                    }),
                );
            }
            if let Some((px, py)) = key.pivot {
                item.insert("pivote".to_string(), json!({ "x": px, "y": py }));
            }
            entries.push(Value::Object(item));
        }
    }
    Ok(json!({ "cantidad": entries.len(), "slices": entries }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use aseprite_format::{ColorMode, LayerSpec, SpriteBuilder};

    fn closed(script: &str) {
        assert!(!script.contains("@@"), "{script}");
    }

    #[test]
    fn crear_pintar_y_colocar_rechazan_lo_incompleto() {
        assert!(create_tilemap_script("Suelo", 0, 8).is_err());
        let created = create_tilemap_script("Capa \"A\"", 8, 8).unwrap();
        closed(&created);
        assert!(created.contains("NewLayer{ tilemap = true }"));
        assert!(created.contains("Rectangle(0, 0, 8, 8)"));
        assert!(created.contains("Capa \\\"A\\\""));

        assert!(
            paint_script(
                "Mapa",
                Some(0),
                &[TilePixel {
                    x: 0,
                    y: 0,
                    color: "#f00".into()
                }]
            )
            .is_err()
        );
        let painted = paint_script(
            "Mapa",
            Some(1),
            &[TilePixel {
                x: 0,
                y: 1,
                color: "#ff0000".into(),
            }],
        )
        .unwrap();
        closed(&painted);
        assert!(painted.contains("rgba(255, 0, 0, 255)"));
        assert!(!painted.contains("#ff0000"));

        assert!(place_script("Mapa", 1, &[]).is_err());
        let placed = place_script(
            "Mapa",
            1,
            &[TilePlacement {
                col: 2,
                row: 3,
                tile_index: 0,
            }],
        )
        .unwrap();
        closed(&placed);
        assert!(placed.contains("{2, 3, 0}"));
        assert!(
            edit_script(&EditSpec {
                layer: "Mapa",
                kind: "sepia",
                tile_index: None,
                pixels: &[],
                frame: None,
                tiles: &[],
            })
            .is_err()
        );
    }

    #[test]
    fn el_slice_exige_el_rectangulo_completo_y_borra_sin_crearlo() {
        assert!(
            slice_script(&SliceSpec {
                name: "Boton",
                delete: false,
                x: Some(1),
                y: None,
                width: Some(4),
                height: Some(4),
                center_x: None,
                center_y: None,
                center_width: None,
                center_height: None,
                pivot_x: None,
                pivot_y: None,
            })
            .is_err()
        );
        let removed = slice_script(&SliceSpec {
            name: "Boton",
            delete: true,
            x: None,
            y: None,
            width: None,
            height: None,
            center_x: None,
            center_y: None,
            center_width: None,
            center_height: None,
            pivot_x: None,
            pivot_y: None,
        })
        .unwrap();
        closed(&removed);
        assert!(removed.contains("deleteSlice"));
        assert!(!removed.contains("newSlice"));
        let updated = slice_script(&SliceSpec {
            name: "Boton",
            delete: false,
            x: Some(0),
            y: Some(0),
            width: Some(8),
            height: Some(8),
            center_x: Some(2),
            center_y: Some(2),
            center_width: Some(4),
            center_height: Some(4),
            pivot_x: Some(1),
            pivot_y: Some(1),
        })
        .unwrap();
        closed(&updated);
        assert!(updated.contains("slice.center = Rectangle(2, 2, 4, 4)"));
        assert!(updated.contains("slice.pivot = Point(1, 1)"));
    }

    #[test]
    fn la_lectura_en_memoria_devuelve_el_tile_volteado_y_el_pivote() {
        let bytes = {
            let mut builder = SpriteBuilder::new(8, 8, ColorMode::Rgba);
            let mut strip = vec![0u8; 2 * 4 * 4];
            strip[16..20].copy_from_slice(&[255, 0, 0, 255]);
            builder.add_tileset(0, "Terreno", 2, 2, 2, strip);
            let layer = builder.add_layer(LayerSpec::tilemap("Mapa", 0));
            let frame = builder.add_frame(100);
            builder.add_tilemap_cel(frame, layer, 0, 0, 2, 1, &[1, 0xC000_0001]);
            builder.add_slice("Boton", 1, 1, 2, 6, 4, Some((3, 4)));
            builder.build()
        };
        let path = std::env::temp_dir().join(format!(
            "aseprite-mcp-tiles-unit-{}.aseprite",
            std::process::id()
        ));
        std::fs::write(&path, bytes).expect("fixture");
        let path = path.to_string_lossy().to_string();

        let report = tilemap_report(&path, "Mapa", 1, Some(1), Some(0)).unwrap();
        assert_eq!(report["ancho_tile"], 2);
        assert_eq!(report["cantidad"], 1);
        assert_eq!(report["indice"], 1);
        assert_eq!(report["voltear_x"], true);
        assert_eq!(report["voltear_y"], true);
        assert_eq!(report["voltear_diagonal"], false);

        let slices = slices_report(&path).unwrap();
        assert_eq!(slices["cantidad"], 1);
        assert_eq!(slices["slices"][0]["nombre"], "Boton");
        assert_eq!(slices["slices"][0]["ancho"], 6);
        assert_eq!(slices["slices"][0]["pivote"]["x"], 3);
        let _ = std::fs::remove_file(path);
    }
}
