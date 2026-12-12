//! Módulos de herramientas MCP consolidadas de `aseprite-mcp`.

use rmcp::{
    ErrorData as McpError,
    model::{CallToolResult, ContentBlock},
};
use serde::Serialize;

pub mod animation;
pub mod canvas;
pub mod control;
pub mod draw;
pub mod export;
pub mod inspect;
pub mod knowledge;
pub mod palette;
pub(crate) mod pixel_font;
pub mod tiles;
pub mod transform;

pub(crate) fn tool_error(msg: impl Into<String>) -> Result<CallToolResult, McpError> {
    Ok(CallToolResult::error(vec![ContentBlock::text(msg.into())]))
}

pub(crate) fn tool_json<T: Serialize>(value: &T) -> Result<CallToolResult, McpError> {
    match serde_json::to_string(value) {
        Ok(json) => Ok(CallToolResult::success(vec![ContentBlock::text(json)])),
        Err(error) => tool_error(format!("Error al serializar respuesta JSON: {error}")),
    }
}
