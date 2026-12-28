//! Módulos de herramientas MCP consolidadas de `aseprite-mcp`.

use rmcp::{
    ErrorData as McpError,
    model::{CallToolResult, ContentBlock},
};
use serde::Serialize;

mod animation;
mod canvas;
mod control;
mod design;
mod draw;
mod export;
mod filters;
mod inspect;
mod layers;
mod palette;
mod tiles;
mod transform;

use aseprite_format::SpriteFile;
use std::path::{Component, Path};

fn read_sprite(filename: &str) -> Result<SpriteFile, String> {
    let path = Path::new(filename);
    if path.components().any(|c| c == Component::ParentDir)
        || !path.extension().is_some_and(|ext| {
            ext.eq_ignore_ascii_case("aseprite") || ext.eq_ignore_ascii_case("ase")
        })
    {
        return Err("Indica un archivo .aseprite o .ase sin segmentos '..'".into());
    }
    if !path.is_file() {
        return Err(format!(
            "No se encontró un archivo de sprite en '{filename}'"
        ));
    }
    aseprite_batch::check_pending(path).map_err(|e| e.to_string())?;
    SpriteFile::from_path(path).map_err(|e| e.to_string())
}

pub(crate) fn tool_error(msg: impl Into<String>) -> Result<CallToolResult, McpError> {
    Ok(CallToolResult::error(vec![ContentBlock::text(msg.into())]))
}

pub(crate) fn tool_json<T: Serialize>(value: &T) -> Result<CallToolResult, McpError> {
    match serde_json::to_string(value) {
        Ok(json) => Ok(CallToolResult::success(vec![ContentBlock::text(json)])),
        Err(error) => tool_error(format!("Error al serializar respuesta JSON: {error}")),
    }
}

fn managed(
    tool: &str,
    filename: &str,
    params: &impl Serialize,
) -> Result<serde_json::Value, Box<dyn std::error::Error + Send + Sync>> {
    let mut args = serde_json::to_value(params)?;
    args.as_object_mut().unwrap().remove("filename");
    aseprite_batch::managed(Path::new(filename), tool, args)
}
