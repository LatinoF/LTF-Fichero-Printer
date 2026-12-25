//! The labels of the user, one file each in the app data folder. They are
//! saved by themselves, so there is nothing to lose.

use crate::label::Label;
use std::path::{Path, PathBuf};

fn folder() -> Result<PathBuf, String> {
    Ok(crate::settings::config_path()?.with_file_name("labels"))
}

/// All labels, the one changed last first. Files that cannot be read are left
/// alone.
pub fn load() -> Vec<Label> {
    folder().map(|folder| load_from(&folder)).unwrap_or_default()
}

fn load_from(folder: &Path) -> Vec<Label> {
    let Ok(files) = std::fs::read_dir(folder) else { return Vec::new() };
    let mut found: Vec<_> = files
        .flatten()
        .filter(|file| file.path().extension().is_some_and(|ending| ending == "json"))
        .filter_map(|file| {
            let changed = file.metadata().and_then(|data| data.modified()).ok()?;
            let mut label: Label = serde_json::from_slice(&std::fs::read(file.path()).ok()?).ok()?;
            // The name of the file decides, also after it was copied by hand.
            label.id = file.path().file_stem()?.to_str()?.to_owned();
            Some((changed, label))
        })
        .collect();
    found.sort_by_key(|(time, _)| std::cmp::Reverse(*time));
    found.into_iter().map(|(_, label)| label).collect()
}

pub fn save(label: &Label) -> Result<(), String> {
    save_to(&folder()?, label)
}

fn save_to(folder: &Path, label: &Label) -> Result<(), String> {
    std::fs::create_dir_all(folder).map_err(|_| "Cannot create the folder for labels")?;
    let data = serde_json::to_vec(label).map_err(|_| "Cannot save the label")?;
    atomicwrites::AtomicFile::new(folder.join(format!("{}.json", label.id)), atomicwrites::AllowOverwrite)
        .write(|file| std::io::Write::write_all(file, &data))
        .map_err(|_| "Cannot save the label".into())
}

pub fn delete(id: &str) -> Result<(), String> {
    let file = folder()?.join(format!("{id}.json"));
    match std::fs::remove_file(file) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err("Cannot delete the label".into()),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_come_back_and_broken_files_stay() {
        let folder = tempfile::tempdir().unwrap();
        assert!(load_from(folder.path()).is_empty());
        let label = Label { name: "Spices".into(), ..Label::new() };
        save_to(folder.path(), &label).unwrap();
        std::fs::write(folder.path().join("broken.json"), "{").unwrap();
        assert_eq!(load_from(folder.path()), [label]);
        assert!(folder.path().join("broken.json").exists());
    }
}
