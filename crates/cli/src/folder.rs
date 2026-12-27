//! The one folder in which files may be read and written. A program that drives this one only
//! ever gives a plain file name; anything that could lead out of the folder is refused.

use std::collections::BTreeSet;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use polyfinch_files::disk;
use polyfinch_files::error::FileError;

use crate::problem::Problem;

/// The core would refuse a larger one anyway; this keeps it from being read at all.
const MOST_BYTES: u64 = 512 << 20;

/// Names that Windows gives to devices, with any ending.
const DEVICES: [&str; 6] = ["CON", "PRN", "AUX", "NUL", "COM", "LPT"];

pub struct Folder {
    path: PathBuf,
    /// Written or opened by this program, see `same_file`. Only these are replaced without asking.
    own: BTreeSet<String>,
}

impl Folder {
    pub fn new(path: &Path) -> Result<Self, Problem> {
        let real = path.canonicalize();
        let real = real.map_err(|error| Problem::from(FileError::reading(path, &error)))?;
        if !real.is_dir() {
            let text = format!("{} is not a folder.", path.display());
            return Err(Problem::new("file.notAFolder", text));
        }
        Ok(Self {
            path: real,
            own: BTreeSet::new(),
        })
    }

    /// For people: without the `\\?\` that Windows puts in front of a real path.
    pub fn shown(&self) -> String {
        let text = self.path.display().to_string();
        text.strip_prefix(r"\\?\")
            .map_or(text.clone(), str::to_owned)
    }

    /// Names and sizes of the files with one of these endings.
    pub fn list(&self, extensions: &[&str]) -> Result<Vec<(String, u64)>, Problem> {
        let entries = fs::read_dir(&self.path);
        let entries = entries.map_err(|error| FileError::reading(&self.path, &error))?;
        let mut files = Vec::new();
        for entry in entries.flatten() {
            let (Ok(kind), Ok(name)) = (entry.file_type(), entry.file_name().into_string()) else {
                continue;
            };
            if kind.is_file() && extensions.contains(&extension(&name).as_str()) {
                files.push((name, entry.metadata().map_or(0, |about| about.len())));
            }
        }
        files.sort();
        Ok(files)
    }

    pub fn read(&mut self, name: &str) -> Result<Vec<u8>, Problem> {
        let path = self.place(name)?;
        let failed = |error| FileError::reading(&path, &error);
        if fs::metadata(&path).map_err(failed)?.len() > MOST_BYTES {
            let text = format!("{name} is larger than 512 MB.");
            return Err(Problem::new("file.tooLarge", text));
        }
        let bytes = fs::read(&path).map_err(failed)?;
        Ok(bytes)
    }

    /// From now on this file may be written without asking, like a document that is open.
    pub fn adopt(&mut self, name: &str) {
        self.own.insert(same_file(name));
    }

    /// A `.polyfinch` file that is replaced stays beside the new one as `.bak`.
    pub fn write(&mut self, name: &str, bytes: &[u8], may_replace: bool) -> Result<(), Problem> {
        let path = self.place(name)?;
        let is_own = self.own.contains(&same_file(name));
        if !may_replace && !is_own && path.exists() {
            let text = format!(
                "{name} exists already and was not made here. Choose another name; use \
                 \"replace\": true only if the user wants to lose the old file."
            );
            return Err(Problem::new("file.exists", text));
        }
        disk::save(&path, bytes)?;
        self.adopt(name);
        Ok(())
    }

    fn place(&self, name: &str) -> Result<PathBuf, Problem> {
        if !is_plain(name) {
            let text = format!(
                "\"{name}\" cannot be used. Give only a file name such as \"table.glb\", without \
                 a folder; files are kept in the folder that the user chose."
            );
            return Err(Problem::new("file.badName", text));
        }
        let path = self.path.join(name);
        match fs::symlink_metadata(&path) {
            // It would lead to a file somewhere else.
            Ok(about) if about.is_symlink() => {
                let text = format!("{name} is a link to another place.");
                Err(Problem::new("file.notAllowed", text))
            }
            Err(error) if error.kind() != ErrorKind::NotFound => {
                Err(FileError::reading(&path, &error).into())
            }
            _ => Ok(path),
        }
    }
}

/// "A.glb" and "a.glb" are one file in Windows and usually in macOS, but two in Linux.
fn same_file(name: &str) -> String {
    if cfg!(any(windows, target_os = "macos")) {
        name.to_lowercase()
    } else {
        name.to_owned()
    }
}

/// In lower case, without the dot.
pub fn extension(name: &str) -> String {
    let extension = Path::new(name).extension().unwrap_or_default();
    extension.to_string_lossy().to_lowercase()
}

/// A colon would open a hidden stream of another file on Windows, or a drive.
fn is_plain(name: &str) -> bool {
    let is_forbidden = |c: char| c.is_control() || r#"/\:<>"|?*"#.contains(c);
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    let upper = stem.to_uppercase();
    let is_device = DEVICES.iter().any(|device| {
        upper.strip_prefix(device).is_some_and(|rest| {
            rest.is_empty()
                || (rest.chars().count() == 1
                    && device.len() == 3
                    && matches!(*device, "COM" | "LPT"))
        })
    });
    let is_console = matches!(upper.as_str(), "CONIN$" | "CONOUT$");
    !name.contains(is_forbidden)
        && !stem.is_empty()
        && !name.starts_with(' ')
        && !name.ends_with(['.', ' '])
        && name.chars().count() <= 200
        && !is_device
        && !is_console
}

#[cfg(test)]
mod tests {
    use polyfinch_files::testing::TempDir;

    use super::*;

    #[test]
    fn only_plain_names_lead_to_a_file() {
        for name in [
            "a.glb",
            "Şişe 2.polyfinch",
            "a.b.stl",
            "console.obj",
            "COM10.stl",
        ] {
            assert!(is_plain(name), "{name}");
        }
        for name in [
            "",
            ".",
            "..",
            ".hidden",
            "../a.glb",
            r"..\a.glb",
            r"C:\a.glb",
            "C:a.glb",
            "/a.glb",
            r"\\server\share\a.glb",
            "sub/a.glb",
            "a.glb:stream",
            "a.glb.",
            "a.glb ",
            "nul.glb",
            "CON",
            "com1.stl",
            "Lpt9 .stl",
            "a\0.glb",
            "a\n.glb",
            "a?.glb",
        ] {
            assert!(!is_plain(name), "{name:?}");
        }
        assert!(!is_plain(&"x".repeat(201)));
    }

    #[test]
    fn files_of_others_are_not_replaced_by_accident() {
        let dir = TempDir::created("cli-replace");
        fs::write(dir.0.join("Old.glb"), "old").unwrap();
        let mut folder = Folder::new(&dir.0).unwrap();
        let mut refused = vec!["Old.glb"];
        if dir.0.join("old.glb").exists() {
            refused.push("old.glb");
        } else {
            // Another file here, and making it gives no right to the first one.
            folder.write("old.glb", b"mine", false).unwrap();
            fs::remove_file(dir.0.join("old.glb")).unwrap();
        }
        for name in refused {
            let error = folder.write(name, b"new", false).unwrap_err();
            assert_eq!(error.code, "file.exists");
        }
        assert_eq!(folder.read("Old.glb").unwrap(), b"old");
        folder.write("new.glb", b"1", false).unwrap();
        folder.write("new.glb", b"2", false).unwrap();
        folder.write("Old.glb", b"new", true).unwrap();
        assert_eq!(folder.read("Old.glb").unwrap(), b"new");
        let names: Vec<_> = folder.list(&["glb"]).unwrap();
        assert_eq!(
            names,
            [("Old.glb".to_owned(), 3), ("new.glb".to_owned(), 1)]
        );
    }

    #[test]
    fn a_missing_folder_or_file_says_so() {
        let dir = TempDir::created("cli-missing");
        let code = |path: &Path| Folder::new(path).err().unwrap().code;
        assert_eq!(code(&dir.0.join("gone")), "file.notFound");
        fs::write(dir.0.join("file"), "").unwrap();
        assert_eq!(code(&dir.0.join("file")), "file.notAFolder");
        let mut folder = Folder::new(&dir.0).unwrap();
        assert_eq!(folder.read("a.glb").unwrap_err().code, "file.notFound");
    }

    #[cfg(unix)]
    #[test]
    fn links_are_not_followed() {
        let dir = TempDir::created("cli-link");
        std::os::unix::fs::symlink("/etc/hosts", dir.0.join("a.glb")).unwrap();
        let mut folder = Folder::new(&dir.0).unwrap();
        assert_eq!(folder.read("a.glb").unwrap_err().code, "file.notAllowed");
    }
}
