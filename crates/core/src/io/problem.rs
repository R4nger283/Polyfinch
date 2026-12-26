//! What can be wrong with a file, and what an import leaves out.

use std::borrow::Cow;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::error::ErrorParam::{self, Count, Length};
use crate::shapes::SIZE_RANGE;

/// Why a file cannot be imported.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum ImportError {
    #[error("the file is larger than {max_megabytes} MB")]
    FileTooLarge { max_megabytes: u32 },
    #[error("the content is not of the chosen format")]
    WrongFormat,
    #[error("version {version} of the format is not supported")]
    UnsupportedVersion { version: u32 },
    #[error("the file ends too early, after {bytes} bytes")]
    Incomplete { bytes: usize },
    #[error("line {line} makes no sense")]
    BadLine { line: usize },
    #[error("{part:?} {index} is damaged")]
    Damaged { part: FilePart, index: usize },
    #[error("the geometry is compressed")]
    Compressed,
    #[error("the geometry is in another file")]
    ExternalFile,
    #[error("the file has no surfaces")]
    Empty,
    #[error("the drawing has no areas, only text, pictures or nothing")]
    EmptyDrawing,
    #[error("the file has more than {max} triangles")]
    TooDetailed { max: usize },
    #[error("the file has more than {max} objects")]
    TooManyObjects { max: usize },
    #[error("the model is not between {min} and {max} metres")]
    SizeOutOfRange { min: f32, max: f32 },
}

/// Counted from 0, in the order of the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilePart {
    Point,
    Face,
    Buffer,
    BufferView,
    Accessor,
    Mesh,
    Node,
    Scene,
}

impl ImportError {
    pub(super) fn size_out_of_range() -> Self {
        Self::SizeOutOfRange {
            min: *SIZE_RANGE.start(),
            max: *SIZE_RANGE.end(),
        }
    }

    /// For text, `line` counted from 1. The very last line was most likely cut off: that is how
    /// half a download looks.
    pub(super) fn bad_line(text: &[u8], line: usize) -> Self {
        let is_last = text.split(|&byte| byte == b'\n').nth(line).is_none();
        if is_last {
            Self::Incomplete { bytes: text.len() }
        } else {
            Self::BadLine { line }
        }
    }

    /// Code, i18n key and parameters for [`crate::CoreError::report`].
    pub(crate) fn report(&self) -> (&'static str, &'static str, Vec<(&'static str, ErrorParam)>) {
        match *self {
            Self::FileTooLarge { max_megabytes } => (
                "import.fileTooLarge",
                "error.import.fileTooLarge",
                vec![("max", Count(max_megabytes.into()))],
            ),
            Self::WrongFormat => ("import.wrongFormat", "error.import.wrongFormat", vec![]),
            Self::UnsupportedVersion { version } => (
                "import.unsupportedVersion",
                "error.import.unsupportedVersion",
                vec![("version", Count(version.into()))],
            ),
            Self::Incomplete { bytes } => (
                "import.incomplete",
                "error.import.incomplete",
                vec![("bytes", Count(bytes as u64))],
            ),
            Self::BadLine { line } => (
                "import.badLine",
                "error.import.badLine",
                vec![("line", Count(line as u64))],
            ),
            Self::Damaged { part, index } => (
                part.code(),
                "error.import.damaged",
                vec![("index", Count(index as u64))],
            ),
            Self::Compressed => ("import.compressed", "error.import.compressed", vec![]),
            Self::ExternalFile => ("import.externalFile", "error.import.externalFile", vec![]),
            Self::Empty => ("import.empty", "error.import.empty", vec![]),
            Self::EmptyDrawing => ("import.emptyDrawing", "error.import.emptyDrawing", vec![]),
            Self::TooDetailed { max } => (
                "import.tooDetailed",
                "error.import.tooDetailed",
                vec![("max", Count(max as u64))],
            ),
            Self::TooManyObjects { max } => (
                "import.tooManyObjects",
                "error.import.tooManyObjects",
                vec![("max", Count(max as u64))],
            ),
            Self::SizeOutOfRange { min, max } => (
                "import.sizeOutOfRange",
                "error.import.sizeOutOfRange",
                vec![("min", Length(min)), ("max", Length(max))],
            ),
        }
    }
}

impl FilePart {
    /// They share one text; the code tells developers where to look.
    fn code(self) -> &'static str {
        match self {
            Self::Point => "import.damagedPoint",
            Self::Face => "import.damagedFace",
            Self::Buffer => "import.damagedBuffer",
            Self::BufferView => "import.damagedBufferView",
            Self::Accessor => "import.damagedAccessor",
            Self::Mesh => "import.damagedMesh",
            Self::Node => "import.damagedNode",
            Self::Scene => "import.damagedScene",
        }
    }
}

/// Something that was in the file and is not in the scene.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Loss {
    BrokenFaces,
    SplitFaces,
    LooseParts,
    Curves,
    EmptyObjects,
    Materials,
    Textures,
    Skins,
    Animations,
    ShapeKeys,
    UnknownExtensions,
    Colours,
    Texts,
    Pictures,
    DrawingEffects,
}

impl Loss {
    pub fn message_key(self) -> &'static str {
        match self {
            // Fewer than three different corners.
            Self::BrokenFaces => "warning.import.brokenFaces",
            // Outlines that visit a point twice; they became triangles.
            Self::SplitFaces => "warning.import.splitFaces",
            // Lines and points that belong to no face.
            Self::LooseParts => "warning.import.looseParts",
            Self::Curves => "warning.import.curves",
            Self::EmptyObjects => "warning.import.emptyObjects",
            Self::Materials => "warning.import.materials",
            Self::Textures => "warning.import.textures",
            Self::Skins => "warning.import.skins",
            Self::Animations => "warning.import.animations",
            Self::ShapeKeys => "warning.import.shapeKeys",
            Self::UnknownExtensions => "warning.import.unknownExtensions",
            // The rest is about drawings.
            Self::Colours => "warning.import.colours",
            Self::Texts => "warning.import.texts",
            Self::Pictures => "warning.import.pictures",
            // Masks and filters.
            Self::DrawingEffects => "warning.import.drawingEffects",
        }
    }
}

/// Tells the user what an import left out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct ImportWarning {
    /// i18n key of the text, e.g. `warning.import.materials`.
    pub message_key: Cow<'static, str>,
    /// How many there were, at least 1; fills `{{count}}` in the text.
    pub count: u32,
}
