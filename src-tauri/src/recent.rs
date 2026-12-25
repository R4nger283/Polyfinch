//! The files the user worked on last, kept in `recent.json`.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, PoisonError, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::disk;
use crate::error::{Code, FileError};

const FILE_NAME: &str = "recent.json";
const LOCK_FILE_NAME: &str = "recent.lock";
const MAX_FILES: usize = 20;

/// How long the list waits for the disks. A network drive that is switched off takes half a
/// minute to answer, and the start of the app must not wait for that.
const PATIENCE: Duration = Duration::from_millis(300);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub path: PathBuf,
    /// Milliseconds since 1970.
    pub opened_at: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    Available,
    Missing,
    /// No answer in time, or an answer that does not tell.
    Unknown,
}

#[derive(Default, Serialize, Deserialize)]
struct Contents {
    files: Vec<Entry>,
}

/// Newest first. A damaged list is an empty list: it is only a convenience.
pub fn list(dir: &Path) -> Vec<Entry> {
    let contents = match fs::read(dir.join(FILE_NAME)) {
        Ok(contents) => contents,
        Err(error) if error.kind() == ErrorKind::NotFound => return Vec::new(),
        Err(error) => {
            log::warn!("The recent files could not be read: {error}");
            return Vec::new();
        }
    };
    match serde_json::from_slice::<Contents>(&contents) {
        Ok(contents) => contents.files,
        Err(error) => {
            log::warn!("The list of recent files is damaged: {error}");
            Vec::new()
        }
    }
}

pub fn add(dir: &Path, path: &Path, now: u64) -> Result<(), FileError> {
    if path.to_str().is_none() {
        return Err(FileError::new(Code::Failed, "the path is not valid text"));
    }
    change(dir, |files| {
        files.retain(|entry| entry.path != path);
        files.insert(
            0,
            Entry {
                path: path.to_owned(),
                opened_at: now,
            },
        );
        files.truncate(MAX_FILES);
    })
}

pub fn remove(dir: &Path, path: &Path) -> Result<(), FileError> {
    change(dir, |files| files.retain(|entry| entry.path != path))
}

fn change(dir: &Path, change: impl FnOnce(&mut Vec<Entry>)) -> Result<(), FileError> {
    fs::create_dir_all(dir)?;
    // Read, change and write as one step, also when a second Polyfinch does the same.
    let lock = File::create(dir.join(LOCK_FILE_NAME))?;
    lock.lock()?;
    let mut files = list(dir);
    change(&mut files);
    let json = serde_json::to_vec_pretty(&Contents { files }).map_err(io::Error::from)?;
    disk::replace(&dir.join(FILE_NAME), &json)?;
    Ok(())
}

/// Which of the files are still there, in the same order.
pub fn states(entries: &[Entry]) -> Vec<State> {
    /// Drives that have not answered yet. Asking them again would only pile up waiting threads.
    static WAITING: LazyLock<Arc<Mutex<HashSet<PathBuf>>>> = LazyLock::new(Arc::default);
    check(entries, &WAITING, PATIENCE, state_of)
}

fn state_of(path: &Path) -> State {
    match fs::metadata(path) {
        Ok(metadata) if metadata.is_file() => State::Available,
        Ok(_) => State::Missing,
        Err(error) if error.kind() == ErrorKind::NotFound => State::Missing,
        Err(_) => State::Unknown,
    }
}

/// One thread per drive, so that a dead one holds up nobody else.
fn check(
    entries: &[Entry],
    waiting: &Arc<Mutex<HashSet<PathBuf>>>,
    patience: Duration,
    state_of: fn(&Path) -> State,
) -> Vec<State> {
    let mut drives: Vec<(PathBuf, Vec<(usize, PathBuf)>)> = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        let drive = drive_of(&entry.path);
        let file = (index, entry.path.clone());
        match drives.iter_mut().find(|(known, _)| *known == drive) {
            Some((_, files)) => files.push(file),
            None => drives.push((drive, vec![file])),
        }
    }

    let (sender, answers) = mpsc::channel();
    for (drive, files) in drives {
        if !lock(waiting).insert(drive.clone()) {
            continue;
        }
        let sender = sender.clone();
        let waiting = Arc::clone(waiting);
        thread::spawn(move || {
            for (index, path) in files {
                // Nobody may be listening any more; the remaining files then cost nothing.
                if sender.send((index, state_of(&path))).is_err() {
                    break;
                }
            }
            lock(&waiting).remove(&drive);
        });
    }
    // Ours would keep the channel open after the last thread has finished.
    drop(sender);

    let mut states = vec![State::Unknown; entries.len()];
    let deadline = Instant::now() + patience;
    while let Ok((index, state)) =
        answers.recv_timeout(deadline.saturating_duration_since(Instant::now()))
    {
        if let Some(place) = states.get_mut(index) {
            *place = state;
        }
    }
    states
}

/// `C:` or `\\server\share`.
fn drive_of(path: &Path) -> PathBuf {
    path.components()
        .take_while(|part| matches!(part, Component::Prefix(_) | Component::RootDir))
        .collect()
}

fn lock(waiting: &Mutex<HashSet<PathBuf>>) -> std::sync::MutexGuard<'_, HashSet<PathBuf>> {
    waiting.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;
    use polyfinch_files::testing::TempDir;

    fn paths(dir: &TempDir) -> Vec<String> {
        list(&dir.0)
            .iter()
            .map(|entry| entry.path.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn the_newest_file_comes_first_and_appears_once() {
        let dir = TempDir::new("recent-order");
        assert_eq!(list(&dir.0), []);
        for (time, name) in [(1, "a"), (2, "şişe"), (3, "a")] {
            add(&dir.0, Path::new(name), time).unwrap();
        }
        assert_eq!(paths(&dir), ["a", "şişe"]);
        assert_eq!(list(&dir.0)[0].opened_at, 3);
        remove(&dir.0, Path::new("a")).unwrap();
        assert_eq!(paths(&dir), ["şişe"]);
    }

    #[test]
    fn the_list_stays_short() {
        let dir = TempDir::new("recent-short");
        for number in 0..MAX_FILES as u64 + 5 {
            add(&dir.0, Path::new(&format!("{number}")), number).unwrap();
        }
        assert_eq!(paths(&dir).len(), MAX_FILES);
        assert_eq!(paths(&dir)[0], "24");
    }

    #[test]
    fn a_damaged_list_is_empty_and_can_be_used_again() {
        let dir = TempDir::created("recent-damaged");
        fs::write(dir.0.join(FILE_NAME), "{\"files\": [").unwrap();
        assert_eq!(list(&dir.0), []);
        add(&dir.0, Path::new("a"), 1).unwrap();
        assert_eq!(paths(&dir), ["a"]);
    }

    #[test]
    fn two_programs_adding_at_once_lose_nothing() {
        let dir = TempDir::new("recent-parallel");
        thread::scope(|scope| {
            for writer in 0..4 {
                let dir = &dir.0;
                scope.spawn(move || {
                    for number in 0..5 {
                        add(dir, Path::new(&format!("{writer}-{number}")), 1).unwrap();
                    }
                });
            }
        });
        assert_eq!(paths(&dir).len(), 20);
    }

    #[test]
    fn missing_files_are_marked() {
        let dir = TempDir::created("recent-missing");
        fs::write(dir.0.join("here"), "").unwrap();
        let entries = ["here", "gone", "here"].map(|name| Entry {
            path: dir.0.join(name),
            opened_at: 0,
        });
        assert_eq!(
            states(&entries),
            [State::Available, State::Missing, State::Available]
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_dead_network_drive_holds_up_neither_the_list_nor_other_drives() {
        fn slow(path: &Path) -> State {
            if path.starts_with(r"\\nas\models") {
                thread::sleep(Duration::from_millis(1500));
            }
            State::Available
        }
        let entries = [r"\\nas\models\a", r"C:\b", r"\\nas\models\c", r"D:\d"].map(|path| Entry {
            path: path.into(),
            opened_at: 0,
        });
        let expected = [
            State::Unknown,
            State::Available,
            State::Unknown,
            State::Available,
        ];
        let waiting = Arc::default();
        // The second time the drive is still being waited for; no further thread is started.
        for _ in 0..2 {
            let started = Instant::now();
            assert_eq!(
                check(&entries, &waiting, Duration::from_millis(200), slow),
                expected
            );
            assert!(started.elapsed() < Duration::from_millis(1000));
            assert_eq!(lock(&waiting).len(), 1);
        }
    }
}
