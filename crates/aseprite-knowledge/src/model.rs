//! Documentos de knowledge ya interpretados.

use std::path::PathBuf;

/// Clase de un archivo de referencia, por su extensión.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    /// `.aseprite` o `.ase`.
    Aseprite,
    /// Imagen fija o animada.
    Image,
    /// Vídeo.
    Video,
    /// Cualquier otra extensión.
    Other,
}

impl MediaKind {
    /// Clave corta en español para las lecturas JSON.
    pub fn clave(self) -> &'static str {
        match self {
            Self::Aseprite => "aseprite",
            Self::Image => "imagen",
            Self::Video => "video",
            Self::Other => "otro",
        }
    }
}

/// Papel de un documento dentro de una lectura.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocRole {
    /// Skill pedida.
    Principal,
    /// Skill alcanzada por un enlace.
    Enlace,
    /// `project.md`.
    Proyecto,
    /// `brief.md` de la carpeta padre.
    Brief,
    /// Guía o brief pedido como destino.
    Guia,
}

impl DocRole {
    /// Valor de la clave `rol`.
    pub fn clave(self) -> &'static str {
        match self {
            Self::Principal => "principal",
            Self::Enlace => "enlace",
            Self::Proyecto => "proyecto",
            Self::Brief => "brief",
            Self::Guia => "guia",
        }
    }
}

/// Skill o guía leída del disco.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnowledgeDoc {
    /// Ruta relativa sin `.md`, con barras `/`.
    pub slug: String,
    /// Ruta absoluta del archivo.
    pub path: PathBuf,
    /// Título del frontmatter o del primer encabezado.
    pub title: String,
    /// Etiquetas del frontmatter.
    pub tags: Vec<String>,
    /// Skills enlazadas, sin incluir el propio documento.
    pub linked_skills: Vec<String>,
    /// Referencias declaradas, todavía sin comprobar en disco.
    pub refs: Vec<String>,
    /// Referencias que existen como archivo.
    pub resolved_refs: Vec<PathBuf>,
    /// Cuerpo Markdown sin el frontmatter.
    pub body: String,
}

/// Un documento dentro de la respuesta de lectura, con su papel en la cadena.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedDoc {
    /// Papel respecto a la petición.
    pub role: DocRole,
    /// `0` es el documento pedido. Los enlaces empiezan en 1.
    pub depth: u32,
    /// Documento parseado.
    pub doc: KnowledgeDoc,
}

/// Carpetas, guías y medios de un proyecto cuando se lee entero.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectOverview {
    /// Subcarpetas, sin contar `refs`.
    pub folders: Vec<String>,
    /// Guías distintas de `project.md`.
    pub guides: Vec<GuideLink>,
    /// Medios relativos al proyecto.
    pub media: Vec<String>,
}

/// Identidad breve de una guía.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuideLink {
    /// Slug relativo al proyecto o a `skills/`.
    pub slug: String,
    /// Título visible.
    pub title: String,
}

/// Resultado de `get_knowledge`, tanto para una skill como para un proyecto.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnowledgeReading {
    /// Documentos en el orden en que deben leerse.
    pub documents: Vec<LoadedDoc>,
    /// Enlaces que no tienen archivo.
    pub missing: Vec<String>,
    /// Estructura del proyecto, solo al leer el proyecto entero.
    pub overview: Option<ProjectOverview>,
    /// Otras guías de la carpeta pedida.
    pub sibling_guides: Vec<String>,
    /// Medios de `refs/` cuando la carpeta no tiene `brief.md`.
    pub folder_media: Vec<PathBuf>,
}

/// Clase de un nodo en el grafo de la carpeta.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphKind {
    /// Skill de `skills/`.
    Skill,
    /// `project.md` o una guía.
    Proyecto,
    /// Enlace cuyo archivo no existe.
    Roto,
}

impl GraphKind {
    /// Valor de la clave `clase`.
    pub fn clave(self) -> &'static str {
        match self {
            Self::Skill => "skill",
            Self::Proyecto => "proyecto",
            Self::Roto => "roto",
        }
    }
}

/// Documento o enlace roto del grafo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphNode {
    /// `skill:<slug>`, `proyecto:<nombre>/<slug>` o `roto:<slug>`.
    pub id: String,
    /// Skill, guía o enlace sin archivo.
    pub kind: GraphKind,
    /// Título visible.
    pub title: String,
    /// Nombre de la skill o del proyecto. Vacío si el nodo está roto.
    pub name: String,
    /// Guía dentro del proyecto. Vacío en una skill, en `project.md` y en un roto.
    pub target: String,
}

/// Arista de `skills:` o de un `[[wiki-link]]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphEdge {
    /// Id del documento que declara el enlace.
    pub from: String,
    /// Id del destino, o de un nodo roto.
    pub to: String,
}

/// Skills, guías y enlaces rotos de toda la carpeta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnowledgeGraph {
    /// Nodos, con las skills primero y los rotos al final.
    pub nodes: Vec<GraphNode>,
    /// Una arista por par, aunque el enlace se repita en el documento.
    pub edges: Vec<GraphEdge>,
}

/// Proyecto tal como lo muestra el listado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedProject {
    /// Nombre de la carpeta.
    pub name: String,
    /// Título de `project.md`, si existe.
    pub title: Option<String>,
    /// Subcarpetas.
    pub folders: Vec<String>,
    /// Guías que pasan el filtro.
    pub guides: Vec<GuideLink>,
    /// Medios relativos.
    pub media: Vec<String>,
}

/// Archivo escrito por un guardado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedDoc {
    /// Ruta absoluta del Markdown.
    pub path: PathBuf,
    /// Slug relativo.
    pub slug: String,
    /// Referencias anotadas en el frontmatter.
    pub references: usize,
}

/// Skill de partida del flujo de animación.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkflowGuide {
    /// Caso pedido, ya normalizado.
    pub requested: String,
    /// Documento encontrado, o `general` si el caso no existe.
    pub doc: Option<KnowledgeDoc>,
}

/// Argumentos de `save_skill`.
#[derive(Debug, Clone, Copy)]
pub struct SaveSkill<'a> {
    /// Nombre o subruta, sin `.md`.
    pub name: &'a str,
    /// Cuerpo Markdown. Puede traer su propio frontmatter.
    pub content: &'a str,
    /// Título. Vacío: se deduce del nombre.
    pub title: &'a str,
    /// Etiquetas separadas por comas.
    pub tags: &'a str,
    /// Slugs separados por comas.
    pub linked_skills: &'a str,
    /// Rutas de medios, separadas por comas.
    pub attach_references: &'a str,
    /// Copia los medios a `refs/`.
    pub copy_references: bool,
    /// Sustituye el archivo si ya existe.
    pub overwrite: bool,
}

/// Argumentos de `save_project_guide`.
#[derive(Debug, Clone, Copy)]
pub struct SaveGuide<'a> {
    /// Carpeta del proyecto.
    pub project: &'a str,
    /// Guía, carpeta o `project`. Vacío escribe `project.md`.
    pub target: &'a str,
    /// Cuerpo Markdown.
    pub content: &'a str,
    /// Título. Vacío: el último tramo de `target`, o el nombre del proyecto.
    pub title: &'a str,
    /// Etiquetas separadas por comas.
    pub tags: &'a str,
    /// Slugs separados por comas.
    pub linked_skills: &'a str,
    /// Rutas de medios, separadas por comas.
    pub attach_references: &'a str,
    /// Copia los medios a `refs/`.
    pub copy_references: bool,
    /// Escribe `<target>/brief.md` aunque la carpeta todavía no exista.
    pub is_entity_folder: bool,
    /// Sustituye el archivo si ya existe.
    pub overwrite: bool,
}
