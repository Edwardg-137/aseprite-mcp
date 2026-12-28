//! Publicación de derivados con el mismo manifiesto que las ediciones.
use super::*;
use std::{collections::BTreeSet, path::PathBuf};

pub fn publish_derivatives(
    source: &Path,
    anchor: &Path,
    outputs: Vec<(PathBuf, Vec<u8>)>,
    overwrite: bool,
) -> Result<Value> {
    let source = Work::new(source)?;
    let work = Work::output(anchor)?;
    let check = |paths: &[PathBuf]| -> Result<()> {
        let files = capture(&source, &source.dir)?;
        let doc = document(&source, &files)?;
        let mut originals = source
            .names()
            .map(|n| source.dir.join(n))
            .collect::<Vec<_>>();
        if let Some(master) = doc.master {
            let master = source.master(&master)?;
            originals.push(master.dir.join(master.design));
        }
        for dest in paths {
            if paths::check_path(dest, false)? {
                for original in &originals {
                    if paths::check_path(original, false)?
                        && same_file::is_same_file(dest, original)?
                    {
                        return Err(format!(
                            "La salida coincide con un original: {}",
                            dest.display()
                        )
                        .into());
                    }
                }
            }
        }
        Ok(())
    };
    let mut paths = Vec::new();
    let mut names = BTreeSet::new();
    let mut after = Files::new();
    let mut total = 0usize;
    for (path, bytes) in outputs {
        let output = Work::output(&path)?;
        let (_, name) = Work::resolve(&path)?;
        if output.dir != work.dir || !names.insert(output.stem) {
            return Err("Las salidas deben ser distintas y estar en el mismo directorio".into());
        }
        total = total.saturating_add(bytes.len());
        if bytes.is_empty() || total > 256 * 1024 * 1024 {
            return Err("Salida vacía o superior al límite total de 256 MiB".into());
        }
        paths.push(work.dir.join(&name));
        after.insert(name, Some(bytes));
    }
    let work = work.with_outputs(after.keys().cloned())?;
    check(&paths)?;
    let _lock = lock(&[&work])?;
    journal::recover_outputs(&work.dir)?;
    check(&paths)?;
    let steps = history(&work, true)?;
    let before = capture(&work, &work.dir)?;
    if !overwrite && before.values().any(Option::is_some) {
        return Err("Un archivo de salida ya existe. Se requiere overwrite=true".into());
    }
    let step = Snapshot::new(&work, &steps, "publish_derivatives")?;
    let saved = commit(&work, step, &before, &after, &steps, limit())?;
    Ok(json!({"files": paths, "snapshot_id": saved.id, "history_filename": anchor}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use aseprite_format::{ColorMode, SpriteBuilder};
    use std::fs;

    #[test]
    fn protege_originales_y_restaura_el_conjunto() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("obra.aseprite");
        let first = dir.path().join("hoja.png");
        let second = dir.path().join("hoja.json");
        let sprite = SpriteBuilder::new(2, 2, ColorMode::Rgba).build();
        fs::write(&source, &sprite)?;
        fs::hard_link(&source, &first)?;
        let files = || vec![(first.clone(), vec![1]), (second.clone(), vec![2])];
        assert!(publish_derivatives(&source, &first, files(), true).is_err());
        fs::remove_file(&first)?;
        fs::write(&first, [3])?;
        assert!(publish_derivatives(&source, &first, files(), false).is_err());
        let result = publish_derivatives(&source, &first, files(), true)?;
        let id = result["snapshot_id"].as_str().unwrap();
        assert!(revert_snapshot(&first, id, false).is_err());
        fs::write(&first, "edición manual")?;
        assert!(revert_snapshot(&first, id, true).is_err());
        assert_eq!(fs::read_to_string(&first)?, "edición manual");
        fs::write(&first, [1])?;
        revert_snapshot(&first, id, true)?;
        assert_eq!(fs::read(first)?, [3]);
        assert!(!second.exists());
        assert_eq!(fs::read(&source)?, sprite);
        Ok(())
    }
}
