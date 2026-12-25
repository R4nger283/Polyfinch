//! One log for everything: Rust code, panics, and what the interface sends through
//! `write_log` (including WASM panics). It goes to `logs/` and to the terminal.

use std::fs::File;
use std::io::{self, ErrorKind, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use log::{Level, LevelFilter};
use tauri::Runtime;
use tauri::plugin::TauriPlugin;
use tauri_plugin_log::{Builder, RotationStrategy, Target, TargetKind, TimezoneStrategy};

/// Marks the lines that came from the interface.
const INTERFACE_TARGET: &str = "interface";

/// Keeps one broken message from flooding the log; long enough for a stack trace.
const MAX_MESSAGE_BYTES: usize = 8 * 1024;

const FILE_NAME: &str = "polyfinch";
const MAX_FILE_BYTES: u128 = 1024 * 1024;
const OLD_FILES_KEPT: usize = 4;

/// What the user can put into a report of a problem.
const TAIL_LINES: usize = 200;
const TAIL_BYTES: u64 = 64 * 1024;

#[derive(Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InterfaceLevel {
    Debug,
    Info,
    Warn,
    Error,
}

impl From<InterfaceLevel> for Level {
    fn from(level: InterfaceLevel) -> Self {
        match level {
            InterfaceLevel::Debug => Self::Debug,
            InterfaceLevel::Info => Self::Info,
            InterfaceLevel::Warn => Self::Warn,
            InterfaceLevel::Error => Self::Error,
        }
    }
}

/// `dir` is given explicitly because the plugin's own default on Windows is the
/// *local* data folder, away from the settings and the future autosaves.
pub fn plugin<R: Runtime>(dir: PathBuf) -> TauriPlugin<R> {
    let own_level = if cfg!(debug_assertions) {
        LevelFilter::Debug
    } else {
        LevelFilter::Info
    };
    Builder::new()
        .targets([
            Target::new(TargetKind::Stdout),
            Target::new(TargetKind::Folder {
                path: dir,
                file_name: Some(FILE_NAME.into()),
            }),
        ])
        .timezone_strategy(TimezoneStrategy::UseLocal)
        .max_file_size(MAX_FILE_BYTES)
        .rotation_strategy(RotationStrategy::KeepSome(OLD_FILES_KEPT))
        // Libraries are chatty below "info"; only our own lines may go lower.
        .level(LevelFilter::Info)
        .level_for("polyfinch_lib", own_level)
        .level_for(INTERFACE_TARGET, own_level)
        .build()
}

pub fn write_from_interface(level: InterfaceLevel, message: &str) {
    log::log!(target: INTERFACE_TARGET, level.into(), "{}", shorten(message));
}

/// The end of the newest log file, oldest line first. Empty when nothing was logged yet.
pub fn last_lines(dir: &Path) -> io::Result<Vec<String>> {
    let mut file = match File::open(dir.join(FILE_NAME).with_extension("log")) {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let start = file.metadata()?.len().saturating_sub(TAIL_BYTES);
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    let text = String::from_utf8_lossy(&bytes);
    // Starting somewhere in the file means starting somewhere in a line.
    let lines: Vec<&str> = text.lines().skip(usize::from(start > 0)).collect();
    let extra = lines.len().saturating_sub(TAIL_LINES);
    Ok(lines[extra..].iter().map(|&line| line.into()).collect())
}

/// Puts panics in the log before the usual message goes to the terminal; a release
/// build has no terminal, so the file is the only trace a crash leaves.
pub fn install_panic_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log::error!("{info}");
        default_hook(info);
    }));
}

/// Cuts at a character boundary: slicing a string anywhere else would panic.
fn shorten(message: &str) -> String {
    if message.len() <= MAX_MESSAGE_BYTES {
        return message.to_owned();
    }
    let end = message.floor_char_boundary(MAX_MESSAGE_BYTES);
    format!("{} [+{} bytes]", &message[..end], message.len() - end)
}

#[cfg(test)]
mod tests {
    use super::*;
    use polyfinch_files::testing::TempDir;
    use std::sync::Mutex;

    #[test]
    fn short_messages_are_kept_as_they_are() {
        assert_eq!(shorten("küp eklendi"), "küp eklendi");
        let full = "x".repeat(MAX_MESSAGE_BYTES);
        assert_eq!(shorten(&full), full);
    }

    #[test]
    fn long_messages_are_cut_between_characters() {
        // "ş" takes two bytes, so with the leading "x" the limit falls inside one.
        let message = format!("x{}", "ş".repeat(MAX_MESSAGE_BYTES));
        let short = shorten(&message);
        assert!(short.starts_with("xşş"));
        assert!(short.ends_with(&format!("ş [+{} bytes]", MAX_MESSAGE_BYTES + 2)));
    }

    #[test]
    fn a_report_gets_the_end_of_the_log_in_whole_lines() {
        let dir = TempDir::created("log-tail");
        assert_eq!(last_lines(&dir.0).unwrap(), Vec::<String>::new());

        let file = dir.0.join("polyfinch.log");
        std::fs::write(&file, "one\r\ntwo\n").unwrap();
        assert_eq!(last_lines(&dir.0).unwrap(), ["one", "two"]);

        let many: String = (0..500).map(|number| format!("line {number}\n")).collect();
        std::fs::write(&file, many).unwrap();
        let lines = last_lines(&dir.0).unwrap();
        assert_eq!(lines.len(), TAIL_LINES);
        assert_eq!(lines.first().unwrap(), "line 300");
        assert_eq!(lines.last().unwrap(), "line 499");

        // The limit falls inside a letter of the first line, which is left out.
        let long = format!("{}\nlast", "ş".repeat(TAIL_BYTES as usize / 2));
        std::fs::write(&file, long).unwrap();
        assert_eq!(last_lines(&dir.0).unwrap(), ["last"]);
    }

    #[test]
    fn levels_use_the_names_of_the_interface_contract() {
        for (name, expected) in [
            ("debug", Level::Debug),
            ("info", Level::Info),
            ("warn", Level::Warn),
            ("error", Level::Error),
        ] {
            let level: InterfaceLevel = serde_json::from_value(name.into()).unwrap();
            assert_eq!(Level::from(level), expected);
        }
        assert!(serde_json::from_value::<InterfaceLevel>("trace".into()).is_err());
    }

    /// Collects records in memory. A process has one logger, so only one test may use it.
    struct Recorder(Mutex<Vec<(Level, String)>>);

    impl log::Log for Recorder {
        fn enabled(&self, _: &log::Metadata) -> bool {
            true
        }

        fn log(&self, record: &log::Record) {
            self.0
                .lock()
                .unwrap()
                .push((record.level(), record.args().to_string()));
        }

        fn flush(&self) {}
    }

    static RECORDER: Recorder = Recorder(Mutex::new(Vec::new()));

    #[test]
    fn panics_are_written_to_the_log_with_their_place() {
        log::set_logger(&RECORDER).unwrap();
        log::set_max_level(LevelFilter::Trace);
        install_panic_hook();

        let result = std::thread::spawn(|| panic!("deliberate test panic")).join();
        assert!(result.is_err());

        let records = RECORDER.0.lock().unwrap();
        let (level, message) = records
            .iter()
            .find(|(_, message)| message.contains("deliberate test panic"))
            .unwrap();
        assert_eq!(*level, Level::Error);
        assert!(message.contains("logging.rs"));
    }
}
