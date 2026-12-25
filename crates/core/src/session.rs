//! One open document with its history.

use std::mem;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::clip::Clip;
use crate::command::Command;
use crate::document::{Document, ImageId, MAX_ID, MeshId, ObjectId};
use crate::edit::{AreaSearch, ElementKind, Elements};
use crate::error::CoreError;
use crate::file::FileError;
use crate::journal::{self, Entry, Journal, JournalError, Patch};
use crate::screen::{ScreenArea, ScreenView};

/// How much history is kept; the oldest steps go first. At least one step always stays.
#[derive(Debug, Clone, Copy)]
pub struct HistoryLimits {
    pub steps: usize,
    /// Geometry that only the history still needs.
    pub bytes: usize,
}

impl Default for HistoryLimits {
    fn default() -> Self {
        Self {
            steps: 500,
            bytes: 256 * 1024 * 1024,
        }
    }
}

/// Why the document changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum ChangeKind {
    Execute,
    /// While dragging; not in the history yet.
    Preview,
    /// The end of dragging: the last preview became a step.
    Commit,
    Cancel,
    Undo,
    Redo,
    Adjust,
    /// Everything was replaced and the history is empty.
    Reset,
}

/// What happened, for everyone who shows or watches the document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct Change {
    pub kind: ChangeKind,
    /// The command that was carried out or taken back.
    pub command: Option<Command>,
    /// Added, removed or changed objects, including those whose geometry changed and those that
    /// entered or left the selection.
    pub changed_objects: Vec<ObjectId>,
    /// Meshes whose buffers must be read again, or that are gone.
    pub changed_meshes: Vec<MeshId>,
    /// Reference pictures whose bytes must be read again, or that are gone. Left out when there
    /// are none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(test, ts(optional, as = "Option<Vec<ImageId>>"))]
    pub changed_images: Vec<ImageId>,
}

/// What came back after a crash.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct Recovery {
    pub change: Change,
    /// Steps that were carried out again; 0 means that the file already had everything.
    pub restored: u32,
    /// Journal lines that could not be used, because one of them was damaged. One is normal: the
    /// program may stop in the middle of writing it.
    pub lost: u32,
}

/// What the undo and redo buttons and the "adjust last action" panel show.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct HistoryInfo {
    pub undo: Option<Command>,
    pub redo: Option<Command>,
    /// The last step, when its values can still be changed; or what was done after it, changed
    /// nothing and might with other values.
    pub adjustable: Option<Command>,
}

/// The command names of every step that can be taken back or repeated.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct HistorySteps {
    /// In the order in which they were made; the last one is undone first.
    pub done: Vec<&'static str>,
    /// Taken back; the first one is redone first.
    pub undone: Vec<&'static str>,
}

/// A command and the document on its other side: before it in the undo list, after it in the
/// redo list.
#[derive(Clone)]
struct Step {
    document: Document,
    command: Command,
    bytes: usize,
    /// Whether a replay of the journal makes this step too. It does not know the steps from
    /// before the last save, because it starts from the saved file.
    in_journal: bool,
}

#[derive(Clone)]
struct Preview {
    base: Document,
    command: Option<Command>,
}

/// A clone is cheap: it shares the geometry, also that of the history. Whoever wants to try
/// something out, or to do several commands or none, works on a clone.
#[derive(Clone)]
pub struct Session {
    document: Document,
    undo: Vec<Step>,
    /// How many steps were left out of the history because it got too long.
    forgotten: usize,
    redo: Vec<Step>,
    /// The last command, if it changed nothing and [`Command::stays_adjustable`]. It is no step:
    /// there is nothing to undo, and what can be redone stays. [`adjust_last`] makes one of it.
    ///
    /// [`adjust_last`]: Session::adjust_last
    idle: Option<Step>,
    preview: Option<Preview>,
    limits: HistoryLimits,
    journal: Journal,
    /// The document in the user's file, or the one a new session began with. `None` when no
    /// file of the user has what is shown.
    saved: Option<Document>,
    /// What the last [`save`] handed out, until the shell says that it is on the disk.
    ///
    /// [`save`]: Session::save
    saving: Option<Document>,
    /// Of the last [`elements_in_area`], until editing ends or the geometry changes.
    ///
    /// [`elements_in_area`]: Session::elements_in_area
    area_search: Option<Arc<AreaSearch>>,
}

impl Default for Session {
    fn default() -> Self {
        Self::new(Document::default())
    }
}

impl Session {
    pub fn new(document: Document) -> Self {
        Self::with_limits(document, HistoryLimits::default())
    }

    pub fn with_limits(document: Document, limits: HistoryLimits) -> Self {
        let journal = Journal::for_new(&document);
        Self::begin(document, limits, journal)
    }

    fn begin(document: Document, limits: HistoryLimits, journal: Journal) -> Self {
        Self {
            saved: Some(document.clone()),
            document,
            undo: vec![],
            forgotten: 0,
            redo: vec![],
            idle: None,
            preview: None,
            limits,
            journal,
            saving: None,
            area_search: None,
        }
    }

    pub fn document(&self) -> &Document {
        &self.document
    }

    /// Like [`Document::elements_in_area`], but quick when only the area is another one than the
    /// last time: a brush asks again with every movement.
    pub fn elements_in_area(
        &mut self,
        view: ScreenView,
        area: &ScreenArea,
        kind: ElementKind,
    ) -> Result<Elements, CoreError> {
        let last = self.area_search.take();
        let search = match last.filter(|last| last.fits(&self.document, &view, kind)) {
            Some(last) => last,
            None => Arc::new(AreaSearch::of(&self.document, view, kind)?),
        };
        Ok(self.area_search.insert(search).find(area))
    }

    /// Replaces the document by one that is in no file, and forgets the history. For files see
    /// [`open`].
    ///
    /// [`open`]: Session::open
    pub fn reset(&mut self, document: Document) -> Change {
        self.replace_with(Self::with_limits(document, self.limits))
    }

    fn replace_with(&mut self, other: Self) -> Change {
        let before = mem::replace(self, other).document;
        self.change(ChangeKind::Reset, None, &before)
    }

    /// Replaces the document by the one in a file and forgets the history. On an error nothing
    /// has changed.
    pub fn open(&mut self, file: &[u8]) -> Result<Change, CoreError> {
        let journal = Journal::for_file(file);
        let opened = Self::begin(Document::from_file(file)?, self.limits, journal);
        Ok(self.replace_with(opened))
    }

    /// The bytes for the user's file; `thumbnail` is a PNG. Something that is just being dragged
    /// is not part of it yet.
    ///
    /// The shell first adds [`take_journal`] to the journal, then writes the file, and calls
    /// [`mark_saved`] when that has worked. In this order a crash at any point loses nothing.
    ///
    /// [`take_journal`]: Session::take_journal
    /// [`mark_saved`]: Session::mark_saved
    pub fn save(&mut self, thumbnail: Option<&[u8]>) -> Result<Vec<u8>, CoreError> {
        let file = self.save_copy(thumbnail)?;
        self.saving = Some(self.settled().clone());
        Ok(file)
    }

    /// Like [`save`], but for a file that is not the user's, such as an automatic copy: the
    /// document does not count as saved. The journal can start from such a file too.
    ///
    /// [`save`]: Session::save
    pub fn save_copy(&mut self, thumbnail: Option<&[u8]>) -> Result<Vec<u8>, CoreError> {
        let file = self.settled().to_file(thumbnail)?;
        self.note_saved(journal::fingerprint(&file));
        Ok(file)
    }

    fn note_saved(&mut self, file: String) {
        self.journal.record(&Entry::Saved { file });
        self.leave_history_behind();
    }

    /// The last [`save`] is on the disk now. Whatever was done since then stays unsaved.
    ///
    /// [`save`]: Session::save
    pub fn mark_saved(&mut self) {
        if let Some(document) = self.saving.take() {
            self.saved = Some(document);
        }
    }

    /// The document is in no file of the user, for example because it came from an automatic
    /// copy. It counts as modified until [`mark_saved`].
    ///
    /// [`mark_saved`]: Session::mark_saved
    pub fn mark_unsaved(&mut self) {
        self.saved = None;
    }

    /// Whether the user's file lacks something. Selecting does not count, and undoing back to
    /// what was saved makes this false again. Cheap enough to ask after every change.
    pub fn is_modified(&self) -> bool {
        let saved = self.saved.as_ref();
        !saved.is_some_and(|saved| self.settled().same_model(saved))
    }

    /// Journal lines since the last call, to be added to the end of the journal. A new section
    /// begins by itself after opening, resetting and recovering.
    pub fn take_journal(&mut self) -> String {
        self.journal.take()
    }

    /// Brings back what the user had when the program stopped: `file` as it is on the disk, or
    /// `None` when the document was never saved, and everything the journal says happened after.
    /// The steps since then can be undone. On an error nothing has changed.
    pub fn recover(&mut self, file: Option<&[u8]>, journal: &str) -> Result<Recovery, CoreError> {
        let replay = journal::read(journal, file)?;
        let mut session = match (file, replay.document) {
            (Some(file), _) => {
                let document = Document::from_file(file)?;
                Self::begin(document, self.limits, Journal::for_file(file))
            }
            (None, Some(start)) => {
                let document = start.applied_to(&Document::default())?;
                Self::with_limits(document, self.limits)
            }
            (None, None) => return Err(JournalError::WrongDocument.into()),
        };
        let (mut restored, mut unused) = (0, replay.entries.len());
        for entry in replay.entries {
            let changes_something = !matches!(entry, Entry::Saved { .. });
            if session.replay(entry).is_err() {
                break;
            }
            restored += u32::from(changes_something);
            unused -= 1;
        }
        Ok(Recovery {
            change: self.replace_with(session),
            restored,
            lost: u32::try_from(replay.lost + unused).unwrap_or(u32::MAX),
        })
    }

    /// Through the same methods as the first time, so everything is in the new journal as well.
    fn replay(&mut self, entry: Entry) -> Result<(), CoreError> {
        let nothing_there = CoreError::Journal(JournalError::Unreadable);
        match entry {
            Entry::Execute { command } => self.execute(command).map(drop),
            Entry::Adjust { command } => self.adjust_last(command).map(drop),
            Entry::Undo => self.undo()?.map(drop).ok_or(nothing_there),
            Entry::Redo => self.redo()?.map(drop).ok_or(nothing_there),
            Entry::Patch(patch) => {
                let after = patch.applied_to(&self.document)?;
                let before = mem::replace(&mut self.document, after);
                self.undo.clear();
                self.redo.clear();
                self.idle = None;
                self.record_result(&before);
                Ok(())
            }
            Entry::Saved { file } => {
                self.note_saved(file);
                Ok(())
            }
            Entry::Open { .. } | Entry::New { .. } => Err(nothing_there),
        }
    }

    /// Carries a command out as one step. On an error nothing has changed.
    pub fn execute(&mut self, command: Command) -> Result<Change, CoreError> {
        self.refuse_while_dragging()?;
        let after = applied(&self.document, &command)?;
        let before = mem::replace(&mut self.document, after);
        let change = self.change(ChangeKind::Execute, Some(&command), &before);
        self.remember(before, command);
        Ok(change)
    }

    /// Shows what `command` would do, starting each time from the document before the first
    /// preview, so nothing adds up while dragging. End with [`commit`] or [`cancel`].
    ///
    /// [`commit`]: Session::commit
    /// [`cancel`]: Session::cancel
    pub fn preview(&mut self, command: Command) -> Result<Change, CoreError> {
        let after = applied(self.settled(), &command)?;
        let shown = mem::replace(&mut self.document, after);
        let change = self.change(ChangeKind::Preview, Some(&command), &shown);
        // The first preview starts from what is on the screen.
        let preview = self.preview.get_or_insert(Preview {
            base: shown,
            command: None,
        });
        preview.command = Some(command);
        Ok(change)
    }

    /// Turns the last preview into one step.
    pub fn commit(&mut self) -> Change {
        let Some(Preview { base, command }) = self.preview.take() else {
            return self.change(ChangeKind::Commit, None, &self.document.clone());
        };
        // Compared with the base: listeners learn about the step as a whole.
        let change = self.change(ChangeKind::Commit, command.as_ref(), &base);
        if let Some(command) = command {
            self.remember(base, command);
        }
        change
    }

    /// Goes back to before the first preview without leaving a trace.
    pub fn cancel(&mut self) -> Change {
        let base = match self.preview.take() {
            Some(preview) => preview.base,
            None => self.document.clone(),
        };
        let shown = mem::replace(&mut self.document, base);
        self.change(ChangeKind::Cancel, None, &shown)
    }

    /// `None` when there is nothing to undo.
    pub fn undo(&mut self) -> Result<Option<Change>, CoreError> {
        self.refuse_while_dragging()?;
        let Some(step) = self.undo.pop() else {
            return Ok(None);
        };
        self.idle = None;
        let after = mem::replace(&mut self.document, step.document);
        let change = self.change(ChangeKind::Undo, Some(&step.command), &after);
        self.record_walk(Entry::Undo, step.in_journal, &after);
        self.redo.push(Step {
            document: after,
            ..step
        });
        Ok(Some(change))
    }

    /// `None` when there is nothing to redo.
    pub fn redo(&mut self) -> Result<Option<Change>, CoreError> {
        self.refuse_while_dragging()?;
        let Some(step) = self.redo.pop() else {
            return Ok(None);
        };
        self.idle = None;
        let before = mem::replace(&mut self.document, step.document);
        let change = self.change(ChangeKind::Redo, Some(&step.command), &before);
        self.record_walk(Entry::Redo, step.in_journal, &before);
        self.push_undo(before, step.command, step.in_journal);
        Ok(Some(change))
    }

    /// Undoes several steps at once, or redoes them if `steps` is positive. Stops at the last one
    /// there is; `None` when there was none at all.
    pub fn walk(&mut self, steps: i32) -> Result<Option<Change>, CoreError> {
        let before = self.document.clone();
        let mut last = None;
        for _ in 0..steps.unsigned_abs() {
            let change = match steps {
                ..0 => self.undo()?,
                _ => self.redo()?,
            };
            if change.is_none() {
                break;
            }
            last = change;
        }
        // For listeners it is one change.
        Ok(last.map(|change| self.change(change.kind, change.command.as_ref(), &before)))
    }

    /// What can be put into this document or another one with [`Command::PasteObjects`].
    pub fn copy(&self, objects: &[ObjectId]) -> Result<Clip, CoreError> {
        if objects.is_empty() {
            return Err(CoreError::NothingSelected);
        }
        for &id in objects {
            self.document.object(id)?;
        }
        Ok(self
            .document
            .part(&objects.iter().copied().collect())
            .into())
    }

    /// Does what the last step did once more, now with what is selected. After copying something
    /// to the side it makes a row of copies. While an object is edited, only what was done to its
    /// parts counts: adding or deleting whole objects once more would end the editing.
    pub fn repeat_last(&mut self) -> Result<Change, CoreError> {
        let editing = self.document.edit().is_some();
        let steps = self.undo.iter().rev();
        let last = steps.clone().find(|step| !step.command.is_selection());
        let last = last
            .filter(|step| !editing || step.command.needs_editing())
            .ok_or(CoreError::NothingToRepeat)?;
        let command = last.command.again(&last.document, &self.document)?;
        self.execute(command)
    }

    /// Repeats the last step with other values. It stays one step.
    pub fn adjust_last(&mut self, command: Command) -> Result<Change, CoreError> {
        self.refuse_while_dragging()?;
        let was_idle = self.idle.is_some();
        let last = self.idle.as_ref().or(self.undo.last());
        let last = last
            .filter(|step| step.command.name() == command.name() && is_adjustable(&command))
            .ok_or(CoreError::NotAdjustable(command.name()))?;
        let after = match applied(&last.document, &command) {
            // Its numbers can be turned down until nothing is left of it, and up again.
            Err(CoreError::NothingChanges) => last.document.clone(),
            result => result?,
        };
        let shown = mem::replace(&mut self.document, after);
        let change = self.change(ChangeKind::Adjust, Some(&command), &shown);
        let Some(step) = self.idle.take().or_else(|| self.undo.pop()) else {
            return Ok(change);
        };
        let in_journal = self.record_adjustment(&step, &shown, &command);
        let is_idle =
            command.stays_adjustable() && self.document.difference(&step.document).is_empty();
        if !(was_idle && is_idle || command.is_selection()) {
            self.redo.clear();
        }
        if is_idle {
            self.idle = Some(Step {
                command,
                in_journal,
                ..step
            });
        } else {
            self.push_undo(step.document, command, in_journal);
        }
        Ok(change)
    }

    pub fn history(&self) -> HistoryInfo {
        let last = |steps: &[Step]| steps.last().map(|step| step.command.clone());
        let undo = last(&self.undo);
        let idle = self.idle.as_ref().map(|step| step.command.clone());
        HistoryInfo {
            adjustable: idle.or(undo.clone().filter(is_adjustable)),
            undo,
            redo: last(&self.redo),
        }
    }

    /// How many steps led here, also those that the history no longer has. Goes down with undo.
    pub fn depth(&self) -> usize {
        self.forgotten + self.undo.len()
    }

    pub fn steps(&self) -> HistorySteps {
        let name = |step: &Step| step.command.name();
        HistorySteps {
            done: self.undo.iter().map(name).collect(),
            undone: self.redo.iter().rev().map(name).collect(),
        }
    }

    /// The document without what is just being dragged.
    pub fn settled(&self) -> &Document {
        self.preview.as_ref().map_or(&self.document, |p| &p.base)
    }

    fn refuse_while_dragging(&self) -> Result<(), CoreError> {
        match self.preview {
            Some(_) => Err(CoreError::Busy),
            None => Ok(()),
        }
    }

    /// Adds the step from `before` to the current document, if there is any difference.
    fn remember(&mut self, before: Document, command: Command) {
        let in_journal = self.record_command(&before, &command);
        if self.document.difference(&before).is_empty() {
            if command.stays_adjustable() {
                self.idle = Some(Step {
                    document: before,
                    command,
                    bytes: 0,
                    in_journal,
                });
            }
            return;
        }
        self.idle = None;
        if command.is_selection() {
            // Clicking around must not bury the real steps, nor take away what can be redone.
            // Beginning and ending to edit are steps of their own, and so is searching: it needs
            // what was selected before, and undoing it must not undo the clicks as well.
            let edited = |document: &Document| document.edit().map(|edit| edit.object);
            let now = edited(&self.document);
            let is_click = |command: &Command| command.is_selection() && !command.is_search();
            let last = self.undo.last_mut().filter(|step| {
                is_click(&step.command)
                    && is_click(&command)
                    && edited(&step.document) == now
                    && edited(&before) == now
            });
            if let Some(last) = last {
                last.command = command;
                return;
            }
        } else {
            self.redo.clear();
        }
        self.push_undo(before, command, in_journal);
    }

    /// Answers whether a replay makes the same step.
    fn record_command(&mut self, before: &Document, command: &Command) -> bool {
        let can_hold = journal::can_hold(command);
        if can_hold {
            let command = command.clone();
            self.journal.record(&Entry::Execute { command });
        } else {
            self.record_result(before);
        }
        can_hold
    }

    /// `step` is the one that was replaced, `shown` the document it had led to.
    fn record_adjustment(&mut self, step: &Step, shown: &Document, command: &Command) -> bool {
        if step.in_journal && journal::can_hold(command) {
            let command = command.clone();
            self.journal.record(&Entry::Adjust { command });
            return true;
        }
        // A replay does not have that step, so it gets the document from before it and then
        // carries the command out as a new one. Without effect that makes no step, or even fails.
        let back = Patch::between(shown, &step.document);
        self.journal.record(&Entry::Patch(back));
        self.leave_history_behind();
        !self.document.difference(&step.document).is_empty()
            && self.record_command(&step.document, command)
    }

    fn record_walk(&mut self, entry: Entry, in_journal: bool, before: &Document) {
        if in_journal {
            self.journal.record(&entry);
        } else {
            self.record_result(before);
        }
    }

    /// For what a replay cannot repeat: writes down how the document looks now.
    fn record_result(&mut self, before: &Document) {
        let patch = Patch::between(before, &self.document);
        self.journal.record(&Entry::Patch(patch));
        self.leave_history_behind();
    }

    /// From here on a replay does not know the steps that were made so far.
    fn leave_history_behind(&mut self) {
        let steps = self.undo.iter_mut().chain(&mut self.redo);
        for step in steps.chain(&mut self.idle) {
            step.in_journal = false;
        }
    }

    fn push_undo(&mut self, before: Document, command: Command, in_journal: bool) {
        self.undo.push(Step {
            bytes: before.bytes_beyond(&self.document),
            document: before,
            command,
            in_journal,
        });
        let mut bytes: usize = self.undo.iter().map(|step| step.bytes).sum();
        let mut surplus = 0;
        while self.undo.len() - surplus > 1
            && (self.undo.len() - surplus > self.limits.steps || bytes > self.limits.bytes)
        {
            bytes -= self.undo[surplus].bytes;
            surplus += 1;
        }
        self.undo.drain(..surplus);
        self.forgotten += surplus;
    }

    /// To be called after everything that changes the document.
    fn change(&mut self, kind: ChangeKind, command: Option<&Command>, before: &Document) -> Change {
        self.area_search
            .take_if(|search| !search.is_current(&self.document));
        let difference = self.document.difference(before);
        Change {
            kind,
            command: command.cloned(),
            changed_objects: difference.objects,
            changed_meshes: difference.meshes,
            changed_images: difference.images,
        }
    }
}

fn is_adjustable(command: &Command) -> bool {
    !command.is_selection() || command.is_search()
}

fn applied(document: &Document, command: &Command) -> Result<Document, CoreError> {
    let mut copy = document.clone();
    command.apply(&mut copy)?;
    // Only a manipulated file can begin with ids as high as that. What is added then could be
    // saved, but the file could not be opened any more.
    if copy.last_id() > MAX_ID {
        return Err(FileError::WrongId { id: copy.last_id() }.into());
    }
    Ok(copy)
}

#[cfg(test)]
mod tests {
    use std::sync::Weak;

    use super::*;
    use crate::edit::SelectHow;
    use crate::frames::Around;
    use crate::screen::tests::{brush, flat_view};
    use crate::shapes::Shape;

    fn add(size: f32) -> Command {
        Command::AddObject {
            shape: Shape::Cube { size },
            position: [0.0; 3],
        }
    }

    fn shift(id: ObjectId, x: f32) -> Command {
        Command::MoveObjects {
            objects: vec![id],
            offset: [x, 0.0, 0.0],
        }
    }

    fn select(ids: &[ObjectId]) -> Command {
        Command::SetSelection {
            objects: ids.to_vec(),
        }
    }

    fn session() -> (Session, ObjectId) {
        let document = Document::with_starting_cube().unwrap();
        let id = document.object_infos().unwrap()[0].id;
        (Session::new(document), id)
    }

    fn x_of(session: &Session, id: ObjectId) -> f32 {
        session.document().object(id).unwrap().transform.position[0]
    }

    #[test]
    fn undo_and_redo_walk_through_the_steps() {
        let (mut session, id) = session();
        let start = session.document().clone();
        session.execute(shift(id, 1.0)).unwrap();
        session.execute(shift(id, 1.0)).unwrap();
        let end = session.document().clone();

        let change = session.undo().unwrap().unwrap();
        assert_eq!((change.kind, x_of(&session, id)), (ChangeKind::Undo, 1.0));
        assert_eq!(change.changed_objects, [id]);
        assert_eq!(change.changed_meshes, []);
        session.undo().unwrap().unwrap();
        assert_eq!(session.document(), &start);
        assert_eq!(session.undo().unwrap(), None);

        session.redo().unwrap().unwrap();
        session.redo().unwrap().unwrap();
        assert_eq!(session.document(), &end);
        assert_eq!(session.redo().unwrap(), None);
    }

    #[test]
    fn several_steps_are_walked_at_once() {
        let (mut session, id) = session();
        let start = session.document().clone();
        session.execute(select(&[id])).unwrap();
        for x in 1..=4 {
            session.execute(shift(id, x as f32)).unwrap();
        }
        let steps = session.steps();
        assert_eq!((steps.done.len(), steps.undone.len()), (5, 0));
        let change = session.walk(-3).unwrap().unwrap();
        assert_eq!((change.kind, x_of(&session, id)), (ChangeKind::Undo, 1.0));
        assert_eq!(change.command, Some(shift(id, 2.0)));
        assert_eq!(change.changed_objects, [id]);
        let steps = session.steps();
        assert_eq!(steps.done, ["selection.set", "object.move"]);
        assert_eq!(steps.undone, ["object.move"; 3]);

        session.walk(2).unwrap().unwrap();
        assert_eq!(x_of(&session, id), 6.0);
        // Farther than there are steps.
        session.walk(-9).unwrap().unwrap();
        assert_eq!(session.document(), &start);
        assert_eq!(session.walk(-1).unwrap(), None);
        assert_eq!(session.walk(0).unwrap(), None);
    }

    #[test]
    fn a_new_step_ends_what_could_be_redone_but_a_selection_does_not() {
        let (mut session, id) = session();
        session.execute(shift(id, 1.0)).unwrap();
        session.undo().unwrap();
        session.execute(select(&[id])).unwrap();
        assert_eq!(session.history().redo, Some(shift(id, 1.0)));
        session.redo().unwrap().unwrap();
        assert_eq!(x_of(&session, id), 1.0);

        session.undo().unwrap();
        session.execute(shift(id, 5.0)).unwrap();
        assert_eq!(session.history().redo, None);
    }

    #[test]
    fn a_failed_command_changes_nothing() {
        let (mut session, id) = session();
        session.execute(shift(id, 1.0)).unwrap();
        let (document, history) = (session.document().clone(), session.history());
        // The first object could be moved, the second does not exist.
        let command = Command::MoveObjects {
            objects: vec![id, ObjectId(99)],
            offset: [1.0; 3],
        };
        let missing = CoreError::ObjectNotFound(ObjectId(99));
        assert_eq!(session.execute(command.clone()), Err(missing.clone()));
        assert_eq!(session.preview(command.clone()), Err(missing.clone()));
        assert_eq!(session.adjust_last(command), Err(missing));
        assert_eq!(session.document(), &document);
        assert_eq!(session.history(), history);
        assert!(
            session.execute(shift(id, 1.0)).is_ok(),
            "not stuck in a preview"
        );
    }

    #[test]
    fn a_command_without_effect_leaves_no_step() {
        let (mut session, id) = session();
        let change = session.execute(shift(id, 0.0)).unwrap();
        assert!(change.changed_objects.is_empty());
        assert_eq!(session.history().undo, None);
    }

    fn by_angle(id: ObjectId, angle: f32) -> Command {
        let objects = vec![id];
        Command::SmoothByAngle { objects, angle }
    }

    #[test]
    fn an_angle_that_changes_nothing_can_be_adjusted_until_it_does() {
        let (mut session, id) = session();
        session.execute(by_angle(id, 0.5)).unwrap();
        session.execute(shift(id, 1.0)).unwrap();
        session.execute(shift(id, 1.0)).unwrap();
        session.undo().unwrap().unwrap();
        let shifted = session.document().clone();
        let before = session.history();

        session.execute(by_angle(id, 0.5)).unwrap();
        let after = session.history();
        assert_eq!(after.adjustable, Some(by_angle(id, 0.5)));
        // There is nothing to take back, and what was taken back is still there.
        assert_eq!((after.undo, after.redo), (before.undo, before.redo));
        session.adjust_last(by_angle(id, 0.6)).unwrap();
        assert_eq!(session.history().adjustable, Some(by_angle(id, 0.6)));
        assert_eq!((session.depth(), session.steps().undone.len()), (2, 1));

        // The first angle with an effect makes the step, and the next one belongs to it.
        for angle in [2.0, 2.5] {
            let change = session.adjust_last(by_angle(id, angle)).unwrap();
            assert_eq!(change.changed_meshes.len(), 1);
            assert_eq!((session.depth(), session.steps().undone.len()), (3, 0));
            assert_eq!(session.history().undo, Some(by_angle(id, angle)));
        }
        // Back to one without: the step is gone again, and comes back with the next.
        session.adjust_last(by_angle(id, 0.5)).unwrap();
        assert_eq!((session.depth(), session.document()), (2, &shifted));
        assert_eq!(session.history().adjustable, Some(by_angle(id, 0.5)));
        session.adjust_last(by_angle(id, 2.0)).unwrap();
        let mut other = Session::default();
        let journal = session.take_journal();
        assert_eq!(other.recover(None, &journal).unwrap().lost, 0);
        assert_eq!(other.document(), session.document());
        assert_eq!(other.depth(), 3);
        session.undo().unwrap().unwrap();
        assert_eq!(session.document(), &shifted);
        assert_eq!(session.history().adjustable, Some(shift(id, 1.0)));

        // It is over with the next step, whatever that is.
        let steps: [fn(&mut Session, ObjectId); 4] = [
            |session, id| drop(session.execute(shift(id, 1.0)).unwrap()),
            |session, id| drop(session.execute(select(&[id])).unwrap()),
            |session, _| drop(session.undo().unwrap().unwrap()),
            |session, id| {
                session.preview(shift(id, 1.0)).unwrap();
                session.commit();
            },
        ];
        for step in steps {
            session.execute(select(&[])).unwrap();
            session.execute(by_angle(id, 0.5)).unwrap();
            assert_eq!(session.history().adjustable, Some(by_angle(id, 0.5)));
            step(&mut session, id);
            assert_ne!(session.history().adjustable, Some(by_angle(id, 0.5)));
        }
    }

    #[test]
    fn selecting_again_and_again_is_one_step() {
        let (mut session, id) = session();
        session.execute(add(1.0)).unwrap();
        let after_add = session.document().clone();
        for ids in [&[][..], &[id], &[]] {
            session.execute(select(ids)).unwrap();
        }
        session.undo().unwrap();
        assert_eq!(session.document(), &after_add);
    }

    #[test]
    fn undo_brings_the_selection_back() {
        let (mut session, id) = session();
        session.execute(select(&[id])).unwrap();
        session
            .execute(Command::DeleteObjects { objects: vec![id] })
            .unwrap();
        assert!(session.document().selection().is_empty());
        let change = session.undo().unwrap().unwrap();
        assert_eq!(session.document().selection(), &[id].into());
        assert_eq!(change.changed_objects, [id]);
        assert_eq!(change.changed_meshes.len(), 1);
    }

    #[test]
    fn dragging_does_not_add_up_and_becomes_one_step() {
        let (mut session, id) = session();
        for x in [1.0, 2.0, 3.0] {
            session.preview(shift(id, x)).unwrap();
            assert_eq!(x_of(&session, id), x);
        }
        assert_eq!(session.history().undo, None);
        assert_eq!(session.execute(shift(id, 1.0)), Err(CoreError::Busy));
        assert_eq!(session.undo(), Err(CoreError::Busy));

        let change = session.commit();
        assert_eq!(change.command, Some(shift(id, 3.0)));
        assert_eq!(change.changed_objects, [id]);
        session.undo().unwrap().unwrap();
        assert_eq!(x_of(&session, id), 0.0);
        assert_eq!(session.history().undo, None);
    }

    #[test]
    fn cancelling_leaves_no_trace() {
        let (mut session, id) = session();
        let before = session.document().clone();
        session.preview(shift(id, 1.0)).unwrap();
        // The last good preview stays when a later one is impossible.
        session.preview(shift(id, f32::NAN)).unwrap_err();
        assert_eq!(x_of(&session, id), 1.0);
        assert_eq!(session.cancel().changed_objects, [id]);
        assert_eq!(session.document(), &before);
        assert_eq!(session.history().undo, None);
        // Harmless without a drag.
        assert!(session.cancel().changed_objects.is_empty());
        assert!(session.commit().changed_objects.is_empty());
    }

    #[test]
    fn the_last_step_can_be_adjusted_and_keeps_its_ids() {
        let (mut session, _) = session();
        session.execute(add(1.0)).unwrap();
        let ids = session.document().selection().clone();
        for size in [2.0, 3.0] {
            session.adjust_last(add(size)).unwrap();
        }
        assert_eq!(session.document().selection(), &ids);
        let infos = session.document().object_infos().unwrap();
        assert_eq!((infos.len(), infos[1].size), (2, [3.0; 3]));
        assert_eq!(session.history().adjustable, Some(add(3.0)));
        session.undo().unwrap().unwrap();
        assert_eq!(session.history().undo, None);
    }

    #[test]
    fn only_the_same_kind_of_step_can_be_adjusted() {
        let (mut session, id) = session();
        let refused = Err(CoreError::NotAdjustable("object.move"));
        assert_eq!(session.adjust_last(shift(id, 1.0)), refused);
        session.execute(add(1.0)).unwrap();
        assert_eq!(session.adjust_last(shift(id, 1.0)), refused);
        session.execute(select(&[id])).unwrap();
        assert_eq!(session.history().adjustable, None);
        assert!(session.adjust_last(select(&[])).is_err());
    }

    #[test]
    fn old_steps_are_dropped_by_number_and_by_size() {
        let document = Document::with_starting_cube().unwrap();
        let id = document.object_infos().unwrap()[0].id;
        let count = |session: &mut Session| std::iter::from_fn(|| session.undo().unwrap()).count();

        let limits = HistoryLimits {
            steps: 3,
            ..HistoryLimits::default()
        };
        let mut session = Session::with_limits(document.clone(), limits);
        for _ in 0..10 {
            session.execute(shift(id, 1.0)).unwrap();
        }
        assert_eq!(count(&mut session), 3);
        assert_eq!(x_of(&session, id), 7.0);

        // Moving keeps no geometry alive; changing the shape does, about 300 KB each time.
        let limits = HistoryLimits {
            bytes: 1024 * 1024,
            ..HistoryLimits::default()
        };
        let mut session = Session::with_limits(document, limits);
        for _ in 0..50 {
            session.execute(shift(id, 1.0)).unwrap();
        }
        assert_eq!(session.undo.len(), 50);
        for _ in 0..10 {
            let shape = Shape::Plane {
                size: 1.0,
                segments: 100,
            };
            session
                .execute(Command::AddObject {
                    shape,
                    position: [0.0; 3],
                })
                .unwrap();
            let objects = session.document().selection().iter().copied().collect();
            session.execute(Command::DeleteObjects { objects }).unwrap();
        }
        assert!(
            (2..10).contains(&session.undo.len()),
            "{}",
            session.undo.len()
        );
    }

    #[test]
    fn a_reset_forgets_everything() {
        let (mut session, id) = session();
        session.execute(shift(id, 1.0)).unwrap();
        let change = session.reset(Document::default());
        assert_eq!(
            (change.kind, change.changed_objects),
            (ChangeKind::Reset, vec![id])
        );
        assert_eq!(session.history().undo, None);
    }

    /// Small fixed random numbers (a linear congruential generator), so that failures repeat.
    struct Dice(u64);
    impl Dice {
        fn below(&mut self, limit: usize) -> usize {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (self.0 >> 33) as usize % limit
        }
    }

    fn random_command(dice: &mut Dice, document: &Document) -> Command {
        let all: Vec<ObjectId> = document
            .object_infos()
            .unwrap()
            .iter()
            .map(|o| o.id)
            .collect();
        let some: Vec<ObjectId> = all.iter().copied().filter(|_| dice.below(2) == 0).collect();
        let value = dice.below(9) as f32 / 4.0 - 1.0;
        let axis = [value, 1.0, 0.5];
        match dice.below(11) {
            0 | 1 => add(value.abs() + 0.5),
            2 => Command::DeleteObjects { objects: some },
            3 if all.len() < 20 => Command::DuplicateObjects {
                objects: some,
                offset: axis,
                linked: value > 0.0,
            },
            4 => Command::RotateObjects {
                objects: some,
                axis,
                angle: value,
                pivot: axis,
                around: Around::Pivot,
                axes: None,
                axes_of: None,
            },
            5 => Command::ResizeObjects {
                objects: some,
                factor: axis,
                pivot: axis,
                around: Around::Pivot,
                axes: None,
                axes_of: None,
            },
            6 => Command::SetVisible {
                objects: some,
                visible: value > 0.0,
            },
            7 => Command::DropToGround { objects: some },
            8 => select(&some),
            // Often it changes nothing the second time.
            9 => Command::SmoothByAngle {
                objects: some,
                angle: value.abs() + 1.0,
            },
            _ => Command::MoveObjects {
                objects: some,
                offset: axis,
            },
        }
    }

    #[test]
    fn any_mix_of_steps_can_be_undone_and_redone_completely() {
        for seed in 0..40 {
            let mut dice = Dice(seed);
            let (mut session, _) = session();
            let start = session.document().clone();
            let mut refused = 0;
            for _ in 0..120 {
                let before = session.document().clone();
                let command = random_command(&mut dice, &before);
                let dragged = dice.below(4) == 0;
                let result = if dragged {
                    let first = session.preview(command.clone()).map(|_| ());
                    let _ = session.preview(random_command(&mut dice, &before));
                    let second = session.preview(command);
                    if dice.below(3) == 0 {
                        session.cancel();
                        assert_eq!(session.document(), &before);
                    } else {
                        session.commit();
                    }
                    first.and(second.map(|_| ()))
                } else {
                    let result = session.execute(command).map(|_| ());
                    if result.is_err() {
                        assert_eq!(session.document(), &before);
                    }
                    result
                };
                refused += usize::from(result.is_err());
                // Every object has its mesh, and every selected object exists.
                let document = session.document();
                document.object_infos().unwrap();
                assert!(
                    document
                        .selection()
                        .iter()
                        .all(|&id| document.object(id).is_ok())
                );
            }
            assert!(refused < 100, "seed {seed}: the test hardly does anything");

            let end = session.document().clone();
            while session.undo().unwrap().is_some() {}
            assert_eq!(session.document(), &start, "seed {seed}");
            while session.redo().unwrap().is_some() {}
            assert_eq!(session.document(), &end, "seed {seed}");
        }
    }

    fn undo_all(session: &mut Session) -> usize {
        std::iter::from_fn(|| session.undo().unwrap()).count()
    }

    #[test]
    fn unsaved_changes_are_known() {
        let (mut session, id) = session();
        assert!(!session.is_modified(), "nothing done yet");
        session.execute(shift(id, 1.0)).unwrap();
        assert!(session.is_modified());

        let file = session.save(None).unwrap();
        assert!(session.is_modified(), "not on the disk yet");
        // Done while the disk was still writing, so not in the file.
        session.execute(shift(id, 1.0)).unwrap();
        session.mark_saved();
        assert!(session.is_modified());
        session.undo().unwrap();
        assert!(!session.is_modified(), "back to what was saved");
        session.undo().unwrap();
        assert!(session.is_modified(), "before what was saved");
        session.redo().unwrap();
        assert!(!session.is_modified());

        session.execute(select(&[id])).unwrap();
        assert!(!session.is_modified(), "selecting is no change");
        session.preview(shift(id, 1.0)).unwrap();
        assert!(!session.is_modified(), "dragging may still be cancelled");
        session.commit();
        assert!(session.is_modified());

        // An automatic copy is not the user's file.
        session.save_copy(None).unwrap();
        session.mark_saved();
        assert!(session.is_modified());
        session.open(&file).unwrap();
        assert!(!session.is_modified());
        assert_eq!(session.history().undo, None);
    }

    #[test]
    fn a_save_that_failed_or_was_overtaken_marks_nothing() {
        let (mut session, id) = session();
        session.execute(shift(id, 1.0)).unwrap();
        let file = session.save(None).unwrap();
        session.open(&file).unwrap();
        session.execute(shift(id, 1.0)).unwrap();
        // Belongs to the document from before `open`.
        session.mark_saved();
        assert!(session.is_modified());
    }

    #[test]
    fn a_file_saved_while_dragging_has_the_state_from_before() {
        let (mut session, id) = session();
        let before = session.document().clone();
        session.preview(shift(id, 1.0)).unwrap();
        let file = session.save(None).unwrap();
        assert_eq!(Document::from_file(&file).unwrap(), before);
        session.commit();
        let mut other = Session::default();
        other.recover(Some(&file), &session.take_journal()).unwrap();
        assert_eq!(x_of(&other, id), 1.0);
    }

    #[test]
    fn a_damaged_file_leaves_the_open_document_alone() {
        let (mut session, id) = session();
        session.execute(shift(id, 1.0)).unwrap();
        let journal = session.take_journal();
        let (document, history) = (session.document().clone(), session.history());
        assert!(session.open(b"PK").is_err());
        assert!(session.recover(Some(b"PK"), &journal).is_err());
        assert!(session.recover(None, "").is_err());
        assert_eq!(session.document(), &document);
        assert_eq!(session.history(), history);
        assert_eq!(session.take_journal(), "");
        assert!(session.is_modified());
    }

    #[test]
    fn work_that_was_never_saved_comes_back_with_its_history() {
        let (mut session, id) = session();
        let start = session.document().clone();
        session.execute(add(2.0)).unwrap();
        session.adjust_last(add(3.0)).unwrap();
        for x in [1.0, 2.0] {
            session.preview(shift(id, x)).unwrap();
        }
        session.commit();
        session.preview(shift(id, 9.0)).unwrap();
        session.cancel();
        session.execute(shift(id, 1.0)).unwrap();
        session.undo().unwrap();
        let journal = session.take_journal();
        assert!(
            !journal.contains("9.0"),
            "previews are not recorded: {journal}"
        );

        let mut other = Session::default();
        let recovery = other.recover(None, &journal).unwrap();
        assert_eq!((recovery.restored, recovery.lost), (5, 0));
        assert_eq!(recovery.change.kind, ChangeKind::Reset);
        assert_eq!(other.document(), session.document());
        assert_eq!(other.history(), session.history());
        assert!(other.is_modified());
        assert_eq!(undo_all(&mut other), 2);
        assert_eq!(other.document(), &start);
        assert!(!other.is_modified());
    }

    /// The journal starts from the saved file, which does not have the steps from before.
    #[test]
    fn steps_from_before_the_save_can_be_taken_back_and_adjusted() {
        let recovered = |session: &mut Session, file: &[u8]| {
            let mut other = Session::default();
            let journal = session.take_journal();
            let recovery = other.recover(Some(file), &journal).unwrap();
            assert_eq!(recovery.lost, 0);
            assert_eq!(other.document(), session.document());
            journal
        };
        let prepared = || {
            let (mut session, id) = session();
            session.execute(shift(id, 1.0)).unwrap();
            session.execute(add(1.0)).unwrap();
            let file = session.save(None).unwrap();
            (session, id, file)
        };

        let (mut session, id, file) = prepared();
        undo_all(&mut session);
        let journal = recovered(&mut session, &file);
        // What could be undone there does not lead anywhere from here.
        let mut other = Session::default();
        other.recover(Some(&file), &journal).unwrap();
        assert_eq!((undo_all(&mut other), x_of(&other, id)), (0, 0.0));

        // The undone cube comes back with its geometry, which the file does not have.
        let (mut session, id, _) = prepared();
        session.undo().unwrap();
        let file = session.save(None).unwrap();
        session.redo().unwrap();
        session.execute(shift(id, 1.0)).unwrap();
        recovered(&mut session, &file);

        // Dragging a slider: only the first adjustment has to go around the missing step.
        let (mut session, _, file) = prepared();
        for size in [2.0, 3.0, 4.0] {
            session.adjust_last(add(size)).unwrap();
        }
        let journal = recovered(&mut session, &file);
        let count = |what: &str| journal.matches(&format!(r#""do":"{what}""#)).count();
        assert_eq!((count("patch"), count("adjust")), (1, 2), "{journal}");

        // Adjusted to nothing: the step stays here, but a replay makes none.
        let (mut session, id) = self::session();
        session.execute(shift(id, 1.0)).unwrap();
        let file = session.save(None).unwrap();
        session.adjust_last(shift(id, 0.0)).unwrap();
        session.undo().unwrap();
        session.redo().unwrap();
        session.execute(add(1.0)).unwrap();
        recovered(&mut session, &file);
    }

    #[test]
    fn a_command_that_json_cannot_hold_is_recorded_by_its_result() {
        let mut session = Session::default();
        let shape = Shape::Plane {
            size: 1.0,
            segments: 1,
        };
        let position = [0.0; 3];
        session
            .execute(Command::AddObject { shape, position })
            .unwrap();
        let object = *session.document().selection().first().unwrap();
        // The plane is flat along Z, so the third number is not even looked at.
        let size = [2.0, 3.0, f32::INFINITY];
        session.execute(Command::SetSize { object, size }).unwrap();
        session.execute(shift(object, 1.0)).unwrap();
        session.undo().unwrap();
        session.undo().unwrap();
        session.redo().unwrap();
        let mut other = Session::default();
        let recovery = other.recover(None, &session.take_journal()).unwrap();
        assert_eq!(recovery.lost, 0);
        assert_eq!(other.document(), session.document());
    }

    #[test]
    fn a_journal_is_only_replayed_onto_its_own_file() {
        let wrong = Err(CoreError::Journal(JournalError::WrongDocument));
        let (mut session, id) = session();
        session.execute(shift(id, 1.0)).unwrap();
        let first = session.save(None).unwrap();
        session.execute(shift(id, 1.0)).unwrap();
        let second = session.save(None).unwrap();
        session.execute(shift(id, 1.0)).unwrap();
        let mut journal = session.take_journal();

        let mut other = Session::default();
        let stranger = Document::with_starting_cube()
            .unwrap()
            .to_file(None)
            .unwrap();
        assert_eq!(other.recover(Some(&stranger), &journal), wrong);
        // Older files work as well, in case the last one did not reach the disk.
        for (file, restored) in [(Some(&second), 1), (Some(&first), 2), (None, 3)] {
            let recovery = other.recover(file.map(|f| &f[..]), &journal).unwrap();
            assert_eq!((recovery.restored, recovery.lost), (restored, 0));
            assert_eq!(x_of(&other, id), 3.0);
        }

        // Another file was opened after that: the old document is no longer what the user had.
        session.open(&stranger).unwrap();
        session.execute(shift(id, -1.0)).unwrap();
        journal += &session.take_journal();
        assert_eq!(other.recover(Some(&second), &journal), wrong);
        assert_eq!(other.recover(None, &journal), wrong);
        other.recover(Some(&stranger), &journal).unwrap();
        assert_eq!(x_of(&other, id), -1.0);
    }

    /// Repeats the command with other values, as the "adjust last action" panel does.
    fn adjusted(dice: &mut Dice, command: Command) -> Command {
        let value = dice.below(9) as f32 / 4.0;
        match command {
            Command::AddObject { .. } => add(value + 0.25),
            Command::MoveObjects { objects, .. } => Command::MoveObjects {
                objects,
                offset: [value, 0.0, 0.0],
            },
            Command::SmoothByAngle { objects, .. } => Command::SmoothByAngle {
                objects,
                angle: value + 1.0,
            },
            other => other,
        }
    }

    /// One random thing that a user can do.
    fn random_step(dice: &mut Dice, session: &mut Session) {
        let before = session.document().clone();
        let command = random_command(dice, &before);
        match dice.below(12) {
            0..=2 => drop(session.undo().unwrap()),
            3 | 4 => drop(session.redo().unwrap()),
            5 => {
                if let Some(last) = session.history().adjustable {
                    let _ = session.adjust_last(adjusted(dice, last));
                }
            }
            6 | 7 => {
                let _ = session.preview(command);
                let _ = session.preview(random_command(dice, &before));
                if dice.below(3) == 0 {
                    session.cancel();
                } else {
                    session.commit();
                }
            }
            _ => drop(session.execute(command)),
        }
    }

    #[test]
    fn any_mix_of_steps_comes_back_from_the_journal() {
        let mut patches = 0;
        for seed in 0..60 {
            let mut dice = Dice(1000 + seed);
            // Few steps of history in some runs, so that old ones are dropped.
            let limits = HistoryLimits {
                steps: if seed % 3 == 0 { 5 } else { 500 },
                ..HistoryLimits::default()
            };
            let document = Document::with_starting_cube().unwrap();
            let mut session = Session::with_limits(document, limits);
            let mut journal = String::new();
            let mut files = vec![None];
            for _ in 0..80 {
                random_step(&mut dice, &mut session);
                if dice.below(3) == 0 {
                    journal += &session.take_journal();
                }
                if dice.below(20) == 0 {
                    files.push(Some(session.save(None).unwrap()));
                    session.mark_saved();
                }
            }
            journal += &session.take_journal();
            patches += journal.matches(r#""do":"patch""#).count();

            for file in &files {
                let file = file.as_deref();
                let mut other = Session::with_limits(Document::default(), limits);
                let recovery = other.recover(file, &journal).unwrap();
                assert_eq!(recovery.lost, 0, "seed {seed}");
                assert_eq!(other.document(), session.document(), "seed {seed}");

                // After a second crash the journal of the recovered session is as good. It is
                // added behind a line that the first crash left unfinished.
                for _ in 0..20 {
                    random_step(&mut dice, &mut other);
                }
                let longer = format!("{journal}{{\"n\":99,\"do\":\"exec{}", other.take_journal());
                let mut third = Session::with_limits(Document::default(), limits);
                let recovery = third.recover(file, &longer).unwrap();
                assert_eq!(recovery.lost, 0, "seed {seed}");
                assert_eq!(third.document(), other.document(), "seed {seed}");
            }
        }
        assert!(patches > 60, "only {patches} times back before a save");
    }

    #[test]
    fn a_journal_can_go_on_from_a_copy_without_its_beginning() {
        let (mut session, id) = session();
        session.execute(shift(id, 1.0)).unwrap();
        session.take_journal();
        let copy = session.save_copy(None).unwrap();
        session.execute(shift(id, 1.0)).unwrap();
        let journal = session.take_journal();

        let mut other = Session::default();
        let recovery = other.recover(Some(&copy), &journal).unwrap();
        assert_eq!((recovery.restored, recovery.lost), (1, 0));
        assert_eq!(x_of(&other, id), 2.0);

        let nothing = other.recover(None, &journal);
        assert_eq!(nothing, Err(CoreError::Journal(JournalError::Unreadable)));
        // A newer copy that never reached the disk: its line is in the way of nothing.
        session.save_copy(None).unwrap();
        session.execute(shift(id, 1.0)).unwrap();
        let journal = journal + &session.take_journal();
        other.recover(Some(&copy), &journal).unwrap();
        assert_eq!(x_of(&other, id), 3.0);
    }

    #[test]
    fn what_no_file_of_the_user_has_counts_as_modified() {
        let (mut session, _) = session();
        session.mark_unsaved();
        assert!(session.is_modified());
        session.save(None).unwrap();
        session.mark_saved();
        assert!(!session.is_modified());
    }

    #[test]
    fn a_journal_that_ends_anywhere_gives_back_all_whole_lines() {
        let (mut session, id) = session();
        session.execute(shift(id, 1.0)).unwrap();
        let file = session.save(None).unwrap();
        let mut journal = session.take_journal();
        // The document after each line; the journal ends where the line does.
        let mut states = vec![(journal.len(), session.document().clone())];
        let mut dice = Dice(5);
        while states.len() < 25 {
            random_step(&mut dice, &mut session);
            let lines = session.take_journal();
            if lines.lines().count() == 1 {
                journal += &lines;
                states.push((journal.len(), session.document().clone()));
            } else if !lines.is_empty() {
                panic!("one step, one line: {lines}");
            }
        }
        for length in states[0].0..=journal.len() {
            let Some(cut) = journal.get(..length) else {
                continue;
            };
            // A line that lacks only the line break is complete.
            let whole = states
                .iter()
                .rposition(|(end, _)| end - 1 <= length)
                .unwrap();
            let mut other = Session::default();
            let recovery = other.recover(Some(&file), cut).unwrap();
            assert_eq!(recovery.restored as usize, whole, "{length}");
            assert_eq!(
                recovery.lost,
                u32::from(length > states[whole].0),
                "{length}"
            );
            assert_eq!(other.document(), &states[whole].1, "{length}");
        }
    }

    #[test]
    fn nothing_is_replayed_behind_a_gap() {
        let (mut session, id) = session();
        for _ in 0..5 {
            session.execute(shift(id, 1.0)).unwrap();
        }
        let journal = session.take_journal();
        let lines: Vec<&str> = journal.lines().filter(|line| !line.is_empty()).collect();
        assert_eq!(lines.len(), 6);
        let damaged = |change: &dyn Fn(&mut Vec<String>)| {
            let mut lines = lines.iter().map(ToString::to_string).collect();
            change(&mut lines);
            let mut other = Session::default();
            let recovery = other.recover(None, &lines.join("\r\n"))?;
            Ok((x_of(&other, id), recovery.restored, recovery.lost))
        };
        assert_eq!(damaged(&|_| ()), Ok((5.0, 5, 0)));
        assert_eq!(damaged(&|lines| drop(lines.remove(3))), Ok((2.0, 2, 2)));
        assert_eq!(
            damaged(&|lines| lines[3] = "\0\0\0".into()),
            Ok((2.0, 2, 3))
        );
        assert_eq!(
            damaged(&|lines| lines.insert(3, lines[2].clone())),
            Ok((2.0, 2, 4))
        );
        // An object that does not exist, a step that is not there, a patch that does not fit.
        for wrong in [
            r#"{"n":3,"do":"execute","command":{"name":"object.delete","params":{"objects":[77]}}}"#,
            r#"{"n":3,"do":"redo"}"#,
            r#"{"n":3,"do":"new","journal":"1"}"#,
            r#"{"n":3,"do":"dance"}"#,
            r#"{"n":3,"do":"patch","lastId":2,"selection":[],"objects":[],"removedObjects":[9],"data":[],"removedData":[]}"#,
            r#"{"n":3,"do":"patch","lastId":2,"selection":[],"objects":[],"removedObjects":[],"data":[{"id":1,"kind":"mesh","content":{"points":9,"faces":9,"corners":9},"buffer":"AAAA"}],"removedData":[]}"#,
            r#"{"n":3,"do":"patch","lastId":2,"selection":[],"objects":[],"removedObjects":[],"data":[{"id":1,"kind":"mesh","content":{},"buffer":"?"}],"removedData":[]}"#,
        ] {
            let result = damaged(&|lines| lines[3] = wrong.into());
            assert_eq!(result, Ok((2.0, 2, 3)), "{wrong}");
        }

        let journal_error = |error| Err(CoreError::Journal(error));
        let newer = JournalError::TooNew {
            version: 2,
            supported: 1,
        };
        let first = r#"{"n":0,"do":"begin","journal":2}"#;
        assert_eq!(
            damaged(&|lines| lines[0] = first.into()),
            journal_error(newer)
        );
        for first in ["", "{", r#"{"n":0,"do":"new","journal":1}"#] {
            let result = damaged(&|lines| lines[0] = first.into());
            assert_eq!(result, journal_error(JournalError::Unreadable), "{first}");
        }
    }

    /// Editing the cube, and what the first touch of a brush has worked out.
    fn brushed() -> (Session, Weak<AreaSearch>) {
        let (mut session, object) = session();
        let kind = ElementKind::Faces;
        session
            .execute(Command::StartEditing { object, kind })
            .unwrap();
        touch(&mut session);
        let search = session.area_search.as_ref().unwrap();
        let search = Arc::downgrade(search);
        (session, search)
    }

    fn touch(session: &mut Session) {
        let dab = brush(&[[100.0, 50.0]], 2.0);
        let found = session.elements_in_area(flat_view(false), &dab, ElementKind::Faces);
        let top = session
            .document()
            .elements_in_area(flat_view(false), &dab, ElementKind::Faces);
        assert_eq!(found, top);
        assert_eq!(found.unwrap().len(), 1);
    }

    fn faces(list: &[u32]) -> Command {
        Command::SelectElements {
            elements: Elements::Faces(list.to_vec()),
            how: SelectHow::Replace,
        }
    }

    #[test]
    fn one_stroke_after_the_other_uses_the_same_tables() {
        let (mut session, search) = brushed();
        for end in [Session::commit, Session::cancel] {
            session.preview(faces(&[1])).unwrap();
            touch(&mut session);
            end(&mut session);
            touch(&mut session);
            assert_eq!(search.strong_count(), 1);
        }
        session.execute(faces(&[0, 2])).unwrap();
        session.undo().unwrap();
        assert_eq!(search.strong_count(), 1);
    }

    #[test]
    fn the_tables_of_a_brush_go_when_nobody_can_use_them_any_more() {
        let subdivide = || Command::SubdivideElements { cuts: 1 };
        let ends: [fn(&mut Session, Command); 4] = [
            |session, _| drop(session.execute(Command::StopEditing {}).unwrap()),
            |session, change| drop(session.execute(change).unwrap()),
            |session, change| drop(session.preview(change).unwrap()),
            |session, _| drop(session.reset(Document::default())),
        ];
        for (index, end) in ends.into_iter().enumerate() {
            let (mut session, search) = brushed();
            session.execute(faces(&[0])).unwrap();
            assert_eq!(search.strong_count(), 1);
            end(&mut session, subdivide());
            assert_eq!(search.strong_count(), 0, "{index}");
        }
        // Undone: the geometry is another one again.
        let (mut session, _) = brushed();
        session.execute(faces(&[0])).unwrap();
        session.execute(subdivide()).unwrap();
        touch(&mut session);
        let search = Arc::downgrade(session.area_search.as_ref().unwrap());
        session.undo().unwrap();
        assert_eq!(search.strong_count(), 0);
        touch(&mut session);
    }
}
