//! The small files of the interface: its settings, and how far the user is with the lessons.
//! What they contain belongs to the interface; this side only keeps them whole, UTF-8 and small.

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;

use crate::disk;

pub const SETTINGS: &str = "settings.json";
pub const PROGRESS: &str = "progress.json";

/// Far above any real file of this kind; stops a runaway caller from filling the disk.
const MAX_BYTES: usize = 1024 * 1024;

/// Returns the raw contents, or `None` when nothing has been saved yet.
pub fn read(dir: &Path, name: &str) -> io::Result<Option<String>> {
    let file = match File::open(dir.join(name)) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let mut contents = String::new();
    // One byte past the limit is enough to tell "too large" from "exactly full".
    file.take(MAX_BYTES as u64 + 1)
        .read_to_string(&mut contents)?;
    check_size(&contents)?;
    Ok(Some(contents))
}

/// Replaces the file in one step, so a crash leaves either the old or the new contents.
pub fn write(dir: &Path, name: &str, contents: &str) -> io::Result<()> {
    check_size(contents)?;
    fs::create_dir_all(dir)?;
    disk::replace(&dir.join(name), contents.as_bytes())
}

fn check_size(contents: &str) -> io::Result<()> {
    if contents.len() > MAX_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::FileTooLarge,
            format!("larger than {MAX_BYTES} bytes"),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use polyfinch_files::testing::TempDir;

    const TEMP_FILE_NAME: &str = "settings.json.tmp";

    #[test]
    fn missing_file_reads_as_none() {
        let dir = TempDir::new("missing");
        assert_eq!(read(&dir.0, SETTINGS).unwrap(), None);
    }

    #[test]
    fn written_settings_are_read_back_and_no_temp_file_stays() {
        let dir = TempDir::new("round-trip");
        write(&dir.0, SETTINGS, r#"{"language":"tr","ad":"Şekil ğüıöç"}"#).unwrap();
        assert_eq!(
            read(&dir.0, SETTINGS).unwrap().as_deref(),
            Some(r#"{"language":"tr","ad":"Şekil ğüıöç"}"#)
        );
        assert_eq!(dir.files(), [SETTINGS]);
    }

    #[test]
    fn a_shorter_write_replaces_everything() {
        let dir = TempDir::new("replace");
        write(&dir.0, SETTINGS, r#"{"theme":"dark","mode":"simple"}"#).unwrap();
        write(&dir.0, SETTINGS, "{}").unwrap();
        assert_eq!(read(&dir.0, SETTINGS).unwrap().as_deref(), Some("{}"));
    }

    #[test]
    fn a_leftover_temp_file_is_ignored_and_overwritten() {
        let dir = TempDir::new("leftover");
        write(&dir.0, SETTINGS, "{}").unwrap();
        fs::write(dir.0.join(TEMP_FILE_NAME), r#"{"half":"#).unwrap();
        assert_eq!(read(&dir.0, SETTINGS).unwrap().as_deref(), Some("{}"));
        write(&dir.0, SETTINGS, r#"{"a":1}"#).unwrap();
        assert_eq!(
            read(&dir.0, SETTINGS).unwrap().as_deref(),
            Some(r#"{"a":1}"#)
        );
        assert_eq!(dir.files(), [SETTINGS]);
    }

    #[test]
    fn too_large_contents_are_refused_and_the_old_file_stays() {
        let dir = TempDir::new("too-large");
        write(&dir.0, SETTINGS, "{}").unwrap();
        let error = write(&dir.0, SETTINGS, &"x".repeat(MAX_BYTES + 1)).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::FileTooLarge);
        assert_eq!(read(&dir.0, SETTINGS).unwrap().as_deref(), Some("{}"));

        write(&dir.0, SETTINGS, &"x".repeat(MAX_BYTES)).unwrap();
        assert_eq!(read(&dir.0, SETTINGS).unwrap().unwrap().len(), MAX_BYTES);
    }

    #[test]
    fn damaged_files_are_errors_not_panics() {
        let dir = TempDir::new("damaged");
        fs::create_dir_all(&dir.0).unwrap();
        fs::write(dir.0.join(SETTINGS), [0xff, 0xfe, 0x00]).unwrap();
        assert_eq!(
            read(&dir.0, SETTINGS).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        fs::write(dir.0.join(SETTINGS), vec![b'x'; MAX_BYTES + 1]).unwrap();
        assert_eq!(
            read(&dir.0, SETTINGS).unwrap_err().kind(),
            io::ErrorKind::FileTooLarge
        );
    }
}
