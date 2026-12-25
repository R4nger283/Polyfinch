//! The command journal: one line of JSON for everything that changes the document, in order.
//! The same start and the same lines give the same document.
//!
//! Lines are only ever added, nothing written is changed: undo is a line of its own. A journal
//! consists of sections. Each begins with a line that says which document it starts from, so
//! that it is never replayed onto another one.

use std::collections::BTreeMap;
use std::sync::Arc;

use base64::prelude::{BASE64_STANDARD, Engine};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::command::Command;
use crate::document::{Document, GroupId, ImageId, MeshId, ObjectId};
use crate::file::FileError;
use crate::file::parts::{
    Block, StoredData, StoredEdit, StoredGroup, StoredObject, pack, pack_image, unpack,
};

/// Goes up when an older program could no longer replay the lines.
pub const JOURNAL_VERSION: u64 = 1;

/// Why a journal cannot be replayed at all. The texts are for logs.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum JournalError {
    #[error("the journal has no readable beginning")]
    Unreadable,
    #[error("journal version {version} is newer than {supported}")]
    TooNew { version: u64, supported: u64 },
    #[error("the journal belongs to another document")]
    WrongDocument,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "camelCase")]
pub(crate) enum Entry {
    /// Begins a section: this file was opened.
    Open {
        journal: u64,
        app: String,
        file: String,
    },
    /// Begins a section: a document that no file holds, so it is written out here.
    New {
        journal: u64,
        app: String,
        document: Patch,
    },
    /// The document as it is at this point went into this file. Changes nothing.
    Saved {
        file: String,
    },
    /// Also for the end of dragging, which has the same effect.
    Execute {
        command: Command,
    },
    /// The last step again with other values.
    Adjust {
        command: Command,
    },
    Undo,
    Redo,
    /// The result of something that cannot be repeated from a file alone, such as taking back
    /// a step from before the last save. The replay has no history after it.
    Patch(Patch),
}

#[derive(Serialize, Deserialize)]
struct Line<E> {
    /// Counts from 0 in every section and shows when a line got lost.
    n: u64,
    #[serde(flatten)]
    entry: E,
}

/// The only part of a first line that every later version must keep.
#[derive(Deserialize)]
struct Beginning {
    journal: u64,
}

/// What differs between two documents, with everything that is needed to get from one to the
/// other.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Patch {
    last_id: u64,
    selection: Vec<ObjectId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    edit: Option<StoredEdit>,
    /// Added or changed.
    objects: Vec<StoredObject>,
    removed_objects: Vec<ObjectId>,
    /// Added or changed.
    groups: Vec<StoredGroup>,
    removed_groups: Vec<GroupId>,
    /// Added or changed.
    data: Vec<StoredData>,
    /// Ids of meshes and pictures.
    removed_data: Vec<u64>,
}

impl Patch {
    pub fn between(before: &Document, after: &Document) -> Self {
        let mut patch = Self {
            last_id: after.last_id(),
            selection: after.selection().iter().copied().collect(),
            edit: after.edit().map(StoredEdit::new),
            objects: vec![],
            removed_objects: vec![],
            groups: vec![],
            removed_groups: vec![],
            data: vec![],
            removed_data: vec![],
        };
        let difference = after.difference(before);
        for id in difference.objects {
            match (before.object(id), after.object(id)) {
                // Only entered or left the selection.
                (Ok(before), Ok(after)) if before == after => {}
                (_, Ok(object)) => patch.objects.push(StoredObject::new(id, object)),
                (_, Err(_)) => patch.removed_objects.push(id),
            }
        }
        for id in difference.groups {
            match after.group(id) {
                Ok(group) => patch.groups.push(StoredGroup::new(id, group)),
                Err(_) => patch.removed_groups.push(id),
            }
        }
        for id in difference.meshes {
            let Ok(mesh) = after.mesh(id) else {
                patch.removed_data.push(id.0);
                continue;
            };
            let (kind, content, bytes) = pack(mesh);
            patch.data.push(StoredData {
                id: id.0,
                kind: kind.to_owned(),
                content,
                buffer: BASE64_STANDARD.encode(bytes),
            });
        }
        for id in difference.images {
            let Ok(image) = after.image(id) else {
                patch.removed_data.push(id.0);
                continue;
            };
            let (kind, content, bytes) = pack_image(image);
            patch.data.push(StoredData {
                id: id.0,
                kind: kind.to_owned(),
                content,
                buffer: BASE64_STANDARD.encode(bytes),
            });
        }
        patch
    }

    pub fn applied_to(self, document: &Document) -> Result<Document, FileError> {
        let mut objects = table(document.objects());
        for id in &self.removed_objects {
            objects.remove(id).ok_or(FileError::WrongId { id: id.0 })?;
        }
        objects.extend(self.objects.into_iter().map(StoredObject::into_object));

        let mut groups = table(document.groups());
        for id in &self.removed_groups {
            groups.remove(id).ok_or(FileError::WrongId { id: id.0 })?;
        }
        groups.extend(self.groups.into_iter().map(StoredGroup::into_group));

        let mut meshes = table(document.meshes());
        let mut images = table(document.images());
        for &id in &self.removed_data {
            let mesh = meshes.remove(&MeshId(id)).map(drop);
            let gone = mesh.or_else(|| images.remove(&ImageId(id)).map(drop));
            gone.ok_or(FileError::WrongId { id })?;
        }
        for data in self.data {
            let bytes = BASE64_STANDARD.decode(&data.buffer);
            let bytes = bytes.map_err(|error| {
                FileError::unreadable("the buffer of a journal line", &error.to_string())
            })?;
            match unpack(&data, &bytes)? {
                Block::Mesh(mesh) => drop(meshes.insert(MeshId(data.id), mesh)),
                Block::Image(image) => drop(images.insert(ImageId(data.id), image)),
            }
        }
        let edit = self.edit.map(StoredEdit::into_edit);
        Document::assemble(
            objects,
            groups,
            meshes,
            images,
            self.selection,
            edit,
            self.last_id,
        )
    }
}

fn table<'a, K: Ord, V: 'a>(items: impl Iterator<Item = (K, &'a Arc<V>)>) -> BTreeMap<K, Arc<V>> {
    items.map(|(id, item)| (id, Arc::clone(item))).collect()
}

/// The section that is being written.
#[derive(Clone)]
pub(crate) struct Journal {
    next: u64,
    /// Written, but not handed over yet.
    lines: String,
}

impl Journal {
    pub fn for_file(file: &[u8]) -> Self {
        Self::beginning_with(&Entry::Open {
            journal: JOURNAL_VERSION,
            app: env!("CARGO_PKG_VERSION").to_owned(),
            file: fingerprint(file),
        })
    }

    pub fn for_new(document: &Document) -> Self {
        Self::beginning_with(&Entry::New {
            journal: JOURNAL_VERSION,
            app: env!("CARGO_PKG_VERSION").to_owned(),
            document: Patch::between(&Document::default(), document),
        })
    }

    fn beginning_with(entry: &Entry) -> Self {
        // The line before may be half written, after a crash. This one must not become its end.
        let mut journal = Self {
            next: 0,
            lines: "\n".to_owned(),
        };
        journal.record(entry);
        journal
    }

    pub fn record(&mut self, entry: &Entry) {
        let n = self.next;
        self.next += 1;
        // Should a line ever be impossible to write, its number is missing, and the replay ends
        // there instead of going on wrongly.
        if let Ok(line) = serde_json::to_string(&Line { n, entry }) {
            self.lines.push_str(&line);
            self.lines.push('\n');
        }
    }

    /// Everything recorded since the last call.
    pub fn take(&mut self) -> String {
        std::mem::take(&mut self.lines)
    }
}

/// Whether a line can hold the command. JSON has no infinite numbers, and a command may ignore
/// one that it was given.
pub(crate) fn can_hold(command: &Command) -> bool {
    // The bytes of a picture always survive, and are too many to try it out.
    if matches!(command, Command::AddImage { data, .. } if !data.as_slice().is_empty()) {
        return can_hold(&command.without_geometry());
    }
    let line = serde_json::to_string(command);
    line.is_ok_and(|line| serde_json::from_str(&line).is_ok_and(|read: Command| read == *command))
}

/// What a journal says about one document.
#[derive(Debug, PartialEq)]
pub(crate) struct Replay {
    /// The document to start from; `None` means the file.
    pub document: Option<Patch>,
    pub entries: Vec<Entry>,
    /// Lines from the first unreadable one on. What follows a gap cannot be trusted.
    pub lost: usize,
}

/// Finds what happened after `file` was opened or written, or after a new document was begun.
/// Only the last section counts: it is what the user was working on. Its beginning may be gone
/// when there is a file: the shell drops old lines once a newer copy holds what they say.
pub(crate) fn read(journal: &str, file: Option<&[u8]>) -> Result<Replay, JournalError> {
    let lines: Vec<&str> = journal
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    let beginning = |line: &&str| serde_json::from_str::<Beginning>(line).ok();
    let last_beginning = lines
        .iter()
        .enumerate()
        .rev()
        .find_map(|(index, line)| Some((index, beginning(line)?.journal)));
    let start = match last_beginning {
        Some((_, version)) if version > JOURNAL_VERSION => {
            return Err(JournalError::TooNew {
                version,
                supported: JOURNAL_VERSION,
            });
        }
        Some((index, _)) => index,
        None => 0,
    };
    let mut section: Vec<Option<Line<Entry>>> = lines[start..]
        .iter()
        .map(|line| serde_json::from_str(line).ok())
        .collect();

    // The last place where the document was the same as in the file.
    let (document, anchor) = match file.map(fingerprint) {
        None => match section.first_mut().map(Option::take) {
            Some(Some(Line {
                n,
                entry: Entry::New { document, .. },
            })) => (Some(document), (0, n)),
            Some(Some(_)) if last_beginning.is_some() => {
                return Err(JournalError::WrongDocument);
            }
            _ => return Err(JournalError::Unreadable),
        },
        Some(wanted) => {
            let files = section.iter().enumerate().filter_map(|(index, line)| {
                let line = line.as_ref()?;
                match &line.entry {
                    Entry::Open { file, .. } | Entry::Saved { file } => Some((index, line.n, file)),
                    _ => None,
                }
            });
            let files: Vec<_> = files.collect();
            if files.is_empty() && last_beginning.is_none() {
                return Err(JournalError::Unreadable);
            }
            let same = files.iter().rfind(|(_, _, file)| **file == wanted);
            let &(index, n, _) = same.ok_or(JournalError::WrongDocument)?;
            (None, (index, n))
        }
    };

    let (index, mut n) = anchor;
    let after = section.split_off(index + 1);
    let total = after.len();
    let entries: Vec<Entry> = after
        .into_iter()
        .map_while(|line| {
            n += 1;
            line.filter(|line| line.n == n)
        })
        .map(|line| line.entry)
        .collect();
    let lost = total - entries.len();
    Ok(Replay {
        document,
        entries,
        lost,
    })
}

/// Names a file by its content (64-bit FNV-1a), so a copy counts as the same file and a changed
/// one does not. Good against mix-ups, not against intent.
pub(crate) fn fingerprint(file: &[u8]) -> String {
    let hash = file.iter().fold(0xcbf2_9ce4_8422_2325_u64, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    // Replaying is tested in `session.rs`, because it needs a session.

    /// With other values, journals written before an
    /// update would no longer find their file.
    #[test]
    fn the_name_of_a_file_never_changes() {
        assert_eq!(fingerprint(b""), "cbf29ce484222325");
        assert_eq!(fingerprint(b"a"), "af63dc4c8601ec8c");
    }

    #[test]
    fn only_first_lines_have_a_version_at_the_top() {
        let document = Document::with_starting_cube().unwrap();
        let mut journal = Journal::for_new(&document);
        let command = Command::SetSelection { objects: vec![] };
        for entry in [
            Entry::Saved { file: "x".into() },
            Entry::Execute {
                command: command.clone(),
            },
            Entry::Adjust { command },
            Entry::Undo,
            Entry::Redo,
            Entry::Patch(Patch::between(&Document::default(), &document)),
        ] {
            journal.record(&entry);
        }
        let text = journal.take();
        let versions = text
            .lines()
            .filter(|line| !line.is_empty())
            .map(|line| serde_json::from_str::<Beginning>(line).is_ok());
        assert_eq!(
            versions.collect::<Vec<_>>(),
            [true, false, false, false, false, false, false]
        );
        assert_eq!(journal.take(), "");
    }

    #[test]
    fn a_patch_leads_from_one_document_to_the_other() {
        let cube = Document::with_starting_cube().unwrap();
        let mut other = cube.clone();
        other.replace_with_test_grid(3).unwrap();
        for (before, after) in [
            (&cube, &other),
            (&other, &cube),
            (&Document::default(), &cube),
            (&cube, &Document::default()),
            (&cube, &cube),
        ] {
            let patch = Patch::between(before, after);
            let json = serde_json::to_string(&patch).unwrap();
            let patch: Patch = serde_json::from_str(&json).unwrap();
            assert_eq!(&patch.applied_to(before).unwrap(), after);
        }
    }
}
