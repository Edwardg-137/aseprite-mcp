use super::{design::run, managed, palette::FileParams, read_sprite, tool_error, tool_json};
use crate::AsepriteMcpServer;
use aseprite_format::{CelContent, LayerKind, SpriteFile, TilemapData};
use rmcp::{
    ErrorData as McpError,
    handler::server::wrapper::Parameters,
    model::CallToolResult,
    schemars::{self, JsonSchema},
    tool, tool_router,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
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

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CreateTilemap {
    filename: String,
    /// Nombre de la capa nueva en la raíz.
    layer: String,
    /// Ancho del mosaico en píxeles, de 1 a 1024.
    tile_width: u16,
    /// Alto del mosaico en píxeles, de 1 a 1024.
    tile_height: u16,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct TilePixel {
    x: u16,
    y: u16,
    /// Color #RGB, #RRGGBB o #RRGGBBAA.
    color: String,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct TilePlacement {
    col: i32,
    row: i32,
    /// Índice del mosaico. El 0 vacía esta posición.
    tile_index: u32,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct EditTiles {
    filename: String,
    layer: String,
    /// Usa paint para pintar el mosaico o place para colocar índices en el mapa.
    kind: String,
    /// Fotograma en base 1. Por defecto es 1.
    frame: Option<u16>,
    /// Último fotograma autorizado para paint, inclusive.
    end_frame: Option<u16>,
    /// Para paint. Usa un índice existente o el siguiente libre.
    tile_index: Option<u32>,
    /// Para paint. Píxeles locales al mosaico.
    pixels: Option<Vec<TilePixel>>,
    /// Para place. Las coordenadas de rejilla empiezan en 0.
    tiles: Option<Vec<TilePlacement>>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetSlice {
    filename: String,
    name: String,
    /// Borra el slice completo. Omite el rectángulo, el centro y el pivote.
    delete: Option<bool>,
    x: Option<i32>,
    y: Option<i32>,
    width: Option<u32>,
    height: Option<u32>,
    /// Borde izquierdo del centro 9-patch relativo al slice.
    center_x: Option<i32>,
    /// Borde superior del centro 9-patch relativo al slice.
    center_y: Option<i32>,
    center_width: Option<u32>,
    center_height: Option<u32>,
    /// Pivote horizontal relativo al slice.
    pivot_x: Option<i32>,
    /// Pivote vertical relativo al slice.
    pivot_y: Option<i32>,
}

#[tool_router(router = tiles_router, vis = "pub(crate)")]
impl AsepriteMcpServer {
    #[tool(
        name = "create_tilemap",
        description = "Crea una capa de mapa y su tileset independiente en la raíz. Ajusta la rejilla del sprite al tamaño indicado y reserva el índice 0 como mosaico vacío.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn create_tilemap(
        &self,
        Parameters(p): Parameters<CreateTilemap>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("create_tilemap", &p.filename, &p)).await
    }

    #[tool(
        name = "edit_tiles",
        description = "Coloca índices en la rejilla de un fotograma o pinta un mosaico del tileset. Para pintar, autoriza los fotogramas afectados con frame y end_frame. Informa si otra capa o fotograma usa ese mosaico.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true
        )
    )]
    async fn edit_tiles(
        &self,
        Parameters(p): Parameters<EditTiles>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("edit_tiles", &p.filename, &p)).await
    }

    #[tool(
        name = "set_slice",
        description = "Crea o actualiza la clave de un slice en el fotograma 1. Acepta los límites, el centro 9-patch y el pivote. Con delete elimina el slice completo.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn set_slice(
        &self,
        Parameters(p): Parameters<SetSlice>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("set_slice", &p.filename, &p)).await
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
fn tilemap_report(
    path: &str,
    layer_name: &str,
    frame: u32,
    col: Option<i32>,
    row: Option<i32>,
) -> Result<Value, String> {
    let cell = match (col, row) {
        (None, None) => None,
        (Some(col), Some(row)) => Some((col, row)),
        _ => return Err("col y row tienen que ir juntos".to_string()),
    };
    let sprite = read_sprite(path)?;
    let layer_index = sprite.find_layer(layer_name).map_err(|e| e.to_string())?;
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
    let mut content = &cel.content;
    while let CelContent::Linked { target_frame } = content {
        content = &sprite.frames[*target_frame as usize]
            .cels
            .iter()
            .find(|c| c.layer_index as usize == layer_index)
            .ok_or("Celda vinculada ausente")?
            .content;
    }
    match content {
        CelContent::Tilemap(tiles) => Ok(Some((origin.0, origin.1, tiles))),
        _ => Err("La celda de esa capa no es un mapa".into()),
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
    let local_x = col.saturating_sub(origin_x.div_euclid(tile_w));
    let local_y = row.saturating_sub(origin_y.div_euclid(tile_h));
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
    let sprite = read_sprite(path)?;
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
