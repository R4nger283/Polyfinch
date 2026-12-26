//! Polyfinch without a window, for scripts and for AI programs: the same core, with tools that
//! make up for not seeing. Objects are addressed by name, every answer has real measures, several
//! steps are carried out together or not at all, and pictures can be asked for.
//!
//! Nothing here opens a network connection. Files are only touched inside one folder, which the
//! user names when starting the program.

#![forbid(unsafe_code)]

mod catalog;
mod check;
mod folder;
pub mod mcp;
mod names;
mod picture;
mod png;
mod problem;
mod subjects;
mod summary;
mod texts;
pub mod tools;
mod workshop;

use std::path::Path;

use serde_json::{Value, json};

use catalog::Catalog;
use folder::Folder;
use texts::Texts;

pub use picture::{Picture, View};
pub use problem::Problem;
pub use texts::Language;
pub use workshop::{
    Answer, CheckInput, ExportInput, OpenInput, PictureInput, RunInput, SaveInput, SceneInput,
    Step, Workshop,
};

/// The overview of the catalogue, or everything about the subjects and commands in `about`. Needs
/// no folder.
pub fn describe(language: Language, about: &[String]) -> Result<Value, Problem> {
    let catalog = Catalog::new(&Texts::new(language)?)?;
    Ok(match about {
        [] => serde_json::to_value(catalog.overview())?,
        _ => serde_json::to_value(catalog.details(about)?)?,
    })
}

/// Writes the whole catalogue into a file, which can be searched. It is too long to be read at
/// once.
pub fn write_catalog(
    language: Language,
    folder: &Path,
    file: &str,
    may_replace: bool,
) -> Result<Value, Problem> {
    let all = Catalog::new(&Texts::new(language)?)?.everything()?;
    let text = format!("{all:#}\n");
    let mut folder = Folder::new(folder)?;
    folder.write(file, text.as_bytes(), may_replace)?;
    Ok(json!({ "saved": file, "folder": folder.shown(), "bytes": text.len() }))
}
