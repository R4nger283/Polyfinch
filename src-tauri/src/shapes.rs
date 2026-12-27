//! What the user keeps to use it again in other projects ("My Shapes"): one `.polyfinch` file for
//! each shape, in a folder of the app. The file is called what the user has called the shape, so
//! files that somebody puts there by hand count too.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::disk::{self, PROJECT_EXTENSION};
use crate::error::{Code, FileError};
use crate::files;

/// In letters. With the folder around it a path must stay below the 260 of older programs.
const LONGEST_NAME: usize = 80;

/// These are devices in Windows, whatever the ending.
const DEVICES: [&str; 4] = ["CON", "PRN", "AUX", "NUL"];

/// In no particular order; how to sort them depends on the language.
pub fn list(dir: &Path) -> Result<Vec<PathBuf>, FileError> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        // Nothing was kept yet.
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(FileError::reading(dir, &error)),
    };
    let paths = entries.filter_map(|entry| Some(entry.ok()?.path()));
    Ok(paths
        .filter(|path| disk::is_project(path) && path.is_file())
        .collect())
}

/// Never replaces a shape: a second one of the same name gets a number.
pub fn add(dir: &Path, name: &str, bytes: &[u8]) -> Result<PathBuf, FileError> {
    fs::create_dir_all(dir).map_err(|error| FileError::writing(dir, &error))?;
    let path = free_path(dir, name, None)?;
    disk::replace(&path, bytes).map_err(|error| FileError::writing(&path, &error))?;
    Ok(path)
}

pub fn rename(dir: &Path, shape: &Path, name: &str) -> Result<PathBuf, FileError> {
    check_place(dir, shape)?;
    let path = free_path(dir, name, Some(shape))?;
    if path != shape {
        fs::rename(shape, &path).map_err(|error| FileError::writing(&path, &error))?;
    }
    Ok(path)
}

/// One that is gone already is no error: that is what was wanted.
pub fn remove(dir: &Path, shape: &Path) -> Result<(), FileError> {
    check_place(dir, shape)?;
    match fs::remove_file(shape) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(FileError::writing(shape, &error)),
        _ => Ok(()),
    }
}

/// The page holds tickets for other files of the user too, and those are never renamed or deleted.
fn check_place(dir: &Path, shape: &Path) -> Result<(), FileError> {
    if shape.parent() == Some(dir) && disk::is_project(shape) {
        return Ok(());
    }
    Err(FileError::new(Code::NotAllowed, "not one of the shapes"))
}

/// `own`: what is to be called so, and is not in its own way.
fn free_path(dir: &Path, name: &str, own: Option<&Path>) -> Result<PathBuf, FileError> {
    let name = file_name(name);
    let is_own = |path: &Path| {
        let lower = |path: &Path| path.to_string_lossy().to_lowercase();
        own.is_some_and(|own| lower(own) == lower(path))
    };
    (1..10_000)
        .map(|number| match number {
            1 => dir.join(format!("{name}.{PROJECT_EXTENSION}")),
            _ => dir.join(format!("{name} {number}.{PROJECT_EXTENSION}")),
        })
        .find(|path| is_own(path) || !path.exists())
        .ok_or_else(|| FileError::new(Code::Failed, "too many shapes of the same name"))
}

/// What a file can be called and still looks like `name`.
fn file_name(name: &str) -> String {
    let short: String = name.trim().chars().take(LONGEST_NAME).collect();
    let name = files::clean_name(&short);
    let start = name.split('.').next().unwrap_or(&name).to_uppercase();
    let is_port = |kind: &str| {
        let number = start.strip_prefix(kind);
        number.is_some_and(|number| number.len() == 1 && number.as_bytes()[0].is_ascii_digit())
    };
    if name.is_empty() || DEVICES.contains(&start.trim_end()) || is_port("COM") || is_port("LPT") {
        return format!("{name}_");
    }
    name
}

#[cfg(test)]
mod tests {
    use super::*;
    use polyfinch_files::testing::TempDir;

    fn names(dir: &TempDir) -> Vec<String> {
        let mut names: Vec<_> = list(&dir.0)
            .unwrap()
            .iter()
            .map(|path| path.file_stem().unwrap().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn nothing_was_kept_yet() {
        let dir = TempDir::new("shapes-none");
        assert_eq!(list(&dir.0).unwrap(), Vec::<PathBuf>::new());
    }

    #[test]
    fn a_shape_is_kept_under_its_name_and_never_replaced() {
        let dir = TempDir::new("shapes-add");
        let first = add(&dir.0, "Çay bardağı", b"1").unwrap();
        let second = add(&dir.0, "Çay bardağı", b"2").unwrap();
        assert_eq!(fs::read(&first).unwrap(), b"1");
        assert_eq!(fs::read(second).unwrap(), b"2");
        assert_eq!(names(&dir), ["Çay bardağı", "Çay bardağı 2"]);
        // Neither other files nor folders are shapes.
        fs::write(dir.0.join("notes.txt"), "").unwrap();
        fs::create_dir(dir.0.join("folder.polyfinch")).unwrap();
        assert_eq!(names(&dir).len(), 2);
    }

    #[test]
    fn every_name_becomes_one_that_a_file_can_have() {
        for (typed, expected) in [
            ("  Masa ", "Masa"),
            ("1/2 inç: \"küçük\"", "1_2 inç_ _küçük_"),
            ("..\\..\\win", "_.._win"),
            ("Sandalye v1.", "Sandalye v1"),
            ("nul", "nul_"),
            ("Con.2", "Con.2_"),
            ("com1", "com1_"),
            ("Command", "Command"),
            ("COM12", "COM12"),
            ("...", "_"),
            ("", "_"),
        ] {
            assert_eq!(file_name(typed), expected, "{typed:?}");
        }
        assert_eq!(file_name(&"ş".repeat(300)).chars().count(), LONGEST_NAME);
        // With " 9999.polyfinch" it still has to fit into 255 bytes.
        assert!(file_name(&"🪑".repeat(80)).len() <= 200);
    }

    #[test]
    fn a_shape_gets_another_name() {
        let dir = TempDir::new("shapes-rename");
        let cup = add(&dir.0, "bardak", b"1").unwrap();
        add(&dir.0, "Masa", b"2").unwrap();
        // Only the size of a letter: it is not in its own way.
        let cup = rename(&dir.0, &cup, "Bardak").unwrap();
        assert_eq!(names(&dir), ["Bardak", "Masa"]);
        assert_eq!(rename(&dir.0, &cup, "Bardak").unwrap(), cup);
        // Linux knows two files where Windows sees one.
        let is_taken = dir.0.join("masa.polyfinch").exists();
        let cup = rename(&dir.0, &cup, "masa").unwrap();
        let expected = if is_taken { "masa 2" } else { "masa" };
        assert_eq!(names(&dir), ["Masa", expected]);
        assert_eq!(fs::read(cup).unwrap(), b"1");
        assert_eq!(fs::read(dir.0.join("Masa.polyfinch")).unwrap(), b"2");
    }

    #[test]
    fn only_shapes_are_renamed_and_removed() {
        let dir = TempDir::new("shapes-remove");
        let shapes = dir.0.join("shapes");
        let shape = add(&shapes, "Masa", b"1").unwrap();
        let project = dir.0.join("project.polyfinch");
        fs::write(&project, b"mine").unwrap();
        for path in [&project, &shapes.join("..").join("project.polyfinch")] {
            assert_eq!(remove(&shapes, path).unwrap_err().code, Code::NotAllowed);
            let refused = rename(&shapes, path, "x").unwrap_err();
            assert_eq!(refused.code, Code::NotAllowed);
        }
        assert_eq!(fs::read(&project).unwrap(), b"mine");
        remove(&shapes, &shape).unwrap();
        assert_eq!(list(&shapes).unwrap(), Vec::<PathBuf>::new());
        // Somebody was quicker.
        remove(&shapes, &shape).unwrap();
    }
}
