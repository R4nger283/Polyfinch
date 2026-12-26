//! What two copies of the core send each other: something small and the geometry that belongs to
//! it, as bytes. They share no memory, because one of them works away from the window. Unlike the
//! text of a command a parcel is made and read in a moment. Never written to a disk: both ends are
//! always the same version of the program.

use std::sync::Arc;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use super::parts::{Block, StoredData, pack, unpack};
use super::zip::{ZipReader, ZipWriter};
use super::{FileError, MAX_UNPACKED};
use crate::mesh::MeshData;

const CONTENTS: &str = "parcel.json";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Contents<T> {
    letter: T,
    meshes: Vec<StoredData>,
}

pub(crate) fn wrap<'a, T: Serialize>(
    letter: T,
    meshes: impl IntoIterator<Item = &'a MeshData>,
) -> Result<Vec<u8>, FileError> {
    let mut parcel = ZipWriter::default();
    let mut stored = vec![];
    for (id, mesh) in (0..).zip(meshes) {
        let (kind, content, bytes) = pack(mesh);
        let buffer = format!("{id}.bin");
        parcel.add(&buffer, &bytes, false)?;
        stored.push(StoredData {
            id,
            kind: kind.to_owned(),
            content,
            buffer,
        });
    }
    let contents = Contents {
        letter,
        meshes: stored,
    };
    let contents = serde_json::to_vec(&contents)
        .map_err(|error| FileError::unreadable(CONTENTS, &error.to_string()))?;
    parcel.add(CONTENTS, &contents, false)?;
    parcel.finish()
}

pub(crate) fn unwrap<T: DeserializeOwned>(
    parcel: &[u8],
) -> Result<(T, Vec<Arc<MeshData>>), FileError> {
    let parcel = ZipReader::new(parcel)?;
    let contents: Contents<T> = serde_json::from_slice(&parcel.read(CONTENTS, MAX_UNPACKED)?)
        .map_err(|error| FileError::unreadable(CONTENTS, &error.to_string()))?;
    let meshes = contents.meshes.into_iter().map(|data| {
        match unpack(&data, &parcel.read(&data.buffer, MAX_UNPACKED)?)? {
            Block::Mesh(mesh) => Ok(mesh),
            Block::Image(_) => Err(FileError::UnknownContent(data.kind)),
        }
    });
    Ok((contents.letter, meshes.collect::<Result<_, _>>()?))
}
