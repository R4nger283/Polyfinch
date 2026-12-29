//! From what the user edits (the source) to what is seen, picked, measured and exported (the
//! result). Everything that reads geometry for one of these purposes asks here; only editing
//! reads [`Document::mesh`]. Without effects and holes both are the same.
//!
//! The results are part of the document, as a table that follows from the rest of it: every
//! command ends with [`Document::refresh_results`], and so does everything else that puts a
//! document together. Undo therefore brings them back without calculating them again. They are
//! not stored in files.
//!
//! In the window, what takes long is not calculated at once ([`Patience`]). Until the result is
//! there the object shows its last one, and the shell has it calculated elsewhere
//! ([`crate::Errands`]). What a command does must not depend on when that is: one that reads
//! results has them all calculated first ([`crate::Command::reads_results`]), no other one may
//! look at them, and a result that cannot be made ([`ModifierProblem`]) refuses no command.
//!
//! An object can need the results of others for its own (`cutting.rs`). Then those come first, and
//! as long as one of them waits this one is held up: nobody can begin with it yet.

use std::cell::Cell;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use crate::document::{Document, MeshId, ObjectId};
use crate::error::CoreError;
use crate::material::Palette;
use crate::mesh::{Bounds, MeshData};
use crate::modifiers::{Made, Modifier, ModifierProblem, Stack, StepReport, outlook};

/// The geometry of an object after everything that is calculated from its source.
#[derive(Debug, Clone, Copy)]
pub struct Evaluated<'a> {
    /// Equal for equal geometry, so that linked copies are sent to the graphics card once.
    pub id: MeshId,
    pub mesh: &'a Arc<MeshData>,
}

/// For how much of the time that effects take somebody waits, in microseconds. Without a limit
/// everything is calculated at once.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Patience(pub Option<u64>);

/// What effects made of a source.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Outcome {
    pub source: Arc<MeshData>,
    pub stack: Stack,
    pub made: Arc<Made>,
    /// What the stack makes of the source is still to be calculated, and `made` is something
    /// older.
    pub waits: bool,
    /// It waits for the result of another object, and its stack has something older of that.
    held_up: bool,
}

impl Outcome {
    pub fn of(source: &Arc<MeshData>, stack: Stack) -> Self {
        #[cfg(test)]
        tests::CALCULATED.with(|count| count.set(count.get() + 1));
        let made = Arc::new(Made::of(source, &stack));
        Self::with(Arc::clone(source), stack, made)
    }

    pub fn with(source: Arc<MeshData>, stack: Stack, made: Arc<Made>) -> Self {
        Self {
            source,
            stack,
            made,
            waits: false,
            held_up: false,
        }
    }

    /// Shows the source until there is something better.
    fn waiting(source: &Arc<MeshData>, stack: Stack) -> Self {
        let made = Arc::new(Made::nothing_yet(source, &stack));
        Self {
            waits: true,
            ..Self::with(Arc::clone(source), stack, made)
        }
    }

    pub fn is_from(&self, source: &Arc<MeshData>, stack: &Stack) -> bool {
        Arc::ptr_eq(&self.source, source) && self.stack == *stack
    }

    /// Corners that there would not be without the effects.
    fn own_corners(&self) -> u64 {
        match Arc::ptr_eq(&self.made.mesh, &self.source) {
            true => 0,
            false => self.made.mesh.corner_count() as u64,
        }
    }

    /// The same, still waiting, with something else to look at.
    fn showing(&self, old: &Self) -> Self {
        let kind = std::mem::discriminant::<Modifier>;
        let kinds = |of: &Self| of.stack.steps.iter().map(kind).collect::<Vec<_>>();
        let is_alike = kinds(self) == kinds(old);
        // What it says about the steps is only of use for the same steps.
        let made = match is_alike {
            true => Arc::clone(&old.made),
            false => Arc::new(Made {
                mesh: Arc::clone(&old.made.mesh),
                ..Made::nothing_yet(&self.source, &self.stack)
            }),
        };
        Self {
            made,
            ..self.clone()
        }
    }
}

/// The results of all objects that have effects or holes.
#[derive(Debug, Clone, Default)]
pub(crate) struct Results {
    /// Which one an object shows.
    shown: BTreeMap<ObjectId, MeshId>,
    /// A result bears the number of the first object that shows it. Objects and meshes draw
    /// their numbers from one counter, so it is no other mesh's.
    outcomes: BTreeMap<MeshId, Arc<Outcome>>,
    /// What the faces of those are painted with that others have brought materials along to. Of
    /// all others it is the palette of the object. While a result waits, this fits to that one and
    /// not to what is seen until then.
    palettes: BTreeMap<ObjectId, Palette>,
    pub patience: Patience,
    /// While a command is carried out that has not asked for finished results.
    #[cfg(debug_assertions)]
    pub is_closed: bool,
}

/// Says what is shown; how that came about makes no difference.
impl PartialEq for Results {
    fn eq(&self, other: &Self) -> bool {
        self.shown == other.shown
            && self.outcomes == other.outcomes
            && self.palettes == other.palettes
    }
}

impl Results {
    fn mesh(&self, id: MeshId) -> Option<&Arc<MeshData>> {
        self.outcomes.get(&id).map(|outcome| &outcome.made.mesh)
    }

    fn of_object(&self, id: ObjectId) -> Option<&Arc<Outcome>> {
        self.outcomes.get(self.shown.get(&id)?)
    }

    /// One that is known already or, for those with patience, is waited for already.
    fn find(&self, id: MeshId, source: &Arc<MeshData>, stack: &Stack) -> Option<&Arc<Outcome>> {
        let can_wait = self.patience.0.is_some();
        let is_useful = |it: &&Arc<Outcome>| !it.held_up && (can_wait || !it.waits);
        let first = self.outcomes.get(&id);
        let all = first.into_iter().chain(self.outcomes.values());
        let mut useful = all.filter(is_useful);
        useful.find(|outcome| outcome.is_from(source, stack))
    }

    /// Those that can be calculated next, each with an object that shows it.
    pub fn waiting(&self) -> impl Iterator<Item = (ObjectId, &Arc<Outcome>)> {
        let all = self.outcomes.iter();
        let all = all.filter(|(_, outcome)| outcome.waits && !outcome.held_up);
        all.map(|(id, outcome)| (ObjectId(id.0), outcome))
    }

    /// Everybody who waits for exactly this gets it. Says whether there was somebody. Those who
    /// were held up by them can only go on with [`Document::refresh_results`].
    pub fn fulfil(&mut self, new: &Arc<Outcome>) -> bool {
        let mut is_wanted = false;
        for outcome in self.outcomes.values_mut() {
            if outcome.waits && !outcome.held_up && outcome.is_from(&new.source, &new.stack) {
                *outcome = Arc::clone(new);
                is_wanted = true;
            }
        }
        is_wanted
    }

    /// `old` was overtaken while it was calculated. If the object still waits and shows nothing
    /// newer than back then, which was `before`, this is better than nothing.
    pub fn show_meanwhile(&mut self, id: ObjectId, old: &Outcome, before: &Arc<MeshData>) -> bool {
        let shown = self.shown.get(&id);
        let outcome = shown.and_then(|shown| self.outcomes.get_mut(shown));
        let still = |it: &&mut Arc<Outcome>| it.waits && Arc::ptr_eq(&it.made.mesh, before);
        let Some(outcome) = outcome.filter(still) else {
            return false;
        };
        *outcome = Arc::new(outcome.showing(old));
        true
    }

    /// What still waits shows the same as in `other`, which is on the screen now.
    pub fn go_on_showing(&mut self, other: &Self) {
        for (&id, outcome) in &mut self.outcomes {
            let on_screen = other.of_object(ObjectId(id.0));
            if let Some(old) = on_screen.filter(|_| outcome.waits)
                && !Arc::ptr_eq(&old.made.mesh, &outcome.made.mesh)
            {
                *outcome = Arc::new(outcome.showing(old));
            }
        }
    }

    /// The number of corners of the largest one that is not just the source.
    pub fn most_corners(&self) -> u64 {
        let corners = self.outcomes.values().map(|outcome| outcome.own_corners());
        corners.max().unwrap_or(0)
    }

    /// Those that are larger have to be calculated anew. Until then the source is shown.
    pub fn give_up_larger_than(&mut self, corners: u64) {
        let too_large = |outcome: &&mut Arc<Outcome>| outcome.own_corners() > corners;
        for outcome in self.outcomes.values_mut().filter(too_large) {
            *outcome = Arc::new(Outcome {
                held_up: outcome.held_up,
                ..Outcome::waiting(&outcome.source, outcome.stack.clone())
            });
        }
    }

    /// They can be calculated again whenever somebody needs them.
    pub fn forget(&mut self) {
        self.shown.clear();
        self.outcomes.clear();
        self.palettes.clear();
    }

    /// Those that are not in both, or not with the same geometry; and objects that show one of
    /// them, or another one, or the same in other colours.
    pub fn difference(&self, other: &Self) -> (Vec<MeshId>, Vec<ObjectId>) {
        let is_other = |id: &MeshId| match (self.mesh(*id), other.mesh(*id)) {
            (Some(a), Some(b)) => !Arc::ptr_eq(a, b),
            _ => true,
        };
        let ids = self.outcomes.keys().chain(other.outcomes.keys());
        let mut meshes: Vec<_> = ids.copied().filter(is_other).collect();
        meshes.sort_unstable();
        meshes.dedup();
        let shows_other = |id: &ObjectId| match (self.shown.get(id), other.shown.get(id)) {
            (Some(a), Some(b)) => {
                let is_painted_so = self.palettes.get(id) == other.palettes.get(id);
                a != b || meshes.binary_search(a).is_ok() || !is_painted_so
            }
            _ => true,
        };
        let ids = self.shown.keys().chain(other.shown.keys());
        let objects = ids.copied().filter(shows_other).collect();
        (meshes, objects)
    }

    /// Bytes that these keep alive and `other` does not.
    pub fn bytes_beyond(&self, other: &Self) -> usize {
        let own = self.outcomes.iter().map(|(id, outcome)| {
            let mesh = &outcome.made.mesh;
            // Without any change it is the source, which is counted there.
            match Arc::ptr_eq(mesh, &outcome.source) {
                true => 0,
                false => mesh.bytes_beyond(other.mesh(*id).map(Arc::as_ref)),
            }
        });
        own.sum()
    }
}

impl Document {
    /// What an object looks like.
    pub fn evaluated(&self, id: ObjectId) -> Result<Evaluated<'_>, CoreError> {
        let object = self.object(id)?;
        let shown = self.results.shown.get(&id);
        debug_assert!(
            match object.modifiers.iter().any(|it| it.enabled) {
                true => shown.is_some(),
                // Only a hole in its group can make a difference then.
                false => shown.is_none() || object.group.is_some(),
            },
            "refresh_results was forgotten"
        );
        #[cfg(debug_assertions)]
        debug_assert!(
            !(self.results.is_closed && self.results.of_object(id).is_some_and(|it| it.waits)),
            "this command belongs to Command::reads_results"
        );
        self.evaluated_mesh(shown.copied().unwrap_or(object.mesh))
    }

    /// What the faces of [`evaluated`](Self::evaluated) are painted with.
    pub fn palette_of(&self, id: ObjectId) -> Result<&Palette, CoreError> {
        let own = &self.object(id)?.palette;
        Ok(self.results.palettes.get(&id).unwrap_or(own))
    }

    /// `id` comes from [`Document::evaluated`].
    pub fn evaluated_mesh(&self, id: MeshId) -> Result<Evaluated<'_>, CoreError> {
        let mesh = match self.results.mesh(id) {
            Some(mesh) => mesh,
            None => self.mesh(id)?,
        };
        Ok(Evaluated { id, mesh })
    }

    /// Why effects of an object do nothing at the moment, and why holes are not cut out of it.
    pub fn problems(&self, id: ObjectId) -> Result<Vec<ModifierProblem>, CoreError> {
        let steps = self.modifier_reports(id)?;
        let steps = steps.into_iter().filter_map(|step| step.problem);
        Ok(steps.chain(self.hole_problem(id)).collect())
    }

    /// Why not every hole of an object is cut out of it.
    pub(crate) fn hole_problem(&self, id: ObjectId) -> Option<ModifierProblem> {
        self.results.of_object(id)?.made.uncut
    }

    /// What there is to say about each effect of an object.
    pub(crate) fn modifier_reports(&self, id: ObjectId) -> Result<Vec<StepReport>, CoreError> {
        let object = self.object(id)?;
        let outcome = self.results.of_object(id);
        let result = self.evaluated(id)?.mesh;
        let mut before = 0;
        let reports = object.modifiers.iter().map(|step| {
            let report = outcome.and_then(|outcome| outcome.made.steps.get(before));
            before += usize::from(step.enabled);
            StepReport {
                // One that is switched off gets what the next active one gets. Behind the last
                // of them lies the result.
                input: report.map_or_else(
                    || result.bounds().unwrap_or_default(),
                    |report| report.input,
                ),
                triangles: report
                    .map_or_else(|| result.triangle_count() as u32, |report| report.triangles),
                problem: report.and_then(|it| it.problem).filter(|_| step.enabled),
            }
        });
        Ok(reports.collect())
    }

    /// Calculates what is missing and forgets what nobody shows any more. Equal effects on the
    /// same source are calculated once, also over several states of the document. What takes too
    /// long for the [`Patience`] of the document has to wait.
    pub(crate) fn refresh_results(&mut self) {
        let old = std::mem::take(&mut self.results);
        let mut new = Results {
            patience: old.patience,
            ..Results::default()
        };
        let mut time_left = old.patience.0;
        let mut of_source: BTreeMap<MeshId, Vec<MeshId>> = BTreeMap::new();
        // Sources of different objects that are equal share their memory (`sharing.rs`).
        let mut of_equal: HashMap<*const MeshData, Vec<Arc<Outcome>>> = HashMap::new();
        let influences = self.influences();
        for &id in &influences.order {
            // Everything that it needs came before.
            let is_held_up = Cell::new(false);
            let shown = |other: ObjectId| {
                let object = self.object(other).ok()?;
                let mesh = match new.of_object(other) {
                    Some(outcome) => {
                        is_held_up.set(is_held_up.get() || outcome.waits);
                        &outcome.made.mesh
                    }
                    None => self.mesh(object.mesh).ok()?,
                };
                let palette = new.palettes.get(&other).unwrap_or(&object.palette);
                Some((Arc::clone(mesh), palette))
            };
            let stack = self.stack_of(id, &influences, shown);
            let object = self.object(id).and_then(|it| Ok((it, self.mesh(it.mesh)?)));
            let (Ok((stack, palette)), Ok((object, source))) = (stack, object) else {
                debug_assert!(false, "an object without geometry");
                continue;
            };
            let source_id = object.mesh;
            if palette != object.palette {
                new.palettes.insert(id, palette);
            }
            let result = MeshId(id.0);
            if is_held_up.get() {
                let outcome = Outcome {
                    held_up: true,
                    ..Outcome::waiting(source, stack)
                };
                new.shown.insert(id, result);
                new.outcomes.insert(result, Arc::new(outcome));
                continue;
            }
            let known = of_source.entry(source_id).or_default();
            let is_same = |it: &&MeshId| {
                let outcome = new.outcomes.get(it);
                outcome.is_some_and(|outcome| outcome.stack == stack)
            };
            if let Some(&same) = known.iter().find(is_same) {
                new.shown.insert(id, same);
                continue;
            }
            known.push(result);
            let equal = of_equal.entry(Arc::as_ptr(source)).or_default();
            if let Some(same) = equal.iter().find(|it| it.stack == stack) {
                new.shown.insert(id, result);
                new.outcomes.insert(result, Arc::clone(same));
                continue;
            }
            let outcome = match old.find(result, source, &stack) {
                Some(outcome) => Arc::clone(outcome),
                None if !takes_too_long(&mut time_left, source, &stack) => {
                    Arc::new(Outcome::of(source, stack))
                }
                None => Arc::new(Outcome::waiting(source, stack)),
            };
            equal.push(Arc::clone(&outcome));
            new.shown.insert(id, result);
            new.outcomes.insert(result, outcome);
        }
        new.go_on_showing(&old);
        self.results = new;
    }

    /// For comparing and keeping, not for looking at.
    pub(crate) fn without_results(&self) -> Self {
        let mut document = self.clone();
        document.results.forget();
        document
    }

    /// Calculates everything that waits, however long it takes, and gives back what is new.
    pub(crate) fn finish_results(&mut self) -> Vec<Arc<Outcome>> {
        let waits = |results: &Results, id: &MeshId| {
            let outcome = results.outcomes.get(id);
            outcome.is_none_or(|outcome| outcome.waits)
        };
        let ids = self.results.outcomes.keys();
        if !ids.into_iter().any(|id| waits(&self.results, id)) {
            return vec![];
        }
        let before = self.results.clone();
        self.results.patience = Patience(None);
        self.refresh_results();
        self.results.patience = before.patience;
        let new = self.results.outcomes.iter();
        let new = new.filter(|(id, _)| waits(&before, id));
        new.map(|(_, outcome)| Arc::clone(outcome)).collect()
    }

    /// Everybody who waits for exactly this gets it, and whoever was held up by them goes on.
    /// Says whether there was somebody.
    pub(crate) fn fulfil(&mut self, new: &Arc<Outcome>) -> bool {
        let is_wanted = self.results.fulfil(new);
        if is_wanted {
            self.go_on();
        }
        is_wanted
    }

    /// Those that were held up may not be any more.
    pub(crate) fn go_on(&mut self) {
        if self.results.outcomes.values().any(|it| it.held_up) {
            self.refresh_results();
        }
    }

    /// Around what the active effects of an object make, one after the other.
    pub(crate) fn boxes_of_results(&self, id: ObjectId) -> Vec<Bounds> {
        let Some(outcome) = self.results.of_object(id) else {
            return vec![];
        };
        debug_assert!(
            !outcome.waits,
            "this command belongs to Command::reads_results"
        );
        let made = &outcome.made;
        let between = made.steps.iter().skip(1).map(|step| step.input);
        between.chain(made.mesh.bounds()).collect()
    }

    /// What a stack makes of a source, even if nobody shows it.
    pub(crate) fn made_of(&self, source: &Arc<MeshData>, stack: &Stack) -> Arc<Made> {
        let known = self.results.find(MeshId(0), source, stack);
        match known.filter(|outcome| !outcome.waits) {
            Some(outcome) => Arc::clone(&outcome.made),
            None => Outcome::of(source, stack.clone()).made,
        }
    }
}

/// Takes the time from what is left if it is enough.
fn takes_too_long(left: &mut Option<u64>, source: &MeshData, stack: &Stack) -> bool {
    let Some(left) = left else {
        return false;
    };
    match left.checked_sub(outlook(source, stack).time) {
        Some(rest) => {
            *left = rest;
            false
        }
        None => true,
    }
}

#[cfg(test)]
#[path = "evaluate_tests.rs"]
mod tests;
