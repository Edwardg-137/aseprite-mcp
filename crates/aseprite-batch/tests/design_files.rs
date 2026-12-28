use aseprite_batch::{list_snapshots, read_design, revert_snapshot, update_design};
use aseprite_design::{Changes, Fields};
use aseprite_format::{ColorMode, LayerSpec, SpriteBuilder};
use serde_json::{Value, json};
use std::fs;

fn change(v: Value) -> Changes {
    serde_json::from_value(v).unwrap()
}
fn sprite() -> Vec<u8> {
    let mut b = SpriteBuilder::new(32, 32, ColorMode::Indexed);
    b.add_layer(LayerSpec::image("Pieza"));
    b.add_frame(120);
    b.build()
}

#[test]
fn design_round_trip() {
    let tmp = tempfile::tempdir().unwrap();
    let work = tmp.path().join("prueba ñ.v2.aseprite");
    let twin = work.with_extension("design.md");
    let master = tmp.path().join("master-original.design.md");
    fs::write(&work, sprite()).unwrap();
    let data = read_design(&work, &Fields::default()).unwrap();
    assert_eq!(data["exists"], false);
    assert_eq!(data["observed"]["width"], 32);
    assert_eq!(list_snapshots(&work).unwrap()["snapshots"], json!([]));
    assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 1);
    update_design(
        &master,
        &change(json!({"style":{"línea":"libre","grano":0},"palette":{"Sol":"#FFF"}})),
    )
    .unwrap();
    let original = fs::read(&master).unwrap();
    let saved=update_design(&work,&change(json!({"master":"master-original.design.md","style":{"línea":false},"decision":"Conservar el reflejo"}))).unwrap();
    let id = saved["snapshot_id"].as_str().unwrap();
    let report = read_design(&twin, &Fields::default()).unwrap();
    assert_eq!(report["effective"]["style.grano"]["source"], "master");
    assert_eq!(report["effective"]["style.línea"]["value"], false);
    assert_eq!(report["effective"]["palette.Sol"]["value"], "#FFF");
    let edited = fs::read(&twin).unwrap();
    assert!(report["markdown"].as_str().unwrap().contains(id));
    assert_eq!(fs::read(&master).unwrap(), original);
    assert!(revert_snapshot(&master, id, true).is_err());
    assert!(
        revert_snapshot(&work, id, false)
            .unwrap_err()
            .to_string()
            .contains("prueba ñ.v2.design.md")
    );
    let reverse = revert_snapshot(&twin, id, true).unwrap();
    assert!(!twin.exists());
    assert_eq!(fs::read(&work).unwrap(), sprite());
    revert_snapshot(&work, reverse["snapshot_id"].as_str().unwrap(), false).unwrap();
    assert_eq!(fs::read(&twin).unwrap(), edited);
    assert_eq!(
        list_snapshots(&twin).unwrap()["snapshots"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
}

#[test]
fn manual_changes_and_corrupt_backup() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("uno.ase");
    let twin = path.with_extension("design.md");
    fs::write(&path, sprite()).unwrap();
    fs::write(&twin, b"").unwrap();
    let edit = change(json!({"style":{"trama":"sí"}}));
    let first = update_design(&path, &edit).unwrap();
    let id = first["snapshot_id"].as_str().unwrap();
    let generated = fs::read(&twin).unwrap();
    fs::write(&path, b"manual").unwrap();
    assert!(revert_snapshot(&path, id, true).is_err());
    assert_eq!(fs::read(&twin).unwrap(), generated);
    fs::write(&path, sprite()).unwrap();
    fs::write(&twin, "## Nota\r\nTexto a mano").unwrap();
    assert_eq!(
        read_design(&path, &Fields::default()).unwrap()["external_changes"],
        true
    );
    assert!(revert_snapshot(&path, id, true).is_err());
    update_design(&path, &edit).unwrap();
    assert!(
        fs::read_to_string(&twin)
            .unwrap()
            .starts_with("## Nota\r\nTexto a mano")
    );
    revert_snapshot(&path, id, false).unwrap();
    assert_eq!(fs::read(&twin).unwrap(), b"");
    let folder = tmp.path().join(".aseprite-backups/uno").join(id);
    fs::write(folder.join("uno.design.md"), "alterado").unwrap();
    assert!(revert_snapshot(&path, id, true).is_err());
    assert!(list_snapshots(&path).is_err());
    assert_eq!(fs::read(&twin).unwrap(), b"");
    assert_eq!(fs::read(&path).unwrap(), sprite());
    fs::write(folder.join("uno.design.md"), "").unwrap();
    let file = folder.join("manifest.json");
    let text = fs::read_to_string(&file).unwrap();
    fs::write(file, text.replace("uno.design.md", "../fuera.design.md")).unwrap();
    assert!(revert_snapshot(&path, id, true).is_err());
}

#[test]
fn paths_and_broken_links() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.aseprite");
    let twin = path.with_extension("design.md");
    let edit = change(json!({"decision":"Una nota"}));
    for name in [
        "../x.design.md",
        "master-x.aseprite",
        ".aseprite-backups/x.design.md",
        "x.png",
        "master-.design.md",
    ] {
        assert!(
            update_design(&dir.path().join(name), &edit).is_err(),
            "{name}"
        );
    }
    for link in [
        "../master-x.design.md",
        "master-x/otro.design.md",
        "a.design.md",
        "master-falta.design.md",
    ] {
        assert!(
            update_design(&path, &change(json!({"master":link}))).is_err(),
            "{link}"
        );
        assert!(!twin.exists());
    }
    fs::write(&twin, "## Trabajo\n- master: master-falta.design.md").unwrap();
    assert_eq!(
        read_design(&path, &Fields::default()).unwrap()["warnings"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert!(update_design(&path, &edit).is_err());
    fs::write(&twin, [0xff]).unwrap();
    assert!(update_design(&path, &edit).is_err());
    assert_eq!(fs::read(&twin).unwrap(), [0xff]);
    fs::write(&path, sprite()).unwrap();
    fs::write(path.with_extension("ase"), sprite()).unwrap();
    assert!(list_snapshots(&path).is_err());
}

#[test]
fn backup_unavailable_and_read_only_original() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("ejemplo.design.md");
    let blocker = dir.path().join(".aseprite-backups");
    fs::write(&path, "manual").unwrap();
    fs::write(&blocker, "ocupado").unwrap();
    let edit = change(json!({"subject":"Objeto"}));
    assert!(update_design(&path, &edit).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "manual");
    fs::remove_file(blocker).unwrap();
    let old = fs::metadata(&path).unwrap().permissions();
    let mut readonly = old.clone();
    readonly.set_readonly(true);
    fs::set_permissions(&path, readonly).unwrap();
    let failed = update_design(&path, &edit);
    fs::set_permissions(&path, old).unwrap();
    assert!(failed.is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "manual");
    assert_eq!(list_snapshots(&path).unwrap()["snapshots"], json!([]));
}

#[test]
fn rejects_symlinks() {
    let dir = tempfile::tempdir().unwrap();
    let real = dir.path().join("real.design.md");
    let link = dir.path().join("alias.design.md");
    fs::write(&real, "manual").unwrap();
    #[cfg(unix)]
    let result = std::os::unix::fs::symlink(&real, &link);
    #[cfg(windows)]
    let result = std::os::windows::fs::symlink_file(&real, &link);
    if let Err(e) = result {
        #[cfg(windows)]
        if e.raw_os_error() == Some(1314) {
            eprintln!("Omitida creación de enlace por falta de privilegio");
            return;
        }
        panic!("{e}");
    }
    assert!(update_design(&link, &change(json!({"subject":"Objeto"}))).is_err());
    assert_eq!(fs::read_to_string(&real).unwrap(), "manual");
}

#[test]
fn draft_for_missing_short_extension() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("prueba.v1.ase");
    let twin = path.with_extension("design.md");
    update_design(&path, &change(json!({"style":{"nivel":0}}))).unwrap();
    assert_eq!(
        read_design(&twin, &Fields::default()).unwrap()["sprite"],
        "prueba.v1.ase"
    );
    assert!(!path.exists());
    let steps = list_snapshots(&twin).unwrap();
    let undone =
        revert_snapshot(&twin, steps["snapshots"][0]["id"].as_str().unwrap(), true).unwrap();
    assert!(!twin.exists());
    assert_eq!(
        list_snapshots(&twin).unwrap()["snapshots"][0]["id"],
        undone["snapshot_id"]
    );
    revert_snapshot(&twin, undone["snapshot_id"].as_str().unwrap(), false).unwrap();
    assert!(twin.exists());
}

#[test]
fn copy_respects_master_and_destination_draft() {
    use aseprite_batch::copy_sprite;
    let root = tempfile::tempdir().unwrap();
    let dst = root.path().join("otro");
    fs::create_dir(&dst).unwrap();
    let source = root.path().join("a.ase");
    let dest = dst.join("b.aseprite");
    let master = "master-base.design.md";
    let text = "## Estilo\n- rasgo: a\n";
    let draft = "## Trabajo\n- master: master-base.design.md\n## Nota\n<!-- conservar -->";
    fs::write(&source, sprite()).unwrap();
    fs::write(root.path().join(master), text).unwrap();
    fs::write(source.with_extension("design.md"), draft).unwrap();
    assert!(copy_sprite(&source, &dest, false).is_err());
    fs::write(dst.join(master), "## Estilo\n- rasgo: b").unwrap();
    assert!(copy_sprite(&source, &dest, false).is_err());
    fs::write(dst.join(master), text).unwrap();
    let twin = dest.with_extension("design.md");
    fs::write(&twin, "## Trabajo\n- master: master-otro.design.md").unwrap();
    assert!(copy_sprite(&source, &dest, true).is_err());
    assert!(!dest.exists());
    fs::write(&twin, draft).unwrap();
    let saved = copy_sprite(&source, &dest, false).unwrap();
    let doc = fs::read_to_string(&twin).unwrap();
    assert!(doc.contains("<!-- conservar -->") && doc.contains("archivo: b.aseprite"));
    assert_eq!(fs::read(dst.join(master)).unwrap(), text.as_bytes());
    revert_snapshot(&dest, saved["snapshot_id"].as_str().unwrap(), true).unwrap();
    assert_eq!(fs::read_to_string(twin).unwrap(), draft);
    assert!(!dest.exists());
}
