//! Laying a large surface out flat takes seconds, so the window has another copy of the core do it
//! before it carries the command out: [`crate::Session::prepare`] asks, [`lay_out_ahead`] answers,
//! and [`crate::Session::take_prepared`] keeps the answer until the command needs it.
//!
//! The command never depends on that. Whatever is not known it calculates itself, with the same
//! result; it only takes longer.

use std::sync::{Arc, Weak};

use serde::{Deserialize, Serialize};

use super::{Way, laid_out};
use crate::error::CoreError;
use crate::file::{Parcel, Source, parcel};
use crate::mesh::MeshData;

/// Measured with balls, plates and houses of up to 100 000 triangles; a slow computer needs four
/// times as long.
const NANOSECONDS_PER_CORNER: u64 = 5_000;

/// A surface that is to be laid out, and how.
pub(crate) type Surface = (Arc<MeshData>, Way);

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Question {
    ticket: u32,
    /// One for each mesh.
    ways: Vec<Way>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Answer {
    ticket: u32,
}

/// Results that somebody has brought before they are needed.
#[derive(Debug, Clone, Default)]
pub(crate) struct Layouts(Arc<Vec<Known>>);

#[derive(Debug)]
struct Known {
    /// Not kept alive by this: once it is gone nobody can ask for it any more.
    source: Weak<MeshData>,
    way: Way,
    result: Arc<MeshData>,
}

/// They say nothing about the document that has them at hand.
impl PartialEq for Layouts {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Layouts {
    pub fn find(&self, mesh: &Arc<MeshData>, way: Way) -> Option<Arc<MeshData>> {
        let this = Arc::downgrade(mesh);
        let is_this = |it: &&Known| it.source.ptr_eq(&this) && it.way == way;
        self.0.iter().find(is_this).map(|it| Arc::clone(&it.result))
    }
}

/// The window's side.
#[derive(Clone, Default)]
pub(crate) struct Preparations {
    last_ticket: u32,
    asked: Vec<(Weak<MeshData>, Way)>,
    pub known: Layouts,
}

impl Preparations {
    /// Of what is over by now only the number of the last question counts: its answer may still
    /// come.
    pub fn begin_again(self) -> Self {
        Self {
            last_ticket: self.last_ticket,
            ..Self::default()
        }
    }

    /// `None` when all of it takes less than `patience`, in microseconds, or is known already.
    pub fn ask(
        &mut self,
        surfaces: &[Surface],
        patience: u64,
    ) -> Result<Option<Parcel>, CoreError> {
        let is_new = |(mesh, way): &&Surface| self.known.find(mesh, *way).is_none();
        let new: Vec<_> = surfaces.iter().filter(is_new).collect();
        let corners: u64 = new.iter().map(|(mesh, _)| mesh.corner_count() as u64).sum();
        if corners.saturating_mul(NANOSECONDS_PER_CORNER) <= patience.saturating_mul(1000) {
            return Ok(None);
        }
        self.last_ticket = self.last_ticket.wrapping_add(1);
        let question = Question {
            ticket: self.last_ticket,
            ways: new.iter().map(|(_, way)| *way).collect(),
        };
        let parcel = parcel::wrap(question, new.iter().map(|(mesh, _)| &**mesh))?;
        let asked = new.iter().map(|(mesh, it)| (Arc::downgrade(mesh), *it));
        self.asked = asked.collect();
        Ok(Some(parcel))
    }

    /// An answer to an earlier question than the last one is of no use.
    pub fn take(&mut self, answer: impl Source) -> Result<(), CoreError> {
        let (answer, meshes) = parcel::unwrap::<Answer>(answer)?;
        if answer.ticket != self.last_ticket {
            return Ok(());
        }
        let asked = std::mem::take(&mut self.asked).into_iter().zip(meshes);
        let known = asked.map(|((source, way), result)| Known {
            source,
            way,
            result,
        });
        self.known = Layouts(Arc::new(known.collect()));
        Ok(())
    }
}

/// Answers a question of [`crate::Session::prepare`], for [`crate::Session::take_prepared`].
/// `tell` hears now and then how much is done, from 0 to 1.
pub fn lay_out_ahead(question: impl Source, tell: &dyn Fn(f32)) -> Result<Parcel, CoreError> {
    let (question, meshes) = parcel::unwrap::<Question>(question)?;
    let all: usize = meshes.iter().map(|mesh| mesh.corner_count()).sum();
    let mut done = 0;
    let mut results = Vec::with_capacity(meshes.len());
    for (mesh, way) in meshes.iter().zip(question.ways) {
        results.push(laid_out(mesh, way)?);
        done += mesh.corner_count();
        tell(done as f32 / all.max(1) as f32);
    }
    let answer = Answer {
        ticket: question.ticket,
    };
    Ok(parcel::wrap(answer, &results)?)
}
