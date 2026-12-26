//! Effects that take long are calculated away from the window, by another copy of the core. This is
//! what the two send each other, as [`parcel`]s. The other side of it is [`Calculator`].
//!
//! There is one errand at a time, always for the newest state of the document. Values change
//! faster than results come, so an answer may be to a question that nobody asks any more.
//!
//! A result may also be too large for the computer. What breaks off is asked once more with room
//! for less ([`Errands::fail`]). So is what the window has no memory to show, if the other copy finds
//! out ([`Calculator::bytes_to_show`]) or the window when it takes it. What only the graphics card
//! has no memory for is made anew ([`Errands::ask_for_less`]).

use std::collections::BTreeMap;
use std::sync::{Arc, Weak};

use serde::{Deserialize, Serialize};

use crate::document::ObjectId;
use crate::drawing::bytes_of_buffers;
use crate::error::CoreError;
use crate::evaluate::{Outcome, Results};
use crate::file::{FileError, Parcel, Source, parcel};
use crate::mesh::MeshData;
use crate::modifiers::{Made, ModifierProblem, Stack, StepReport, outlook};

/// If not even as many corners can be calculated, the reason is another one than their number.
const HARDLY_ANY_CORNERS: u64 = 100_000;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Question {
    ticket: u32,
    source: u32,
    stack: Stack<u32>,
    /// Numbers stand for the geometry. These come along; all others were in the last question.
    /// Packing a large one again for every movement of a slider would hold up the window.
    enclosed: Vec<u32>,
    /// See [`Errands::room`].
    room: Option<u64>,
}

/// Without geometry the result is the source itself.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Answer {
    ticket: u32,
    steps: Vec<StepReport>,
    uncut: Option<ModifierProblem>,
}

/// What is being calculated elsewhere.
#[derive(Clone)]
struct Errand {
    ticket: u32,
    object: ObjectId,
    source: Arc<MeshData>,
    stack: Stack,
    /// What the object showed when it was handed out.
    shown: Arc<MeshData>,
    /// About so many corners somebody has to have memory for.
    corners: u64,
}

/// The window's side.
#[derive(Clone, Default)]
pub(crate) struct Errands {
    current: Option<Errand>,
    last_ticket: u32,
    last_mesh: u32,
    /// The geometry that the other copy has, with the numbers that stand for it.
    sent: Vec<(u32, Weak<MeshData>)>,
    /// How many corners a step may make, once more have been too many for this computer.
    room: Option<u64>,
}

/// What came of an errand.
pub(crate) struct Delivery {
    pub object: ObjectId,
    pub outcome: Arc<Outcome>,
    pub shown: Arc<MeshData>,
}

impl Errands {
    /// `None` when nothing waits, or while another one is under way.
    pub fn next(&mut self, results: &Results) -> Result<Option<Parcel>, CoreError> {
        if self.current.is_some() {
            return Ok(None);
        }
        let Some((object, outcome)) = results.waiting().next() else {
            return Ok(None);
        };
        self.last_ticket = self.last_ticket.wrapping_add(1);
        let ticket = self.last_ticket;
        let known = std::mem::take(&mut self.sent);
        let mut enclosed: Vec<(u32, &MeshData)> = vec![];
        let mut number_of = |mesh| {
            let this = Arc::downgrade(mesh);
            let is_this = |(_, it): &&(u32, Weak<_>)| it.ptr_eq(&this);
            if let Some((number, _)) = self.sent.iter().find(is_this) {
                return *number;
            }
            let number = match known.iter().find(is_this) {
                Some((number, _)) => *number,
                None => {
                    self.last_mesh = self.last_mesh.wrapping_add(1);
                    enclosed.push((self.last_mesh, mesh));
                    self.last_mesh
                }
            };
            self.sent.push((number, this));
            number
        };
        let source = number_of(&outcome.source);
        let Some(stack) = outcome.stack.try_map(|mesh| Some(number_of(mesh))) else {
            return Ok(None);
        };
        let question = Question {
            ticket,
            source,
            stack,
            enclosed: enclosed.iter().map(|(number, _)| *number).collect(),
            room: self.room,
        };
        let question = parcel::wrap(question, enclosed.into_iter().map(|(_, mesh)| mesh))?;
        self.current = Some(Errand {
            ticket,
            object,
            source: Arc::clone(&outcome.source),
            stack: outcome.stack.clone(),
            shown: Arc::clone(&outcome.made.mesh),
            corners: (outlook(&outcome.source, &outcome.stack).corners)
                .min(self.room.unwrap_or(u64::MAX)),
        });
        Ok(Some(question))
    }

    /// Whether what is being calculated is of no use for the document any more.
    pub fn is_overtaken(&self, results: &Results) -> bool {
        self.current.as_ref().is_none_or(|errand| {
            let mut waiting = results.waiting();
            !waiting.any(|(_, outcome)| outcome.is_from(&errand.source, &errand.stack))
        })
    }

    /// `None` for the answer to an errand that was given up in the meantime. An error if there is
    /// not enough memory for it: then [`Errands::fail`] knows what to do.
    pub fn finish(&mut self, answer: impl Source) -> Result<Option<Delivery>, CoreError> {
        if !is_there_memory_for(bytes_to_take(answer.left())) {
            return Err(FileError::TooLarge.into());
        }
        let (answer, meshes) = parcel::unwrap::<Answer>(answer)?;
        let is_this = |errand: &mut Errand| errand.ticket == answer.ticket;
        let Some(errand) = self.current.take_if(is_this) else {
            return Ok(None);
        };
        let mesh = meshes.into_iter().next();
        let mesh = mesh.unwrap_or_else(|| Arc::clone(&errand.source));
        let Answer { steps, uncut, .. } = answer;
        Ok(Some(errand.brings(Made { mesh, steps, uncut })))
    }

    /// Nobody calculates it any more. If it is still needed, it is the next one again.
    pub fn abandon(&mut self) {
        *self = Self {
            last_ticket: self.last_ticket,
            last_mesh: self.last_mesh,
            room: self.room,
            ..Self::default()
        };
    }

    /// There is a result with so many corners, but no place to show it. From now on there is room
    /// for a quarter. `None` if their number cannot be the reason.
    pub fn ask_for_less(&mut self, corners: u64) -> Option<u64> {
        let less = corners / 4;
        if less < HARDLY_ANY_CORNERS {
            return None;
        }
        self.abandon();
        self.room = Some(less);
        self.room
    }

    /// There may be more memory by now, or somebody else's geometry was in the way.
    pub fn forget_what_was_too_large(&mut self) {
        self.room = None;
    }

    /// It cannot be calculated, or there is no place for the result: most likely the memory is not
    /// enough. Then it is the next one again, but with room for a quarter: effects that fit do
    /// their work, and only the others say what is wrong. If it was not much to begin with,
    /// asking again would only fail again, and none of them does anything.
    pub fn fail(&mut self) -> Option<Delivery> {
        let errand = self.current.take();
        self.abandon();
        let errand = errand?;
        if self.ask_for_less(errand.corners).is_some() {
            return None;
        }
        self.room = None;
        let mut made = Made::nothing_yet(&errand.source, &errand.stack);
        for step in &mut made.steps {
            step.problem = Some(ModifierProblem::Failed);
        }
        Some(errand.brings(made))
    }
}

/// So many the core needs for an answer: drawing it takes one and a half times as much on top, and
/// cannot say that there is no more.
fn bytes_to_take(answer: usize) -> u64 {
    answer as u64 / 2 * 5
}

/// Without memory for something the program breaks off, unless it asks before.
fn is_there_memory_for(bytes: u64) -> bool {
    let mut trial = Vec::<u8>::new();
    let is_there = usize::try_from(bytes).is_ok_and(|bytes| trial.try_reserve_exact(bytes).is_ok());
    // Or the compiler sees that nobody uses it, and does not even try.
    std::hint::black_box(&trial);
    is_there
}

impl Errand {
    fn brings(self, made: Made) -> Delivery {
        Delivery {
            object: self.object,
            outcome: Arc::new(Outcome::with(self.source, self.stack, Arc::new(made))),
            shown: self.shown,
        }
    }
}

/// The side that calculates. It keeps the geometry of the last question, because the next one is
/// most often about the same with other values.
#[derive(Default)]
pub struct Calculator {
    meshes: BTreeMap<u32, Arc<MeshData>>,
    bytes_to_show: u64,
}

impl Calculator {
    /// `None` when the question is about geometry that only an earlier copy had. Then
    /// [`crate::Session::abandon_errand`] and [`crate::Session::next_errand`] send it again.
    pub fn answer(&mut self, question: impl Source) -> Result<Option<Parcel>, CoreError> {
        self.bytes_to_show = 0;
        let (question, meshes) = parcel::unwrap::<Question>(question)?;
        let mut known = std::mem::take(&mut self.meshes);
        known.extend(question.enclosed.into_iter().zip(meshes));
        let mut mesh_of = |number: &u32| {
            let mesh = known.get(number)?;
            self.meshes.insert(*number, Arc::clone(mesh));
            Some(Arc::clone(mesh))
        };
        let source = mesh_of(&question.source);
        let (Some(source), Some(stack)) = (source, question.stack.try_map(mesh_of)) else {
            return Ok(None);
        };
        let made = Made::within(&source, &stack, question.room);
        let is_new = !Arc::ptr_eq(&made.mesh, &source);
        let answer = Answer {
            ticket: question.ticket,
            steps: made.steps,
            uncut: made.uncut,
        };
        let mesh = is_new.then_some(&*made.mesh);
        let answer = parcel::wrap(answer, mesh)?;
        // Until the core has it, the answer itself is there as well. After that come the buffers,
        // and the driver of the graphics card keeps a copy of them.
        let buffers = mesh.map_or(0, |mesh| 2 * bytes_of_buffers(mesh));
        let length = answer.length();
        self.bytes_to_show = bytes_to_take(length) + buffers.max(length as u64);
        Ok(Some(answer))
    }

    /// How much memory the window needs for the last answer, from getting it until it is on the
    /// screen. The window itself could only find out too late: a browser without memory for a
    /// picture breaks off.
    pub fn bytes_to_show(&self) -> u64 {
        self.bytes_to_show
    }
}

#[cfg(test)]
#[path = "errands_tests.rs"]
mod tests;
