//! Ediciones gestionadas de la línea de tiempo y las celdas.
use super::{design::run, managed};
use crate::AsepriteMcpServer;
use rmcp::{
    ErrorData as McpError,
    handler::server::wrapper::Parameters,
    model::CallToolResult,
    schemars::{self, JsonSchema},
    tool, tool_router,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AddFrames {
    filename: String,
    /// Fotogramas que se añaden al final, de 1 a 512.
    count: u16,
    /// Duración en ms. Si se omite, se conserva la duración del último fotograma.
    duration_ms: Option<u16>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DeleteFrames {
    filename: String,
    /// Primer fotograma del rango inclusivo, en base 1.
    start_frame: u16,
    /// Último fotograma. 0 indica el final, y omitirlo el primero.
    end_frame: Option<u16>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct FrameDuration {
    filename: String,
    /// Duración de 1 a 65535 ms.
    duration_ms: u16,
    /// Primer fotograma. Si también se omite end_frame, se edita todo el sprite.
    start_frame: Option<u16>,
    /// Último fotograma. 0 indica el final.
    end_frame: Option<u16>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DuplicateFrames {
    filename: String,
    /// Primer fotograma del rango inclusivo, en base 1.
    start_frame: u16,
    /// Último fotograma. 0 indica el final, y omitirlo el primero.
    end_frame: Option<u16>,
    /// Repeticiones del rango, de 1 a 32. Por defecto 1.
    times: Option<u8>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CopyFrames {
    filename: String,
    /// Fotograma de origen, en base 1.
    source_frame: u16,
    /// Primer fotograma de destino. Si se omite, añade uno al final.
    target_frame: Option<u16>,
    /// Último fotograma de destino. 0 indica el final.
    end_frame: Option<u16>,
    /// Capas o grupos que se copian. Una lista vacía selecciona todas las capas.
    layers: Option<Vec<String>>,
    /// Autoriza sustituir celdas ocupadas en fotogramas existentes.
    overwrite: Option<bool>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetTag {
    filename: String,
    name: String,
    /// Primer fotograma de la etiqueta, en base 1.
    from_frame: Option<u16>,
    /// Último fotograma. 0 indica el final, y omitirlo el primero.
    to_frame: Option<u16>,
    /// forward, reverse, pingpong o pingpong_reverse. Por defecto forward.
    direction: Option<String>,
    /// Borra la etiqueta elegida.
    delete: Option<bool>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct PlaceCel {
    filename: String,
    /// Capa editable, requerida en la colocación ordinaria.
    layer: Option<String>,
    /// Fotograma de destino en base 1.
    frame: u16,
    /// Posición horizontal, junto con y.
    x: Option<i16>,
    /// Posición vertical, junto con x.
    y: Option<i16>,
    /// Opacidad de la celda, de 0 a 255.
    opacity: Option<u8>,
    /// Crea la celda ordinaria si falta.
    create: Option<bool>,
    /// Borra la celda ordinaria.
    clear: Option<bool>,
    /// Origen para crear una celda ordinaria.
    source_frame: Option<u16>,
    /// Giros locales en grados por nombre de hueso. Se aplican desde la referencia del gemelo.
    bone_rotations: Option<BTreeMap<String, f64>>,
    /// Autoriza sustituir las piezas ocupadas de una pose.
    overwrite: Option<bool>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct OffsetCels {
    filename: String,
    layer: String,
    /// Primer fotograma del rango inclusivo, en base 1.
    start_frame: u16,
    /// Último fotograma. 0 indica el final, y omitirlo el primero.
    end_frame: Option<u16>,
    dx: i32,
    dy: i32,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct TweenCels {
    filename: String,
    layer: String,
    /// position, opacity o scale.
    kind: String,
    /// Primera clave, en base 1.
    start_frame: u16,
    /// Última clave. 0 indica el final.
    end_frame: u16,
    /// linear, ease_in, ease_out, ease_in_out o smoothstep. Por defecto smoothstep.
    easing: Option<String>,
    start_x: Option<i16>,
    start_y: Option<i16>,
    end_x: Option<i16>,
    end_y: Option<i16>,
    start_opacity: Option<u8>,
    end_opacity: Option<u8>,
    start_scale: Option<f64>,
    end_scale: Option<f64>,
    /// center o topleft. Por defecto center.
    anchor: Option<String>,
    /// Crea las celdas intermedias que falten.
    create: Option<bool>,
    /// Origen para crear y escalar celdas. Por defecto, la primera clave.
    source_frame: Option<u16>,
    /// Autoriza modificar las celdas intermedias ocupadas.
    overwrite: Option<bool>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct OscillateCels {
    filename: String,
    layer: String,
    /// Primer fotograma del rango inclusivo, en base 1.
    start_frame: u16,
    /// Último fotograma. 0 indica el final.
    end_frame: u16,
    amplitude_x: Option<i32>,
    amplitude_y: Option<i32>,
    /// Vueltas durante el rango, de magnitud máxima 64. Por defecto 1.
    cycles: Option<f64>,
    /// Fase inicial en grados. Por defecto 0.
    phase_deg: Option<f64>,
    /// Crea las celdas que falten.
    create: Option<bool>,
    /// Origen para crear celdas. Por defecto, el primer fotograma del rango.
    source_frame: Option<u16>,
}

#[tool_router(router=animation_router,vis="pub(crate)")]
impl AsepriteMcpServer {
    #[tool(
        name = "add_frames",
        description = "Añade fotogramas al final copiando el último. Puedes indicar la duración.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn add_frames(
        &self,
        Parameters(p): Parameters<AddFrames>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("add_frames", &p.filename, &p)).await
    }

    #[tool(
        name = "delete_frames",
        description = "Borra un rango de fotogramas y conserva al menos uno. Protege la referencia de la estructura y los vínculos supervivientes.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn delete_frames(
        &self,
        Parameters(p): Parameters<DeleteFrames>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("delete_frames", &p.filename, &p)).await
    }

    #[tool(
        name = "set_frame_duration",
        description = "Cambia la duración de los fotogramas elegidos, en milisegundos.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true
        )
    )]
    async fn set_frame_duration(
        &self,
        Parameters(p): Parameters<FrameDuration>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("set_frame_duration", &p.filename, &p)).await
    }

    #[tool(
        name = "duplicate_frames",
        description = "Añade al final copias de un rango de fotogramas con sus duraciones.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn duplicate_frames(
        &self,
        Parameters(p): Parameters<DuplicateFrames>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("duplicate_frames", &p.filename, &p)).await
    }

    #[tool(
        name = "copy_frames",
        description = "Copia las celdas de un fotograma al rango elegido o a uno nuevo. Exige overwrite si una celda de un fotograma existente está ocupada.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn copy_frames(
        &self,
        Parameters(p): Parameters<CopyFrames>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("copy_frames", &p.filename, &p)).await
    }

    #[tool(
        name = "set_tag",
        description = "Crea, actualiza o borra una etiqueta por nombre.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true
        )
    )]
    async fn set_tag(&self, Parameters(p): Parameters<SetTag>) -> Result<CallToolResult, McpError> {
        run(move || managed("set_tag", &p.filename, &p)).await
    }

    #[tool(
        name = "place_cel",
        description = "Edita una celda o aplica giros locales a una pose articulada desde la referencia del gemelo.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true
        )
    )]
    async fn place_cel(
        &self,
        Parameters(p): Parameters<PlaceCel>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("place_cel", &p.filename, &p)).await
    }

    #[tool(
        name = "offset_cels",
        description = "Suma dx y dy a la posición de las celdas existentes del rango.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn offset_cels(
        &self,
        Parameters(p): Parameters<OffsetCels>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("offset_cels", &p.filename, &p)).await
    }

    #[tool(
        name = "tween_cels",
        description = "Interpola posición, opacidad o escala. Conserva las dos claves y sus duraciones.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn tween_cels(
        &self,
        Parameters(p): Parameters<TweenCels>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("tween_cels", &p.filename, &p)).await
    }

    #[tool(
        name = "oscillate_cels",
        description = "Suma una onda de desplazamiento a las celdas del rango.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn oscillate_cels(
        &self,
        Parameters(p): Parameters<OscillateCels>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("oscillate_cels", &p.filename, &p)).await
    }
}
