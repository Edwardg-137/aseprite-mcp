//! Lua libre, el historial de snapshots y el arranque de Live Studio.
//!
//! El script no se envuelve ni se guarda solo. Listar y restaurar no abren Aseprite.
//! `studio_control` no los sustituye: solo abre el servidor local o dice si está activo.

use std::path::Path;

use aseprite_batch::{MutationReport, MutationRequest, validate_sprite_path};
use rmcp::{
    ErrorData as McpError,
    handler::server::wrapper::Parameters,
    model::CallToolResult,
    schemars::{self, JsonSchema},
    tool, tool_router,
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::server::AsepriteMcpServer;
use crate::studio::StudioInfo;
use crate::tools::{tool_error, tool_json};

const MAX_SCRIPT_BYTES: usize = 65_536;

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct RunLuaParams {
    /// Código Lua. Una línea que empiece por `ERROR:` se considera un fallo.
    pub script: String,
    /// `.aseprite` que se abre antes del script. Vacío: no se abre ningún archivo.
    #[serde(default)]
    pub filename: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct ListSnapshotsParams {
    /// Ruta del `.aseprite` cuyo historial se quiere ver.
    pub filename: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct RevertSnapshotParams {
    /// Ruta del `.aseprite` que se va a restaurar.
    pub filename: String,
    /// Identificador devuelto por la herramienta que hizo el cambio, o por `list_snapshots`.
    pub snapshot_id: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct StudioControlParams {
    /// `open` levanta el servidor. `status` consulta si está activo y en qué URL.
    pub action: String,
}

#[tool_router(router = control_router, vis = "pub(crate)")]
impl AsepriteMcpServer {
    #[tool(
        name = "run_lua_script",
        description = "Último recurso: ejecuta Lua de Aseprite tal cual, con acceso al sistema. Prefiere las herramientas de dibujo, paleta, animación y exportación. Si pasas filename, el sprite queda en app.activeSprite y debes llamar a spr:saveAs(spr.filename) para guardar. print() devuelve datos. Una línea ERROR: hace fallar la llamada. Sin filename no hay snapshot. El script admite hasta 65536 bytes.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn run_lua_script(
        &self,
        Parameters(params): Parameters<RunLuaParams>,
    ) -> Result<CallToolResult, McpError> {
        if let Err(message) = validate_script(&params.script) {
            return tool_error(message);
        }
        let filename = params
            .filename
            .as_deref()
            .map(str::trim)
            .filter(|path| !path.is_empty());
        let summary = script_summary(&params.script);
        match filename {
            Some(filename) => match self
                .run_lua_on_file(filename, &params.script, &summary)
                .await
            {
                Ok(value) => tool_json(&value),
                Err(message) => tool_error(message),
            },
            None => match self.batch.run_script(&params.script).await {
                Ok(output) => tool_json(&script_json("Script ejecutado", &output.stdout, None)),
                Err(error) => tool_error(error.to_string()),
            },
        }
    }

    #[tool(
        name = "list_snapshots",
        description = "Lista el historial del sprite en esta sesión, del paso más antiguo al más reciente. bytes en 0 significa que el archivo todavía no existía: restaurar ese paso lo borra. No abre Aseprite.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true
        )
    )]
    async fn list_snapshots(
        &self,
        Parameters(params): Parameters<ListSnapshotsParams>,
    ) -> Result<CallToolResult, McpError> {
        if let Err(message) = require_aseprite_path(&params.filename) {
            return tool_error(message);
        }
        let listed = self.batch.list_snapshots(Path::new(params.filename.trim()));
        let snapshots = listed
            .iter()
            .map(|info| {
                json!({
                    "id": info.id,
                    "creado": info.created_at,
                    "herramienta": info.tool,
                    "argumentos": info.args_summary,
                    "bytes": info.byte_len,
                })
            })
            .collect::<Vec<_>>();
        tool_json(&json!({ "cantidad": snapshots.len(), "snapshots": snapshots }))
    }

    #[tool(
        name = "revert_snapshot",
        description = "Restaura el sprite a los bytes anteriores al paso indicado. El snapshot sigue en el historial. Si aquel paso se tomó cuando el archivo no existía, esta llamada lo borra. No abre Aseprite.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true
        )
    )]
    async fn revert_snapshot(
        &self,
        Parameters(params): Parameters<RevertSnapshotParams>,
    ) -> Result<CallToolResult, McpError> {
        if let Err(message) = require_aseprite_path(&params.filename) {
            return tool_error(message);
        }
        let snapshot_id = params.snapshot_id.trim();
        if snapshot_id.is_empty() {
            return tool_error("Indica el identificador del snapshot");
        }
        match self
            .batch
            .revert_snapshot(Path::new(params.filename.trim()), snapshot_id)
            .await
        {
            Ok(report) => tool_json(&restore_json(&params.filename, report)),
            Err(error) => tool_error(error.to_string()),
        }
    }

    #[tool(
        name = "studio_control",
        description = "Abre el Live Studio en 127.0.0.1 o consulta si ya está activo. action=open levanta el servidor en el puerto pedido (8420 por defecto) o en el siguiente libre, y devuelve la URL. La página muestra el lienzo, el historial de cada paso y una pestaña Knowledge para editar skills y guías y ver qué enlaces existen o están rotos. Soltar un archivo en el documento abierto lo escribe en su carpeta refs/. La vista del agente muestra la hoja de contacto y los metadatos de view_reference. Si el directorio actual está en un repositorio con `.aseprite-mcp/knowledge`, el estudio usa esa carpeta. El autocompletado de [[wiki-links]] ofrece skills y guías como proyecto/ruta. Si un Markdown del knowledge cambia en disco, el estudio avisa y refresca el catálogo. Abrir en Aseprite abre el archivo del lienzo en el escritorio y avisa de no guardarlo mientras el agente dibuja. action=status dice si está activo, sin abrir nada. No lista ni restaura snapshots: para eso están list_snapshots y revert_snapshot. Si el puerto no se puede abrir, la sesión MCP sigue.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true
        )
    )]
    async fn studio_control(
        &self,
        Parameters(params): Parameters<StudioControlParams>,
    ) -> Result<CallToolResult, McpError> {
        match params.action.trim() {
            "open" => match self.open_studio().await {
                Ok(info) => tool_json(&studio_json(Some(&info))),
                Err(message) => tool_error(message),
            },
            "status" => tool_json(&studio_json(self.studio_status().await.as_ref())),
            _ => tool_error("action admite open o status"),
        }
    }
}

impl AsepriteMcpServer {
    async fn run_lua_on_file(
        &self,
        filename: &str,
        script: &str,
        summary: &str,
    ) -> Result<Value, String> {
        require_aseprite_path(filename)?;
        let report = self
            .batch
            .mutate(MutationRequest {
                sprite_path: filename.into(),
                tool: "run_lua_script".to_string(),
                args_summary: summary.to_string(),
                script: script.to_string(),
                open_existing: true,
            })
            .await
            .map_err(|error| error.to_string())?;
        let mut value = script_json(
            "Script ejecutado",
            &report.stdout,
            report.snapshot_id.as_deref(),
        );
        let object = value
            .as_object_mut()
            .expect("el resultado del script es un objeto");
        object.insert(
            "pixeles_cambiados".to_string(),
            json!(report.changed_pixels),
        );
        object.insert("limites".to_string(), json!(report.changed_bounds));
        object.insert("diff_ms".to_string(), json!(report.diff_ms));
        object.insert("aviso".to_string(), json!(report.warning));
        Ok(value)
    }
}

fn validate_script(script: &str) -> Result<(), String> {
    if script.trim().is_empty() {
        return Err("El script no puede estar vacío".to_string());
    }
    if script.len() > MAX_SCRIPT_BYTES {
        return Err(format!("El script supera los {MAX_SCRIPT_BYTES} bytes"));
    }
    Ok(())
}

fn script_summary(script: &str) -> String {
    let line = script
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("");
    let trimmed = line.trim();
    let mut summary: String = trimmed.chars().take(120).collect();
    if trimmed.chars().count() > 120 {
        summary.push('…');
    }
    summary
}

fn require_aseprite_path(path: &str) -> Result<(), String> {
    validate_sprite_path(path).map_err(|error| error.to_string())?;
    if !path.trim().to_ascii_lowercase().ends_with(".aseprite") {
        return Err("La ruta debe terminar en .aseprite".to_string());
    }
    Ok(())
}

fn script_json(message: &str, stdout: &str, snapshot_id: Option<&str>) -> Value {
    let salida = stdout.trim();
    json!({
        "mensaje": if salida.is_empty() { "Script ejecutado sin salida" } else { message },
        "salida": salida,
        "snapshot_id": snapshot_id,
    })
}

fn studio_json(info: Option<&StudioInfo>) -> Value {
    match info {
        Some(info) => json!({
            "activo": true,
            "url": info.url,
            "puerto": info.port,
            "mensaje": format!("Live Studio en {}", info.url),
        }),
        None => json!({
            "activo": false,
            "mensaje": "Live Studio no está activo",
        }),
    }
}

fn restore_json(filename: &str, report: MutationReport) -> Value {
    json!({
        "mensaje": format!("Sprite restaurado en '{}'", filename.trim()),
        "snapshot_id": report.snapshot_id,
        "pixeles_cambiados": report.changed_pixels,
        "limites": report.changed_bounds,
        "diff_ms": report.diff_ms,
        "aviso": report.warning,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_script_vacio_o_enorme_se_rechaza_antes_de_aseprite() {
        assert!(validate_script("   ").is_err());
        assert!(validate_script(&"a".repeat(MAX_SCRIPT_BYTES + 1)).is_err());
        assert!(validate_script("print(1)").is_ok());
        assert!(require_aseprite_path("../secreto.aseprite").is_err());
        assert!(require_aseprite_path("hero.png").is_err());
        let summary = script_summary("   \nprint('hola')\n");
        assert_eq!(summary, "print('hola')");
    }
}
