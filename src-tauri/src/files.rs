//! The files the user has given to the app. The page never sees or sends a path that counts:
//! it holds a ticket, and only a dialog, a drop, the recent list, what the user keeps and the recovery
//! store hand out tickets. A page that was taken over can therefore not reach any other file.

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::Serialize;

use crate::error::{Code, FileError};
use crate::{beside, disk};

/// The page and the core hold a file in memory more than once; beyond this they would run out.
pub const MAX_FILE_BYTES: u64 = 1024 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileRef {
    id: String,
    name: String,
    /// For showing it to the user; it is never read back.
    path: String,
}

struct Grant {
    path: PathBuf,
    writable: bool,
}

/// Tickets last as long as the program; the number of a ticket is its place in the list.
#[derive(Default)]
pub struct Files(Mutex<Vec<Grant>>);

impl Files {
    /// For a file that was opened, dropped or remembered. Saving over it is only allowed when it
    /// is one of our own: an imported model must not be replaced by a click on "Save".
    pub fn grant(&self, path: &Path) -> FileRef {
        self.add(path, disk::is_project(path))
    }

    /// For a place chosen in the "Save as" dialog, where the user has agreed to replace the file.
    pub fn grant_writing(&self, path: &Path) -> FileRef {
        self.add(path, true)
    }

    fn add(&self, path: &Path, writable: bool) -> FileRef {
        let mut grants = self.lock();
        let index = match grants.iter().position(|grant| grant.path == path) {
            Some(index) => index,
            None => {
                grants.push(Grant {
                    path: path.to_owned(),
                    writable: false,
                });
                grants.len() - 1
            }
        };
        if let Some(grant) = grants.get_mut(index) {
            grant.writable |= writable;
        }
        FileRef {
            id: index.to_string(),
            name: path
                .file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy()
                .into_owned(),
            path: path.to_string_lossy().into_owned(),
        }
    }

    pub fn path(&self, id: &str) -> Result<PathBuf, FileError> {
        self.find(id, |_| true)
    }

    fn writable_path(&self, id: &str) -> Result<PathBuf, FileError> {
        self.find(id, |grant| grant.writable)
    }

    fn find(&self, id: &str, allowed: impl Fn(&Grant) -> bool) -> Result<PathBuf, FileError> {
        let index: Option<usize> = id.parse().ok();
        index
            .and_then(|index| {
                let grants = self.lock();
                let grant = grants.get(index).filter(|grant| allowed(grant))?;
                Some(grant.path.clone())
            })
            .ok_or_else(|| FileError::new(Code::NotAllowed, format!("ticket {id:?}")))
    }

    /// `limit`: how many bytes the page wants at most, when that is less than always.
    pub fn read(&self, id: &str, limit: Option<u64>) -> Result<Vec<u8>, FileError> {
        read_up_to(&self.path(id)?, limit.unwrap_or(MAX_FILE_BYTES))
    }

    pub fn save(&self, id: &str, bytes: &[u8]) -> Result<(), FileError> {
        disk::save(&self.writable_path(id)?, bytes)
    }

    /// The materials that the model with this ticket names; see `beside.rs`.
    pub fn read_beside(&self, id: &str, name: &str) -> Result<Option<Vec<u8>>, FileError> {
        beside::read(&self.path(id)?, name)
    }

    pub fn name_beside(&self, id: &str, name: &str) -> Result<String, FileError> {
        beside::free_name(&self.writable_path(id)?, name)
    }

    pub fn save_beside(&self, id: &str, name: &str, bytes: &[u8]) -> Result<(), FileError> {
        beside::save(&self.writable_path(id)?, name, bytes)
    }

    fn lock(&self) -> MutexGuard<'_, Vec<Grant>> {
        // The list is never left half changed, so a panic elsewhere does not spoil it.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Also used for the recovery store: every file that goes to the page as one block of bytes.
pub fn read(path: &Path) -> Result<Vec<u8>, FileError> {
    read_up_to(path, MAX_FILE_BYTES)
}

pub fn read_up_to(path: &Path, limit: u64) -> Result<Vec<u8>, FileError> {
    let limit = limit.min(MAX_FILE_BYTES);
    let failed = |error| match error {
        // Windows calls opening a folder "access denied".
        _ if path.is_dir() => FileError::new(Code::NotAFile, path.display().to_string()),
        error => FileError::reading(path, &error),
    };
    let too_large = || FileError::new(Code::TooLarge, path.display().to_string());

    let file = File::open(path).map_err(failed)?;
    let size = file.metadata().map_err(failed)?.len();
    if size > limit {
        return Err(too_large());
    }
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(usize::try_from(size).map_err(|_| too_large())?)
        .map_err(|_| too_large())?;
    // The file may still be growing.
    file.take(limit).read_to_end(&mut bytes).map_err(failed)?;
    Ok(bytes)
}

/// Turns any text, such as the name of a model, into a name that every system accepts.
pub fn clean_name(text: &str) -> String {
    let mut bytes = 0;
    let name: String = text
        .chars()
        .map(|char| match char {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            char if char.is_control() => '_',
            char => char,
        })
        // The longest name is 255, and an ending has to fit behind it. Linux counts bytes, of
        // which a letter such as "ş" has two.
        .take_while(|char| {
            bytes += char.len_utf8();
            bytes <= 200
        })
        .collect();
    name.trim_matches([' ', '.']).to_owned()
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use polyfinch_files::testing::TempDir;

    #[test]
    fn only_tickets_open_files_never_paths() {
        let dir = TempDir::created("tickets");
        let path = dir.0.join("secret.txt");
        fs::write(&path, "secret").unwrap();
        let files = Files::default();

        for id in [&*path.to_string_lossy(), "0", "-1", "", "../0"] {
            assert_eq!(files.read(id, None).unwrap_err().code, Code::NotAllowed);
            assert_eq!(files.save(id, b"x").unwrap_err().code, Code::NotAllowed);
        }
        let ticket = files.grant(&path);
        assert_eq!(ticket.name, "secret.txt");
        assert_eq!(files.read(&ticket.id, None).unwrap(), b"secret");
        assert_eq!(files.read("1", None).unwrap_err().code, Code::NotAllowed);
        assert_eq!(fs::read(&path).unwrap(), b"secret");
    }

    #[test]
    fn an_opened_file_of_another_kind_cannot_be_saved_over() {
        let dir = TempDir::created("foreign");
        let model = dir.0.join("model.stl");
        fs::write(&model, "stl").unwrap();
        let files = Files::default();

        let opened = files.grant(&model);
        assert_eq!(
            files.save(&opened.id, b"x").unwrap_err().code,
            Code::NotAllowed
        );
        assert_eq!(fs::read(&model).unwrap(), b"stl");

        // Choosing the same file in "Save as" gives the right to replace it, for good.
        assert_eq!(files.grant_writing(&model), opened);
        files.save(&opened.id, b"x").unwrap();
        files.grant(&model);
        files.save(&opened.id, b"y").unwrap();
        assert_eq!(fs::read(&model).unwrap(), b"y");
    }

    #[test]
    fn materials_are_only_written_next_to_a_model_that_may_be_written() {
        let dir = TempDir::created("materials");
        let model = dir.0.join("model.obj");
        let files = Files::default();
        let opened = files.grant(&model).id;
        let materials = dir.0.join("model.mtl");
        fs::write(&materials, "# Made with Polyfinch").unwrap();
        let read = files.read_beside(&opened, "model.mtl").unwrap();
        assert_eq!(read.unwrap(), b"# Made with Polyfinch");
        let refusal = files.save_beside(&opened, "model.mtl", b"x").unwrap_err();
        assert_eq!(refusal.code, Code::NotAllowed);
        assert!(files.name_beside(&opened, "model.mtl").is_err());

        let chosen = files.grant_writing(&model).id;
        let name = files.name_beside(&chosen, "model.mtl").unwrap();
        files.save_beside(&chosen, &name, b"x").unwrap();
        assert_eq!(fs::read(&materials).unwrap(), b"x");
        assert!(files.read_beside("7", "model.mtl").is_err());
    }

    #[test]
    fn an_opened_project_can_be_saved_again() {
        let dir = TempDir::created("project");
        let path = dir.0.join("Şişe.POLYFINCH");
        fs::write(&path, "old").unwrap();
        let files = Files::default();
        let ticket = files.grant(&path);
        files.save(&ticket.id, b"new").unwrap();
        assert_eq!(files.read(&ticket.id, None).unwrap(), b"new");
    }

    #[test]
    fn what_cannot_be_read_says_why() {
        let dir = TempDir::created("unreadable");
        let code = |path: &Path| read(path).unwrap_err().code;
        assert_eq!(code(&dir.0), Code::NotAFile);
        assert_eq!(code(&dir.0.join("gone")), Code::NotFound);
        assert_eq!(code(&dir.0.join("no-folder").join("gone")), Code::NotFound);
        assert_eq!(code(&dir.0.join("x".repeat(300))), Code::PathTooLong);
    }

    #[cfg(windows)]
    #[test]
    fn a_file_that_another_program_locks_is_in_use() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = TempDir::created("locked");
        let path = dir.0.join("a.polyfinch");
        fs::write(&path, "x").unwrap();
        let _held = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&path)
            .unwrap();
        assert_eq!(read(&path).unwrap_err().code, Code::InUse);
    }

    #[test]
    fn a_huge_file_is_refused_before_it_is_read() {
        let dir = TempDir::created("huge");
        let path = dir.0.join("huge.polyfinch");
        // Takes no space on the disk: nothing is ever written to it.
        File::create(&path)
            .unwrap()
            .set_len(MAX_FILE_BYTES + 1)
            .unwrap();
        assert_eq!(read(&path).unwrap_err().code, Code::TooLarge);
    }

    #[test]
    fn the_page_may_want_less() {
        let dir = TempDir::created("limit");
        let path = dir.0.join("photo.png");
        fs::write(&path, [1, 2, 3]).unwrap();
        let files = Files::default();
        let id = files.grant(&path).id;
        assert_eq!(files.read(&id, Some(3)).unwrap(), [1, 2, 3]);
        assert_eq!(files.read(&id, Some(2)).unwrap_err().code, Code::TooLarge);
        // More than ever goes at once is not to be had by asking.
        File::create(&path)
            .unwrap()
            .set_len(MAX_FILE_BYTES + 1)
            .unwrap();
        assert_eq!(
            files.read(&id, Some(u64::MAX)).unwrap_err().code,
            Code::TooLarge
        );
    }

    #[test]
    fn any_text_becomes_a_usable_file_name() {
        assert_eq!(clean_name("Küçük şişe"), "Küçük şişe");
        assert_eq!(clean_name(r"C:\Windows\a?.txt"), "C__Windows_a_.txt");
        assert_eq!(clean_name(" ..\n. "), "_");
        assert_eq!(clean_name("..."), "");
        assert_eq!(clean_name(&"s".repeat(300)).len(), 200);
        assert_eq!(clean_name(&"ş".repeat(300)).len(), 200);
    }
}
