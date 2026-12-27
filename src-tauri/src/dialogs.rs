//! The native "Open" and "Save as" dialogs. They run on a thread of their own (rfd starts it),
//! so the window behind them keeps drawing.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use rfd::AsyncFileDialog;
use serde::Deserialize;
use tauri::WebviewWindow;

use crate::error::{Code, FileError};
use crate::files::clean_name;

/// One line in the list of file kinds: a text for the user and endings without a dot.
#[derive(Debug, Clone, Deserialize)]
pub struct Filter {
    label: String,
    extensions: Vec<String>,
}

pub async fn open(
    window: &WebviewWindow,
    title: &str,
    filters: &[Filter],
) -> Result<Option<PathBuf>, FileError> {
    let _guard = OnlyDialog::new()?;
    let file = dialog(window, title, filters).pick_file().await;
    Ok(file.map(|file| file.path().to_owned()))
}

/// `None` when the user cancelled. Otherwise the user has agreed to replace a file that exists.
pub async fn save(
    window: &WebviewWindow,
    title: &str,
    filters: &[Filter],
    suggested_name: &str,
    mut folder: Option<PathBuf>,
) -> Result<Option<PathBuf>, FileError> {
    let _guard = OnlyDialog::new()?;
    let mut name = with_extension(Path::new(&clean_name(suggested_name)), filters);
    loop {
        let mut dialog = dialog(window, title, filters).set_file_name(name.to_string_lossy());
        if let Some(folder) = &folder {
            dialog = dialog.set_directory(folder);
        }
        let Some(chosen) = dialog.save_file().await else {
            return Ok(None);
        };
        let chosen = chosen.path();
        let path = with_extension(chosen, filters);
        if path == chosen || !path.exists() {
            return Ok(Some(path));
        }
        // The user agreed to "model.txt", not to replacing the "model.txt.polyfinch" that we
        // would write. Ask again with the real name; now the dialog itself warns.
        folder = path.parent().map(Path::to_owned);
        name = path.file_name().map(PathBuf::from).unwrap_or_default();
    }
}

/// `title`: only Windows has one of its own, and that is in the language of the system.
fn dialog(window: &WebviewWindow, title: &str, filters: &[Filter]) -> AsyncFileDialog {
    let mut dialog = AsyncFileDialog::new().set_parent(window).set_title(title);
    for filter in filters {
        dialog = dialog.add_filter(&filter.label, &filter.extensions);
    }
    dialog
}

/// Adds the first ending unless the name already has one of them. The file kind decides which
/// file gets a backup and can be opened again, so it must not depend on what the user types.
fn with_extension(path: &Path, filters: &[Filter]) -> PathBuf {
    let mut known = filters.iter().flat_map(|filter| &filter.extensions);
    let has_known = path.extension().is_some_and(|extension| {
        known
            .clone()
            .any(|known| extension.eq_ignore_ascii_case(known))
    });
    match known.next() {
        Some(first) if !has_known => {
            let mut path = path.to_owned().into_os_string();
            path.push(".");
            path.push(first);
            path.into()
        }
        _ => path.to_owned(),
    }
}

/// A second dialog would open behind or beside the first one.
struct OnlyDialog;

static IS_OPEN: AtomicBool = AtomicBool::new(false);

impl OnlyDialog {
    fn new() -> Result<Self, FileError> {
        if IS_OPEN.swap(true, Ordering::AcqRel) {
            return Err(FileError::new(Code::DialogOpen, "a dialog is already open"));
        }
        Ok(Self)
    }
}

impl Drop for OnlyDialog {
    fn drop(&mut self) {
        IS_OPEN.store(false, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filter(extensions: &[&str]) -> Filter {
        Filter {
            label: "Model".into(),
            extensions: extensions.iter().map(|&text| text.into()).collect(),
        }
    }

    #[test]
    fn the_chosen_name_always_gets_a_known_ending() {
        let filters = [filter(&["glb", "gltf"]), filter(&["stl"])];
        for (typed, expected) in [
            ("chair", "chair.glb"),
            ("chair.stl", "chair.stl"),
            ("chair.GLTF", "chair.GLTF"),
            ("chair.v2", "chair.v2.glb"),
            ("chair.txt", "chair.txt.glb"),
        ] {
            assert_eq!(
                with_extension(Path::new(typed), &filters),
                Path::new(expected)
            );
        }
        assert_eq!(with_extension(Path::new("chair"), &[]), Path::new("chair"));
    }

    #[test]
    fn a_second_dialog_is_refused_while_one_is_open() {
        let first = OnlyDialog::new().unwrap();
        assert_eq!(OnlyDialog::new().err().unwrap().code, Code::DialogOpen);
        drop(first);
        assert!(OnlyDialog::new().is_ok());
    }
}
