//! What two copies of the core send each other: something small and the geometry that belongs to
//! it, as bytes. They share no memory, because one of them works away from the window. Unlike the
//! text of a command a parcel is made and read in a moment. Never written to a disk: both ends are
//! always the same version of the program.
//!
//! First comes how long the contents are, then the contents as JSON, then the numbers of every
//! mesh. All of it goes piece by piece ([`Parcel::write`], [`Source`]): a large mesh fills the
//! memory of the core almost by itself, and another copy of it would be the end of the program on
//! a small computer.

use std::sync::Arc;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::FileError;
use super::parts::{Numbers, Source, read_mesh};
use crate::mesh::MeshData;

const CONTENTS: &str = "the parcel";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Contents<T> {
    letter: T,
    meshes: Vec<Announced>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Announced {
    content: Value,
    /// In bytes.
    length: usize,
}

/// See [`wrap`]. The meshes share their numbers with those that it was made from.
#[derive(Debug, PartialEq)]
pub struct Parcel {
    head: Vec<u8>,
    meshes: Vec<MeshData>,
    length: usize,
}

impl Parcel {
    /// In bytes.
    pub fn length(&self) -> usize {
        self.length
    }

    /// Gives all of it to `take`, one piece after the other.
    pub fn write(&self, take: &mut dyn FnMut(&[u8])) {
        take(&self.head);
        for mesh in &self.meshes {
            Numbers::of(mesh).write(take);
        }
    }

    pub fn to_vec(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.length);
        self.write(&mut |piece| bytes.extend_from_slice(piece));
        bytes
    }
}

pub(crate) fn wrap<'a, T: Serialize>(
    letter: T,
    meshes: impl IntoIterator<Item = &'a MeshData>,
) -> Result<Parcel, FileError> {
    let meshes: Vec<_> = meshes.into_iter().cloned().collect();
    let announced = meshes.iter().map(|mesh| {
        let numbers = Numbers::of(mesh);
        Announced {
            content: numbers.content(),
            length: numbers.length(),
        }
    });
    let contents = Contents {
        letter,
        meshes: announced.collect(),
    };
    let json = serde_json::to_vec(&contents)
        .map_err(|error| FileError::unreadable(CONTENTS, &error.to_string()))?;
    let length = u32::try_from(json.len()).map_err(|_| FileError::TooLarge)?;
    let head = [&length.to_le_bytes()[..], &json].concat();
    let of_meshes: usize = contents.meshes.iter().map(|it| it.length).sum();
    Ok(Parcel {
        length: head.len() + of_meshes,
        head,
        meshes,
    })
}

pub(crate) fn unwrap<T: DeserializeOwned>(
    mut parcel: impl Source,
) -> Result<(T, Vec<Arc<MeshData>>), FileError> {
    let damaged = |reason: &str| FileError::unreadable(CONTENTS, reason);
    let mut length = [0; 4];
    if parcel.left() < length.len() {
        return Err(damaged("too short"));
    }
    parcel.read(&mut length);
    let length = u32::from_le_bytes(length) as usize;
    if parcel.left() < length {
        return Err(damaged("too short"));
    }
    let mut json = vec![0; length];
    parcel.read(&mut json);
    let contents: Contents<T> =
        serde_json::from_slice(&json).map_err(|error| damaged(&error.to_string()))?;
    let meshes = (0..).zip(contents.meshes).map(|(id, mesh)| {
        let mesh = read_mesh(id, &mesh.content, mesh.length, &mut parcel)?;
        Ok(Arc::new(mesh))
    });
    let meshes = meshes.collect::<Result<_, FileError>>()?;
    match parcel.left() {
        0 => Ok((contents.letter, meshes)),
        _ => Err(damaged("something is left over")),
    }
}
