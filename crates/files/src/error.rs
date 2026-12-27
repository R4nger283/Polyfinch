//! What can go wrong with a file, as a code for which the interface has a sentence.

use std::io::{self, ErrorKind};
use std::path::Path;

use serde::Serialize;

/// The names are a contract with `src/platform/errors.ts`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Code {
    #[serde(rename = "file.notFound")]
    NotFound,
    /// Saving: the folder is not there any more.
    #[serde(rename = "file.folderMissing")]
    FolderMissing,
    /// A network drive or a USB stick that does not answer.
    #[serde(rename = "file.unreachable")]
    Unreachable,
    #[serde(rename = "file.noPermission")]
    NoPermission,
    /// Another program keeps the file open.
    #[serde(rename = "file.inUse")]
    InUse,
    #[serde(rename = "file.diskFull")]
    DiskFull,
    #[serde(rename = "file.pathTooLong")]
    PathTooLong,
    #[serde(rename = "file.tooLarge")]
    TooLarge,
    /// A folder, most likely one that was dropped on the window.
    #[serde(rename = "file.notAFile")]
    NotAFile,
    /// The page asked for something the user never gave it.
    #[serde(rename = "file.notAllowed")]
    NotAllowed,
    #[serde(rename = "file.dialogOpen")]
    DialogOpen,
    #[serde(rename = "file.failed")]
    Failed,
}

/// The form in which a failure reaches the interface.
#[derive(Debug, Serialize)]
pub struct FileError {
    pub code: Code,
    /// English, for the log only.
    pub detail: String,
}

impl FileError {
    pub fn new(code: Code, detail: impl Into<String>) -> Self {
        Self {
            code,
            detail: detail.into(),
        }
    }

    pub fn reading(path: &Path, error: &io::Error) -> Self {
        Self::at(path, code_of(path, error), error)
    }

    /// While writing, "not found" can only mean the folder: the file itself is created.
    pub fn writing(path: &Path, error: &io::Error) -> Self {
        let code = match code_of(path, error) {
            Code::NotFound => Code::FolderMissing,
            code => code,
        };
        Self::at(path, code, error)
    }

    pub fn at(path: &Path, code: Code, error: &io::Error) -> Self {
        Self::new(code, format!("{}: {error}", path.display()))
    }
}

impl From<io::Error> for FileError {
    fn from(error: io::Error) -> Self {
        Self::new(code_of(Path::new(""), &error), error.to_string())
    }
}

fn code_of(path: &Path, error: &io::Error) -> Code {
    if let Some(code) = error.raw_os_error().and_then(system_code) {
        return code;
    }
    match error.kind() {
        ErrorKind::NotFound => Code::NotFound,
        ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem => Code::NoPermission,
        ErrorKind::ResourceBusy | ErrorKind::ExecutableFileBusy => Code::InUse,
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded => Code::DiskFull,
        ErrorKind::FileTooLarge | ErrorKind::OutOfMemory => Code::TooLarge,
        ErrorKind::IsADirectory => Code::NotAFile,
        // Windows gives the same answer for forbidden characters, which a dialog never returns.
        ErrorKind::InvalidFilename if has_long_name(path) => Code::PathTooLong,
        ErrorKind::HostUnreachable
        | ErrorKind::NetworkUnreachable
        | ErrorKind::NetworkDown
        | ErrorKind::NotConnected
        | ErrorKind::StaleNetworkFileHandle
        | ErrorKind::TimedOut => Code::Unreachable,
        _ => Code::Failed,
    }
}

/// Windows answers that the standard library lumps together or does not name.
#[cfg(windows)]
fn system_code(code: i32) -> Option<Code> {
    match code {
        // Sharing violation, lock violation, a file mapped into memory.
        32 | 33 | 1224 => Some(Code::InUse),
        // Disk full (twice), quota used up.
        39 | 112 | 1295 => Some(Code::DiskFull),
        206 => Some(Code::PathTooLong),
        // Drive not ready, network path or share gone, device removed, no network.
        21 | 51 | 53 | 54 | 55 | 59 | 64 | 65 | 67 | 121 | 433 | 1167 | 1231 | 1232 => {
            Some(Code::Unreachable)
        }
        _ => None,
    }
}

/// A stick that was pulled out answers "input/output error" or "no such device".
#[cfg(target_os = "linux")]
fn system_code(code: i32) -> Option<Code> {
    // EIO, ENXIO, ENODEV, EHOSTDOWN, EREMOTEIO, ENOMEDIUM.
    matches!(code, 5 | 6 | 19 | 112 | 121 | 123).then_some(Code::Unreachable)
}

#[cfg(not(any(windows, target_os = "linux")))]
fn system_code(_: i32) -> Option<Code> {
    None
}

/// No common file system takes a name of more than 255 units: letters of UTF-16 in Windows,
/// bytes elsewhere.
fn has_long_name(path: &Path) -> bool {
    path.iter().any(|name| {
        let length = if cfg!(windows) {
            name.to_string_lossy().encode_utf16().count()
        } else {
            name.len()
        };
        length > 255
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_have_the_names_of_the_interface_contract() {
        let error = FileError::new(Code::InUse, "why");
        assert_eq!(
            serde_json::to_string(&error).unwrap(),
            r#"{"code":"file.inUse","detail":"why"}"#
        );
    }

    #[test]
    fn a_missing_file_and_a_missing_folder_are_told_apart() {
        let path = Path::new("model.polyfinch");
        let error = io::Error::from(ErrorKind::NotFound);
        assert_eq!(FileError::reading(path, &error).code, Code::NotFound);
        assert_eq!(FileError::writing(path, &error).code, Code::FolderMissing);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_answers_are_understood() {
        for (raw, expected) in [
            (2, Code::NotFound),
            (5, Code::Unreachable),
            (13, Code::NoPermission),
            (19, Code::Unreachable),
            (21, Code::NotAFile),
            (28, Code::DiskFull),
            (30, Code::NoPermission),
            (107, Code::Unreachable),
            (116, Code::Unreachable),
            (122, Code::DiskFull),
        ] {
            let error = io::Error::from_raw_os_error(raw);
            assert_eq!(code_of(Path::new("a"), &error), expected, "code {raw}");
        }
        let error = io::Error::from_raw_os_error(36);
        // 150 letters are 300 bytes.
        assert_eq!(
            code_of(Path::new(&"ş".repeat(150)), &error),
            Code::PathTooLong
        );
    }

    #[cfg(windows)]
    #[test]
    fn windows_answers_are_understood() {
        for (raw, expected) in [
            (2, Code::NotFound),
            (3, Code::NotFound),
            (5, Code::NoPermission),
            (19, Code::NoPermission),
            (32, Code::InUse),
            (53, Code::Unreachable),
            (112, Code::DiskFull),
            (206, Code::PathTooLong),
            (1231, Code::Unreachable),
        ] {
            let error = io::Error::from_raw_os_error(raw);
            assert_eq!(code_of(Path::new("a"), &error), expected, "code {raw}");
        }
    }
}
