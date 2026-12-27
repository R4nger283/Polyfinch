//! Replacing a file in one step, so that a crash or a full disk leaves the old one whole.

use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use crate::error::{Code, FileError};

/// The ending of our own files; only these get a backup.
pub const PROJECT_EXTENSION: &str = "polyfinch";

/// Virus scanners and cloud drives open a new file for a moment and block renaming it.
const RENAME_PATIENCE: Duration = Duration::from_secs(1);

pub fn is_project(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case(PROJECT_EXTENSION))
}

/// For the app's own files: a leftover `.tmp` of a crash is simply overwritten next time.
pub fn replace(target: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut name = target.file_name().unwrap_or_default().to_owned();
    name.push(".tmp");
    // Same folder as the target: a rename is only atomic within one drive.
    let temp = target.with_file_name(name);
    fill(File::create(&temp)?, bytes)?;
    rename(&temp, target)
}

/// For the user's files. The previous version of a project stays beside it as `….polyfinch.bak`.
pub fn save(target: &Path, bytes: &[u8]) -> Result<(), FileError> {
    save_with(&behind_link(target), |file| fill(file, bytes))
}

/// Replacing a link would leave the file it leads to as it was, and nobody would notice.
fn behind_link(target: &Path) -> PathBuf {
    let is_link = fs::symlink_metadata(target).is_ok_and(|about| about.is_symlink());
    // One that leads nowhere is replaced after all: there is no old file to forget.
    let real = is_link.then(|| target.canonicalize().ok()).flatten();
    real.unwrap_or_else(|| target.to_owned())
}

fn save_with(target: &Path, fill: impl FnOnce(File) -> io::Result<()>) -> Result<(), FileError> {
    let failed = |error: io::Error| FileError::writing(target, &error);

    // Asked before anything is written: a protected or open file is known at once.
    let exists = match OpenOptions::new().write(true).open(target) {
        Ok(_) => true,
        Err(error) if error.kind() == ErrorKind::NotFound => false,
        Err(_) if target.is_dir() => {
            return Err(FileError::new(Code::NotAFile, target.display().to_string()));
        }
        Err(error) => return Err(failed(error)),
    };

    let temp = TempFile::beside(target);
    let file = File::create_new(&temp.0).map_err(failed)?;
    if exists {
        // Before the first byte: what only the user may read must not be open for a moment.
        keep_rights(target, &temp.0);
    }
    fill(file).map_err(failed)?;
    if exists && is_project(target) {
        // Saving the work matters more than keeping the version before it.
        if let Err(error) = back_up(target) {
            log::warn!("No backup of {}: {error}", target.display());
        }
    }
    rename(&temp.0, target).map_err(|error| match error.kind() {
        // We could write to the file and to its folder a moment ago, so it is not about rights.
        // Elsewhere it is: in a shared folder such as `/tmp`, only the owner replaces a file.
        ErrorKind::PermissionDenied if cfg!(windows) => FileError::at(target, Code::InUse, &error),
        _ => failed(error),
    })
}

/// A copy and not a rename: the user's file must never be missing, not even for a moment.
fn back_up(target: &Path) -> io::Result<()> {
    let copy = TempFile::beside(target);
    fs::copy(target, &copy.0)?;
    let mut name = target.file_name().unwrap_or_default().to_owned();
    name.push(".bak");
    rename(&copy.0, &target.with_file_name(name))
}

/// A new file would get the usual rights. Windows takes them from the folder, where they belong.
#[cfg(unix)]
fn keep_rights(from: &Path, to: &Path) {
    let rights = fs::metadata(from).map(|about| about.permissions());
    // A USB stick may know no rights. Saving the work matters more.
    if let Err(error) = rights.and_then(|rights| fs::set_permissions(to, rights)) {
        log::warn!(
            "The rights of {} could not be kept: {error}",
            from.display()
        );
    }
}

#[cfg(not(unix))]
fn keep_rights(_: &Path, _: &Path) {}

fn fill(mut file: File, bytes: &[u8]) -> io::Result<()> {
    file.write_all(bytes)?;
    // Without this a power cut can leave a renamed but empty file.
    file.sync_all()
}

fn rename(from: &Path, to: &Path) -> io::Result<()> {
    let started = Instant::now();
    loop {
        match fs::rename(from, to) {
            Err(error) if is_blocked(&error) && started.elapsed() < RENAME_PATIENCE => {
                thread::sleep(Duration::from_millis(50));
            }
            result => return result,
        }
    }
}

fn is_blocked(error: &io::Error) -> bool {
    // Only Windows refuses for a moment. 32: sharing violation, which the standard library gives
    // no kind of its own.
    cfg!(windows)
        && (error.kind() == ErrorKind::PermissionDenied || error.raw_os_error() == Some(32))
}

/// Removed when dropped; after a successful rename there is nothing left to remove.
struct TempFile(PathBuf);

impl TempFile {
    /// Not derived from the target's name, which may already be as long as a name can be.
    fn beside(target: &Path) -> Self {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let number = COUNTER.fetch_add(1, Ordering::Relaxed);
        let name = format!("~polyfinch-{}-{number}.tmp", std::process::id());
        Self(target.with_file_name(name))
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    #[test]
    fn saving_keeps_the_previous_version_beside_the_file() {
        let dir = TempDir::created("save-backup");
        let path = dir.0.join("Şişe.polyfinch");
        save(&path, b"one").unwrap();
        assert_eq!(dir.files(), ["Şişe.polyfinch"]);

        save(&path, b"two").unwrap();
        save(&path, b"three").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"three");
        assert_eq!(fs::read(dir.0.join("Şişe.polyfinch.bak")).unwrap(), b"two");
        assert_eq!(dir.files(), ["Şişe.polyfinch", "Şişe.polyfinch.bak"]);
    }

    #[test]
    fn exported_files_get_no_backup() {
        let dir = TempDir::created("save-export");
        let path = dir.0.join("model.stl");
        save(&path, b"one").unwrap();
        save(&path, b"two").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"two");
        assert_eq!(dir.files(), ["model.stl"]);
    }

    #[test]
    fn a_full_disk_leaves_the_old_file_and_no_rubbish() {
        let dir = TempDir::created("save-full");
        let path = dir.0.join("a.polyfinch");
        save(&path, b"one").unwrap();
        save(&path, b"two").unwrap();
        let error = save_with(&path, |mut file| {
            file.write_all(b"thr")?;
            Err(ErrorKind::StorageFull.into())
        });
        assert_eq!(error.unwrap_err().code, Code::DiskFull);
        assert_eq!(fs::read(&path).unwrap(), b"two");
        assert_eq!(fs::read(dir.0.join("a.polyfinch.bak")).unwrap(), b"one");
        assert_eq!(dir.files(), ["a.polyfinch", "a.polyfinch.bak"]);
    }

    #[test]
    fn a_backup_that_cannot_be_written_does_not_stop_the_save() {
        let dir = TempDir::created("save-no-backup");
        let path = dir.0.join("a.polyfinch");
        save(&path, b"one").unwrap();
        fs::create_dir(dir.0.join("a.polyfinch.bak")).unwrap();
        save(&path, b"two").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"two");
        assert_eq!(dir.files(), ["a.polyfinch", "a.polyfinch.bak"]);
    }

    #[test]
    fn places_that_cannot_be_written_say_why() {
        let dir = TempDir::created("save-refused");
        let code = |path: &Path| save(path, b"x").unwrap_err().code;
        assert_eq!(code(&dir.0.join("gone").join("a")), Code::FolderMissing);
        assert_eq!(code(&dir.0), Code::NotAFile);
        assert_eq!(code(&dir.0.join("x".repeat(300))), Code::PathTooLong);

        let protected = dir.0.join("protected.polyfinch");
        fs::write(&protected, "old").unwrap();
        let writable = fs::metadata(&protected).unwrap().permissions();
        let mut permissions = writable.clone();
        permissions.set_readonly(true);
        fs::set_permissions(&protected, permissions).unwrap();
        assert_eq!(code(&protected), Code::NoPermission);
        fs::set_permissions(&protected, writable).unwrap();
        assert_eq!(fs::read(&protected).unwrap(), b"old");
        assert_eq!(dir.files(), ["protected.polyfinch"]);
    }

    #[test]
    fn a_deep_folder_beyond_the_old_windows_limit_works() {
        let dir = TempDir::created("save-deep");
        let folder = (0..4).fold(dir.0.clone(), |path, _| path.join("d".repeat(90)));
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("a.polyfinch");
        save(&path, b"one").unwrap();
        save(&path, b"two").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"two");
    }

    #[cfg(unix)]
    #[test]
    fn saving_through_a_link_changes_the_file_behind_it() {
        use std::os::unix::fs::symlink;
        let dir = TempDir::created("save-link");
        let folder = dir.0.join("real");
        fs::create_dir(&folder).unwrap();
        let real = folder.join("a.polyfinch");
        save(&real, b"one").unwrap();
        let link = dir.0.join("b.polyfinch");
        symlink("real/a.polyfinch", &link).unwrap();
        save(&link, b"two").unwrap();
        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        assert_eq!(fs::read(&real).unwrap(), b"two");
        assert_eq!(fs::read(folder.join("a.polyfinch.bak")).unwrap(), b"one");
        assert_eq!(dir.files(), ["b.polyfinch", "real"]);

        let lost = dir.0.join("c.polyfinch");
        symlink("nowhere", &lost).unwrap();
        save(&lost, b"new").unwrap();
        assert_eq!(fs::read(&lost).unwrap(), b"new");
    }

    #[cfg(unix)]
    #[test]
    fn a_saved_file_and_its_backup_keep_their_rights() {
        use std::os::unix::fs::PermissionsExt;
        let dir = TempDir::created("save-rights");
        let path = dir.0.join("a.polyfinch");
        save(&path, b"one").unwrap();
        for mode in [0o600, 0o664] {
            fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
            let rights = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
            save_with(&path, |file| {
                assert_eq!(file.metadata()?.permissions().mode() & 0o777, mode);
                fill(file, b"two")
            })
            .unwrap();
            assert_eq!(rights(&path), mode);
            assert_eq!(rights(&dir.0.join("a.polyfinch.bak")), mode);
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_file_that_another_program_keeps_open_is_in_use_and_unharmed() {
        use std::os::windows::fs::OpenOptionsExt;
        const SHARE_READ: u32 = 1;
        const SHARE_READ_WRITE: u32 = 3;
        let dir = TempDir::created("save-in-use");
        let path = dir.0.join("a.polyfinch");
        save(&path, b"one").unwrap();
        // The second kind only shows when the file is to be replaced.
        for share in [SHARE_READ, SHARE_READ_WRITE] {
            let held = OpenOptions::new()
                .read(true)
                .share_mode(share)
                .open(&path)
                .unwrap();
            assert_eq!(save(&path, b"two").unwrap_err().code, Code::InUse);
            drop(held);
            assert_eq!(fs::read(&path).unwrap(), b"one");
        }
        assert!(!dir.files().iter().any(|name| name.ends_with(".tmp")));
        save(&path, b"two").unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn a_short_visit_of_a_virus_scanner_is_waited_for() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = TempDir::created("save-scanner");
        let path = dir.0.join("a.polyfinch");
        save(&path, b"one").unwrap();
        let held = OpenOptions::new()
            .read(true)
            .share_mode(3)
            .open(&path)
            .unwrap();
        let visit = thread::spawn(move || {
            thread::sleep(Duration::from_millis(200));
            drop(held);
        });
        save(&path, b"two").unwrap();
        visit.join().unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"two");
    }
}
