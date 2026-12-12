//! Módulo 9: skills, guías de proyecto y flujo de animación.
//!
//! Lee y escribe Markdown con frontmatter. No inspecciona imágenes ni observa
//! el disco: eso queda para el tramo de referencias.

use std::path::PathBuf;

use aseprite_knowledge::{
    KnowledgeReading, KnowledgeStore, ListedProject, LoadedDoc, SaveGuide, SaveSkill, SavedDoc,
    media_kind,
};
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
use crate::tools::{tool_error, tool_json};

#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
pub struct ListKnowledgeParams {
    /// `all` (por defecto), `skills` o `projects`.
    #[serde(default)]
    pub kind: Option<String>,
    /// Nombre exacto de un proyecto. Vacío: todos.
    #[serde(default)]
    pub project: Option<String>,
    /// Texto a buscar, sin distinguir mayúsculas, en título, etiquetas, enlaces y cuerpo.
    #[serde(default)]
    pub query: Option<String>,
    /// Etiqueta exacta, sin distinguir mayúsculas.
    #[serde(default)]
    pub tag: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
pub struct GetKnowledgeParams {
    /// Skill o subruta bajo `skills/`, por ejemplo `character` o `combat/corte`. No lo combines con `project`.
    #[serde(default)]
    pub skill_name: Option<String>,
    /// Proyecto bajo `projects/`. No lo combines con `skill_name`.
    #[serde(default)]
    pub project: Option<String>,
    /// Guía o carpeta dentro del proyecto. Vacío o `project` lee `project.md` y la estructura.
    #[serde(default)]
    pub target: Option<String>,
    /// Carga también las skills del frontmatter y de los `[[wiki-links]]`. Por defecto `true`.
    #[serde(default)]
    pub include_linked: Option<bool>,
    /// Profundidad del grafo, de 0 a 5. Por defecto 2.
    #[serde(default)]
    pub max_depth: Option<i64>,
}

#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
pub struct SaveSkillParams {
    /// Nombre o subruta. `combat/corte` escribe `skills/combat/corte.md`.
    pub skill_name: String,
    /// Instrucciones en Markdown. Si ya trae frontmatter, se mezcla con el resto de campos.
    pub content: String,
    /// Título visible. Vacío: se deduce del nombre.
    #[serde(default)]
    pub title: Option<String>,
    /// Etiquetas separadas por comas.
    #[serde(default)]
    pub tags: Option<String>,
    /// Slugs de skills relacionadas, separados por comas.
    #[serde(default)]
    pub linked_skills: Option<String>,
    /// Rutas de archivos de referencia, separadas por comas. Se copian a `refs/`.
    #[serde(default)]
    pub attach_references: Option<String>,
    /// Copia las referencias a `refs/`. Por defecto `true`. En `false` solo anota la ruta.
    #[serde(default)]
    pub copy_references: Option<bool>,
    /// Sustituye la skill si ya existe. Por defecto `true`.
    #[serde(default)]
    pub overwrite: Option<bool>,
}

#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
pub struct SaveProjectGuideParams {
    /// Nombre del proyecto. Si no existe, se crea.
    pub project: String,
    /// Destino. Vacío o `project` escribe `project.md`. `personaje1/correr` escribe esa guía.
    #[serde(default)]
    pub target: Option<String>,
    /// Contenido Markdown de la guía.
    pub content: String,
    /// Título visible. Vacío: el último tramo de `target`, o el nombre del proyecto.
    #[serde(default)]
    pub title: Option<String>,
    /// Etiquetas separadas por comas.
    #[serde(default)]
    pub tags: Option<String>,
    /// Slugs de skills relacionadas, separados por comas.
    #[serde(default)]
    pub linked_skills: Option<String>,
    /// Rutas de archivos de referencia, separadas por comas.
    #[serde(default)]
    pub attach_references: Option<String>,
    /// Copia las referencias a `refs/` de la guía. Por defecto `true`.
    #[serde(default)]
    pub copy_references: Option<bool>,
    /// Trata `target` como carpeta y escribe `brief.md`, aunque la carpeta aún no exista.
    #[serde(default)]
    pub is_entity_folder: Option<bool>,
    /// Sustituye la guía si ya existe. Por defecto `true`.
    #[serde(default)]
    pub overwrite: Option<bool>,
}

#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
pub struct WorkflowParams {
    /// Skill de partida: `character`, `idle`, `environment`, `general` o un slug propio. Por defecto `character`.
    #[serde(default)]
    pub use_case: Option<String>,
}

#[tool_router(router = knowledge_router, vis = "pub(crate)")]
impl AsepriteMcpServer {
    #[tool(
        name = "list_knowledge",
        description = "Lista las skills y los proyectos de knowledge. kind puede ser all, skills o projects. project limita a un proyecto. query busca texto sin distinguir mayúsculas. tag filtra por una etiqueta exacta. Úsala para descubrir una guía antes de animar.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true
        )
    )]
    async fn list_knowledge(
        &self,
        Parameters(params): Parameters<ListKnowledgeParams>,
    ) -> Result<CallToolResult, McpError> {
        let kind = match kind_of(params.kind.as_deref()) {
            Ok(kind) => kind,
            Err(message) => return tool_error(message),
        };
        let store = match self.knowledge_store() {
            Ok(store) => store,
            Err(message) => return tool_error(message),
        };
        let query = params.query.unwrap_or_default();
        let tag = params.tag.unwrap_or_default();
        let project = params.project.unwrap_or_default();
        let mut body = Map::new();
        body.insert(
            "raiz".to_string(),
            json!(store.root().display().to_string()),
        );
        if kind == "all" || kind == "skills" {
            let skills = match store.matching_skills(&query, &tag) {
                Ok(skills) => skills,
                Err(error) => return tool_error(error.to_string()),
            };
            body.insert("cantidad_skills".to_string(), json!(skills.len()));
            body.insert(
                "skills".to_string(),
                json!(skills.iter().map(skill_summary).collect::<Vec<_>>()),
            );
        }
        if kind == "all" || kind == "projects" {
            let projects = match store.matching_projects(&project, &query, &tag) {
                Ok(projects) => projects,
                Err(error) => return tool_error(error.to_string()),
            };
            body.insert("cantidad_proyectos".to_string(), json!(projects.len()));
            body.insert(
                "proyectos".to_string(),
                json!(projects.iter().map(project_summary).collect::<Vec<_>>()),
            );
        }
        tool_json(&Value::Object(body))
    }

    #[tool(
        name = "get_knowledge",
        description = "Lee una skill o el contexto de un proyecto. Con skill_name recorre las skills enlazadas por el frontmatter y por [[wiki-links]]. Con project lee project.md, el brief de la carpeta padre y la guía de target, y después sus skills. No combines skill_name y project. La respuesta trae documentos con rol, titulo, cuerpo, enlaces, referencias y ausentes.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true
        )
    )]
    async fn get_knowledge(
        &self,
        Parameters(params): Parameters<GetKnowledgeParams>,
    ) -> Result<CallToolResult, McpError> {
        let skill = params.skill_name.unwrap_or_default();
        let project = params.project.unwrap_or_default();
        let target = params.target.unwrap_or_default();
        let skill = skill.trim();
        let project = project.trim();
        if !skill.is_empty() && !project.is_empty() {
            return tool_error("Indica skill_name o project, no los dos a la vez");
        }
        if skill.is_empty() && project.is_empty() {
            return tool_error("Indica skill_name o project");
        }
        let depth = match bounded_depth(params.max_depth) {
            Ok(depth) => depth,
            Err(message) => return tool_error(message),
        };
        let include = params.include_linked.unwrap_or(true);
        let store = match self.knowledge_store() {
            Ok(store) => store,
            Err(message) => return tool_error(message),
        };
        let reading = if project.is_empty() {
            store.read_skill(skill, include, depth)
        } else {
            store.read_project(project, &target, include, depth)
        };
        match reading {
            Ok(reading) => tool_json(&reading_json(&reading)),
            Err(error) => tool_error(error.to_string()),
        }
    }

    #[tool(
        name = "save_skill",
        description = "Crea o sustituye una skill en skills/<nombre>.md. El Markdown queda editable a mano. title, tags y linked_skills se guardan en el frontmatter. attach_references copia archivos a refs/ cuando copy_references es true. overwrite en false no pisa una skill existente.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true
        )
    )]
    async fn save_skill(
        &self,
        Parameters(params): Parameters<SaveSkillParams>,
    ) -> Result<CallToolResult, McpError> {
        let store = match self.knowledge_store() {
            Ok(store) => store,
            Err(message) => return tool_error(message),
        };
        let saved = store.save_skill(SaveSkill {
            name: &params.skill_name,
            content: &params.content,
            title: params.title.as_deref().unwrap_or(""),
            tags: params.tags.as_deref().unwrap_or(""),
            linked_skills: params.linked_skills.as_deref().unwrap_or(""),
            attach_references: params.attach_references.as_deref().unwrap_or(""),
            copy_references: params.copy_references.unwrap_or(true),
            overwrite: params.overwrite.unwrap_or(true),
        });
        match saved {
            Ok(saved) => tool_json(&saved_json(
                &format!("Skill '{}' guardada", saved.slug),
                &saved,
            )),
            Err(error) => tool_error(error.to_string()),
        }
    }

    #[tool(
        name = "save_project_guide",
        description = "Crea o sustituye una guía dentro de projects/<proyecto>. Si el proyecto no existe, lo crea. target vacío o project escribe project.md. Con is_entity_folder, o si target ya es una carpeta, escribe brief.md. En otro caso escribe <target>.md. Una guía nueva deja un project.md mínimo si todavía no había.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true
        )
    )]
    async fn save_project_guide(
        &self,
        Parameters(params): Parameters<SaveProjectGuideParams>,
    ) -> Result<CallToolResult, McpError> {
        let store = match self.knowledge_store() {
            Ok(store) => store,
            Err(message) => return tool_error(message),
        };
        let target = params.target.unwrap_or_default();
        let saved = store.save_project_guide(SaveGuide {
            project: &params.project,
            target: &target,
            content: &params.content,
            title: params.title.as_deref().unwrap_or(""),
            tags: params.tags.as_deref().unwrap_or(""),
            linked_skills: params.linked_skills.as_deref().unwrap_or(""),
            attach_references: params.attach_references.as_deref().unwrap_or(""),
            copy_references: params.copy_references.unwrap_or(true),
            is_entity_folder: params.is_entity_folder.unwrap_or(false),
            overwrite: params.overwrite.unwrap_or(true),
        });
        match saved {
            Ok(saved) => tool_json(&saved_json("Guía guardada", &saved)),
            Err(error) => tool_error(error.to_string()),
        }
    }

    #[tool(
        name = "animation_workflow_guide",
        description = "Devuelve la skill de partida para animar, leída del Markdown editable. use_case puede ser character, idle, environment, general o el slug de una skill propia. Si no existe, responde con general. Léela antes de animar.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true
        )
    )]
    async fn animation_workflow_guide(
        &self,
        Parameters(params): Parameters<WorkflowParams>,
    ) -> Result<CallToolResult, McpError> {
        let store = match self.knowledge_store() {
            Ok(store) => store,
            Err(message) => return tool_error(message),
        };
        match store.workflow(params.use_case.as_deref().unwrap_or("")) {
            Ok(guide) => {
                let mut body = Map::new();
                body.insert("caso".to_string(), json!(guide.requested));
                if let Some(doc) = guide.doc {
                    body.insert("slug".to_string(), json!(doc.slug));
                    body.insert("titulo".to_string(), json!(doc.title));
                    body.insert("archivo".to_string(), json!(doc.path.display().to_string()));
                    body.insert("enlaces".to_string(), json!(doc.linked_skills));
                    body.insert(
                        "referencias".to_string(),
                        json!(resolved_refs(&doc.resolved_refs)),
                    );
                    body.insert("cuerpo".to_string(), json!(doc.body));
                } else {
                    body.insert("cuerpo".to_string(), json!(""));
                }
                tool_json(&Value::Object(body))
            }
            Err(error) => tool_error(error.to_string()),
        }
    }
}

impl AsepriteMcpServer {
    pub(crate) fn knowledge_store(&self) -> Result<KnowledgeStore, String> {
        match &self.knowledge_root {
            Some(root) => KnowledgeStore::new(root.clone()).map_err(|error| error.to_string()),
            None => KnowledgeStore::from_env().map_err(|error| error.to_string()),
        }
    }
}

fn kind_of(value: Option<&str>) -> Result<String, String> {
    let raw = value.unwrap_or("all").trim();
    let kind = if raw.is_empty() { "all" } else { raw };
    match kind.to_ascii_lowercase().as_str() {
        "all" | "skills" | "projects" => Ok(kind.to_ascii_lowercase()),
        _ => Err("kind debe ser all, skills o projects".to_string()),
    }
}

fn bounded_depth(value: Option<i64>) -> Result<u32, String> {
    let depth = value.unwrap_or(2);
    if !(0..=5).contains(&depth) {
        Err("max_depth debe estar entre 0 y 5".to_string())
    } else {
        Ok(u32::try_from(depth).unwrap_or(0))
    }
}

fn skill_summary(doc: &aseprite_knowledge::KnowledgeDoc) -> Value {
    json!({
        "slug": doc.slug,
        "titulo": doc.title,
        "etiquetas": doc.tags,
        "enlaces": doc.linked_skills,
        "cantidad_referencias": doc.resolved_refs.len(),
    })
}

fn project_summary(project: &ListedProject) -> Value {
    let mut item = Map::new();
    item.insert("nombre".to_string(), json!(project.name));
    if let Some(title) = &project.title {
        item.insert("titulo".to_string(), json!(title));
    }
    item.insert("carpetas".to_string(), json!(project.folders));
    item.insert(
        "guias".to_string(),
        json!(
            project
                .guides
                .iter()
                .map(|guide| json!({"slug": guide.slug, "titulo": guide.title}))
                .collect::<Vec<_>>()
        ),
    );
    item.insert("referencias".to_string(), json!(project.media));
    Value::Object(item)
}

fn reading_json(reading: &KnowledgeReading) -> Value {
    let mut body = Map::new();
    body.insert(
        "documentos".to_string(),
        json!(
            reading
                .documents
                .iter()
                .map(loaded_json)
                .collect::<Vec<_>>()
        ),
    );
    body.insert("ausentes".to_string(), json!(reading.missing));
    if let Some(overview) = &reading.overview {
        body.insert(
            "estructura".to_string(),
            json!({
                "carpetas": overview.folders,
                "guias": overview.guides.iter().map(|guide| json!({
                    "slug": guide.slug,
                    "titulo": guide.title,
                })).collect::<Vec<_>>(),
                "referencias": overview.media,
            }),
        );
    }
    if !reading.sibling_guides.is_empty() {
        body.insert("guias_hermanas".to_string(), json!(reading.sibling_guides));
    }
    if !reading.folder_media.is_empty() {
        body.insert(
            "medios_carpeta".to_string(),
            json!(
                reading
                    .folder_media
                    .iter()
                    .map(|path| path.display().to_string())
                    .collect::<Vec<_>>()
            ),
        );
    }
    Value::Object(body)
}

fn loaded_json(loaded: &LoadedDoc) -> Value {
    let doc = &loaded.doc;
    json!({
        "rol": loaded.role.clave(),
        "profundidad": loaded.depth,
        "slug": doc.slug,
        "titulo": doc.title,
        "archivo": doc.path.display().to_string(),
        "etiquetas": doc.tags,
        "enlaces": doc.linked_skills,
        "referencias": doc.refs,
        "referencias_resueltas": resolved_refs(&doc.resolved_refs),
        "cuerpo": doc.body,
    })
}

fn resolved_refs(paths: &[PathBuf]) -> Vec<Value> {
    paths
        .iter()
        .map(|path| {
            json!({
                "ruta": path.display().to_string(),
                "tipo": media_kind(path).clave(),
            })
        })
        .collect()
}

fn saved_json(message: &str, saved: &SavedDoc) -> Value {
    json!({
        "mensaje": message,
        "slug": saved.slug,
        "ruta": saved.path.display().to_string(),
        "referencias": saved.references,
    })
}
