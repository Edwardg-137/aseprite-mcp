//! Carpeta de knowledge: skills, proyectos, grafo de enlaces y guardado.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};

use crate::defaults::{default_skills, join_lines};
use crate::error::{KnowledgeError, Result, io_error};
use crate::markdown::{format_markdown, is_media_file, parse_file, slug_of};
use crate::model::{
    DocRole, GraphEdge, GraphKind, GraphNode, GuideLink, KnowledgeDoc, KnowledgeGraph,
    KnowledgeReading, ListedProject, LoadedDoc, ProjectOverview, SaveGuide, SaveSkill, SavedDoc,
    WorkflowGuide,
};
use crate::path::{
    append_md, clean_md_name, contains_parent_segment, dedupe, forward_relative, is_absolute_text,
    is_inside, leaf_name, normalize_skill_ref, parse_csv, path_key, read_sorted, resolve_inside,
    resolve_root, same_path, title_from_slug,
};
use crate::{ReferenceQuery, ReferenceView};

/// Carpeta de documentos Markdown.
#[derive(Debug, Clone)]
pub struct KnowledgeStore {
    root: PathBuf,
}

struct ProjectRecord {
    name: String,
    folders: Vec<String>,
    guides: Vec<KnowledgeDoc>,
    media: Vec<String>,
    project: Option<KnowledgeDoc>,
}

struct GraphBuild<'a> {
    by_path: &'a HashMap<String, String>,
    nodes: &'a mut Vec<GraphNode>,
    edges: &'a mut Vec<GraphEdge>,
    seen: &'a mut HashSet<String>,
}

struct NetworkHit {
    depth: u32,
    doc: KnowledgeDoc,
}

struct NetworkWalk {
    hits: Vec<NetworkHit>,
    missing: Vec<String>,
}

struct FolderListing {
    guide: Option<KnowledgeDoc>,
    sibling_guides: Vec<String>,
    folder_media: Vec<PathBuf>,
}

struct PendingReading {
    documents: Vec<LoadedDoc>,
    include_linked: bool,
    max_depth: u32,
    proj_dir: PathBuf,
    overview: Option<ProjectOverview>,
    sibling_guides: Vec<String>,
    folder_media: Vec<PathBuf>,
}

struct GuideSpot {
    project_name: String,
    proj_dir: PathBuf,
    target: PathBuf,
    doc_dir: PathBuf,
    default_title: String,
}

impl KnowledgeStore {
    /// Usa `root` como carpeta de knowledge. No la crea todavía.
    pub fn new(root: impl Into<PathBuf>) -> Result<Self> {
        let given = root.into();
        let text = given.to_string_lossy();
        let resolved = if text.starts_with('~') {
            resolve_root(Some(text.as_ref()))?
        } else {
            crate::path::absolutize(given)?
        };
        Ok(Self { root: resolved })
    }

    /// Lee `ASEPRITE_KNOWLEDGE_DIR`, si no la carpeta del repositorio git, y si no `~/.aseprite-mcp/knowledge`.
    pub fn from_env() -> Result<Self> {
        let value = std::env::var("ASEPRITE_KNOWLEDGE_DIR").ok();
        let root = resolve_root(value.as_deref())?;
        Ok(Self { root })
    }

    /// Carpeta raíz, absoluta.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Crea `skills/`, `projects/` y las cuatro skills base que falten.
    ///
    /// Un archivo que ya existe no se reescribe.
    pub fn ensure_initialized(&self) -> Result<()> {
        let skills = self.skills_dir();
        let refs = skills.join("refs");
        std::fs::create_dir_all(&refs).map_err(|source| io_error("crear", &refs, source))?;
        let projects = self.projects_dir();
        std::fs::create_dir_all(&projects)
            .map_err(|source| io_error("crear", &projects, source))?;
        for skill in default_skills() {
            let path = skills.join(format!("{}.md", skill.slug));
            if path.exists() {
                continue;
            }
            let tags = owned_slice(skill.tags);
            let links = owned_slice(skill.skills);
            let text = format_markdown(&join_lines(skill.lines), skill.title, &tags, &links, &[]);
            std::fs::write(&path, text).map_err(|source| io_error("escribir", &path, source))?;
        }
        Ok(())
    }

    /// Todas las skills, ordenadas por slug.
    pub fn list_skills(&self) -> Result<Vec<KnowledgeDoc>> {
        self.ensure_initialized()?;
        let root = self.skills_dir();
        let mut docs = Vec::new();
        for file in markdown_files(&root, true)? {
            docs.push(parse_file(&file, &root, &self.root, false)?);
        }
        docs.sort_by_key(|doc| doc.slug.to_lowercase());
        Ok(docs)
    }

    /// Skills que pasan el filtro de texto y de etiqueta.
    pub fn matching_skills(&self, query: &str, tag: &str) -> Result<Vec<KnowledgeDoc>> {
        Ok(self
            .list_skills()?
            .into_iter()
            .filter(|doc| matches_document(doc, query, tag))
            .collect())
    }

    /// Proyectos que pasan el filtro. `project_filter` es el nombre exacto.
    pub fn matching_projects(
        &self,
        project_filter: &str,
        query: &str,
        tag: &str,
    ) -> Result<Vec<ListedProject>> {
        self.ensure_initialized()?;
        let mut listed = Vec::new();
        for record in self.project_records(project_filter)? {
            let filtering = !query.trim().is_empty() || !tag.trim().is_empty();
            let name_matches = tag.trim().is_empty()
                && !query.trim().is_empty()
                && record
                    .name
                    .to_lowercase()
                    .contains(&query.trim().to_lowercase());
            let project_matches = record
                .project
                .as_ref()
                .is_some_and(|doc| matches_document(doc, query, tag))
                || name_matches;
            let matching_guides: Vec<&KnowledgeDoc> = record
                .guides
                .iter()
                .filter(|doc| matches_document(doc, query, tag))
                .collect();
            if filtering && !project_matches && matching_guides.is_empty() {
                continue;
            }
            let guides = if filtering && !project_matches {
                matching_guides.iter().copied().map(guide_link).collect()
            } else {
                record.guides.iter().map(guide_link).collect()
            };
            listed.push(ListedProject {
                name: record.name,
                title: record.project.as_ref().map(|doc| doc.title.clone()),
                folders: record.folders,
                guides,
                media: record.media,
            });
        }
        Ok(listed)
    }

    /// Skills, guías y los enlaces de `skills:` y `[[wiki-links]]`.
    ///
    /// Un destino sin archivo queda como nodo `roto`. Desde una skill se busca
    /// solo en `skills/`. Desde una guía se busca primero en su proyecto.
    pub fn knowledge_graph(&self) -> Result<KnowledgeGraph> {
        let skills = self.list_skills()?;
        let records = self.project_records("")?;
        let mut nodes = Vec::new();
        let mut by_path = HashMap::new();
        for doc in &skills {
            let id = format!("skill:{}", doc.slug);
            by_path.insert(path_key(&doc.path), id.clone());
            nodes.push(GraphNode {
                id,
                kind: GraphKind::Skill,
                title: doc.title.clone(),
                name: doc.slug.clone(),
                target: String::new(),
            });
        }
        for record in &records {
            let mut docs = Vec::new();
            if let Some(project) = &record.project {
                docs.push(project);
            }
            docs.extend(record.guides.iter());
            for doc in docs {
                let id = format!("proyecto:{}/{}", record.name, doc.slug);
                by_path.insert(path_key(&doc.path), id.clone());
                let target = if doc.slug.eq_ignore_ascii_case("project") {
                    String::new()
                } else {
                    doc.slug.clone()
                };
                nodes.push(GraphNode {
                    id,
                    kind: GraphKind::Proyecto,
                    title: doc.title.clone(),
                    name: record.name.clone(),
                    target,
                });
            }
        }
        let mut edges = Vec::new();
        let mut seen = HashSet::new();
        for doc in &skills {
            let Some(from) = by_path.get(&path_key(&doc.path)).cloned() else {
                continue;
            };
            self.link_doc(
                doc,
                &[],
                &from,
                GraphBuild {
                    by_path: &by_path,
                    nodes: &mut nodes,
                    edges: &mut edges,
                    seen: &mut seen,
                },
            )?;
        }
        for record in &records {
            let extra = [self.projects_dir().join(&record.name)];
            let mut docs = Vec::new();
            if let Some(project) = &record.project {
                docs.push(project);
            }
            docs.extend(record.guides.iter());
            for doc in docs {
                let Some(from) = by_path.get(&path_key(&doc.path)).cloned() else {
                    continue;
                };
                self.link_doc(
                    doc,
                    &extra,
                    &from,
                    GraphBuild {
                        by_path: &by_path,
                        nodes: &mut nodes,
                        edges: &mut edges,
                        seen: &mut seen,
                    },
                )?;
            }
        }
        Ok(KnowledgeGraph { nodes, edges })
    }

    fn link_doc(
        &self,
        doc: &KnowledgeDoc,
        extra: &[PathBuf],
        from: &str,
        build: GraphBuild<'_>,
    ) -> Result<()> {
        for name in &doc.linked_skills {
            let resolved = match self.find_skill(name, extra)? {
                Some(found) => build.by_path.get(&path_key(&found.path)).cloned(),
                None => None,
            };
            // shortcut: un archivo resuelto fuera de skills/ y projects/ se marca roto, indexarlo si aparece otra raíz.
            let toward = resolved.unwrap_or_else(|| format!("roto:{}", normalize_skill_ref(name)));
            if toward.starts_with("roto:") && !build.nodes.iter().any(|node| node.id == toward) {
                let title = toward.trim_start_matches("roto:").to_string();
                build.nodes.push(GraphNode {
                    id: toward.clone(),
                    kind: GraphKind::Roto,
                    title,
                    name: String::new(),
                    target: String::new(),
                });
            }
            let key = format!("{from}\n{toward}");
            if from != toward && build.seen.insert(key) {
                build.edges.push(GraphEdge {
                    from: from.to_string(),
                    to: toward,
                });
            }
        }
        Ok(())
    }

    /// Lee una skill y, si `include_linked`, el grafo hasta `max_depth` (0..=5).
    pub fn read_skill(
        &self,
        name: &str,
        include_linked: bool,
        max_depth: u32,
    ) -> Result<KnowledgeReading> {
        self.ensure_initialized()?;
        check_depth(max_depth)?;
        let cleaned = clean_md_name(name);
        if cleaned.is_empty() {
            return Err(KnowledgeError::message(
                "El nombre de la skill no puede estar vacío",
            ));
        }
        resolve_inside(&self.skills_dir(), &format!("{cleaned}.md"))?;
        let depth = if include_linked { max_depth } else { 0 };
        let network = self.resolve_network(std::slice::from_ref(&cleaned), depth, &[], &[])?;
        if network.hits.is_empty() {
            let available = self
                .list_skills()?
                .into_iter()
                .map(|doc| doc.slug)
                .collect::<Vec<_>>();
            let list = if available.is_empty() {
                "ninguna".to_string()
            } else {
                available.join(", ")
            };
            return Err(KnowledgeError::message(format!(
                "No se encontró la skill '{cleaned}'. Skills disponibles: {list}"
            )));
        }
        let documents = network
            .hits
            .into_iter()
            .map(|hit| LoadedDoc {
                role: if hit.depth == 0 {
                    DocRole::Principal
                } else {
                    DocRole::Enlace
                },
                depth: hit.depth,
                doc: hit.doc,
            })
            .collect();
        Ok(KnowledgeReading {
            documents,
            missing: network.missing,
            overview: None,
            sibling_guides: Vec::new(),
            folder_media: Vec::new(),
        })
    }

    /// Lee `project.md`, el brief padre y la guía pedida, más las skills enlazadas.
    pub fn read_project(
        &self,
        project: &str,
        target: &str,
        include_linked: bool,
        max_depth: u32,
    ) -> Result<KnowledgeReading> {
        self.ensure_initialized()?;
        check_depth(max_depth)?;
        let project_name = project.trim();
        if project_name.is_empty() {
            return Err(KnowledgeError::message(
                "El nombre del proyecto no puede estar vacío",
            ));
        }
        let proj_dir = resolve_inside(&self.projects_dir(), project_name)?;
        if !proj_dir.is_dir() {
            let existing = self.project_names()?;
            let hint = if existing.is_empty() {
                String::new()
            } else {
                format!(" Proyectos: {}", existing.join(", "))
            };
            return Err(KnowledgeError::message(format!(
                "No se encontró el proyecto '{project_name}'.{hint}"
            )));
        }

        let mut documents = Vec::new();
        let project_md = proj_dir.join("project.md");
        if project_md.is_file() {
            documents.push(LoadedDoc {
                role: DocRole::Proyecto,
                depth: 0,
                doc: parse_file(&project_md, &proj_dir, &self.root, true)?,
            });
        }

        let clean_target = clean_md_name(target);
        let mut overview = None;
        let mut sibling_guides = Vec::new();
        let mut folder_media = Vec::new();
        if clean_target.is_empty() || clean_target.eq_ignore_ascii_case("project") {
            let record = self.project_record(&proj_dir, project_name)?;
            if !record.folders.is_empty() || !record.guides.is_empty() || !record.media.is_empty() {
                overview = Some(ProjectOverview {
                    folders: record.folders,
                    guides: record.guides.iter().map(guide_link).collect(),
                    media: record.media,
                });
            }
        } else {
            let sub = resolve_inside(&proj_dir, &clean_target)?;
            if sub.is_dir() {
                let listing = self.read_folder(project_name, &proj_dir, &sub, &clean_target)?;
                sibling_guides = listing.sibling_guides;
                folder_media = listing.folder_media;
                if let Some(doc) = listing.guide {
                    documents.push(LoadedDoc {
                        role: DocRole::Guia,
                        depth: 0,
                        doc,
                    });
                }
            } else {
                let md_file = append_md(&sub);
                if md_file.is_file() {
                    self.push_target_file(&proj_dir, &md_file, &mut documents)?;
                } else if let Some(found) = self.find_in_project(&clean_target, &proj_dir)? {
                    self.push_found(&proj_dir, found, &mut documents)?;
                } else {
                    return Err(KnowledgeError::message(format!(
                        "No se encontró '{clean_target}' en el proyecto '{project_name}'"
                    )));
                }
            }
        }

        let reading = self.finish_reading(PendingReading {
            documents,
            include_linked,
            max_depth,
            proj_dir,
            overview,
            sibling_guides,
            folder_media,
        })?;
        if reading.documents.is_empty()
            && reading.overview.is_none()
            && reading.sibling_guides.is_empty()
            && reading.folder_media.is_empty()
        {
            return Err(KnowledgeError::message(format!(
                "El proyecto '{project_name}' está vacío"
            )));
        }
        Ok(reading)
    }

    /// Crea o sustituye `skills/<nombre>.md`.
    pub fn save_skill(&self, request: SaveSkill<'_>) -> Result<SavedDoc> {
        self.ensure_initialized()?;
        let (name, target, doc_dir) = self.skill_location(request.name)?;
        if target.is_file() && !request.overwrite {
            return Err(KnowledgeError::message(format!(
                "La skill '{name}' ya existe en '{}'. Pasa overwrite para sustituirla",
                target.display()
            )));
        }
        std::fs::create_dir_all(&doc_dir).map_err(|source| io_error("crear", &doc_dir, source))?;
        let stored = self.attach(request.attach_references, &doc_dir, request.copy_references)?;
        let title = if request.title.trim().is_empty() {
            title_from_slug(&name)
        } else {
            request.title.trim().to_string()
        };
        let text = format_markdown(
            request.content,
            &title,
            &parse_csv(request.tags),
            &parse_csv(request.linked_skills),
            &stored,
        );
        std::fs::write(&target, text).map_err(|source| io_error("escribir", &target, source))?;
        Ok(SavedDoc {
            path: target,
            slug: name,
            references: stored.len(),
        })
    }

    /// Crea o sustituye una guía. Si hace falta, crea el proyecto y un `project.md` mínimo.
    pub fn save_project_guide(&self, request: SaveGuide<'_>) -> Result<SavedDoc> {
        self.ensure_initialized()?;
        let spot = self.guide_spot(request.project, request.target, request.is_entity_folder)?;
        let project_refs = spot.proj_dir.join("refs");
        std::fs::create_dir_all(&project_refs)
            .map_err(|source| io_error("crear", &project_refs, source))?;
        if spot.target.is_file() && !request.overwrite {
            return Err(KnowledgeError::message(format!(
                "La guía ya existe en '{}'. Pasa overwrite para sustituirla",
                spot.target.display()
            )));
        }
        let guide_refs = spot.doc_dir.join("refs");
        std::fs::create_dir_all(&guide_refs)
            .map_err(|source| io_error("crear", &guide_refs, source))?;
        let stored = self.attach(
            request.attach_references,
            &spot.doc_dir,
            request.copy_references,
        )?;
        let title = if request.title.trim().is_empty() {
            spot.default_title
        } else {
            request.title.trim().to_string()
        };
        let text = format_markdown(
            request.content,
            &title,
            &parse_csv(request.tags),
            &parse_csv(request.linked_skills),
            &stored,
        );
        std::fs::write(&spot.target, text)
            .map_err(|source| io_error("escribir", &spot.target, source))?;

        let project_md = spot.proj_dir.join("project.md");
        if !project_md.exists() {
            let stub = format_markdown(
                &format!(
                    "# {name}\n\nContexto general del proyecto `{name}`.",
                    name = spot.project_name
                ),
                &spot.project_name,
                &[],
                &[],
                &[],
            );
            std::fs::write(&project_md, stub)
                .map_err(|source| io_error("escribir", &project_md, source))?;
        }

        let mut slug = forward_relative(&spot.target, &spot.proj_dir);
        if slug.to_ascii_lowercase().ends_with(".md") {
            slug.truncate(slug.len() - 3);
        }
        Ok(SavedDoc {
            path: spot.target,
            slug,
            references: stored.len(),
        })
    }

    /// Escribe bytes en `refs/` junto al `.md` de la skill. No toca el Markdown.
    pub fn deposit_skill_reference(
        &self,
        name: &str,
        file_name: &str,
        bytes: &[u8],
    ) -> Result<String> {
        self.ensure_initialized()?;
        let (_name, _target, doc_dir) = self.skill_location(name)?;
        write_new_reference(&doc_dir, file_name, bytes)
    }

    /// Inspecciona una referencia de la skill con `view_reference`. No toca el Markdown.
    pub fn view_skill_reference(&self, name: &str, reference: &str) -> Result<ReferenceView> {
        self.ensure_initialized()?;
        let (_name, _target, doc_dir) = self.skill_location(name)?;
        self.view_attached(&doc_dir, reference)
    }

    /// Inspecciona una referencia de la guía con `view_reference`. No toca el Markdown.
    pub fn view_guide_reference(
        &self,
        project: &str,
        target: &str,
        reference: &str,
    ) -> Result<ReferenceView> {
        self.ensure_initialized()?;
        let spot = self.guide_spot(project, target, false)?;
        self.view_attached(&spot.doc_dir, reference)
    }

    fn view_attached(&self, doc_dir: &Path, reference: &str) -> Result<ReferenceView> {
        let path = self.file_of_reference(doc_dir, reference)?;
        // Mismos valores por defecto que la herramienta view_reference.
        self.view_reference(&ReferenceQuery {
            reference_path: path.to_string_lossy().into_owned(),
            project: String::new(),
            max_frames: 12,
            start_sec: 0.0,
            end_sec: 0.0,
            scale: 0,
        })
    }

    fn file_of_reference(&self, doc_dir: &Path, raw: &str) -> Result<PathBuf> {
        let cleaned = raw.trim();
        if cleaned.is_empty() {
            return Err(KnowledgeError::message("La ruta no puede estar vacía"));
        }
        if cleaned.contains('\0') {
            return Err(KnowledgeError::message("La ruta contiene un byte nulo"));
        }
        if contains_parent_segment(cleaned) {
            return Err(KnowledgeError::message(format!(
                "La ruta '{cleaned}' no puede contener '..'"
            )));
        }
        let norm = cleaned.replace('\\', "/");
        if is_absolute_text(&norm) {
            return Err(KnowledgeError::message(format!(
                "La ruta '{cleaned}' es absoluta"
            )));
        }
        let candidates = [
            doc_dir.join(cleaned),
            doc_dir.join("refs").join(cleaned),
            self.root.join(cleaned),
        ];
        candidates
            .into_iter()
            .find(|candidate| candidate.is_file())
            .ok_or_else(|| {
                KnowledgeError::message(format!("No se encontró la referencia '{cleaned}'"))
            })
    }

    /// Escribe bytes en `refs/` junto al `.md` de la guía. No toca el Markdown.
    pub fn deposit_guide_reference(
        &self,
        project: &str,
        target: &str,
        file_name: &str,
        bytes: &[u8],
    ) -> Result<String> {
        self.ensure_initialized()?;
        let spot = self.guide_spot(project, target, false)?;
        write_new_reference(&spot.doc_dir, file_name, bytes)
    }

    fn skill_location(&self, name: &str) -> Result<(String, PathBuf, PathBuf)> {
        let name = clean_md_name(name);
        if name.is_empty() {
            return Err(KnowledgeError::message(
                "El nombre de la skill no puede estar vacío",
            ));
        }
        let target = resolve_inside(&self.skills_dir(), &format!("{name}.md"))?;
        let Some(doc_dir) = target.parent().map(Path::to_path_buf) else {
            return Err(KnowledgeError::message(
                "La ruta de la skill no tiene carpeta",
            ));
        };
        Ok((name, target, doc_dir))
    }

    fn guide_spot(&self, project: &str, target: &str, is_entity_folder: bool) -> Result<GuideSpot> {
        let project_name = project.trim();
        if project_name.is_empty() {
            return Err(KnowledgeError::message(
                "El nombre del proyecto no puede estar vacío",
            ));
        }
        let proj_dir = resolve_inside(&self.projects_dir(), project_name)?;
        let clean_target = clean_md_name(target);
        let (rel_md, default_title) =
            if clean_target.is_empty() || clean_target.eq_ignore_ascii_case("project") {
                ("project.md".to_string(), project_name.to_string())
            } else {
                let candidate = resolve_inside(&proj_dir, &clean_target)?;
                if is_entity_folder || candidate.is_dir() {
                    (format!("{clean_target}/brief.md"), leaf_name(&clean_target))
                } else {
                    (format!("{clean_target}.md"), leaf_name(&clean_target))
                }
            };
        let target_path = resolve_inside(&proj_dir, &rel_md)?;
        let Some(doc_dir) = target_path.parent().map(Path::to_path_buf) else {
            return Err(KnowledgeError::message(
                "La ruta de la guía no tiene carpeta",
            ));
        };
        Ok(GuideSpot {
            project_name: project_name.to_string(),
            proj_dir,
            target: target_path,
            doc_dir,
            default_title,
        })
    }

    /// Devuelve la skill pedida, o `general` si ese nombre no existe.
    pub fn workflow(&self, use_case: &str) -> Result<WorkflowGuide> {
        self.ensure_initialized()?;
        let requested = {
            let trimmed = use_case.trim();
            if trimmed.is_empty() {
                "character".to_string()
            } else {
                trimmed.to_lowercase()
            }
        };
        resolve_inside(&self.skills_dir(), &format!("{requested}.md"))?;
        let doc = match self.find_skill(&requested, &[])? {
            Some(doc) => Some(doc),
            None => self.find_skill("general", &[])?,
        };
        Ok(WorkflowGuide { requested, doc })
    }

    pub(crate) fn skills_dir(&self) -> PathBuf {
        self.root.join("skills")
    }

    pub(crate) fn projects_dir(&self) -> PathBuf {
        self.root.join("projects")
    }

    fn project_names(&self) -> Result<Vec<String>> {
        let root = self.projects_dir();
        if !root.is_dir() {
            return Ok(Vec::new());
        }
        let mut names = Vec::new();
        for entry in read_sorted(&root)? {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let file_type = entry
                .file_type()
                .map_err(|source| io_error("leer", &root, source))?;
            if file_type.is_dir() && !file_type.is_symlink() {
                names.push(name);
            }
        }
        Ok(names)
    }

    fn project_records(&self, project_filter: &str) -> Result<Vec<ProjectRecord>> {
        let filter = project_filter.trim();
        let mut records = Vec::new();
        for name in self.project_names()? {
            if !filter.is_empty() && !name.eq_ignore_ascii_case(filter) {
                continue;
            }
            let dir = self.projects_dir().join(&name);
            records.push(self.project_record(&dir, &name)?);
        }
        Ok(records)
    }

    fn project_record(&self, dir: &Path, name: &str) -> Result<ProjectRecord> {
        let project_md = dir.join("project.md");
        let project = if project_md.is_file() {
            Some(parse_file(&project_md, dir, &self.root, true)?)
        } else {
            None
        };
        let mut folders = Vec::new();
        let mut guides = Vec::new();
        let mut media = Vec::new();
        scan_project(dir, dir, &self.root, &mut folders, &mut guides, &mut media)?;
        folders.sort();
        guides.sort_by_key(|doc| doc.slug.to_lowercase());
        media.sort();
        Ok(ProjectRecord {
            name: name.to_string(),
            folders,
            guides,
            media,
            project,
        })
    }

    fn find_skill(&self, name: &str, extra_roots: &[PathBuf]) -> Result<Option<KnowledgeDoc>> {
        let norm = normalize_skill_ref(name);
        if norm.is_empty() {
            return Ok(None);
        }
        let mut roots = extra_roots.to_vec();
        roots.push(self.skills_dir());
        for root in &roots {
            if !root.is_dir() {
                continue;
            }
            if let Some(direct) = direct_markdown(root, &norm) {
                return Ok(Some(parse_file(&direct, root, &self.root, false)?));
            }
        }
        let target = norm.to_lowercase();
        for root in &roots {
            if !root.is_dir() {
                continue;
            }
            let mut matches = Vec::new();
            for file in markdown_files(root, true)? {
                let relative = slug_of(&file, root);
                let stem = file
                    .file_stem()
                    .map(|stem| stem.to_string_lossy().to_lowercase())
                    .unwrap_or_default();
                if relative.to_lowercase() == target || stem == target {
                    matches.push(file);
                }
            }
            if matches.is_empty() {
                continue;
            }
            matches.sort_by(|left, right| {
                let left_text = left.to_string_lossy();
                let right_text = right.to_string_lossy();
                left_text
                    .len()
                    .cmp(&right_text.len())
                    .then_with(|| left_text.to_lowercase().cmp(&right_text.to_lowercase()))
            });
            return Ok(Some(parse_file(&matches[0], root, &self.root, false)?));
        }
        // La skill gana. Solo si no hubo archivo, `proyecto/ruta` apunta a projects/<ruta>.md.
        if let Some(direct) = direct_markdown(&self.projects_dir(), &norm) {
            return Ok(Some(parse_file(
                &direct,
                &self.projects_dir(),
                &self.root,
                false,
            )?));
        }
        Ok(None)
    }

    fn find_in_project(&self, name: &str, proj_dir: &Path) -> Result<Option<KnowledgeDoc>> {
        let Some(found) = self.find_skill(name, &[proj_dir.to_path_buf()])? else {
            return Ok(None);
        };
        if is_inside(proj_dir, &found.path) {
            Ok(Some(found))
        } else {
            Ok(None)
        }
    }

    fn resolve_network(
        &self,
        seeds: &[String],
        max_depth: u32,
        extra_roots: &[PathBuf],
        already_seen: &[PathBuf],
    ) -> Result<NetworkWalk> {
        let mut seen: HashSet<String> = already_seen.iter().map(|path| path_key(path)).collect();
        let mut visited = HashSet::new();
        let mut missing = Vec::new();
        let mut hits = Vec::new();
        let mut queue = VecDeque::new();
        for name in seeds {
            let norm = normalize_skill_ref(name);
            if !norm.is_empty() {
                queue.push_back((norm, 0_u32));
            }
        }
        while let Some((current, depth)) = queue.pop_front() {
            if !visited.insert(current.to_lowercase()) {
                continue;
            }
            let Some(doc) = self.find_skill(&current, extra_roots)? else {
                missing.push(current);
                continue;
            };
            if !seen.insert(path_key(&doc.path)) {
                continue;
            }
            if depth < max_depth {
                for child in &doc.linked_skills {
                    if !visited.contains(&child.to_lowercase()) {
                        queue.push_back((child.clone(), depth + 1));
                    }
                }
            }
            hits.push(NetworkHit { depth, doc });
        }
        Ok(NetworkWalk {
            hits,
            missing: dedupe(missing),
        })
    }

    fn read_folder(
        &self,
        project_name: &str,
        proj_dir: &Path,
        folder: &Path,
        clean_target: &str,
    ) -> Result<FolderListing> {
        let brief_path = folder.join("brief.md");
        let guide = if brief_path.is_file() {
            Some(parse_file(&brief_path, proj_dir, &self.root, true)?)
        } else {
            None
        };
        let mut sibling_guides = Vec::new();
        for entry in read_sorted(folder)? {
            let file_type = entry
                .file_type()
                .map_err(|source| io_error("leer", folder, source))?;
            if !file_type.is_file() || file_type.is_symlink() {
                continue;
            }
            let name = entry.file_name();
            let name_text = name.to_string_lossy();
            if name_text.to_ascii_lowercase().ends_with(".md")
                && !name_text.eq_ignore_ascii_case("brief.md")
            {
                let stem = Path::new(&name)
                    .file_stem()
                    .map(|stem| stem.to_string_lossy().into_owned())
                    .unwrap_or_default();
                sibling_guides.push(format!("{clean_target}/{stem}"));
            }
        }
        let mut media_paths = Vec::new();
        let refs_dir = folder.join("refs");
        if refs_dir.is_dir() {
            for entry in read_sorted(&refs_dir)? {
                let path = entry.path();
                let file_type = entry
                    .file_type()
                    .map_err(|source| io_error("leer", &refs_dir, source))?;
                if file_type.is_file() && !file_type.is_symlink() && is_media_file(&path) {
                    media_paths.push(path);
                }
            }
        }
        if guide.is_none() && sibling_guides.is_empty() && media_paths.is_empty() {
            return Err(KnowledgeError::message(format!(
                "La carpeta '{clean_target}' del proyecto '{project_name}' no tiene brief.md, guías ni referencias"
            )));
        }
        let folder_media = if guide.is_none() {
            media_paths
        } else {
            Vec::new()
        };
        Ok(FolderListing {
            guide,
            sibling_guides,
            folder_media,
        })
    }

    fn push_target_file(
        &self,
        proj_dir: &Path,
        md_file: &Path,
        documents: &mut Vec<LoadedDoc>,
    ) -> Result<()> {
        let is_brief = is_brief_file(md_file);
        self.push_parent_brief(proj_dir, md_file, is_brief, documents)?;
        documents.push(LoadedDoc {
            role: DocRole::Guia,
            depth: 0,
            doc: parse_file(md_file, proj_dir, &self.root, is_brief)?,
        });
        Ok(())
    }

    fn push_found(
        &self,
        proj_dir: &Path,
        found: KnowledgeDoc,
        documents: &mut Vec<LoadedDoc>,
    ) -> Result<()> {
        let is_brief = is_brief_file(&found.path);
        self.push_parent_brief(proj_dir, &found.path, is_brief, documents)?;
        documents.push(LoadedDoc {
            role: DocRole::Guia,
            depth: 0,
            doc: found,
        });
        Ok(())
    }

    fn push_parent_brief(
        &self,
        proj_dir: &Path,
        md_file: &Path,
        is_brief: bool,
        documents: &mut Vec<LoadedDoc>,
    ) -> Result<()> {
        if is_brief {
            return Ok(());
        }
        let Some(parent) = md_file.parent() else {
            return Ok(());
        };
        if same_path(parent, proj_dir) {
            return Ok(());
        }
        let brief = parent.join("brief.md");
        if brief.is_file() {
            documents.push(LoadedDoc {
                role: DocRole::Brief,
                depth: 0,
                doc: parse_file(&brief, proj_dir, &self.root, true)?,
            });
        }
        Ok(())
    }

    fn finish_reading(&self, mut pending: PendingReading) -> Result<KnowledgeReading> {
        let mut missing = Vec::new();
        if pending.include_linked && pending.max_depth > 0 {
            let mut seeds = Vec::new();
            for document in &pending.documents {
                for skill in &document.doc.linked_skills {
                    if !seeds.iter().any(|existing: &String| existing == skill) {
                        seeds.push(skill.clone());
                    }
                }
            }
            if !seeds.is_empty() {
                let seen = pending
                    .documents
                    .iter()
                    .map(|document| document.doc.path.clone())
                    .collect::<Vec<_>>();
                let network = self.resolve_network(
                    &seeds,
                    pending.max_depth - 1,
                    std::slice::from_ref(&pending.proj_dir),
                    &seen,
                )?;
                for hit in network.hits {
                    pending.documents.push(LoadedDoc {
                        role: DocRole::Enlace,
                        depth: hit.depth + 1,
                        doc: hit.doc,
                    });
                }
                missing = network.missing;
            }
        }
        Ok(KnowledgeReading {
            documents: pending.documents,
            missing,
            overview: pending.overview,
            sibling_guides: pending.sibling_guides,
            folder_media: pending.folder_media,
        })
    }

    fn attach(&self, raw: &str, doc_dir: &Path, copy: bool) -> Result<Vec<String>> {
        let items = parse_csv(raw);
        if items.is_empty() {
            return Ok(Vec::new());
        }
        let mut errors = Vec::new();
        let mut sources = Vec::new();
        for item in &items {
            if contains_parent_segment(item) {
                errors.push(format!(
                    "Referencia rechazada '{item}': no puede contener '..'"
                ));
                continue;
            }
            match self.locate_reference(item, doc_dir) {
                Ok(path) => sources.push(path),
                Err(error) => errors.push(error.to_string()),
            }
        }
        if !errors.is_empty() {
            return Err(KnowledgeError::message(errors.join("; ")));
        }
        let refs_dir = doc_dir.join("refs");
        std::fs::create_dir_all(&refs_dir)
            .map_err(|source| io_error("crear", &refs_dir, source))?;
        let mut stored = Vec::new();
        for source in sources {
            if copy {
                let Some(file_name) = source.file_name() else {
                    return Err(KnowledgeError::message(format!(
                        "No se pudo copiar la referencia '{}'",
                        source.display()
                    )));
                };
                let dest = refs_dir.join(file_name);
                if !same_file(&source, &dest) {
                    std::fs::copy(&source, &dest)
                        .map_err(|err| io_error("copiar", &source, err))?;
                }
                stored.push(forward_relative(&dest, doc_dir));
            } else if is_inside(doc_dir, &source) {
                stored.push(forward_relative(&source, doc_dir));
            } else {
                stored.push(source.to_string_lossy().replace('\\', "/"));
            }
        }
        Ok(dedupe(stored))
    }

    fn locate_reference(&self, raw: &str, doc_dir: &Path) -> Result<PathBuf> {
        let candidates = [
            PathBuf::from(raw),
            doc_dir.join(raw),
            doc_dir.join("refs").join(raw),
            self.root.join(raw),
        ];
        for candidate in candidates {
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
        Err(KnowledgeError::message(format!(
            "No se encontró el archivo de referencia: {raw}"
        )))
    }
}

fn write_new_reference(doc_dir: &Path, file_name: &str, bytes: &[u8]) -> Result<String> {
    let leaf = reference_leaf(file_name)?;
    let refs_dir = doc_dir.join("refs");
    std::fs::create_dir_all(&refs_dir).map_err(|source| io_error("crear", &refs_dir, source))?;
    let dest = refs_dir.join(&leaf);
    if dest.exists() {
        return Err(KnowledgeError::message(format!(
            "Ya existe '{leaf}' en refs/. No se sustituye"
        )));
    }
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&dest)
        .map_err(|source| {
            if source.kind() == std::io::ErrorKind::AlreadyExists {
                KnowledgeError::message(format!("Ya existe '{leaf}' en refs/. No se sustituye"))
            } else {
                io_error("crear", &dest, source)
            }
        })?;
    if let Err(source) = std::io::Write::write_all(&mut file, bytes) {
        drop(file);
        let _ = std::fs::remove_file(&dest);
        return Err(io_error("escribir", &dest, source));
    }
    Ok(forward_relative(&dest, doc_dir))
}

fn reference_leaf(file_name: &str) -> Result<String> {
    let cleaned = file_name.trim();
    if cleaned.is_empty() {
        return Err(KnowledgeError::message(
            "El nombre del archivo no puede estar vacío",
        ));
    }
    if contains_parent_segment(cleaned) {
        return Err(KnowledgeError::message(format!(
            "La ruta '{cleaned}' no puede contener '..'"
        )));
    }
    if cleaned.contains('/') || cleaned.contains('\\') {
        return Err(KnowledgeError::message(format!(
            "El nombre '{cleaned}' no es un solo archivo"
        )));
    }
    resolve_inside(Path::new("."), cleaned)?;
    if !is_media_file(Path::new(cleaned)) {
        return Err(KnowledgeError::message(format!(
            "'{cleaned}' no es un archivo de referencia"
        )));
    }
    Ok(cleaned.to_string())
}

/// `query` es una subcadena, sin distinguir mayúsculas. `tag` es exacta.
pub fn matches_document(doc: &KnowledgeDoc, query: &str, tag: &str) -> bool {
    let tag_l = tag.trim().to_lowercase();
    let query_l = query.trim().to_lowercase();
    if !tag_l.is_empty() && !doc.tags.iter().any(|item| item.to_lowercase() == tag_l) {
        return false;
    }
    if query_l.is_empty() {
        return true;
    }
    let haystack = format!(
        "{}\n{}\n{}\n{}\n{}",
        doc.slug,
        doc.title,
        doc.tags.join(" "),
        doc.linked_skills.join(" "),
        doc.body
    )
    .to_lowercase();
    haystack.contains(&query_l)
}

fn check_depth(max_depth: u32) -> Result<()> {
    if max_depth > 5 {
        Err(KnowledgeError::message("max_depth debe estar entre 0 y 5"))
    } else {
        Ok(())
    }
}

fn owned_slice(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_string()).collect()
}

fn guide_link(doc: &KnowledgeDoc) -> GuideLink {
    GuideLink {
        slug: doc.slug.clone(),
        title: doc.title.clone(),
    }
}

fn is_brief_file(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("brief.md"))
}

fn same_file(left: &Path, right: &Path) -> bool {
    match (std::fs::canonicalize(left), std::fs::canonicalize(right)) {
        (Ok(left), Ok(right)) => left == right,
        _ => false,
    }
}

fn direct_markdown(root: &Path, norm: &str) -> Option<PathBuf> {
    let path = resolve_inside(root, &format!("{norm}.md")).ok()?;
    path.is_file().then_some(path)
}

fn markdown_files(dir: &Path, skip_refs: bool) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    collect_markdown(dir, skip_refs, &mut out)?;
    Ok(out)
}

fn collect_markdown(dir: &Path, skip_refs: bool, out: &mut Vec<PathBuf>) -> Result<()> {
    if !dir.is_dir() {
        return Ok(());
    }
    for entry in read_sorted(dir)? {
        let name = entry.file_name();
        let name_text = name.to_string_lossy();
        if name_text.starts_with('.') {
            continue;
        }
        let file_type = entry
            .file_type()
            .map_err(|source| io_error("leer", dir, source))?;
        if file_type.is_symlink() {
            continue;
        }
        let path = entry.path();
        if file_type.is_dir() {
            if skip_refs && name_text.eq_ignore_ascii_case("refs") {
                continue;
            }
            collect_markdown(&path, skip_refs, out)?;
        } else if file_type.is_file() && name_text.to_ascii_lowercase().ends_with(".md") {
            out.push(path);
        }
    }
    Ok(())
}

fn scan_project(
    dir: &Path,
    proj_dir: &Path,
    root: &Path,
    folders: &mut Vec<String>,
    guides: &mut Vec<KnowledgeDoc>,
    media: &mut Vec<String>,
) -> Result<()> {
    for entry in read_sorted(dir)? {
        let name = entry.file_name();
        let name_text = name.to_string_lossy();
        if name_text.starts_with('.') {
            continue;
        }
        let file_type = entry
            .file_type()
            .map_err(|source| io_error("leer", dir, source))?;
        if file_type.is_symlink() {
            continue;
        }
        let path = entry.path();
        if file_type.is_dir() {
            if !name_text.eq_ignore_ascii_case("refs") {
                folders.push(forward_relative(&path, proj_dir));
            }
            scan_project(&path, proj_dir, root, folders, guides, media)?;
        } else if file_type.is_file() {
            let relative = forward_relative(&path, proj_dir);
            if name_text.to_ascii_lowercase().ends_with(".md") {
                if !relative.eq_ignore_ascii_case("project.md") {
                    let is_brief = name_text.eq_ignore_ascii_case("brief.md");
                    guides.push(parse_file(&path, proj_dir, root, is_brief)?);
                }
            } else if is_media_file(&path) {
                media.push(relative);
            }
        }
    }
    Ok(())
}
