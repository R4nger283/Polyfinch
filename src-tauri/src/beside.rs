//! An OBJ model has its materials in a second file of the same folder and says only its name. The
//! user chose the model, not that file. So the page may reach files next to a model, but only of
//! this one kind, and what somebody else made is never replaced.

use std::ffi::OsStr;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::disk;
use crate::error::{Code, FileError};
use crate::files::read_up_to;

const MODEL: &str = "obj";
const MATERIALS: &str = "mtl";

/// Thousands of materials take less than one; a list of them is text.
const MAX_BYTES: u64 = 16 * 1024 * 1024;

/// How our own files begin (`crates/core/src/io/mtl.rs`).
const OUR_MARK: &[u8] = b"# Made with Polyfinch";

/// Our models name the other file in their second line.
const HEAD_BYTES: u64 = 4096;

/// `None` if there is no such file.
pub fn read(model: &Path, name: &str) -> Result<Option<Vec<u8>>, FileError> {
    let path = place(model, name)?;
    if !path.is_file() {
        return Ok(None);
    }
    read_up_to(&path, MAX_BYTES).map(Some)
}

/// What the file can be called: `name`, or the same with a number if that one is taken.
pub fn free_name(model: &Path, name: &str) -> Result<String, FileError> {
    let wanted = place(model, name)?;
    let stem = wanted.file_stem().unwrap_or_default().to_string_lossy();
    let others = (2..1000).map(|number| format!("{stem}_{number}.{MATERIALS}"));
    std::iter::once(name.to_owned())
        .chain(others)
        .find(|name| is_free(model, name))
        .ok_or_else(|| refused(name))
}

pub fn save(model: &Path, name: &str, bytes: &[u8]) -> Result<(), FileError> {
    let path = place(model, name)?;
    if !is_free(model, name) {
        return Err(refused(name));
    }
    disk::save(&path, bytes)
}

fn place(model: &Path, name: &str) -> Result<PathBuf, FileError> {
    let is_plain = !name.contains(['/', '\\', ':'])
        && !name.contains(char::is_control)
        && Path::new(name).file_name() == Some(OsStr::new(name));
    let path = model.with_file_name(name);
    if is_plain && has_ending(model, MODEL) && has_ending(&path, MATERIALS) {
        Ok(path)
    } else {
        Err(refused(name))
    }
}

fn refused(name: &str) -> FileError {
    FileError::new(Code::NotAllowed, format!("{name:?} next to a model"))
}

fn has_ending(path: &Path, ending: &str) -> bool {
    path.extension()
        .is_some_and(|own| own.eq_ignore_ascii_case(ending))
}

/// Whether nothing is there, or only what an earlier save of this model has left.
fn is_free(model: &Path, name: &str) -> bool {
    let path = model.with_file_name(name);
    match path.try_exists() {
        Ok(false) => true,
        Ok(true) => {
            head(&path).starts_with(OUR_MARK)
                && (path.file_stem() == model.file_stem() || mentions(model, name))
        }
        Err(_) => false,
    }
}

/// "my chair.obj" and "my_chair.obj" want the same name for their materials, because that must
/// not have spaces. So the model itself is asked.
fn mentions(model: &Path, name: &str) -> bool {
    let head = head(model);
    head.starts_with(OUR_MARK)
        && String::from_utf8_lossy(&head)
            .lines()
            .any(|line| line.strip_prefix("mtllib ") == Some(name))
}

/// Empty if it cannot be read, which then counts as somebody else's.
fn head(path: &Path) -> Vec<u8> {
    let mut bytes = vec![];
    let file = File::open(path).map(|file| file.take(HEAD_BYTES));
    match file.and_then(|mut file| file.read_to_end(&mut bytes)) {
        Ok(_) => bytes,
        Err(_) => vec![],
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use polyfinch_files::testing::TempDir;

    const OURS: &str = "# Made with Polyfinch\nnewmtl Red\n";

    #[test]
    fn only_materials_next_to_a_model_can_be_read() {
        let dir = TempDir::created("beside-read");
        let model = dir.0.join("chair.obj");
        fs::write(&model, "mtllib chair.mtl").unwrap();
        fs::write(dir.0.join("chair.MTL"), "newmtl a").unwrap();
        fs::write(dir.0.join("secret.txt"), "secret").unwrap();
        let inner = dir.0.join("inner");
        fs::create_dir(&inner).unwrap();
        fs::write(inner.join("a.mtl"), "newmtl b").unwrap();

        assert_eq!(read(&model, "chair.MTL").unwrap().unwrap(), b"newmtl a");
        assert_eq!(read(&model, "gone.mtl").unwrap(), None);
        let outside = inner.join("a.mtl");
        for name in [
            "secret.txt",
            "chair.obj",
            "",
            ".",
            "..",
            ".mtl",
            "inner/a.mtl",
            r"inner\a.mtl",
            "../beside-read/chair.mtl",
            "secret.txt:a.mtl",
            &*outside.to_string_lossy(),
        ] {
            assert_eq!(read(&model, name).unwrap_err().code, Code::NotAllowed);
            assert_eq!(save(&model, name, b"x").unwrap_err().code, Code::NotAllowed);
        }
        // Nothing lies next to other files.
        for other in ["model.stl", "a.polyfinch", "obj"] {
            let result = read(&dir.0.join(other), "chair.MTL");
            assert_eq!(result.unwrap_err().code, Code::NotAllowed);
        }
    }

    #[test]
    fn the_file_of_somebody_else_stays() {
        let dir = TempDir::created("beside-save");
        let model = dir.0.join("chair.obj");
        let of = |name: &str| dir.0.join(name);
        assert_eq!(free_name(&model, "chair.mtl").unwrap(), "chair.mtl");
        save(&model, "chair.mtl", OURS.as_bytes()).unwrap();
        // Saved again: it belongs to this model.
        assert_eq!(free_name(&model, "chair.mtl").unwrap(), "chair.mtl");
        save(&model, "chair.mtl", OURS.as_bytes()).unwrap();

        fs::write(of("chair.mtl"), "# Blender\n").unwrap();
        assert_eq!(free_name(&model, "chair.mtl").unwrap(), "chair_2.mtl");
        let refusal = save(&model, "chair.mtl", OURS.as_bytes()).unwrap_err();
        assert_eq!(refusal.code, Code::NotAllowed);
        assert_eq!(fs::read(of("chair.mtl")).unwrap(), b"# Blender\n");
        fs::create_dir(of("chair_2.mtl")).unwrap();
        assert_eq!(free_name(&model, "chair.mtl").unwrap(), "chair_3.mtl");
    }

    #[test]
    fn two_models_whose_materials_want_one_name_get_two() {
        let dir = TempDir::created("beside-twins");
        fs::write(dir.0.join("my_chair.mtl"), OURS).unwrap();
        let other = dir.0.join("my chair.obj");
        assert_eq!(free_name(&other, "my_chair.mtl").unwrap(), "my_chair_2.mtl");
        // Unless it is its own from the last time.
        fs::write(&other, "# Made with Polyfinch\nmtllib my_chair.mtl\no a\n").unwrap();
        assert_eq!(free_name(&other, "my_chair.mtl").unwrap(), "my_chair.mtl");
    }
}
