//! Laying a large surface out flat takes seconds, and dividing it finely takes a while too. So the
//! window has another copy of the core do it before it carries the command out:
//! [`crate::Session::prepare`] asks, [`make_ahead`] answers, and
//! [`crate::Session::take_prepared`] keeps the answer until the command needs it.
//!
//! The command never depends on that. Whatever is not known it calculates itself, with the same
//! result; it only takes longer.

use std::sync::{Arc, Weak};

use serde::{Deserialize, Serialize};

use crate::edit::Finer;
use crate::error::CoreError;
use crate::file::{Parcel, Source, parcel};
use crate::mesh::MeshData;
use crate::unwrap::{Way, laid_out};

/// Measured with balls, plates and houses of up to 100 000 triangles; a slow computer needs four
/// times as long.
const NANOSECONDS_PER_CORNER: u64 = 5_000;

/// What is to be made of a mesh.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Making {
    LaidOut(Way),
    Finer(Finer),
}

impl Making {
    pub fn made_of(self, mesh: &MeshData) -> Result<MeshData, CoreError> {
        match self {
            Self::LaidOut(way) => laid_out(mesh, way),
            Self::Finer(finer) => finer.made_of(mesh),
        }
    }

    /// About how long that takes.
    fn nanoseconds(self, mesh: &MeshData) -> u64 {
        match self {
            Self::LaidOut(_) => (mesh.corner_count() as u64).saturating_mul(NANOSECONDS_PER_CORNER),
            Self::Finer(finer) => finer.nanoseconds(mesh),
        }
    }
}

pub(crate) type Wish = (Arc<MeshData>, Making);

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Question {
    ticket: u32,
    /// One for each mesh.
    makings: Vec<Making>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Answer {
    ticket: u32,
}

/// Results that somebody has brought before they are needed.
#[derive(Debug, Clone, Default)]
pub(crate) struct Prepared(Arc<Vec<Known>>);

#[derive(Debug)]
struct Known {
    /// Not kept alive by this: once it is gone nobody can ask for it any more.
    source: Weak<MeshData>,
    making: Making,
    result: Arc<MeshData>,
}

/// They say nothing about the document that has them at hand.
impl PartialEq for Prepared {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Prepared {
    pub fn find(&self, mesh: &Arc<MeshData>, making: Making) -> Option<Arc<MeshData>> {
        let this = Arc::downgrade(mesh);
        let is_this = |it: &&Known| it.source.ptr_eq(&this) && it.making == making;
        self.0.iter().find(is_this).map(|it| Arc::clone(&it.result))
    }
}

/// The window's side.
#[derive(Clone, Default)]
pub(crate) struct Preparations {
    last_ticket: u32,
    asked: Vec<(Weak<MeshData>, Making)>,
    pub known: Prepared,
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
    pub fn ask(&mut self, wishes: &[Wish], patience: u64) -> Result<Option<Parcel>, CoreError> {
        let is_new = |(mesh, making): &&Wish| self.known.find(mesh, *making).is_none();
        let new: Vec<_> = wishes.iter().filter(is_new).collect();
        let each = new.iter().map(|(mesh, making)| making.nanoseconds(mesh));
        if each.fold(0, u64::saturating_add) <= patience.saturating_mul(1000) {
            return Ok(None);
        }
        self.last_ticket = self.last_ticket.wrapping_add(1);
        let question = Question {
            ticket: self.last_ticket,
            makings: new.iter().map(|(_, making)| *making).collect(),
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
        let known = asked.map(|((source, making), result)| Known {
            source,
            making,
            result,
        });
        self.known = Prepared(Arc::new(known.collect()));
        Ok(())
    }
}

/// Answers a question of [`crate::Session::prepare`], for [`crate::Session::take_prepared`].
/// `tell` hears now and then how much is done, from 0 to 1.
pub fn make_ahead(question: impl Source, tell: &dyn Fn(f32)) -> Result<Parcel, CoreError> {
    let (question, meshes) = parcel::unwrap::<Question>(question)?;
    let all: usize = meshes.iter().map(|mesh| mesh.corner_count()).sum();
    let mut done = 0;
    let mut results = Vec::with_capacity(meshes.len());
    for (mesh, making) in meshes.iter().zip(question.makings) {
        results.push(making.made_of(mesh)?);
        done += mesh.corner_count();
        tell(done as f32 / all.max(1) as f32);
    }
    let answer = Answer {
        ticket: question.ticket,
    };
    Ok(parcel::wrap(answer, &results)?)
}
