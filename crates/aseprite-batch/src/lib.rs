//! Coordinación de diseños y versiones persistentes.

mod animation;
mod derivatives;
mod diff;
mod engine;
mod import;
mod journal;
mod maps;
mod paths;
mod pixel_font;
mod runner;
mod scope;
pub use derivatives::publish_derivatives;
pub use engine::{copy_sprite, edit, managed};

use aseprite_design::{Changes, Document, Fields, resolve};
use aseprite_format::SpriteFile;
use journal::{Files, Snapshot, capture, commit, history, recover};
use paths::{MAX_TEXT, Work, lock, read};
use serde_json::{Value, json};
use std::path::Path;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

fn limit() -> usize {
    let n = std::env::var("ASEPRITE_SNAPSHOT_LIMIT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(30);
    if n == 0 {
        eprintln!("ASEPRITE_SNAPSHOT_LIMIT=0 conservará al menos el último respaldo");
    }
    n.max(1)
}

fn sprite(work: &Work, files: &Files) -> Result<Option<SpriteFile>> {
    Ok(work
        .sprite
        .as_ref()
        .and_then(|name| files[name].as_deref())
        .map(SpriteFile::from_bytes)
        .transpose()?)
}

fn document<'a>(work: &Work, files: &'a Files) -> Result<Document<'a>> {
    let text = std::str::from_utf8(files[&work.design].as_deref().unwrap_or_default())
        .map_err(|_| "El documento no es UTF-8 válido")?;
    let doc = Document::parse(text, work.sprite.is_none())?;
    if doc.filename.is_some() && doc.filename != work.sprite {
        return Err("El gemelo nombra un archivo distinto".into());
    }
    Ok(doc)
}

fn master_text(work: &Work, name: &str) -> Result<Option<String>> {
    let master = work.master(name)?;
    if history(&master, false)?
        .last()
        .is_some_and(Snapshot::pending)
    {
        return Err(
            format!("El maestro '{name}' tiene una operación pendiente de recuperación").into(),
        );
    }
    read(&master.dir.join(name), MAX_TEXT)?
        .map(|bytes| String::from_utf8(bytes).map_err(|_| "El maestro no es UTF-8 válido".into()))
        .transpose()
}

/// Una inspección no debe presentar un resultado parcial como confirmado.
pub fn check_pending(path: &Path) -> Result<()> {
    let path = path.canonicalize()?;
    if let (Some(dir), Some(stem)) = (path.parent(), path.file_stem())
        && dir.join(paths::BACKUPS).join(stem).try_exists()?
        && history(&Work::new(&path)?, false)?
            .last()
            .is_some_and(Snapshot::pending)
    {
        return Err(
            "Operación pendiente de recuperación. Consulta list_snapshots antes de continuar"
                .into(),
        );
    }
    Ok(())
}

pub fn read_sprite_for_export(path: &Path) -> Result<(SpriteFile, Option<String>)> {
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("ase") || ext.eq_ignore_ascii_case("aseprite"))
    {
        return Err("Indica un archivo .ase o .aseprite".into());
    }
    let work = Work::new(path)?;
    let name = work.sprite.as_ref().ok_or("Indica un archivo de sprite")?;
    let source = work.dir.join(name);
    check_pending(&source)?;
    let design = read(&work.dir.join(&work.design), MAX_TEXT)?;
    let files = capture(&work, &work.dir)?;
    check_pending(&source)?;
    if files[&work.design] != design {
        return Err("El gemelo cambió al leer el sprite de exportación".into());
    }
    let doc = document(&work, &files)?;
    let sprite = sprite(&work, &files)?.ok_or("Falta el sprite de origen")?;
    Ok((sprite, doc.structure.and_then(|structure| structure.guide)))
}

pub fn read_design(path: &Path, request: &Fields) -> Result<Value> {
    let work = Work::new(path)?;
    let steps = history(&work, false)?;
    let files = capture(&work, &work.dir)?;
    let mut warnings = Vec::new();
    if steps.last().is_some_and(Snapshot::pending) {
        warnings.push("Hay una operación pendiente de recuperación".into());
    }
    let changed = steps
        .iter()
        .rev()
        .find(|s| s.committed())
        .is_some_and(|s| s.changed(&files));
    if changed {
        warnings.push("Los archivos difieren de la última versión confirmada".into());
    }
    let doc = document(&work, &files)?;
    let sprite = sprite(&work, &files)?;
    if let Some(structure) = &doc.structure
        && let Err(e) = structure.validate(sprite.as_ref())
    {
        warnings.push(e);
    }
    let master = if let Some(name) = &doc.master {
        let text = master_text(&work, name)?;
        if text.is_none() {
            warnings.push(format!("No se encontró el maestro '{name}'"));
        }
        text
    } else {
        None
    };
    let parent = master
        .as_deref()
        .map(|s| Document::parse(s, true))
        .transpose()?;
    let is_master = work.sprite.is_none();
    let effective = if is_master {
        resolve(request, None, Some(&doc.fields))?
    } else {
        resolve(
            request,
            Some(&doc.fields),
            parent.as_ref().map(|m| &m.fields),
        )?
    };
    Ok(json!({
        "design":work.design,"exists":files[&work.design].is_some(),"is_master":is_master,
        "sprite":work.sprite,"sprite_exists":sprite.is_some(),
        "observed":sprite.as_ref().map(|s|s.info_report(false,"",None)).transpose()?,
        "markdown":files[&work.design].as_deref().map(std::str::from_utf8).transpose()?,
        "fields":doc.fields,"structure":doc.structure,"master":doc.master,"master_markdown":master,
        "effective":effective,"warnings":warnings,"external_changes":changed,
    }))
}

pub fn update_design(path: &Path, changes: &Changes) -> Result<Value> {
    let work = Work::new(path)?;
    let _locks = lock(&[&work])?;
    let previous = recover(&work)?;
    let before = capture(&work, &work.dir)?;
    let doc = document(&work, &before)?;
    let sprite = sprite(&work, &before)?;
    let mut keys = Vec::new();
    let fields = &changes.fields;
    for (k, present) in [
        ("master", changes.master.is_some()),
        ("subject", fields.subject.is_some()),
        ("proportions", fields.proportions.is_some()),
        ("animation", fields.animation.is_some()),
        ("structure", changes.structure.is_some()),
        ("decision", changes.decision.is_some()),
        ("reference", changes.reference.is_some()),
        ("pending", changes.pending.is_some()),
    ] {
        if present {
            keys.push(k.to_string());
        }
    }
    keys.extend(fields.style.keys().map(|k| format!("style.{k}")));
    keys.extend(fields.palette.keys().map(|k| format!("palette.{k}")));
    if keys.is_empty() {
        return Err("Indica al menos un cambio explícito".into());
    }
    let step = Snapshot::new(&work, &previous, "update_design")?;
    let log = format!("{} — update_design · respaldo {}", step.created_at, step.id);
    let text = doc.update(changes, work.sprite.as_deref(), sprite.as_ref(), &log)?;
    if text.len() as u64 > MAX_TEXT {
        return Err("El diseño supera 8 MiB".into());
    }
    let mut after = before.clone();
    after.insert(work.design.clone(), Some(text.into_bytes()));
    let next = document(&work, &after)?;
    if let Some(s) = &next.structure {
        s.validate(sprite.as_ref())?;
    }
    if let Some(name) = &next.master {
        let parent = master_text(&work, name)?
            .ok_or_else(|| format!("No se encontró el maestro '{name}'"))?;
        Document::parse(&parent, true)?;
    }
    let saved = commit(&work, step, &before, &after, &previous, limit())?;
    Ok(json!({"action":"update_design","files":[work.design],"fields":keys,"snapshot_id":saved.id}))
}

pub fn list_snapshots(path: &Path) -> Result<Value> {
    let work = Work::for_history(path)?;
    let steps = history(&work, true)?;
    let mut changed = false;
    if let Some(last) = steps.iter().rfind(|s| s.committed()) {
        let members = work.with_outputs(last.outputs().cloned())?;
        changed = last.changed(&capture(&members, &work.dir)?);
    }
    Ok(
        json!({"snapshots":steps.iter().rev().filter(|s|s.committed()).collect::<Vec<_>>(),
        "pending":steps.iter().find(|s|s.pending()).map(|s|&s.id),"external_changes":changed}),
    )
}

pub fn revert_snapshot(path: &Path, id: &str, allow_remove: bool) -> Result<Value> {
    let work = Work::for_history(path)?;
    uuid::Uuid::parse_str(id).map_err(|_| "Identificador de respaldo inválido")?;
    let _locks = lock(&[&work])?;
    let step = journal::revert(&work, id, allow_remove, limit())?;
    Ok(
        json!({"action":"revert_snapshot","restored_id":id,"snapshot_id":step.id,"files":step.outputs().collect::<Vec<_>>()}),
    )
}

pub fn compare_snapshot(path: &Path, id: &str) -> Result<Value> {
    let work = Work::new(path)?;
    let name = work.sprite.as_ref().ok_or("Indica un sprite o su gemelo")?;
    uuid::Uuid::parse_str(id).map_err(|_| "Identificador de respaldo inválido")?;
    let history_head = || -> Result<_> {
        let steps = history(&work, false)?;
        if steps.last().is_some_and(Snapshot::pending) {
            return Err("Hay una operación pendiente de recuperación".into());
        }
        Ok(steps)
    };
    let steps = history_head()?;
    let snapshot = steps
        .iter()
        .find(|step| step.id == id && step.committed())
        .ok_or("No existe ese respaldo confirmado para el trabajo")?;
    let before = snapshot.prior(&work)?;
    let current = capture(&work, &work.dir)?;
    if history_head()?.last().map(|s| &s.id) != steps.last().map(|s| &s.id)
        || capture(&work, &work.dir)? != current
    {
        return Err("El trabajo cambió durante la comparación".into());
    }
    let old = sprite(&work, &before)?;
    let new = sprite(&work, &current)?;
    let mut frames = Vec::new();
    let sprite_changed = before[name] != current[name];
    let frame_count = old
        .as_ref()
        .map_or(0, |s| s.frames.len())
        .max(new.as_ref().map_or(0, |s| s.frames.len()));
    for frame in (1..=frame_count).filter(|_| sprite_changed) {
        let duration = |s: Option<&SpriteFile>| {
            s.and_then(|s| s.frames.get(frame - 1))
                .map(|f| f.duration_ms)
        };
        let durations = [duration(old.as_ref()), duration(new.as_ref())];
        let a = diff::frame_canvas(old.as_ref(), new.as_ref(), frame)?;
        let b = diff::frame_canvas(new.as_ref(), old.as_ref(), frame)?;
        let (pixels, bounds) = diff::diff_canvases(&a, &b)?;
        if pixels > 0 || durations[0] != durations[1] {
            frames.push(json!({
                "frame":frame, "changed_pixels":pixels, "changed_bounds":bounds,
                "snapshot_duration_ms":durations[0], "current_duration_ms":durations[1],
            }));
        }
    }
    let measured = |sprite: Option<&SpriteFile>| -> Result<Value> {
        let Some(s) = sprite else {
            return Ok(Value::Null);
        };
        let mut report = json!(s.info_report(false, "", None)?);
        report["palette"] = json!(s.palette);
        report["grid"] = json!(s.grid);
        Ok(report)
    };
    let design_fields = |files: &Files| -> Result<Value> {
        let doc = document(&work, files)?;
        let mut fields = json!(doc.fields);
        fields["structure"] = json!(doc.structure);
        fields["master"] = json!(doc.master);
        Ok(fields)
    };
    Ok(json!({
        "snapshot_id":id,
        "snapshot_sprite_exists":old.is_some(), "current_sprite_exists":new.is_some(),
        "frames":frames, "sprite_changed":sprite_changed,
        "sprite_metadata": changed_fields(&measured(old.as_ref())?, &measured(new.as_ref())?),
        "design_changed": before[&work.design] != current[&work.design],
        "design_fields": changed_fields(&design_fields(&before)?, &design_fields(&current)?),
    }))
}

fn changed_fields(before: &Value, current: &Value) -> Value {
    let mut changes = serde_json::Map::new();
    let keys: std::collections::BTreeSet<_> = [before, current]
        .into_iter()
        .filter_map(Value::as_object)
        .flat_map(|object| object.keys())
        .collect();
    for key in keys {
        if before[key] != current[key] {
            changes.insert(
                key.clone(),
                json!({"snapshot":before[key], "current":current[key]}),
            );
        }
    }
    Value::Object(changes)
}
