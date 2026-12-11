//! Módulo 1: Lienzo y capas.
//!
//! `create_canvas` y las ediciones de capas pasan por `aseprite --batch`.
//! `copy_sprite` copia los bytes del archivo para no recomprimir el documento.

use aseprite_batch::{
    FIND_LAYER, MutationReport, MutationRequest, lua_escape, validate_sprite_path,
};
use rmcp::{
    ErrorData as McpError,
    handler::server::wrapper::Parameters,
    model::CallToolResult,
    schemars::{self, JsonSchema},
    tool, tool_router,
};
use serde::Deserialize;

use crate::server::AsepriteMcpServer;
use crate::tools::{tool_error, tool_json};

const BLEND_MODES: &[(&str, &str)] = &[
    ("normal", "BlendMode.NORMAL"),
    ("darken", "BlendMode.DARKEN"),
    ("multiply", "BlendMode.MULTIPLY"),
    ("color_burn", "BlendMode.COLOR_BURN"),
    ("lighten", "BlendMode.LIGHTEN"),
    ("screen", "BlendMode.SCREEN"),
    ("color_dodge", "BlendMode.COLOR_DODGE"),
    ("addition", "BlendMode.ADDITION"),
    ("overlay", "BlendMode.OVERLAY"),
    ("soft_light", "BlendMode.SOFT_LIGHT"),
    ("hard_light", "BlendMode.HARD_LIGHT"),
    ("difference", "BlendMode.DIFFERENCE"),
    ("exclusion", "BlendMode.EXCLUSION"),
    ("subtract", "BlendMode.SUBTRACT"),
    ("divide", "BlendMode.DIVIDE"),
    ("hue", "BlendMode.HSL_HUE"),
    ("saturation", "BlendMode.HSL_SATURATION"),
    ("color", "BlendMode.HSL_COLOR"),
    ("luminosity", "BlendMode.HSL_LUMINOSITY"),
];

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct CreateCanvasParams {
    /// Ancho del lienzo en píxeles, entre 1 y 65535.
    pub width: u32,
    /// Alto del lienzo en píxeles, entre 1 y 65535.
    pub height: u32,
    /// Ruta del archivo `.aseprite` a crear.
    pub filename: String,
    /// Modo de color: `rgba` (por defecto), `gris` o `indexado`.
    #[serde(default)]
    pub color_mode: Option<String>,
    /// Si es `true`, sustituye el archivo cuando ya existe (por defecto `false`).
    #[serde(default)]
    pub overwrite: Option<bool>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct CopySpriteParams {
    /// Ruta del `.aseprite` de origen.
    pub filename: String,
    /// Ruta del `.aseprite` de destino.
    pub output_filename: String,
    /// Si es `true`, sustituye el destino cuando ya existe (por defecto `false`).
    #[serde(default)]
    pub overwrite: Option<bool>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct AddLayerParams {
    /// Ruta del archivo `.aseprite` a modificar.
    pub filename: String,
    /// Nombre visible de la capa nueva.
    pub layer_name: String,
    /// Grupo donde colocarla, por nombre o ruta `grupo/subgrupo` (vacío: nivel superior).
    #[serde(default)]
    pub group: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct AddGroupParams {
    /// Ruta del archivo `.aseprite` a modificar.
    pub filename: String,
    /// Nombre visible del grupo nuevo.
    pub group_name: String,
    /// Grupo padre, por nombre o ruta (vacío: nivel superior).
    #[serde(default)]
    pub parent_group: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct DeleteLayerParams {
    /// Ruta del archivo `.aseprite` a modificar.
    pub filename: String,
    /// Capa o grupo a borrar, por nombre exacto o ruta `grupo/capa`.
    pub layer: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct RenameLayerParams {
    /// Ruta del archivo `.aseprite` a modificar.
    pub filename: String,
    /// Capa o grupo a renombrar.
    pub layer: String,
    /// Nombre nuevo. No puede estar vacío.
    pub new_name: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct DuplicateLayerParams {
    /// Ruta del archivo `.aseprite` a modificar.
    pub filename: String,
    /// Capa de imagen a duplicar, con todos sus *cels*. Un grupo no se duplica.
    pub layer: String,
    /// Nombre de la copia (vacío: el nombre de la capa más ` copia`).
    #[serde(default)]
    pub new_name: Option<String>,
    /// Grupo donde colocar la copia (vacío: justo encima del original).
    #[serde(default)]
    pub group: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct ReorderLayerParams {
    /// Ruta del archivo `.aseprite` a modificar.
    pub filename: String,
    /// Capa o grupo a mover, dentro de su mismo padre.
    pub layer: String,
    /// Posición en base 1 dentro del padre. `1` es el fondo de esa pila.
    pub position: u32,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct SetLayerPropsParams {
    /// Ruta del archivo `.aseprite` a modificar.
    pub filename: String,
    /// Capa o grupo a modificar.
    pub layer: String,
    /// Visibilidad. Omítelo para no cambiarla.
    #[serde(default)]
    pub visible: Option<bool>,
    /// Opacidad de 0 a 255. Omítela para no cambiarla.
    #[serde(default)]
    pub opacity: Option<u32>,
    /// Modo de mezcla (`normal`, `multiply`, `screen`, …). Omítelo para no cambiarlo.
    #[serde(default)]
    pub blend_mode: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct MergeLayersParams {
    /// Ruta del archivo `.aseprite` a modificar.
    pub filename: String,
    /// `down` fusiona `layer` con la capa de debajo. `flatten` aplana todo el sprite.
    pub action: String,
    /// Capa a fusionar hacia abajo. Obligatoria si `action` es `down`.
    #[serde(default)]
    pub layer: Option<String>,
}

#[tool_router(router = canvas_router, vis = "pub(crate)")]
impl AsepriteMcpServer {
    #[tool(
        name = "create_canvas",
        description = "Crea un archivo .aseprite nuevo con el tamaño y el modo de color indicados. No abre Aseprite en pantalla. Por defecto no sustituye un archivo ya existente.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn create_canvas(
        &self,
        Parameters(params): Parameters<CreateCanvasParams>,
    ) -> Result<CallToolResult, McpError> {
        if let Err(message) = validate_aseprite_path(&params.filename) {
            return tool_error(message);
        }
        if params.width == 0 || params.height == 0 || params.width > 65535 || params.height > 65535
        {
            return tool_error("El ancho y el alto deben estar entre 1 y 65535 píxeles");
        }
        let mode = match color_mode_lua(params.color_mode.as_deref()) {
            Ok(mode) => mode,
            Err(message) => return tool_error(message),
        };
        let overwrite = params.overwrite.unwrap_or(false);
        if !overwrite
            && tokio::fs::try_exists(&params.filename)
                .await
                .unwrap_or(false)
        {
            return tool_error(format!(
                "El archivo de destino ya existe: '{}'",
                params.filename
            ));
        }
        let script = create_canvas_script(params.width, params.height, &params.filename, mode);
        self.run_lua(
            &params.filename,
            "create_canvas",
            &format!("{}x{}", params.width, params.height),
            script,
            false,
            format!(
                "Lienzo de {}x{} creado en '{}'",
                params.width, params.height, params.filename
            ),
        )
        .await
    }

    #[tool(
        name = "copy_sprite",
        description = "Copia un .aseprite a otra ruta conservando capas, frames, tags y slices. La copia es byte a byte y deja un snapshot del destino.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn copy_sprite(
        &self,
        Parameters(params): Parameters<CopySpriteParams>,
    ) -> Result<CallToolResult, McpError> {
        if let Err(message) = validate_aseprite_path(&params.filename) {
            return tool_error(message);
        }
        if let Err(message) = validate_aseprite_path(&params.output_filename) {
            return tool_error(message);
        }
        match self
            .batch
            .copy_sprite_file(
                std::path::Path::new(&params.filename),
                std::path::Path::new(&params.output_filename),
                params.overwrite.unwrap_or(false),
            )
            .await
        {
            Ok(report) => mutation_result(
                &format!(
                    "Sprite copiado de '{}' a '{}'",
                    params.filename, params.output_filename
                ),
                report,
            ),
            Err(error) => tool_error(error.to_string()),
        }
    }

    #[tool(
        name = "add_layer",
        description = "Añade una capa de imagen vacía. Con `group` la coloca dentro de un grupo existente, buscado por nombre exacto o por ruta grupo/subgrupo.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn add_layer(
        &self,
        Parameters(params): Parameters<AddLayerParams>,
    ) -> Result<CallToolResult, McpError> {
        let group = params.group.unwrap_or_default();
        let script = match add_layer_script(&params.layer_name, &group) {
            Ok(script) => script,
            Err(message) => return tool_error(message),
        };
        let where_txt = if group.is_empty() {
            String::new()
        } else {
            format!(" dentro de '{group}'")
        };
        self.run_lua(
            &params.filename,
            "add_layer",
            &params.layer_name,
            script,
            true,
            format!(
                "Capa '{}' añadida{where_txt} en '{}'",
                params.layer_name, params.filename
            ),
        )
        .await
    }

    #[tool(
        name = "add_group",
        description = "Añade un grupo de capas vacío. `parent_group` lo anida dentro de otro grupo.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn add_group(
        &self,
        Parameters(params): Parameters<AddGroupParams>,
    ) -> Result<CallToolResult, McpError> {
        let parent = params.parent_group.unwrap_or_default();
        let script = match add_group_script(&params.group_name, &parent) {
            Ok(script) => script,
            Err(message) => return tool_error(message),
        };
        self.run_lua(
            &params.filename,
            "add_group",
            &params.group_name,
            script,
            true,
            format!(
                "Grupo '{}' creado en '{}'",
                params.group_name, params.filename
            ),
        )
        .await
    }

    #[tool(
        name = "delete_layer",
        description = "Borra una capa o un grupo por nombre o ruta. No permite borrar la única capa de nivel superior.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn delete_layer(
        &self,
        Parameters(params): Parameters<DeleteLayerParams>,
    ) -> Result<CallToolResult, McpError> {
        let script = match delete_layer_script(&params.layer) {
            Ok(script) => script,
            Err(message) => return tool_error(message),
        };
        self.run_lua(
            &params.filename,
            "delete_layer",
            &params.layer,
            script,
            true,
            format!("Capa '{}' eliminada de '{}'", params.layer, params.filename),
        )
        .await
    }

    #[tool(
        name = "rename_layer",
        description = "Renombra una capa o un grupo. El nombre nuevo es literal: una barra no crea una ruta.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn rename_layer(
        &self,
        Parameters(params): Parameters<RenameLayerParams>,
    ) -> Result<CallToolResult, McpError> {
        let script = match rename_layer_script(&params.layer, &params.new_name) {
            Ok(script) => script,
            Err(message) => return tool_error(message),
        };
        self.run_lua(
            &params.filename,
            "rename_layer",
            &format!("{} -> {}", params.layer, params.new_name),
            script,
            true,
            format!(
                "Capa '{}' renombrada a '{}' en '{}'",
                params.layer, params.new_name, params.filename
            ),
        )
        .await
    }

    #[tool(
        name = "duplicate_layer",
        description = "Duplica una capa de imagen y todos sus cels, conservando opacidad y modo de mezcla. Para un grupo, duplica sus capas interiores por separado.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn duplicate_layer(
        &self,
        Parameters(params): Parameters<DuplicateLayerParams>,
    ) -> Result<CallToolResult, McpError> {
        let new_name = params.new_name.unwrap_or_default();
        let group = params.group.unwrap_or_default();
        let script = match duplicate_layer_script(&params.layer, &new_name, &group) {
            Ok(script) => script,
            Err(message) => return tool_error(message),
        };
        self.run_lua(
            &params.filename,
            "duplicate_layer",
            &params.layer,
            script,
            true,
            format!("Capa '{}' duplicada en '{}'", params.layer, params.filename),
        )
        .await
    }

    #[tool(
        name = "reorder_layer",
        description = "Mueve una capa o grupo dentro de su mismo padre. La posición 1 es el fondo de esa pila y la más alta queda delante.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn reorder_layer(
        &self,
        Parameters(params): Parameters<ReorderLayerParams>,
    ) -> Result<CallToolResult, McpError> {
        if params.position == 0 {
            return tool_error("La posición empieza en 1 (el fondo de la pila)");
        }
        let script = match reorder_layer_script(&params.layer, params.position) {
            Ok(script) => script,
            Err(message) => return tool_error(message),
        };
        self.run_lua(
            &params.filename,
            "reorder_layer",
            &format!("{} -> {}", params.layer, params.position),
            script,
            true,
            format!(
                "Capa '{}' movida a la posición {} en '{}'",
                params.layer, params.position, params.filename
            ),
        )
        .await
    }

    #[tool(
        name = "set_layer_props",
        description = "Cambia visibilidad, opacidad (0-255) y modo de mezcla de una capa o grupo. Indica solo las propiedades que quieras modificar.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true
        )
    )]
    async fn set_layer_props(
        &self,
        Parameters(params): Parameters<SetLayerPropsParams>,
    ) -> Result<CallToolResult, McpError> {
        let script = match set_layer_props_script(
            &params.layer,
            params.visible,
            params.opacity,
            params.blend_mode.as_deref(),
        ) {
            Ok(script) => script,
            Err(message) => return tool_error(message),
        };
        self.run_lua(
            &params.filename,
            "set_layer_props",
            &params.layer,
            script,
            true,
            format!(
                "Propiedades de '{}' actualizadas en '{}'",
                params.layer, params.filename
            ),
        )
        .await
    }

    #[tool(
        name = "merge_layers",
        description = "Fusiona capas. `action=down` une la capa indicada con la de debajo. `action=flatten` aplana todo el sprite en una sola capa.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn merge_layers(
        &self,
        Parameters(params): Parameters<MergeLayersParams>,
    ) -> Result<CallToolResult, McpError> {
        let script = match merge_layers_script(&params.action, params.layer.as_deref()) {
            Ok(script) => script,
            Err(message) => return tool_error(message),
        };
        let message = if params.action.trim().eq_ignore_ascii_case("flatten") {
            format!("Sprite aplanado en '{}'", params.filename)
        } else {
            format!(
                "Capa '{}' fusionada hacia abajo en '{}'",
                params.layer.unwrap_or_default(),
                params.filename
            )
        };
        self.run_lua(
            &params.filename,
            "merge_layers",
            &params.action,
            script,
            true,
            message,
        )
        .await
    }

    pub(crate) async fn run_lua(
        &self,
        filename: &str,
        tool: &str,
        args_summary: &str,
        script: String,
        open_existing: bool,
        message: String,
    ) -> Result<CallToolResult, McpError> {
        if let Err(error) = validate_sprite_path(filename) {
            return tool_error(error.to_string());
        }
        if !filename_is_aseprite(filename) {
            return tool_error("La ruta debe terminar en .aseprite");
        }
        match self
            .batch
            .mutate(MutationRequest {
                sprite_path: filename.into(),
                tool: tool.to_string(),
                args_summary: args_summary.to_string(),
                script,
                open_existing,
            })
            .await
        {
            Ok(report) => mutation_result(&message, report),
            Err(error) => tool_error(error.to_string()),
        }
    }
}

fn mutation_result(message: &str, report: MutationReport) -> Result<CallToolResult, McpError> {
    tool_json(&serde_json::json!({
        "mensaje": message,
        "snapshot_id": report.snapshot_id,
        "pixeles_cambiados": report.changed_pixels,
        "limites": report.changed_bounds,
        "diff_ms": report.diff_ms,
        "aviso": report.warning,
    }))
}

fn validate_aseprite_path(path: &str) -> Result<(), String> {
    validate_sprite_path(path).map_err(|error| error.to_string())?;
    if !filename_is_aseprite(path) {
        return Err("La ruta debe terminar en .aseprite".to_string());
    }
    Ok(())
}

fn filename_is_aseprite(path: &str) -> bool {
    std::path::Path::new(path.trim())
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("aseprite"))
}

fn lua_path(path: &str) -> String {
    lua_escape(&path.trim().replace('\\', "/"))
}

fn require_name<'a>(name: &'a str, what: &str) -> Result<&'a str, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        Err(format!("El nombre de {what} no puede estar vacío"))
    } else {
        Ok(trimmed)
    }
}

fn color_mode_lua(mode: Option<&str>) -> Result<&'static str, String> {
    match mode.unwrap_or("rgba").trim().to_ascii_lowercase().as_str() {
        "" | "rgba" | "rgb" => Ok("ColorMode.RGB"),
        "gris" | "grayscale" | "gray" => Ok("ColorMode.GRAY"),
        "indexado" | "indexed" => Ok("ColorMode.INDEXED"),
        other => Err(format!(
            "Modo de color desconocido '{other}'. Usa rgba, gris o indexado"
        )),
    }
}

fn blend_mode_lua(mode: &str) -> Result<&'static str, String> {
    let key = mode.trim().to_ascii_lowercase();
    BLEND_MODES
        .iter()
        .find(|(name, _)| *name == key)
        .map(|(_, lua)| *lua)
        .ok_or_else(|| {
            let names = BLEND_MODES
                .iter()
                .map(|(name, _)| *name)
                .collect::<Vec<_>>()
                .join(", ");
            format!("Modo de mezcla desconocido '{mode}'. Modos válidos: {names}")
        })
}

fn sprite_open() -> String {
    format!(
        "{FIND_LAYER}\n\
local spr = app.activeSprite\n\
if not spr then\n\
    print(\"ERROR:No hay un sprite activo\")\n\
    return\n\
end\n"
    )
}

fn create_canvas_script(width: u32, height: u32, filename: &str, color_mode: &str) -> String {
    let path = lua_path(filename);
    format!(
        "local spr = Sprite({width}, {height}, {color_mode})\n\
if not spr then\n\
    print(\"ERROR:No se pudo crear el lienzo\")\n\
    return\n\
end\n\
spr:saveAs(\"{path}\")\n\
print(\"OK\")\n"
    )
}

fn add_layer_script(layer_name: &str, group: &str) -> Result<String, String> {
    let layer_name = require_name(layer_name, "la capa")?;
    Ok(format!(
        "{header}\
local parent = nil\n\
if \"{group}\" ~= \"\" then\n\
    parent = find_layer(spr, \"{group}\")\n\
    if not parent then print(\"ERROR:No se encontró el grupo\") return end\n\
    if not parent.isGroup then print(\"ERROR:El destino no es un grupo\") return end\n\
end\n\
app.transaction(function()\n\
    local lyr = spr:newLayer()\n\
    lyr.name = \"{layer}\"\n\
    if parent then lyr.parent = parent end\n\
end)\n\
spr:saveAs(spr.filename)\n\
print(\"OK\")\n",
        header = sprite_open(),
        group = lua_escape(group.trim()),
        layer = lua_escape(layer_name),
    ))
}

fn add_group_script(group_name: &str, parent_group: &str) -> Result<String, String> {
    let group_name = require_name(group_name, "el grupo")?;
    Ok(format!(
        "{header}\
local parent = nil\n\
if \"{parent}\" ~= \"\" then\n\
    parent = find_layer(spr, \"{parent}\")\n\
    if not parent then print(\"ERROR:No se encontró el grupo padre\") return end\n\
    if not parent.isGroup then print(\"ERROR:El destino no es un grupo\") return end\n\
end\n\
app.transaction(function()\n\
    local grp = spr:newGroup()\n\
    grp.name = \"{name}\"\n\
    if parent then grp.parent = parent end\n\
end)\n\
spr:saveAs(spr.filename)\n\
print(\"OK\")\n",
        header = sprite_open(),
        parent = lua_escape(parent_group.trim()),
        name = lua_escape(group_name),
    ))
}

fn delete_layer_script(layer: &str) -> Result<String, String> {
    let layer = require_name(layer, "la capa")?;
    Ok(format!(
        "{header}\
local target = find_layer(spr, \"{layer}\")\n\
if not target then print(\"ERROR:No se encontró la capa\") return end\n\
if target.parent == spr and #spr.layers <= 1 then\n\
    print(\"ERROR:No se puede borrar la única capa del nivel superior\")\n\
    return\n\
end\n\
app.transaction(function()\n\
    spr:deleteLayer(target)\n\
end)\n\
spr:saveAs(spr.filename)\n\
print(\"OK\")\n",
        header = sprite_open(),
        layer = lua_escape(layer),
    ))
}

fn rename_layer_script(layer: &str, new_name: &str) -> Result<String, String> {
    let layer = require_name(layer, "la capa")?;
    let new_name = require_name(new_name, "la capa")?;
    Ok(format!(
        "{header}\
local target = find_layer(spr, \"{layer}\")\n\
if not target then print(\"ERROR:No se encontró la capa\") return end\n\
app.transaction(function()\n\
    target.name = \"{new_name}\"\n\
end)\n\
spr:saveAs(spr.filename)\n\
print(\"OK\")\n",
        header = sprite_open(),
        layer = lua_escape(layer),
        new_name = lua_escape(new_name),
    ))
}

fn duplicate_layer_script(layer: &str, new_name: &str, group: &str) -> Result<String, String> {
    let layer = require_name(layer, "la capa")?;
    Ok(format!(
        "{header}\
local src = find_layer(spr, \"{layer}\")\n\
if not src then print(\"ERROR:No se encontró la capa\") return end\n\
if src.isGroup then\n\
    print(\"ERROR:Duplica las capas interiores del grupo, no el grupo entero\")\n\
    return\n\
end\n\
local parent = nil\n\
if \"{group}\" ~= \"\" then\n\
    parent = find_layer(spr, \"{group}\")\n\
    if not parent then print(\"ERROR:No se encontró el grupo\") return end\n\
    if not parent.isGroup then print(\"ERROR:El destino no es un grupo\") return end\n\
end\n\
app.transaction(function()\n\
    local copy = spr:newLayer()\n\
    local copy_name = \"{new_name}\"\n\
    if copy_name == \"\" then copy_name = src.name .. \" copia\" end\n\
    copy.name = copy_name\n\
    copy.opacity = src.opacity\n\
    copy.blendMode = src.blendMode\n\
    if parent then\n\
        copy.parent = parent\n\
    else\n\
        copy.stackIndex = src.stackIndex + 1\n\
    end\n\
    for _, frame in ipairs(spr.frames) do\n\
        local cel = src:cel(frame)\n\
        if cel then\n\
            local created = spr:newCel(copy, frame, cel.image:clone(), cel.position)\n\
            created.opacity = cel.opacity\n\
        end\n\
    end\n\
end)\n\
spr:saveAs(spr.filename)\n\
print(\"OK\")\n",
        header = sprite_open(),
        layer = lua_escape(layer),
        group = lua_escape(group.trim()),
        new_name = lua_escape(new_name.trim()),
    ))
}

fn reorder_layer_script(layer: &str, position: u32) -> Result<String, String> {
    let layer = require_name(layer, "la capa")?;
    Ok(format!(
        "{header}\
local target = find_layer(spr, \"{layer}\")\n\
if not target then print(\"ERROR:No se encontró la capa\") return end\n\
local pile = target.parent.layers\n\
if {position} > #pile then print(\"ERROR:La posición queda fuera de la pila\") return end\n\
app.transaction(function()\n\
    target.stackIndex = {position}\n\
end)\n\
spr:saveAs(spr.filename)\n\
print(\"OK\")\n",
        header = sprite_open(),
        layer = lua_escape(layer),
        position = position,
    ))
}

fn set_layer_props_script(
    layer: &str,
    visible: Option<bool>,
    opacity: Option<u32>,
    blend_mode: Option<&str>,
) -> Result<String, String> {
    let layer = require_name(layer, "la capa")?;
    if visible.is_none() && opacity.is_none() && blend_mode.unwrap_or("").trim().is_empty() {
        return Err("Indica visibilidad, opacidad o modo de mezcla".to_string());
    }
    if let Some(opacity) = opacity
        && opacity > 255
    {
        return Err("La opacidad debe estar entre 0 y 255".to_string());
    }
    let blend = match blend_mode.map(str::trim).filter(|value| !value.is_empty()) {
        Some(mode) => Some(blend_mode_lua(mode)?),
        None => None,
    };
    let mut body = String::new();
    if let Some(visible) = visible {
        body.push_str(&format!(
            "    target.isVisible = {}\n",
            if visible { "true" } else { "false" }
        ));
    }
    if let Some(opacity) = opacity {
        body.push_str(&format!("    target.opacity = {opacity}\n"));
    }
    if let Some(blend) = blend {
        body.push_str(&format!("    target.blendMode = {blend}\n"));
    }
    Ok(format!(
        "{header}\
local target = find_layer(spr, \"{layer}\")\n\
if not target then print(\"ERROR:No se encontró la capa\") return end\n\
app.transaction(function()\n\
{body}\
end)\n\
spr:saveAs(spr.filename)\n\
print(\"OK\")\n",
        header = sprite_open(),
        layer = lua_escape(layer),
    ))
}

fn merge_layers_script(action: &str, layer: Option<&str>) -> Result<String, String> {
    match action.trim().to_ascii_lowercase().as_str() {
        "flatten" | "aplanar" => Ok(format!(
            "{header}\
app.transaction(function()\n\
    spr:flatten()\n\
end)\n\
spr:saveAs(spr.filename)\n\
print(\"OK\")\n",
            header = sprite_open(),
        )),
        "down" | "abajo" => {
            let layer = require_name(layer.unwrap_or(""), "la capa")?;
            Ok(format!(
                "{header}\
local target = find_layer(spr, \"{layer}\")\n\
if not target then print(\"ERROR:No se encontró la capa\") return end\n\
if target.stackIndex <= 1 then\n\
    print(\"ERROR:La capa ya está al fondo; no hay nada debajo\")\n\
    return\n\
end\n\
app.activeLayer = target\n\
app.command.MergeDownLayer{{ ui = false }}\n\
spr:saveAs(spr.filename)\n\
print(\"OK\")\n",
                header = sprite_open(),
                layer = lua_escape(layer),
            ))
        }
        other => Err(format!(
            "Acción de fusión desconocida '{other}'. Usa down o flatten"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn los_scripts_escapan_comillas_y_rechazan_nombres_vacios() {
        let script = add_layer_script("a\"b", "grupo/sub").expect("capa");
        assert!(script.contains(r#"lyr.name = "a\"b""#));
        assert!(script.contains("find_layer"));
        assert!(script.contains("app.transaction"));
        assert!(add_layer_script("   ", "").is_err());

        let props = set_layer_props_script("Cuerpo", Some(false), Some(128), Some("multiply"))
            .expect("props");
        assert!(props.contains("target.isVisible = false"));
        assert!(props.contains("target.opacity = 128"));
        assert!(props.contains("BlendMode.MULTIPLY"));
        assert!(set_layer_props_script("Cuerpo", None, Some(300), None).is_err());
        assert!(set_layer_props_script("Cuerpo", None, None, None).is_err());
        assert!(set_layer_props_script("Cuerpo", None, None, Some("no-existe")).is_err());

        let canvas = create_canvas_script(16, 16, r"arte\hero.aseprite", "ColorMode.RGB");
        assert!(canvas.contains("Sprite(16, 16, ColorMode.RGB)"));
        assert!(canvas.contains("arte/hero.aseprite"));
        assert!(
            merge_layers_script("flatten", None)
                .unwrap()
                .contains("spr:flatten()")
        );
        assert!(
            duplicate_layer_script("Espada", "", "")
                .unwrap()
                .contains("src.isGroup")
        );
    }

    #[test]
    fn modos_de_color_y_rutas() {
        assert_eq!(color_mode_lua(Some("gris")).unwrap(), "ColorMode.GRAY");
        assert_eq!(
            color_mode_lua(Some("indexado")).unwrap(),
            "ColorMode.INDEXED"
        );
        assert!(color_mode_lua(Some("cmyk")).is_err());
        assert!(validate_aseprite_path("arte/../x.aseprite").is_err());
        assert!(validate_aseprite_path("arte/hero.png").is_err());
        assert!(validate_aseprite_path("arte/hero.aseprite").is_ok());
    }
}
