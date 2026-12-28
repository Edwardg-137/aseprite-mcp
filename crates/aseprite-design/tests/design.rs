use aseprite_design::{Changes, Document, Fields, resolve};
use aseprite_format::{ColorMode, LayerSpec, SpriteBuilder, SpriteFile};
use serde_json::json;

const GUIDE: &str = include_str!("../../../docs/archivos-gemelos.md");
fn example(title: &str) -> &'static str {
    GUIDE
        .split_once(title)
        .unwrap()
        .1
        .split_once("```markdown\n")
        .unwrap()
        .1
        .split_once("```")
        .unwrap()
        .0
}

#[test]
fn public_examples_and_isolated_projects() {
    let master = Document::parse(example("## Ejemplo de maestro"), true).unwrap();
    let twin = Document::parse(example("## Ejemplo de gemelo"), false).unwrap();
    let other = Document::parse("## Estilo\n- contorno: sin contorno\n", true).unwrap();
    let request: Fields = serde_json::from_value(
        json!({"style":{"sombras":false,"nivel":0,"contorno":""},"palette":{"Brillo":"#ffff00"}}),
    )
    .unwrap();
    let v = resolve(&request, Some(&twin.fields), Some(&master.fields)).unwrap();
    assert_eq!(v["style.contorno"]["value"], "un píxel");
    assert_eq!(v["style.iluminación"]["source"], "twin");
    assert_eq!(v["style.nivel"]["value"], 0);
    assert_eq!(
        v["style.sombras"],
        json!({"value":false,"source":"request"})
    );
    assert_eq!(v["palette.Brillo"]["value"], "#ffff00");
    assert_eq!(v["palette.Bufanda"]["source"], "master");
    assert_eq!(
        resolve(&Fields::default(), None, Some(&other.fields)).unwrap()["style.contorno"]["value"],
        "sin contorno"
    );
    assert!(resolve(&Fields::default(), None, None).unwrap().is_empty());
    assert_eq!(twin.fields.palette["Brillo"], "#F7DBAA");
}

#[test]
fn selective_edits_preserve_manual_content() {
    let raw = "## Estilo\r\n- borde:  grueso  <!-- nota -->\r\n- valor: 0\r\n## Mis notas\r\n~~~md\r\n## Estilo\r\n~~~\r\n<!--\r\n## Trabajo\r\n-->\r\n## Paleta\r\n| Uso | Color |\r\n| --- | --- |\r\n| Sol | #000 |\r\n\r\n## Decisiones\r\n- anterior";
    let doc = Document::parse(raw, false).unwrap();
    let changes:Changes=serde_json::from_value(json!({"style":{"borde":false},"palette":{"Sol":"#FFF","Luz":"#234"},"decision":"Cambio pedido"})).unwrap();
    let text = doc
        .update(
            &changes,
            Some("hero.v2.aseprite"),
            None,
            "2026-12-27T10:00:00Z · prueba",
        )
        .unwrap();
    assert!(text.contains("- borde:  false  <!-- nota -->\r\n- valor: 0"));
    assert!(
        text.contains("## Mis notas\r\n~~~md\r\n## Estilo\r\n~~~\r\n<!--\r\n## Trabajo\r\n-->")
    );
    assert!(text.contains("| Sol | #FFF |\r\n| Luz | #234 |"));
    assert!(text.contains("- anterior\r\n- 2026-12-27 — Cambio pedido"));
    let next = Document::parse(&text, false).unwrap();
    assert_eq!(next.fields.style["borde"], false);
    assert_eq!(next.fields.style["valor"], 0);
    assert_eq!(next.filename.as_deref(), Some("hero.v2.aseprite"));
    assert!(serde_json::from_value::<Changes>(json!({"unknown":true})).is_err());
}

#[test]
fn rejects_conflicts() {
    for text in [
        "## Estilo\n## Estilo",
        "## Trabajo\n- master: a\n- master: b",
        "## Paleta\n| Sol | #000 |\n| Sol | #111 |",
        "## Estilo\n~~~",
        "\0",
    ] {
        assert!(Document::parse(text, false).is_err(), "{text}");
    }
    assert!(Document::parse("## Trabajo\n- master: master-otro.design.md", true).is_err());
}

#[test]
fn hierarchy_and_links() {
    let text = example("## Estructura opcional");
    let mut doc = Document::parse(text, false).unwrap();
    let mut builder = SpriteBuilder::new(48, 64, ColorMode::Rgba);
    let structure = doc.structure.take().unwrap();
    for bone in &structure.bones {
        builder.add_layer(LayerSpec::image(bone.layer.as_ref().unwrap()));
    }
    let sprite = SpriteFile::from_bytes(&builder.build()).unwrap();
    structure.validate(Some(&sprite)).unwrap();
    let mut changes = Changes {
        structure: Some(structure),
        ..Default::default()
    };
    let edited = doc
        .update(
            &changes,
            None,
            Some(&sprite),
            "2026-12-27T10:00:00Z · prueba",
        )
        .unwrap();
    assert_eq!(
        Document::parse(&edited, false)
            .unwrap()
            .structure
            .unwrap()
            .bones
            .len(),
        4
    );
    let structure = changes.structure.as_mut().unwrap();
    structure.bones[1].pivot = structure.bones[0].pivot;
    structure.validate(None).unwrap();
    structure.bones[1].parent = Some("pantalla".into());
    assert!(structure.validate(None).is_err());
    structure.bones[1].parent = Some("ajeno".into());
    assert!(structure.validate(None).is_err());
    structure.bones[1].parent = None;
    assert!(structure.validate(None).is_err());
}
