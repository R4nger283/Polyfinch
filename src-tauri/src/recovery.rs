//! Unsaved work that must survive a crash. Every window keeps its own in a folder of its own:
//!
//! ```text
//! recovery/<id>.lock              held open as long as the window lives
//! recovery/<id>/about.json        which document this is
//! recovery/<id>/autosave-2.polyfinch
//! recovery/<id>/journal-2.jsonl   what happened since that autosave, one entry per line
//! ```
//!
//! The operating system lets go of the lock however the program ends. So a folder whose lock is
//! free was left behind by a crash, and one whose lock is held belongs to a running window.
//!
//! Journal 0 continues the user's own file; journal N continues autosave N. A new autosave gets
//! the next number while it is still being written, and the old pair is only deleted once it is
//! whole: at every moment there is one complete start with everything that followed it.

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::disk::{self, PROJECT_EXTENSION};
use crate::error::{Code, FileError};
use crate::files;

/// A crash of the app loses nothing that was written; only a power cut can. This is how much.
const SYNC_INTERVAL: Duration = Duration::from_secs(2);

/// Which document the unsaved work belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct About {
    pub name: String,
    /// `None` when it was never saved.
    pub path: Option<PathBuf>,
}

/// Work that a window left behind.
#[derive(Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub about: About,
    pub saved_at: u64,
    pub has_autosave: bool,
}

pub struct Recovery {
    root: PathBuf,
    /// By window label.
    windows: Mutex<HashMap<String, Work>>,
}

struct Work {
    about: About,
    /// Made with the first thing there is to keep, so that opening and closing leaves nothing.
    slot: Option<Slot>,
}

struct Slot {
    id: String,
    dir: PathBuf,
    /// Never read; it only has to stay open.
    _lock: File,
    autosave: u64,
    journal: Option<Journal>,
}

struct Journal {
    generation: u64,
    file: File,
    lines: u64,
    /// Length of the whole lines; anything behind it is left over from a failed write.
    length: u64,
    damaged: bool,
    synced: Instant,
}

impl Recovery {
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            windows: Mutex::default(),
        }
    }

    /// From now on the window works on this document; what was kept for the last one is deleted.
    pub fn start(&self, window: &str, about: About) {
        let work = Work { about, slot: None };
        let before = self.lock().insert(window.to_owned(), work);
        self.discard(before);
    }

    /// The window has nothing to lose any more.
    pub fn clear(&self, window: &str) {
        let before = self.lock().remove(window);
        self.discard(before);
    }

    /// The page is gone but its work is not: it can be recovered, by the reloaded page too.
    pub fn release(&self, window: &str) {
        self.lock().remove(window);
    }

    fn discard(&self, work: Option<Work>) {
        let Some(slot) = work.and_then(|work| work.slot) else {
            return;
        };
        let id = slot.id.clone();
        // Closes the files first: Windows does not delete a folder with open files.
        drop(slot);
        if let Err(error) = self.remove(&id) {
            log::warn!("Old recovery data {id} stays: {}", error.detail);
        }
    }

    pub fn write_autosave(
        &self,
        window: &str,
        generation: u64,
        bytes: &[u8],
    ) -> Result<(), FileError> {
        let (id, dir) = self.with_slot(window, |slot| Ok((slot.id.clone(), slot.dir.clone())))?;
        // Outside the lock, so that the journal goes on while a large autosave is written.
        let path = dir.join(format!("autosave-{generation}.{PROJECT_EXTENSION}"));
        disk::replace(&path, bytes).map_err(|error| FileError::writing(&path, &error))?;

        let is_current = self.with_slot(window, |slot| {
            if slot.id != id {
                return Ok(false);
            }
            slot.autosave = slot.autosave.max(generation);
            slot.journal
                .take_if(|journal| journal.generation < generation);
            Ok(true)
        })?;
        if !is_current {
            // The window moved on to another document in the meantime.
            return self.remove(&id);
        }
        for part in parts(&dir)? {
            if part.generation < generation {
                // A leftover is ignored when recovering, and goes with the folder.
                let _ = fs::remove_file(part.path);
            }
        }
        Ok(())
    }

    /// `first` is the number of the first line within its generation. When an answer gets lost,
    /// the page sends lines again, and they must not end up in the journal twice.
    pub fn append(
        &self,
        window: &str,
        generation: u64,
        first: u64,
        lines: &[String],
    ) -> Result<(), FileError> {
        self.with_slot(window, |slot| {
            if generation < slot.autosave {
                // Already part of the autosave.
                return Ok(());
            }
            // Lines come in order, so another generation can only be a newer one.
            let journal = match slot.journal.take() {
                Some(journal) if journal.generation >= generation => journal,
                _ => Journal::create(&slot.dir, generation)?,
            };
            let journal = slot.journal.insert(journal);
            if journal.generation != generation {
                return Err(FileError::new(Code::Failed, "the journal went backwards"));
            }
            journal.append(first, lines)
        })
    }

    fn with_slot<T>(
        &self,
        window: &str,
        action: impl FnOnce(&mut Slot) -> Result<T, FileError>,
    ) -> Result<T, FileError> {
        let mut windows = self.lock();
        let work = windows
            .get_mut(window)
            .ok_or_else(|| FileError::new(Code::NotAllowed, "recovery was not started"))?;
        let slot = match work.slot.take() {
            Some(slot) => slot,
            None => Slot::create(&self.root, &work.about)?,
        };
        action(work.slot.insert(slot))
    }

    /// What crashed windows left behind, newest first. Running ones are not listed.
    pub fn list(&self) -> Result<Vec<Entry>, FileError> {
        let folders = match fs::read_dir(&self.root) {
            Ok(folders) => folders,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error.into()),
        };
        let mut entries = Vec::new();
        for folder in folders {
            let folder = folder?;
            let name = folder.file_name();
            let Some(id) = name.to_str().filter(|_| folder.path().is_dir()) else {
                continue;
            };
            match self.look_at(id) {
                Ok(Some(entry)) => entries.push(entry),
                Ok(None) => {}
                Err(error) => log::warn!("Recovery data {id} is unusable: {}", error.detail),
            }
        }
        entries.sort_by_key(|entry| std::cmp::Reverse(entry.saved_at));
        Ok(entries)
    }

    fn look_at(&self, id: &str) -> Result<Option<Entry>, FileError> {
        let lock = self.open_lock(id)?;
        // Shared, so that two programs looking at the same time do not hide it from each other.
        if lock.try_lock_shared().is_err() {
            return Ok(None);
        }
        let parts = parts(&self.dir(id)?)?;
        if parts.is_empty() {
            drop(lock);
            self.remove(id)?;
            return Ok(None);
        }
        Ok(Some(Entry {
            id: id.to_owned(),
            about: read_about(&self.dir(id)?),
            saved_at: parts.iter().map(|part| part.saved_at).max().unwrap_or(0),
            has_autosave: parts.iter().any(|part| part.kind == PartKind::Autosave),
        }))
    }

    /// The newest complete autosave, or `None` when the journal continues the user's own file.
    pub fn autosave(&self, id: &str) -> Result<Option<Vec<u8>>, FileError> {
        let parts = parts(&self.dir(id)?)?;
        newest_autosave(&parts)
            .map(|part| files::read(&part.path))
            .transpose()
    }

    /// Everything that happened since the autosave. Ends at the first damaged line, because
    /// what follows a gap cannot be repeated.
    pub fn journal(&self, id: &str) -> Result<Vec<String>, FileError> {
        let parts = parts(&self.dir(id)?)?;
        let base = newest_autosave(&parts).map_or(0, |part| part.generation);
        let mut lines = Vec::new();
        for part in parts {
            if part.kind != PartKind::Journal || part.generation < base {
                continue;
            }
            let is_whole = read_lines(&files::read(&part.path)?, &mut lines);
            if !is_whole {
                log::warn!("{} ends in a damaged line", part.path.display());
                break;
            }
        }
        Ok(lines)
    }

    pub fn remove(&self, id: &str) -> Result<(), FileError> {
        let dir = self.dir(id)?;
        let lock = self.open_lock(id)?;
        if lock.try_lock().is_err() {
            return Err(FileError::new(Code::InUse, id));
        }
        match fs::remove_dir_all(&dir) {
            Err(error) if error.kind() != ErrorKind::NotFound => {
                return Err(FileError::writing(&dir, &error));
            }
            _ => {}
        }
        drop(lock);
        let _ = fs::remove_file(self.lock_path(id));
        Ok(())
    }

    /// The id comes back from the page, so it must not lead out of our folder.
    fn dir(&self, id: &str) -> Result<PathBuf, FileError> {
        let is_id = !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit() || b == b'-');
        if !is_id {
            return Err(FileError::new(
                Code::NotAllowed,
                format!("recovery id {id:?}"),
            ));
        }
        Ok(self.root.join(id))
    }

    fn lock_path(&self, id: &str) -> PathBuf {
        self.root.join(format!("{id}.lock"))
    }

    fn open_lock(&self, id: &str) -> Result<File, FileError> {
        // Without a folder there is nothing to lock, and no lock file should appear.
        let dir = self.dir(id)?;
        if !dir.is_dir() {
            return Err(FileError::new(Code::NotFound, format!("recovery id {id}")));
        }
        Ok(OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.lock_path(id))?)
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<String, Work>> {
        self.windows.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Slot {
    fn create(root: &Path, about: &About) -> Result<Self, FileError> {
        fs::create_dir_all(root)?;
        let (id, lock) = Self::claim(root)?;
        // Only now, with the lock already held: another program never sees an unlocked folder.
        let dir = root.join(&id);
        fs::create_dir(&dir)?;
        let json = serde_json::to_vec(about).map_err(io::Error::from)?;
        disk::replace(&dir.join("about.json"), &json)?;
        Ok(Self {
            id,
            dir,
            _lock: lock,
            autosave: 0,
            journal: None,
        })
    }

    fn claim(root: &Path) -> Result<(String, File), FileError> {
        let now = milliseconds(SystemTime::now());
        let program = std::process::id();
        for number in 0..1000 {
            let id = format!("{now}-{program}-{number}");
            match File::create_new(root.join(format!("{id}.lock"))) {
                Ok(lock) => {
                    lock.try_lock().map_err(io::Error::from)?;
                    return Ok((id, lock));
                }
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error.into()),
            }
        }
        Err(FileError::new(Code::Failed, "no free recovery id"))
    }
}

impl Journal {
    fn create(dir: &Path, generation: u64) -> Result<Self, FileError> {
        let path = dir.join(format!("journal-{generation}.jsonl"));
        // Not opened for appending: Windows would then refuse to cut off a half-written line.
        let file = File::create_new(&path).map_err(|error| FileError::writing(&path, &error))?;
        Ok(Self {
            generation,
            file,
            lines: 0,
            length: 0,
            damaged: false,
            synced: Instant::now(),
        })
    }

    fn append(&mut self, first: u64, lines: &[String]) -> Result<(), FileError> {
        let known = self
            .lines
            .checked_sub(first)
            .and_then(|known| usize::try_from(known).ok())
            .ok_or_else(|| FileError::new(Code::Failed, "the journal would get a gap"))?;
        let new = lines.get(known..).unwrap_or_default();
        if new.iter().any(|line| line.contains(['\n', '\0'])) {
            return Err(FileError::new(Code::Failed, "a journal entry is one line"));
        }
        let text: String = new.iter().flat_map(|line| [line, "\n"]).collect();
        self.write(text.as_bytes())?;
        self.lines += new.len() as u64;
        self.length += text.len() as u64;
        Ok(())
    }

    fn write(&mut self, text: &[u8]) -> io::Result<()> {
        if self.damaged {
            self.file.set_len(self.length)?;
            self.damaged = false;
        }
        self.file.seek(SeekFrom::Start(self.length))?;
        self.damaged = true;
        self.file.write_all(text)?;
        self.damaged = false;
        if self.synced.elapsed() >= SYNC_INTERVAL {
            self.synced = Instant::now();
            // The lines are in the file; reporting this would make the page send them again.
            if let Err(error) = self.file.sync_data() {
                log::warn!("The journal could not be flushed: {error}");
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PartKind {
    Autosave,
    Journal,
}

struct Part {
    kind: PartKind,
    generation: u64,
    path: PathBuf,
    saved_at: u64,
}

/// The files with content, oldest generation first. Unfinished `.tmp` files are not among them.
fn parts(dir: &Path) -> Result<Vec<Part>, FileError> {
    let mut parts = Vec::new();
    for entry in fs::read_dir(dir).map_err(|error| FileError::reading(dir, &error))? {
        let entry = entry?;
        let name = entry.file_name();
        let Some((kind, generation)) = name.to_str().and_then(parse_name) else {
            continue;
        };
        // Not `entry.metadata()`: Windows updates that copy only when the file is closed.
        let metadata = fs::metadata(entry.path())?;
        if metadata.len() > 0 {
            parts.push(Part {
                kind,
                generation,
                path: entry.path(),
                saved_at: metadata.modified().map_or(0, milliseconds),
            });
        }
    }
    parts.sort_by_key(|part| part.generation);
    Ok(parts)
}

fn parse_name(name: &str) -> Option<(PartKind, u64)> {
    let (stem, extension) = name.split_once('.')?;
    let (kind, generation) = stem.split_once('-')?;
    let kind = match (kind, extension) {
        ("autosave", PROJECT_EXTENSION) => PartKind::Autosave,
        ("journal", "jsonl") => PartKind::Journal,
        _ => return None,
    };
    Some((kind, generation.parse().ok()?))
}

fn newest_autosave(parts: &[Part]) -> Option<&Part> {
    parts
        .iter()
        .rev()
        .find(|part| part.kind == PartKind::Autosave)
}

/// Adds the whole lines and tells whether that was everything. A crash can cut the last line,
/// and a power cut can leave zeros where the text never reached the disk.
fn read_lines(bytes: &[u8], lines: &mut Vec<String>) -> bool {
    let mut rest = bytes;
    while let Some(end) = rest.iter().position(|&byte| byte == b'\n') {
        let (line, after) = rest.split_at(end);
        match str::from_utf8(line) {
            Ok(line) if !line.contains('\0') => lines.push(line.to_owned()),
            _ => return false,
        }
        rest = after.get(1..).unwrap_or_default();
    }
    rest.is_empty()
}

fn read_about(dir: &Path) -> About {
    let about = fs::read(dir.join("about.json"))
        .ok()
        .and_then(|json| serde_json::from_slice(&json).ok());
    // The work itself is still worth offering.
    about.unwrap_or(About {
        name: String::new(),
        path: None,
    })
}

pub fn milliseconds(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|since| u64::try_from(since.as_millis()).ok())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use polyfinch_files::testing::TempDir;

    fn about(name: &str) -> About {
        About {
            name: name.into(),
            path: Some(PathBuf::from(format!(r"C:\models\{name}.polyfinch"))),
        }
    }

    fn append(recovery: &Recovery, generation: u64, first: u64, lines: &[&str]) {
        let lines: Vec<String> = lines.iter().map(|&line| line.into()).collect();
        recovery.append("main", generation, first, &lines).unwrap();
    }

    /// What a new start of the program finds after `recovery` has crashed.
    fn after_crash(recovery: Recovery) -> Recovery {
        let root = recovery.root.clone();
        drop(recovery);
        Recovery::new(root)
    }

    fn only_entry(recovery: &Recovery) -> Entry {
        let mut entries = recovery.list().unwrap();
        assert_eq!(entries.len(), 1);
        entries.remove(0)
    }

    #[test]
    fn unsaved_work_is_found_after_a_crash() {
        let dir = TempDir::new("recovery-crash");
        let recovery = Recovery::new(dir.0.clone());
        assert_eq!(recovery.list().unwrap(), []);
        recovery.start("main", about("şişe"));
        append(&recovery, 0, 0, &["{\"a\":1}", "{\"ad\":\"küp\"}"]);
        append(&recovery, 0, 2, &["3"]);

        let next = after_crash(recovery);
        let entry = only_entry(&next);
        assert_eq!(entry.about, about("şişe"));
        assert!(!entry.has_autosave);
        assert!(entry.saved_at > 1_700_000_000_000);
        assert_eq!(next.autosave(&entry.id).unwrap(), None);
        assert_eq!(
            next.journal(&entry.id).unwrap(),
            ["{\"a\":1}", "{\"ad\":\"küp\"}", "3"]
        );

        next.remove(&entry.id).unwrap();
        assert_eq!(next.list().unwrap(), []);
        assert_eq!(dir.files(), [""; 0]);
    }

    #[test]
    fn an_autosave_replaces_what_came_before_it() {
        let dir = TempDir::new("recovery-autosave");
        let recovery = Recovery::new(dir.0.clone());
        recovery.start("main", about("a"));
        append(&recovery, 0, 0, &["zero"]);
        // The page counts on as soon as it hands over the autosave.
        append(&recovery, 1, 0, &["one"]);
        recovery.write_autosave("main", 1, b"first").unwrap();
        append(&recovery, 1, 1, &["two"]);
        // A late retry of something the autosave already contains.
        append(&recovery, 0, 1, &["late"]);

        let next = after_crash(recovery);
        let entry = only_entry(&next);
        assert!(entry.has_autosave);
        assert_eq!(next.autosave(&entry.id).unwrap().unwrap(), b"first");
        assert_eq!(next.journal(&entry.id).unwrap(), ["one", "two"]);
        let mut names: Vec<_> = fs::read_dir(dir.0.join(&entry.id))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        assert_eq!(
            names,
            ["about.json", "autosave-1.polyfinch", "journal-1.jsonl"]
        );
    }

    #[test]
    fn a_crash_while_writing_the_autosave_loses_nothing() {
        let dir = TempDir::new("recovery-half");
        let recovery = Recovery::new(dir.0.clone());
        recovery.start("main", about("a"));
        recovery.write_autosave("main", 1, b"first").unwrap();
        append(&recovery, 1, 0, &["one"]);
        append(&recovery, 2, 0, &["two"]);
        let id = dir
            .files()
            .into_iter()
            .find(|name| !name.ends_with(".lock"))
            .unwrap();
        fs::write(dir.0.join(&id).join("autosave-2.polyfinch.tmp"), b"sec").unwrap();

        let next = after_crash(recovery);
        assert_eq!(next.autosave(&id).unwrap().unwrap(), b"first");
        assert_eq!(next.journal(&id).unwrap(), ["one", "two"]);
    }

    #[test]
    fn two_programs_keep_their_work_apart() {
        let dir = TempDir::new("recovery-two");
        let first = Recovery::new(dir.0.clone());
        let second = Recovery::new(dir.0.clone());
        for (recovery, name) in [(&first, "first"), (&second, "second")] {
            recovery.start("main", about(name));
            append(recovery, 0, 0, &[name]);
        }
        // Both are alive, so neither has anything to recover, and neither can touch the other.
        assert_eq!(first.list().unwrap(), []);
        let ids: Vec<_> = dir
            .files()
            .into_iter()
            .filter(|name| !name.ends_with(".lock"))
            .collect();
        assert_eq!(ids.len(), 2);
        for id in &ids {
            assert_eq!(second.remove(id).unwrap_err().code, Code::InUse);
        }

        drop(first);
        let entry = only_entry(&second);
        assert_eq!(entry.about.name, "first");
        assert_eq!(second.journal(&entry.id).unwrap(), ["first"]);
        append(&second, 0, 1, &["more"]);
        let mut names: Vec<_> = after_crash(second)
            .list()
            .unwrap()
            .into_iter()
            .map(|entry| entry.about.name)
            .collect();
        names.sort();
        assert_eq!(names, ["first", "second"]);
    }

    #[test]
    fn a_reloaded_page_finds_its_own_work() {
        let dir = TempDir::new("recovery-reload");
        let recovery = Recovery::new(dir.0.clone());
        recovery.start("main", about("a"));
        append(&recovery, 0, 0, &["one"]);
        assert_eq!(recovery.list().unwrap(), []);
        recovery.release("main");
        assert_eq!(only_entry(&recovery).about.name, "a");
        let error = recovery.append("main", 0, 0, &[]).unwrap_err();
        assert_eq!(error.code, Code::NotAllowed);
    }

    #[test]
    fn saved_or_given_up_work_leaves_nothing_behind() {
        let dir = TempDir::created("recovery-clean");
        let recovery = Recovery::new(dir.0.clone());
        recovery.start("main", about("a"));
        assert_eq!(dir.files(), [""; 0]);
        append(&recovery, 0, 0, &["one"]);
        assert_eq!(dir.files().len(), 2);
        recovery.start("main", about("a"));
        assert_eq!(dir.files(), [""; 0]);
        recovery.write_autosave("main", 1, b"bytes").unwrap();
        recovery.clear("main");
        assert_eq!(dir.files(), [""; 0]);
    }

    #[test]
    fn a_folder_without_work_is_cleaned_up() {
        let dir = TempDir::new("recovery-empty");
        let recovery = Recovery::new(dir.0.clone());
        recovery.start("main", about("a"));
        append(&recovery, 0, 0, &[]);
        let next = after_crash(recovery);
        assert_eq!(dir.files().len(), 2);
        assert_eq!(next.list().unwrap(), []);
        assert_eq!(dir.files(), [""; 0]);
    }

    #[test]
    fn a_damaged_end_costs_only_the_last_line() {
        for (bytes, expected) in [
            ("one\ntwo\n".as_bytes(), true),
            (b"one\ntwo\nthr", false),
            (b"one\ntwo\n\0\0\0\0\n\0", false),
            (b"one\ntwo\n\xff\nfour\n", false),
        ] {
            let mut lines = Vec::new();
            assert_eq!(read_lines(bytes, &mut lines), expected);
            assert_eq!(lines, ["one", "two"]);
        }
    }

    #[test]
    fn lines_sent_twice_are_written_once_and_gaps_are_refused() {
        let dir = TempDir::new("recovery-twice");
        let recovery = Recovery::new(dir.0.clone());
        recovery.start("main", about("a"));
        append(&recovery, 0, 0, &["one", "two"]);
        append(&recovery, 0, 0, &["one", "two"]);
        append(&recovery, 0, 1, &["two", "three"]);
        for (first, line) in [(5, "gap"), (3, "two\nlines")] {
            assert!(recovery.append("main", 0, first, &[line.into()]).is_err());
        }
        let next = after_crash(recovery);
        let id = only_entry(&next).id;
        assert_eq!(next.journal(&id).unwrap(), ["one", "two", "three"]);
    }

    #[test]
    fn a_half_written_line_is_cut_off_before_the_next_one() {
        let dir = TempDir::created("recovery-cut");
        let mut journal = Journal::create(&dir.0, 0).unwrap();
        journal.append(0, &["one".into()]).unwrap();
        // What a full disk leaves behind.
        journal.file.write_all(b"a long half line").unwrap();
        journal.damaged = true;
        journal.append(1, &["two".into()]).unwrap();
        assert_eq!(
            fs::read(dir.0.join("journal-0.jsonl")).unwrap(),
            b"one\ntwo\n"
        );
    }

    #[test]
    fn ids_cannot_lead_out_of_the_folder() {
        let dir = TempDir::created("recovery-ids");
        fs::create_dir(dir.0.join("private")).unwrap();
        fs::write(dir.0.join("private").join("journal-0.jsonl"), "secret\n").unwrap();
        let root = dir.0.join("recovery");
        fs::create_dir(&root).unwrap();
        let recovery = Recovery::new(root);
        for id in [
            "",
            "..",
            "../private",
            r"..\private",
            "private",
            "C:",
            "1/2",
        ] {
            assert_eq!(recovery.journal(id).unwrap_err().code, Code::NotAllowed);
            assert_eq!(recovery.autosave(id).unwrap_err().code, Code::NotAllowed);
            assert_eq!(recovery.remove(id).unwrap_err().code, Code::NotAllowed);
        }
        assert_eq!(recovery.remove("12-3").unwrap_err().code, Code::NotFound);
        assert_eq!(dir.files(), ["private", "recovery"]);
        assert_eq!(recovery.list().unwrap(), []);
    }
}
