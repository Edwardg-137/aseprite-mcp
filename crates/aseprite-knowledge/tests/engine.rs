//! El motor de documentos usa un directorio temporal. No toca el knowledge del usuario.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use aseprite_knowledge::{KnowledgeStore, SaveGuide, SaveSkill};

struct Scratch {
    path: PathBuf,
    store: KnowledgeStore,
}

impl Scratch {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "aseprite-knowledge-{name}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("reloj")
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("carpeta temporal");
        let store = KnowledgeStore::new(&path).expect("store");
        Self { path, store }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

fn save_skill<'a>(
    name: &'a str,
    content: &'a str,
    title: &'a str,
    tags: &'a str,
    linked: &'a str,
    attach: &'a str,
    overwrite: bool,
) -> SaveSkill<'a> {
    SaveSkill {
        name,
        content,
        title,
        tags,
        linked_skills: linked,
        attach_references: attach,
        copy_references: true,
        overwrite,
    }
}

#[test]
fn inicializa_cuatro_skills_en_espanol_y_no_pisa_ediciones() {
    let scratch = Scratch::new("init");
    scratch.store.ensure_initialized().expect("init");
    let skills = scratch.path.join("skills");
    for slug in ["character", "idle", "environment", "general"] {
        assert!(skills.join(format!("{slug}.md")).is_file(), "falta {slug}");
    }
    assert!(skills.join("refs").is_dir());
    assert!(scratch.path.join("projects").is_dir());

    let docs = scratch.store.list_skills().expect("listar");
    let titles = docs
        .iter()
        .map(|doc| (doc.slug.as_str(), doc.title.as_str()))
        .collect::<Vec<_>>();
    assert!(titles.contains(&("character", "Animación de personajes")));
    assert!(titles.contains(&("idle", "Bucles de espera y respiración")));
    assert!(titles.contains(&("environment", "Animación de entorno y fondo")));
    assert!(titles.contains(&("general", "Principios generales de animación")));

    let character = docs.iter().find(|doc| doc.slug == "character").unwrap();
    assert_eq!(character.linked_skills, vec!["idle", "general"]);
    for tool in [
        "erase_region",
        "view_sprite",
        "copy_frames",
        "audit_animation",
        "set_frame_duration",
    ] {
        assert!(character.body.contains(tool), "character no cita {tool}");
    }
    assert!(character.body.contains("poses clave"));
    for absent in [
        "render_onion_skin",
        "animation_sanitize",
        "quantize_to_palette",
        "view_reference",
    ] {
        assert!(!character.body.contains(absent), "character cita {absent}");
    }

    let idle_path = skills.join("idle.md");
    let original = std::fs::read_to_string(&idle_path).unwrap();
    std::fs::write(
        &idle_path,
        format!("{original}\n- Regla manual de prueba.\n"),
    )
    .unwrap();
    scratch.store.ensure_initialized().expect("reinit");
    let guide = scratch.store.workflow("idle").unwrap();
    let doc = guide.doc.expect("idle");
    assert!(doc.body.contains("Regla manual de prueba."));
    assert!(doc.body.contains("compare_frames"));
    assert!(doc.body.contains("pingpong"));
}

#[test]
fn el_grafo_une_la_skill_con_la_guia_y_marca_el_enlace_roto() {
    let scratch = Scratch::new("grafo");
    scratch
        .store
        .save_skill(save_skill(
            "nota",
            "Ver [[character]].\n\n```\n[[no_contar]]\n```\n",
            "Nota",
            "",
            "idle",
            "",
            true,
        ))
        .unwrap();
    scratch
        .store
        .save_project_guide(SaveGuide {
            project: "demo",
            target: "",
            content: "Sigue [[idle]] y también [[no-existe]].",
            title: "Demo",
            tags: "",
            linked_skills: "",
            attach_references: "",
            copy_references: false,
            overwrite: true,
            is_entity_folder: false,
        })
        .unwrap();

    let graph = scratch.store.knowledge_graph().unwrap();
    let une = |from: &str, to: &str| {
        graph
            .edges
            .iter()
            .any(|edge| edge.from == from && edge.to == to)
    };
    assert!(une("skill:character", "skill:idle"));
    assert!(une("skill:nota", "skill:character"));
    assert!(une("skill:nota", "skill:idle"));
    assert!(une("proyecto:demo/project", "skill:idle"));
    assert!(une("proyecto:demo/project", "roto:no-existe"));
    assert!(!une("skill:nota", "roto:no_contar"));
    let rotos = graph
        .nodes
        .iter()
        .filter(|node| node.kind.clave() == "roto")
        .count();
    assert_eq!(rotos, 1);
    let guia = graph
        .nodes
        .iter()
        .find(|node| node.id == "proyecto:demo/project")
        .unwrap();
    assert_eq!(guia.kind.clave(), "proyecto");
    assert_eq!(guia.name, "demo");
    assert!(guia.target.is_empty());
}

#[test]
fn un_wiki_de_skill_alcanza_la_guia_por_su_ruta_y_no_sale_del_proyecto() {
    let scratch = Scratch::new("wiki-guia");
    scratch
        .store
        .save_project_guide(SaveGuide {
            project: "demo",
            target: "notas",
            content: "Apunte.",
            title: "Notas",
            tags: "",
            linked_skills: "",
            attach_references: "",
            copy_references: false,
            overwrite: true,
            is_entity_folder: false,
        })
        .unwrap();
    scratch
        .store
        .save_skill(save_skill(
            "nota",
            "Ver [[demo/project]], [[demo/notas]], [[idle]] y [[demo/../idle]].",
            "Nota",
            "",
            "",
            "",
            true,
        ))
        .unwrap();
    let graph = scratch.store.knowledge_graph().unwrap();
    let une = |from: &str, to: &str| {
        graph
            .edges
            .iter()
            .any(|edge| edge.from == from && edge.to == to)
    };
    assert!(une("skill:nota", "proyecto:demo/project"));
    assert!(une("skill:nota", "proyecto:demo/notas"));
    assert!(une("skill:nota", "skill:idle"));
    assert!(une("skill:nota", "roto:demo/../idle"));
}

#[test]
fn soltar_bytes_escribe_refs_junto_al_md_y_no_pisa() {
    let scratch = Scratch::new("soltar");
    let relativa = scratch
        .store
        .deposit_skill_reference("nota", "punto.png", b"png-original")
        .unwrap();
    assert_eq!(relativa, "refs/punto.png");
    let archivo = scratch.path.join("skills").join("refs").join("punto.png");
    assert_eq!(std::fs::read(&archivo).unwrap(), b"png-original");
    assert!(
        !scratch
            .path
            .join("skills")
            .join("nota")
            .join("refs")
            .exists()
    );
    assert!(!scratch.path.join("skills").join("nota.md").exists());

    let repetido = scratch
        .store
        .deposit_skill_reference("nota", "punto.png", b"otro")
        .unwrap_err();
    assert!(
        repetido.to_string().contains("No se sustituye"),
        "{repetido}"
    );
    assert_eq!(std::fs::read(&archivo).unwrap(), b"png-original");

    for nombre in ["..", "a/../b.png", "   ", "notas.txt"] {
        let error = scratch
            .store
            .deposit_skill_reference("nota", nombre, b"no")
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("..")
                || error.contains("vacío")
                || error.contains("no es un archivo de referencia"),
            "{nombre}: {error}"
        );
    }
    assert_eq!(std::fs::read(&archivo).unwrap(), b"png-original");

    let anidada = scratch
        .store
        .deposit_skill_reference("equipo/nota", "punto.png", b"anidada")
        .unwrap();
    assert_eq!(anidada, "refs/punto.png");
    assert_eq!(
        std::fs::read(
            scratch
                .path
                .join("skills")
                .join("equipo")
                .join("refs")
                .join("punto.png")
        )
        .unwrap(),
        b"anidada"
    );
    assert!(
        !scratch
            .path
            .join("skills")
            .join("equipo")
            .join("nota.md")
            .exists()
    );

    let guia = scratch
        .store
        .deposit_guide_reference("demo", "", "clip.png", b"clip")
        .unwrap();
    assert_eq!(guia, "refs/clip.png");
    assert_eq!(
        std::fs::read(
            scratch
                .path
                .join("projects")
                .join("demo")
                .join("refs")
                .join("clip.png")
        )
        .unwrap(),
        b"clip"
    );
    assert!(
        !scratch
            .path
            .join("projects")
            .join("demo")
            .join("project.md")
            .exists()
    );

    scratch
        .store
        .save_skill(SaveSkill {
            name: "nota",
            content: "Cuerpo intacto",
            title: "Nota",
            tags: "",
            linked_skills: "",
            attach_references: "refs/punto.png",
            copy_references: false,
            overwrite: true,
        })
        .unwrap();
    let markdown = std::fs::read_to_string(scratch.path.join("skills").join("nota.md")).unwrap();
    assert!(markdown.contains("refs: [refs/punto.png]"), "{markdown}");
    assert!(markdown.contains("Cuerpo intacto"), "{markdown}");
    assert_eq!(std::fs::read(&archivo).unwrap(), b"png-original");

    let falta = scratch
        .store
        .save_skill(SaveSkill {
            name: "nota",
            content: "Cuerpo intacto",
            title: "Nota",
            tags: "",
            linked_skills: "",
            attach_references: "refs/no-esta.png",
            copy_references: false,
            overwrite: true,
        })
        .unwrap_err();
    assert!(falta.to_string().contains("no-esta.png"), "{falta}");
    let markdown = std::fs::read_to_string(scratch.path.join("skills").join("nota.md")).unwrap();
    assert!(markdown.contains("Cuerpo intacto"), "{markdown}");
}

#[test]
fn la_vista_muestra_la_hoja_de_la_referencia_sin_reescribir_el_md() {
    let scratch = Scratch::new("vista");
    let verde = png_solido([0, 180, 40, 255]);
    let rojo = png_solido([200, 0, 0, 255]);
    scratch
        .store
        .deposit_skill_reference("nota", "punto.png", &verde)
        .unwrap();
    let antes = std::fs::read(scratch.path.join("skills").join("refs").join("punto.png")).unwrap();
    let view = scratch
        .store
        .view_skill_reference("nota", "refs/punto.png")
        .unwrap();
    assert_eq!(view.width, 2);
    assert_eq!(view.height, 2);
    assert!(view.png.starts_with(b"\x89PNG"));
    assert!(
        view.colors.iter().any(|color| color == "#00B428"),
        "{:?}",
        view.colors
    );
    assert!(!scratch.path.join("skills").join("nota.md").exists());
    assert_eq!(
        std::fs::read(scratch.path.join("skills").join("refs").join("punto.png")).unwrap(),
        antes
    );

    scratch
        .store
        .deposit_skill_reference("equipo/nota", "punto.png", &rojo)
        .unwrap();
    let anidada = scratch
        .store
        .view_skill_reference("equipo/nota", "refs/punto.png")
        .unwrap();
    assert!(
        anidada.colors.iter().any(|color| color == "#C80000"),
        "{:?}",
        anidada.colors
    );

    scratch
        .store
        .deposit_guide_reference("demo", "", "clip.png", &verde)
        .unwrap();
    let guia = scratch
        .store
        .view_guide_reference("demo", "", "refs/clip.png")
        .unwrap();
    assert_eq!(guia.width, 2);
    assert!(
        !scratch
            .path
            .join("projects")
            .join("demo")
            .join("project.md")
            .exists()
    );

    for referencia in ["..", "a/../b.png", "C:/fuera.png", "   "] {
        let error = scratch
            .store
            .view_skill_reference("nota", referencia)
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("..") || error.contains("absoluta") || error.contains("vacía"),
            "{referencia}: {error}"
        );
    }
    std::fs::write(
        scratch.path.join("skills").join("refs").join("notas.txt"),
        b"hola",
    )
    .unwrap();
    let texto = scratch
        .store
        .view_skill_reference("nota", "refs/notas.txt")
        .unwrap_err()
        .to_string();
    assert!(texto.contains(".txt"), "{texto}");
}

fn png_solido(color: [u8; 4]) -> Vec<u8> {
    let mut bytes = Vec::new();
    image::RgbaImage::from_pixel(2, 2, image::Rgba(color))
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )
        .unwrap();
    bytes
}

#[test]
fn la_red_resuelve_wikilinks_corta_ciclos_y_filtra() {
    let scratch = Scratch::new("red");
    scratch
        .store
        .save_skill(save_skill(
            "salto_base",
            "1. Anticipación agachado (2px).",
            "Salto Base",
            "salto, movimiento",
            "salto_golpe_humano",
            "",
            true,
        ))
        .unwrap();
    scratch
        .store
        .save_skill(save_skill(
            "salto_golpe_humano",
            "En el punto más alto del [[salto_base]], un smear.\n\n```\n[[no_contar]]\n```\n",
            "Salto con Golpe Humano",
            "combate, salto, humano",
            "character",
            "",
            true,
        ))
        .unwrap();

    let reading = scratch
        .store
        .read_skill("salto_golpe_humano", true, 2)
        .unwrap();
    let slugs = reading
        .documents
        .iter()
        .map(|doc| doc.doc.slug.as_str())
        .collect::<Vec<_>>();
    assert_eq!(slugs[0], "salto_golpe_humano");
    assert_eq!(reading.documents[0].role.clave(), "principal");
    assert!(slugs.contains(&"salto_base"));
    assert!(slugs.contains(&"character"));
    assert!(slugs.contains(&"idle"));
    assert!(slugs.contains(&"general"));
    assert!(!slugs.contains(&"no_contar"));
    assert_eq!(
        slugs.len(),
        slugs.iter().collect::<std::collections::HashSet<_>>().len()
    );

    let shallow = scratch
        .store
        .read_skill("salto_golpe_humano", false, 2)
        .unwrap();
    assert_eq!(shallow.documents.len(), 1);
    assert!(
        shallow.documents[0]
            .doc
            .linked_skills
            .contains(&"character".to_string())
    );

    let by_tag = scratch.store.matching_skills("", "humano").unwrap();
    assert_eq!(by_tag.len(), 1);
    assert_eq!(by_tag[0].slug, "salto_golpe_humano");
    let by_query = scratch.store.matching_skills("agachado", "").unwrap();
    assert_eq!(by_query.len(), 1);
    assert_eq!(by_query[0].slug, "salto_base");

    let missing = scratch
        .store
        .save_skill(save_skill(
            "hueca",
            "Ver [[no_existe]].",
            "",
            "",
            "",
            "",
            true,
        ))
        .unwrap();
    assert_eq!(missing.slug, "hueca");
    let hole = scratch.store.read_skill("hueca", true, 2).unwrap();
    assert_eq!(hole.missing, vec!["no_existe".to_string()]);

    let fallback = scratch.store.workflow("no-existe").unwrap();
    assert_eq!(fallback.requested, "no-existe");
    assert_eq!(fallback.doc.unwrap().slug, "general");
}

#[test]
fn el_proyecto_hereda_el_brief_y_descubre_refs() {
    let scratch = Scratch::new("proyecto");
    scratch
        .store
        .save_project_guide(SaveGuide {
            project: "Jumper-the-game",
            target: "project",
            content: "Resolución base 48x48, paleta DawnBringer16, luz arriba-izquierda.",
            title: "",
            tags: "platformer, 16bit",
            linked_skills: "general",
            attach_references: "",
            copy_references: true,
            is_entity_folder: false,
            overwrite: true,
        })
        .unwrap();
    scratch
        .store
        .save_project_guide(SaveGuide {
            project: "Jumper-the-game",
            target: "personaje1",
            content: "Altura 36px, bufanda roja de 4px que sigue [[idle]].",
            title: "",
            tags: "protagonista",
            linked_skills: "",
            attach_references: "",
            copy_references: true,
            is_entity_folder: true,
            overwrite: true,
        })
        .unwrap();
    let refs = scratch
        .path
        .join("projects")
        .join("Jumper-the-game")
        .join("personaje1")
        .join("refs");
    std::fs::create_dir_all(&refs).unwrap();
    std::fs::write(refs.join("pose_base.png"), b"png").unwrap();
    scratch
        .store
        .save_project_guide(SaveGuide {
            project: "Jumper-the-game",
            target: "personaje1/ataque_aereo",
            content: "Usa smear blanco en el frame 3.",
            title: "",
            tags: "",
            linked_skills: "character",
            attach_references: "",
            copy_references: true,
            is_entity_folder: false,
            overwrite: true,
        })
        .unwrap();

    let reading = scratch
        .store
        .read_project("Jumper-the-game", "personaje1/ataque_aereo", true, 2)
        .unwrap();
    let bodies = reading
        .documents
        .iter()
        .map(|doc| doc.doc.body.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(bodies.contains("DawnBringer16"));
    assert!(bodies.contains("bufanda roja"));
    assert!(bodies.contains("smear blanco en el frame 3"));
    assert!(bodies.contains("poses clave"));
    let roles = reading
        .documents
        .iter()
        .map(|doc| doc.role.clave())
        .collect::<Vec<_>>();
    assert!(roles.contains(&"proyecto"));
    assert!(roles.contains(&"brief"));
    assert!(roles.contains(&"guia"));
    assert!(roles.contains(&"enlace"));
    assert!(reading.documents.iter().any(|doc| {
        doc.doc
            .resolved_refs
            .iter()
            .any(|path| path.ends_with(Path::new("pose_base.png")))
    }));

    let listed = scratch
        .store
        .matching_projects("Jumper-the-game", "", "")
        .unwrap();
    assert_eq!(listed.len(), 1);
    assert!(
        listed[0]
            .folders
            .iter()
            .any(|folder| folder == "personaje1")
    );
    assert!(
        listed[0]
            .guides
            .iter()
            .any(|guide| guide.slug.contains("ataque_aereo"))
    );
    assert!(
        listed[0]
            .media
            .iter()
            .any(|media| media.contains("pose_base.png"))
    );
}

#[test]
fn guardar_copia_referencias_y_rechaza_rutas_peligrosas() {
    let scratch = Scratch::new("rutas");
    let source = scratch.path.join("origen.png");
    std::fs::write(&source, b"png").unwrap();
    let saved = scratch
        .store
        .save_skill(save_skill(
            "combat/corte",
            "Un tajo.",
            "",
            "combate",
            "character",
            &source.display().to_string(),
            true,
        ))
        .unwrap();
    assert_eq!(saved.references, 1);
    assert_eq!(saved.slug, "combat/corte");
    assert!(saved.path.is_file());
    let copied = scratch
        .path
        .join("skills")
        .join("combat")
        .join("refs")
        .join("origen.png");
    assert!(copied.is_file());
    let text = std::fs::read_to_string(&saved.path).unwrap();
    assert!(text.contains("refs/origen.png"));
    assert!(text.contains("title: \"Corte\""));

    let blocked =
        scratch
            .store
            .save_skill(save_skill("combat/corte", "otro", "", "", "", "", false));
    assert!(blocked.unwrap_err().to_string().contains("overwrite"));
    assert!(
        std::fs::read_to_string(&saved.path)
            .unwrap()
            .contains("Un tajo.")
    );

    let traversal =
        scratch
            .store
            .save_skill(save_skill("mala", "no", "", "", "", "../secreto.png", true));
    assert!(traversal.unwrap_err().to_string().contains(".."));
    assert!(!scratch.path.join("skills").join("mala.md").is_file());

    assert!(
        scratch
            .store
            .save_skill(save_skill("../fuera", "no", "", "", "", "", true))
            .is_err()
    );
    assert!(
        scratch
            .store
            .save_skill(save_skill(r"C:\fuera", "no", "", "", "", "", true))
            .unwrap_err()
            .to_string()
            .contains("absoluta")
    );
    assert!(
        scratch
            .store
            .save_project_guide(SaveGuide {
                project: "",
                target: "",
                content: "x",
                title: "",
                tags: "",
                linked_skills: "",
                attach_references: "",
                copy_references: true,
                is_entity_folder: false,
                overwrite: true,
            })
            .is_err()
    );
    assert!(scratch.store.read_skill("", true, 2).is_err());
    assert!(scratch.store.read_skill("character", true, 9).is_err());
    assert!(scratch.store.workflow(r"..\general").is_err());
}
