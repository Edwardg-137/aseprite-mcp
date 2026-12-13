//! Servidor principal Model Context Protocol (`AsepriteMcpServer`).

use std::path::PathBuf;
use std::sync::Arc;

use aseprite_batch::BatchEngine;
use rmcp::{
    ServerHandler,
    handler::server::tool::ToolRouter,
    model::{Implementation, ServerCapabilities, ServerConfig},
    tool_handler,
};

use crate::studio::{Studio, StudioInfo};

const SERVER_INSTRUCTIONS: &str = "\
Servidor MCP en Rust para creación, inspección y animación de Pixel Art con Aseprite.

Convenciones generales:
- Todas las coordenadas (x, y) son globales respecto a la esquina superior izquierda (0, 0) del sprite.
- Todos los números de frame comienzan en 1 (base 1).
- Los nombres de capa aceptan tanto coincidencia exacta como rutas jerárquicas 'grupo/subgrupo/capa'.

Creación y capas:
- `create_canvas` abre un lienzo nuevo. `add_layer`, `add_group`, `duplicate_layer`, `reorder_layer`, `set_layer_props` y `merge_layers` modifican el archivo y dejan un snapshot reversible.
- Los nombres de capa nuevos son el nombre visible. Para apuntar a una capa ya creada vale el nombre exacto o la ruta `grupo/subgrupo/capa`.

Dibujo:
- `draw_pixels`, `draw_rows`, `draw_line`, `draw_path`, `draw_rect`, `draw_ellipse`, `draw_polygon`, `fill_area`, `draw_gradient`, `draw_iso_box` y `draw_text` pintan en coordenadas globales del sprite.
- `layer` y `frame` son opcionales: si faltan, se usa la primera capa de imagen y el frame 1. `region` recorta con el formato `x,y,ancho,alto`.
- `draw_text` usa la fuente de píxeles 5×7 integrada y solo cubre el ASCII imprimible.

Regiones y transformación:
- `move_region` recorta un rectángulo y lo pega en otro sitio. `copy_region` lo copia, también a otra capa o frame. `erase_region` lo vuelve transparente o borra un color.
- `flip` y `rotate` voltean o giran el cel. Con `region` actúan solo dentro de ese rectángulo.
- `resize_canvas` escala el sprite. `crop_canvas` recorta el lienzo y descarta lo que queda fuera.

Paleta y efectos:
- `get_palette` lee la paleta en memoria. `set_palette` la sustituye por colores o por un preset retro, y puede cambiar el modo de color. `generate_color_ramp` calcula una rampa con desplazamiento de tono, sin tocar el archivo.
- `quantize_palette` ajusta los píxeles a la paleta o extrae una paleta nueva. `replace_color` sustituye colores. `outline` traza un contorno de 1 px. `dither` rellena con tramado Bayer.
- `adjust_color` y `apply_convolution` llaman a los filtros nativos de Aseprite.

Animación:
- `add_frames`, `delete_frames`, `set_frame_duration` y `duplicate_frames` gestionan la línea de tiempo. `copy_frames` copia un frame, o unas capas, a otro frame o a un rango.
- `set_tag` crea, actualiza o borra una etiqueta. `place_cel` mueve un cel, cambia su opacidad, lo crea o lo borra. `offset_cels` suma un desplazamiento.
- `tween_cels` deja la posición, la opacidad o la escala en el valor interpolado. `oscillate_cels` suma una onda a la posición actual.

Tilemaps y slices:
- `create_tilemap` crea una capa de tiles y fija la rejilla. `edit_tiles` pinta un tile del tileset (`paint`) o coloca índices en el mapa (`place`). `get_tilemap` lee el tamaño y una celda en memoria.
- `set_slice` crea o actualiza un slice, su centro de 9-patch y su pivote, o lo borra. `list_slices` los enumera en memoria.

Exportación:
- `export_sprite` escribe un PNG de un frame o un GIF de la animación, con escala y un color de fondo. `tag` limita los frames. `export_sheet` arma una hoja o guarda cada capa en su PNG. Nada de esto modifica el archivo `.aseprite`.
- `import_layer` coloca un PNG o un GIF en una capa. Si la capa no existe, la crea.

Knowledge:
- Los documentos viven en ASEPRITE_KNOWLEDGE_DIR o, si no está, en `.aseprite-mcp/knowledge` del repositorio git del directorio actual, y si ese no existe en ~/.aseprite-mcp/knowledge: skills/<nombre>.md y projects/<proyecto>/project.md, con briefs, guías y refs/ opcional.
- `list_knowledge` enumera skills y proyectos. `get_knowledge` lee una skill y sus [[wiki-links]], o el contexto de un proyecto si pasas project. No combina las dos lecturas en la misma llamada. Un wiki-link `[[proyecto/ruta]]` apunta a una guía bajo projects/, por ejemplo `[[demo/project]]`. El nombre pelado sigue buscando primero la skill.
- `save_skill` y `save_project_guide` escriben Markdown editable. `animation_workflow_guide` devuelve la skill de partida: character, idle, environment, general, o un slug propio.
- `view_reference` inspecciona un .aseprite, un .png, un .gif o un vídeo y devuelve la hoja de contacto junto con el tamaño, los frames, las duraciones, las etiquetas, las capas, los colores y los límites. El vídeo usa ffmpeg del sistema (`FFMPEG_PATH` o el PATH); si no está, falla solo esa llamada.
- La primera lectura crea esas cuatro skills, en español, si faltan. Una edición a mano no se vuelve a pisar. El watcher de la carpeta queda listo para el estudio; esta sesión headless no lo arranca.

Lua y snapshots:
- `run_lua_script` es el último recurso. No guarda el sprite por su cuenta: si lo modificas, llama a `spr:saveAs(spr.filename)`. Una línea `ERROR:` se trata como fallo.
- `list_snapshots` muestra el historial de un archivo, del paso más antiguo al más reciente. `revert_snapshot` restaura los bytes previos a ese paso. Si el archivo no existía, restaurar lo borra.
- `studio_control` con action=open abre Live Studio en 127.0.0.1 (8420 o el siguiente puerto libre) y action=status dice si está activo y en qué URL. La página tiene el lienzo, el historial (antes, después, máscara y restaurar) y una pestaña Knowledge para leer y guardar skills y guías, con el grafo de `skills:` y `[[wiki-links]]`. Soltar un archivo en el documento abierto lo escribe en su carpeta refs/. La vista del agente muestra la hoja de contacto y los metadatos de view_reference. Abrir en Aseprite abre el archivo del lienzo en el escritorio y avisa de no guardarlo mientras el agente dibuja. No lista ni restaura snapshots por esta herramienta. Si el puerto no se puede abrir, la sesión MCP sigue.

Flujo de inspección recomendado:
- Usa `get_sprite_info` para conocer tamaño, capas, duraciones, tags, slices y bounding boxes (`include_bounds=true`).
- Usa `view_sprite` para inspeccionar visualmente los frames con cuadrícula, reglas de coordenadas y onion-skin opcional.
- Usa `read_pixels` (en modo 'rows' o 'rgba') para leer regiones exactas, `lint_sprite` para detectar píxeles sueltos o huérfanos, `color_stats` para vigilar la disciplina de paleta, y `compare_frames` / `audit_animation` para validar movimiento y continuidad.";

/// Estado compartido del servidor MCP de Aseprite.
#[derive(Clone)]
pub struct AsepriteMcpServer {
    tool_router: ToolRouter<Self>,
    pub(crate) batch: Arc<BatchEngine>,
    /// `None` lee `ASEPRITE_KNOWLEDGE_DIR` en cada llamada de knowledge.
    pub(crate) knowledge_root: Option<PathBuf>,
    pub(crate) studio: Studio,
}

impl std::fmt::Debug for AsepriteMcpServer {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("AsepriteMcpServer")
            .finish_non_exhaustive()
    }
}

impl Default for AsepriteMcpServer {
    fn default() -> Self {
        Self::new()
    }
}

impl AsepriteMcpServer {
    /// Construye una nueva instancia del servidor MCP con el catálogo de herramientas registrado.
    pub fn new() -> Self {
        Self::assemble(None, crate::studio::DEFAULT_STUDIO_PORT)
    }

    /// Usa `root` como carpeta de knowledge en lugar de `ASEPRITE_KNOWLEDGE_DIR`.
    pub fn with_knowledge_root(root: impl Into<PathBuf>) -> Self {
        Self::assemble(Some(root.into()), crate::studio::DEFAULT_STUDIO_PORT)
    }

    /// Fija el primer puerto de Live Studio. No abre ningún socket.
    pub fn with_studio_port(port: u16) -> Self {
        Self::assemble(None, port)
    }

    /// Puerto del estudio y carpeta de knowledge, sin abrir el socket.
    pub fn with_studio_port_and_knowledge(port: u16, root: impl Into<PathBuf>) -> Self {
        Self::assemble(Some(root.into()), port)
    }

    /// Abre Live Studio en el puerto fijado, o en el siguiente libre.
    pub async fn open_studio(&self) -> Result<StudioInfo, String> {
        self.studio.open().await
    }

    /// `None` si el proceso todavía no escucha.
    pub(crate) async fn studio_status(&self) -> Option<StudioInfo> {
        self.studio.status().await
    }

    fn assemble(knowledge_root: Option<PathBuf>, studio_port: u16) -> Self {
        let tool_router = Self::inspect_router()
            + Self::canvas_router()
            + Self::draw_router()
            + Self::transform_router()
            + Self::palette_router()
            + Self::animation_router()
            + Self::tiles_router()
            + Self::export_router()
            + Self::knowledge_router()
            + Self::control_router();
        let batch = Arc::new(BatchEngine::session());
        let studio = Studio::new(Arc::clone(&batch), studio_port, knowledge_root.clone());
        Self {
            tool_router,
            batch,
            knowledge_root,
            studio,
        }
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for AsepriteMcpServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new(
                "aseprite-mcp",
                env!("CARGO_PKG_VERSION"),
            ))
            .with_instructions(SERVER_INSTRUCTIONS)
    }
}
