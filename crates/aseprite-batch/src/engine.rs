use super::*;
use crate::{
    diff::diff_sprites,
    journal::{cancel, finish, prepare},
};

fn target(path: &Path) -> Result<Work> {
    if !path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("ase") || e.eq_ignore_ascii_case("aseprite"))
    {
        return Err("Indica un destino .ase o .aseprite".into());
    }
    Work::new(path)
}

fn design(work: &Work, doc: &Document) -> Result<Option<String>> {
    let text = doc
        .master
        .as_deref()
        .map(|name| -> Result<String> {
            master_text(work, name)?.ok_or_else(|| format!("Falta el maestro '{name}'").into())
        })
        .transpose()?;
    let parent = text
        .as_deref()
        .map(|s| Document::parse(s, true))
        .transpose()?;
    resolve(
        &Fields::default(),
        Some(&doc.fields),
        parent.as_ref().map(|p| &p.fields),
    )?;
    Ok(text)
}

pub fn copy_sprite(source: &Path, destination: &Path, overwrite: bool) -> Result<Value> {
    let src = target(source)?;
    let dst = target(destination)?;
    let _locks = lock(&[&src, &dst])?;
    let src = target(source)?;
    let dst = target(destination)?;
    if src.dir == dst.dir && src.stem == dst.stem {
        return Err("Origen y destino coinciden".into());
    }
    recover(&src)?;
    let from = capture(&src, &src.dir)?;
    let original = document(&src, &from)?;
    let master = design(&src, &original)?;
    if master != design(&dst, &original)? {
        return Err("El maestro de destino difiere del original".into());
    }
    let name = src.sprite.as_ref().unwrap();
    let data = from[name]
        .as_ref()
        .ok_or("No existe el archivo de origen")?;
    change(
        &dst,
        "copy_sprite",
        Some(overwrite),
        Some(&original),
        name,
        None,
        |_, _, _| {
            if capture(&src, &src.dir)? != from || design(&src, &original)? != master {
                return Err("El origen cambió durante la copia".into());
            }
            Ok((data.clone(), String::new()))
        },
    )
}

pub fn edit(
    path: &Path,
    tool: &str,
    overwrite: Option<bool>,
    scope: &str,
    script: &str,
) -> Result<Value> {
    let work = target(path)?;
    let _locks = lock(&[&work])?;
    let work = target(path)?;
    change(&work, tool, overwrite, None, scope, None, |input, _, _| {
        runner::execute(&work.dir, input, script)
    })
}

fn change(
    work: &Work,
    tool: &str,
    overwrite: Option<bool>,
    source: Option<&Document>,
    scope: &str,
    params: Option<Value>,
    execute: impl FnOnce(Option<&[u8]>, &str, Option<&[u8]>) -> Result<(Vec<u8>, String)>,
) -> Result<Value> {
    let previous = recover(work)?;
    let before = capture(work, &work.dir)?;
    let name = work.sprite.as_ref().unwrap();
    let input = before[name].as_deref();
    match (overwrite, input) {
        (Some(false), Some(_)) => {
            return Err("El destino ya existe. Se requiere overwrite=true".into());
        }
        (None, None) => return Err("No existe el archivo".into()),
        _ => {}
    }
    let old = sprite(work, &before)?;
    let local = document(work, &before)?;
    let doc = if let Some(src) = source {
        if before[&work.design].as_ref().is_none_or(Vec::is_empty) {
            src
        } else {
            for (a, b) in [
                (
                    serde_json::to_value(&src.fields)?,
                    serde_json::to_value(&local.fields)?,
                ),
                (json!(src.structure), json!(local.structure)),
                (json!(src.master), json!(local.master)),
            ] {
                if a != b && a != json!(Fields::default()) && !a.is_null() {
                    return Err("Conflicto de diseño entre origen y destino".into());
                }
            }
            &local
        }
    } else {
        &local
    };
    let master = design(work, doc)?;
    let (scope, script, area) = if let Some(p) = params {
        plan(old.as_ref().ok_or("No existe el archivo")?, doc, tool, p)?
    } else {
        (scope.to_string(), String::new(), Verification::None)
    };
    let mut step = Snapshot::new(work, &previous, tool)?;
    prepare(work, &mut step, &before)?;
    let result = (|| -> Result<_> {
        let input = if overwrite.is_none() { input } else { None };
        let input = match (&area, input) {
            (Verification::Animation(animation), Some(data)) => {
                Some(animation.prepare_input(data)?)
            }
            (_, data) => data.map(std::borrow::Cow::Borrowed),
        };
        let asset = match &area {
            Verification::Import(import) => Some(import.asset.as_slice()),
            Verification::Animation(animation) => animation.asset(),
            _ => None,
        };
        let native = match (&area, input.as_deref()) {
            (Verification::Animation(animation), Some(data)) => animation.execute_native(data)?,
            _ => None,
        };
        let (bytes, stdout) = match native {
            Some(bytes) => (bytes, String::new()),
            None => execute(input.as_deref(), &script, asset)?,
        };
        let new = SpriteFile::from_bytes(&bytes)?;
        if new.layers.is_empty() || new.frames.is_empty() {
            return Err("El resultado no contiene capas o fotogramas".into());
        }
        if let Some(prior) = &old {
            match &area {
                Verification::None => {}
                Verification::Local(scope) => scope.verify(prior, &new)?,
                Verification::Animation(animation) => animation.verify(prior, &new)?,
                Verification::Maps(maps) => maps.verify(prior, &new)?,
                Verification::Import(import) => import.verify(prior, &new)?,
            }
        }
        let reference_frame = match &area {
            Verification::Animation(animation) => animation.reference_frame(),
            _ => None,
        };
        if let Some(structure) = &doc.structure {
            if reference_frame.is_none() {
                structure.validate(Some(&new))?;
            }
            if let Some(guide) = &structure.guide {
                new.find_layer(guide)?;
            }
        }
        let (pixels, bounds) = diff_sprites(old.as_ref(), Some(&new))?;
        let changed = old.as_ref().is_none_or(|s| {
            aseprite_design::sprite_state(s) != aseprite_design::sprite_state(&new)
                || s.layers != new.layers
                || s.slices != new.slices
                || s.tags != new.tags
                || s.palette != new.palette
                || s.grid != new.grid
                || s.tilesets != new.tilesets
        });
        let log = format!(
            "{} — {tool} · {} · respaldo {}",
            step.created_at, scope, step.id
        );
        let text = if let Some(frame) = reference_frame {
            doc.update_reference_frame(frame, name, &new, &log)?
        } else {
            doc.update(&Changes::default(), Some(name), Some(&new), &log)?
        };
        if text.len() as u64 > MAX_TEXT {
            return Err("El diseño supera 8 MiB".into());
        }
        let after = Files::from([
            (name.clone(), Some(bytes)),
            (work.design.clone(), Some(text.into_bytes())),
        ]);
        if design(work, &document(work, &after)?)? != master {
            return Err("El maestro cambió durante la operación".into());
        }
        Ok((
            after,
            json!({"action":tool,"files":[name,work.design],"snapshot_id":step.id,
            "changed_pixels":pixels,"changed_bounds":bounds,"structure_changed":changed,"stdout":stdout}),
        ))
    })();
    let (after, report) = match result {
        Ok(v) => v,
        Err(e) => {
            cancel(work, &mut step)?;
            return Err(e);
        }
    };
    finish(work, step, &before, &after, &previous, limit())?;
    Ok(report)
}

pub fn managed(path: &Path, tool: &str, p: Value) -> Result<Value> {
    let work = target(path)?;
    if tool == "transfer_cels" {
        let source = target(Path::new(
            p["source_filename"]
                .as_str()
                .ok_or("Falta el sprite de origen")?,
        ))?;
        if source.dir == work.dir && source.sprite == work.sprite {
            return Err("Origen y destino coinciden. Usa copy_frames para el mismo sprite".into());
        }
    }
    let _locks = lock(&[&work])?;
    let work = target(path)?;
    change(
        &work,
        tool,
        None,
        None,
        "",
        Some(p),
        |input, script, asset| runner::execute_with_asset(&work.dir, input, script, asset),
    )
}

enum Verification {
    None,
    Local(crate::scope::Scope),
    Animation(crate::animation::Animation),
    Maps(crate::maps::Maps),
    Import(crate::import::Import),
}

fn plan(
    s: &SpriteFile,
    doc: &Document,
    tool: &str,
    mut p: Value,
) -> Result<(String, String, Verification)> {
    let extra = if let Some(animation) = animation::plan(s, doc, tool, &mut p)? {
        Some((
            Verification::Animation(animation),
            include_str!("lua/animation.lua"),
        ))
    } else if let Some(maps) = maps::plan(s, doc, tool, &mut p)? {
        Some((Verification::Maps(maps), include_str!("lua/maps.lua")))
    } else if tool == "import_layer" {
        Some((
            Verification::Import(import::plan(s, &mut p)?),
            concat!(
                include_str!("lua/pixels.lua"),
                include_str!("lua/import.lua")
            ),
        ))
    } else {
        None
    };
    if tool == "set_palette"
        && (s.color_mode == aseprite_format::ColorMode::Indexed || !p["color_mode"].is_null())
        && s.layers
            .iter()
            .any(|l| !l.flags.editable || l.flags.reference || l.is_tilemap())
    {
        return Err("La conversión afectaría capas protegidas".into());
    }
    if extra.is_none()
        && p.get("frame").is_some()
        && !(tool == "quantize_palette" && p["action"] == "extract")
    {
        if p["frame"].is_null() {
            p["frame"] = json!(1);
        }
        if p["layer"].is_null() {
            let mut images = s
                .layers
                .iter()
                .filter(|l| l.kind == aseprite_format::LayerKind::Image && !l.flags.reference);
            let layer = images.next().ok_or("Falta una capa de imagen")?;
            if images.next().is_some() {
                return Err("Indica una capa de imagen inequívoca".into());
            }
            p["layer"] = json!(layer.full_path);
        }
    }
    for field in ["layer", "group", "parent_group", "target_layer"]
        .into_iter()
        .filter(|_| extra.is_none())
    {
        if let Some(name) = p[field]
            .as_str()
            .filter(|n| !n.is_empty() || field == "layer")
        {
            let i = s.find_layer(name)?;
            let mut next = Some(i);
            while let Some(idx) = next {
                let layer = &s.layers[idx];
                if !layer.flags.editable
                    || layer.flags.reference
                    || layer.flags.lock_movement && tool == "reorder_layer"
                {
                    return Err(
                        format!("Capa bloqueada o de referencia: {}", layer.full_path).into(),
                    );
                }
                next = layer.parent_index;
            }
            p[format!("{field}_index")] = json!(i + 1);
        }
    }
    let scope = [
        "layer",
        "layer_name",
        "group_name",
        "target_layer",
        "source_filename",
        "source_layer",
        "frame",
        "start_frame",
        "end_frame",
        "target_frame",
        "source_frame",
        "duration_ms",
        "name",
        "region",
    ]
    .iter()
    .filter(|k| !p[**k].is_null())
    .map(|k| format!("{k}={}", p[*k]))
    .collect::<Vec<_>>()
    .join(" ");
    if tool == "draw_text" {
        let text = p["text"].as_str().ok_or("Falta texto")?;
        let glyphs = text
            .chars()
            .map(crate::pixel_font::glyph)
            .collect::<Option<Vec<_>>>()
            .ok_or("Se requiere texto ASCII imprimible")?;
        p["glyphs"] = json!(glyphs);
    }
    if matches!(tool, "resize_canvas" | "crop_canvas")
        && (doc.structure.is_some()
            || !s.slices.is_empty()
            || s.layers.iter().any(|l| {
                !l.flags.editable || l.flags.lock_movement || l.flags.reference || l.is_tilemap()
            }))
    {
        return Err(
            "El cambio de lienzo afectaría a pivotes, referencias o capas protegidas".into(),
        );
    }

    // Aseprite puede regenerar una paleta RGB negra a partir de los píxeles al abrirla.
    if s.color_mode == aseprite_format::ColorMode::Rgba
        && s.palette.len() == 256
        && s.palette
            .iter()
            .all(|e| e.color == aseprite_format::Rgba::new(0, 0, 0, 255) && e.name.is_none())
    {
        p["restore_blank_palette"] = json!(true);
    }
    let common = include_str!("lua/common.lua");
    let (verification, body) = if let Some(extra) = extra {
        extra
    } else {
        let body = match tool {
            "add_group" | "add_layer" | "delete_layer" | "rename_layer" | "duplicate_layer"
            | "reorder_layer" | "set_layer_props" | "merge_layers" => {
                include_str!("lua/layers.lua")
            }
            "draw_pixels" | "draw_rows" | "draw_line" | "draw_path" | "draw_rect"
            | "draw_ellipse" | "draw_polygon" | "fill_area" | "draw_gradient" | "draw_iso_box"
            | "draw_text" => {
                concat!(include_str!("lua/pixels.lua"), include_str!("lua/draw.lua"))
            }
            "move_region" | "copy_region" | "erase_region" | "flip" | "rotate"
            | "resize_canvas" | "crop_canvas" => concat!(
                include_str!("lua/pixels.lua"),
                include_str!("lua/transform.lua")
            ),
            "set_palette" | "quantize_palette" | "replace_color" | "outline" | "dither"
            | "adjust_color" | "apply_convolution" => concat!(
                include_str!("lua/pixels.lua"),
                include_str!("lua/hsl.lua"),
                include_str!("lua/filters.lua")
            ),
            _ => return Err("Herramienta desconocida".into()),
        };
        let verification = crate::scope::Scope::from_params(s, tool, &p)?
            .map_or(Verification::None, Verification::Local);
        (verification, body)
    };
    let script = format!(
        "local op={}\nlocal p=json.decode({})\n{common}\n{body}",
        runner::quote(tool),
        runner::quote(&p.to_string())
    );
    Ok((scope, script, verification))
}

#[cfg(test)]
mod tests {
    use super::*;
    use aseprite_format::{ColorMode, LayerSpec, SpriteBuilder};
    use std::fs;
    fn sample() -> Vec<u8> {
        let mut b = SpriteBuilder::new(4, 4, ColorMode::Rgba);
        b.add_layer(LayerSpec::image("Arte"));
        b.add_frame(100);
        b.build()
    }
    #[test]
    fn backup_precedes_script_and_failures_preserve_originals() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("obra.ase");
        let w = target(&path)?;
        fs::write(&path, sample())?;
        let _guard = lock(&[&w])?;
        for failure in 0..3 {
            let result = change(&w, "prueba", None, None, "Arte", None, |input, _, _| {
                let h = history(&w, true)?;
                assert!(h.last().unwrap().pending());
                assert_eq!(input, Some(sample().as_slice()));
                match failure {
                    0 => Err("Tiempo agotado".into()),
                    1 => Ok((vec![0; 128], String::new())),
                    _ => {
                        fs::write(w.dir.join(&w.design), "Manual")?;
                        Ok((sample(), String::new()))
                    }
                }
            });
            assert!(result.is_err());
            assert!(history(&w, true)?.is_empty());
            assert_eq!(fs::read(&path)?, sample());
        }
        assert_eq!(fs::read_to_string(w.dir.join(&w.design))?, "Manual");
        Ok(())
    }

    #[test]
    fn reject_valid_sprite_outside_region() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("arte.ase");
        fs::write(&path, sample())?;
        let w = target(&path)?;
        let _guard = lock(&[&w])?;
        let args = json!({"frame":1,"layer":"Arte","region":"0,0,2,2"});
        let err = change(&w, "draw_pixels", None, None, "", Some(args), |_, _, _| {
            let mut b = SpriteBuilder::new(4, 4, ColorMode::Rgba);
            let l = b.add_layer(LayerSpec::image("Arte"));
            let f = b.add_frame(100);
            b.add_compressed_cel(f, l, 3, 3, 1, 1, 255, 0, &[255; 4]);
            Ok((b.build(), String::new()))
        })
        .unwrap_err();
        assert!(err.to_string().contains("fuera del área"), "{err}");
        assert_eq!(fs::read(path)?, sample());
        assert!(!w.dir.join(&w.design).exists());
        Ok(())
    }

    #[test]
    fn copy_exact_and_revert() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let a = dir.path().join("a.ase");
        let b = dir.path().join("b.aseprite");
        fs::write(&a, sample())?;
        fs::write(
            a.with_extension("design.md"),
            "## Trabajo\n- archivo: a.ase\n## Nota\nManual",
        )?;
        let report = copy_sprite(&a, &b, false)?;
        assert_eq!(fs::read(&a)?, fs::read(&b)?);
        let text = fs::read_to_string(b.with_extension("design.md"))?;
        assert!(text.contains("archivo: b.aseprite") && text.contains("Manual"));
        assert!(copy_sprite(&a, &b, false).is_err());
        revert_snapshot(&b, report["snapshot_id"].as_str().unwrap(), true)?;
        assert!(!b.exists());
        Ok(())
    }
}
