//! Effects that take long are calculated away from the window, by another copy of the core. This is
//! what the two send each other, as [`parcel`]s. The other side of it is [`Calculator`].
//!
//! There is one errand at a time, always for the newest state of the document. Values change
//! faster than results come, so an answer may be to a question that nobody asks any more.

use std::collections::BTreeMap;
use std::sync::{Arc, Weak};

use serde::{Deserialize, Serialize};

use crate::document::ObjectId;
use crate::error::CoreError;
use crate::evaluate::{Outcome, Results};
use crate::file::parcel;
use crate::mesh::MeshData;
use crate::modifiers::{Made, ModifierProblem, Stack, StepReport};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Question {
    ticket: u32,
    source: u32,
    stack: Stack<u32>,
    /// Numbers stand for the geometry. These come along; all others were in the last question.
    /// Packing a large one again for every movement of a slider would hold up the window.
    enclosed: Vec<u32>,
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
}

/// The window's side.
#[derive(Clone, Default)]
pub(crate) struct Errands {
    current: Option<Errand>,
    last_ticket: u32,
    last_mesh: u32,
    /// The geometry that the other copy has, with the numbers that stand for it.
    sent: Vec<(u32, Weak<MeshData>)>,
}

/// What came of an errand.
pub(crate) struct Delivery {
    pub object: ObjectId,
    pub outcome: Arc<Outcome>,
    pub shown: Arc<MeshData>,
}

impl Errands {
    /// `None` when nothing waits, or while another one is under way.
    pub fn next(&mut self, results: &Results) -> Result<Option<Vec<u8>>, CoreError> {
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
        };
        let question = parcel::wrap(question, enclosed.into_iter().map(|(_, mesh)| mesh))?;
        self.current = Some(Errand {
            ticket,
            object,
            source: Arc::clone(&outcome.source),
            stack: outcome.stack.clone(),
            shown: Arc::clone(&outcome.made.mesh),
        });
        Ok(Some(question))
    }

    /// Whether what is being calculated is of no use for the document any more.
    pub fn is_overtaken(&self, results: &Results) -> bool {
        self.current.as_ref().is_some_and(|errand| {
            let mut waiting = results.waiting();
            !waiting.any(|(_, outcome)| outcome.is_from(&errand.source, &errand.stack))
        })
    }

    /// `None` for the answer to an errand that was given up in the meantime.
    pub fn finish(&mut self, answer: &[u8]) -> Result<Option<Delivery>, CoreError> {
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
            ..Self::default()
        };
    }

    /// It cannot be calculated: asking again would only fail again.
    pub fn fail(&mut self) -> Option<Delivery> {
        let errand = self.current.take();
        self.abandon();
        let errand = errand?;
        let mut made = Made::nothing_yet(&errand.source, &errand.stack);
        for step in &mut made.steps {
            step.problem = Some(ModifierProblem::Failed);
        }
        Some(errand.brings(made))
    }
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
}

impl Calculator {
    /// `None` when the question is about geometry that only an earlier copy had. Then
    /// [`crate::Session::abandon_errand`] and [`crate::Session::next_errand`] send it again.
    pub fn answer(&mut self, question: &[u8]) -> Result<Option<Vec<u8>>, CoreError> {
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
        let made = Made::of(&source, &stack);
        let is_new = !Arc::ptr_eq(&made.mesh, &source);
        let answer = Answer {
            ticket: question.ticket,
            steps: made.steps,
            uncut: made.uncut,
        };
        let mesh = is_new.then_some(&*made.mesh);
        Ok(Some(parcel::wrap(answer, mesh)?))
    }
}

#[cfg(test)]
#[path = "errands_tests.rs"]
mod tests;
