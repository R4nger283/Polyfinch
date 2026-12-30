use std::collections::BTreeMap;

use serde::Serialize;
use thiserror::Error;

use crate::document::{GroupId, MeshId, ObjectId};
use crate::file::FileError;
use crate::image::{ImageError, MAX_IMAGE_BYTES, MAX_IMAGE_SIDE};
use crate::io::ImportError;
use crate::journal::JournalError;
use crate::material::MaterialId;
use crate::mesh::MeshError;
use crate::shapes::ShapeError;

/// Everything the core can refuse. The English texts are for logs and for programs that drive
/// the core; the user sees the i18n text behind [`ErrorReport::message_key`].
#[derive(Debug, Clone, PartialEq, Error)]
pub enum CoreError {
    #[error(transparent)]
    Mesh(#[from] MeshError),
    #[error(transparent)]
    Shape(#[from] ShapeError),
    #[error(transparent)]
    File(#[from] FileError),
    #[error(transparent)]
    Journal(#[from] JournalError),
    #[error(transparent)]
    Import(#[from] ImportError),
    #[error(transparent)]
    Image(#[from] ImageError),
    #[error("object {0:?} does not exist")]
    ObjectNotFound(ObjectId),
    #[error("mesh {0:?} does not exist")]
    MeshNotFound(MeshId),
    #[error("group {0:?} does not exist")]
    GroupNotFound(GroupId),
    #[error("material {0:?} does not exist")]
    MaterialNotFound(MaterialId),
    #[error(
        "the object would end up more than 1000000 m away, or its size would become 0, negative \
         or change by a factor outside 0.000001 to 1000000"
    )]
    ObjectOutOfRange,
    #[error("the command needs at least one object")]
    NothingSelected,
    #[error("the command needs at least {needed} objects")]
    TooFewSelected { needed: usize },
    #[error("the objects are one group already")]
    AlreadyGrouped,
    #[error("none of the objects is in a group")]
    NotGrouped,
    #[error("an object cannot follow itself, not even through others")]
    FollowsItself,
    #[error("none of the objects is attached to another one")]
    NotAttached,
    #[error("there is no step that can be repeated here")]
    NothingToRepeat,
    #[error("the name is longer than {max} characters")]
    NameTooLong { max: usize },
    #[error("{0:?} is not a format that can be used here")]
    UnknownFormat(String),
    #[error("there is nothing to export")]
    NothingToExport,
    #[error("the result is larger than the format allows")]
    ExportTooLarge,
    #[error("not possible while something is being dragged")]
    Busy,
    #[error("no object is being edited; begin with edit.start")]
    NotEditing,
    #[error("a hidden object cannot be edited")]
    HiddenObject,
    #[error("the object has no such point, edge or face")]
    NoSuchElement,
    #[error("no points, edges or faces are selected; use edit.select")]
    NoElements,
    #[error("the command needs at least one selected edge")]
    NeedsEdges,
    #[error("the command needs at least one selected face")]
    NeedsFaces,
    #[error("the command needs at least {needed} selected points that can become one")]
    TooFewPoints { needed: usize },
    #[error("the command would change nothing here")]
    NothingChanges,
    #[error("nothing would be left of the object; delete the object instead")]
    NothingLeft,
    #[error("the selected faces are closed all around, so there is no rim to move inwards")]
    NoRim,
    #[error("one face cannot take the place of what is selected")]
    CannotDissolve,
    #[error(
        "no new face fits: needed are edges that form one line without branches, or at least \
         three points"
    )]
    CannotFill,
    #[error(
        "the line of edges needs an even number of edges, at least four, to be filled with a grid"
    )]
    NeedsEvenLine,
    #[error(
        "a bridge needs two separate lines of edges or two faces, both closed or both open, \
         with room for new faces between them"
    )]
    CannotBridge,
    #[error("there are no holes that could be closed")]
    NoHoles,
    #[error("the angle must be between 0 and a quarter turn")]
    AngleOutOfRange,
    #[error("the angle must be between 0 and half a turn")]
    BendOutOfRange,
    #[error("the faces beside these edges are flat; use mesh.setSmooth first")]
    NeedsSmooth,
    #[error("the number of cuts must be between 1 and {max}")]
    CutsOutOfRange { max: u32 },
    #[error(
        "the selected faces are not divided evenly: needed are rows of faces with four corners, or \
         triangles cut into smaller ones, from which the lines can be taken out all around"
    )]
    NotDivided,
    #[error("the result would have too many faces")]
    TooManyFaces,
    #[error("no line of edges to follow: select an edge, or two faces side by side")]
    NoLoop,
    #[error("only faces with four corners can be cut along a row, and there are none here")]
    NoQuads,
    #[error("the lines can only slide between their neighbours: -1 to 1, for a new cut less")]
    SlideOutOfRange,
    #[error("only lines of edges without branches can slide")]
    CannotSlide,
    #[error("a direction must have a length")]
    NoDirection,
    #[error(
        "no single way leads over the surface from one place of the path to the next one; add \
         places in between, and stay on the side that can be seen"
    )]
    KnifeUnclear,
    #[error("the path crosses itself inside a face")]
    KnifeCrosses,
    #[error("the path cuts no face in two; it has to run from one edge of a face to another")]
    KnifeCutsNothing,
    #[error(
        "the path comes back to the place on the edge where it began; it has to end at another \
         place of the edge, or to close inside the face"
    )]
    KnifeReturns,
    #[error(
        "with mirror editing no closed path fits into a face that lies on both sides; cut that \
         face in two along the middle first"
    )]
    KnifeRingOnMirror,
    #[error(
        "only edges between exactly two faces that face the same way, with room beside them, can be rounded"
    )]
    CannotBevel,
    #[error("the number of segments must be between 1 and {max}")]
    SegmentsOutOfRange { max: u32 },
    #[error(
        "what is selected would only turn within itself: the axis has to run beside it, or in line \
         with one of its sides"
    )]
    CannotSpin,
    #[error(
        "what is selected lies on both sides of the axis: after a full turn both would lie in the \
         same place"
    )]
    AcrossAxis,
    #[error("without a rise at most one full turn is possible, with one {max}")]
    TurnOutOfRange { max: u32 },
    #[error("the angle must be between -{max} and {max} degrees")]
    LeanOutOfRange { max: u32 },
    #[error("the two axes must be different")]
    SameAxis,
    #[error("no part of the object has a mirror image on its other side")]
    NotSymmetric,
    #[error("a factor must not be negative")]
    NegativeFactor,
    #[error("the value must be between {min} and {max}")]
    ValueOutOfRange { min: f32, max: f32 },
    #[error("the object has nothing like that")]
    NothingFound,
    #[error("the command needs exactly two selected points, edges or faces")]
    NeedsTwo,
    #[error(
        "the surface only opens between selected faces and others, or along at least two \
         selected edges in a row; a single one has to begin at a rim"
    )]
    CannotSplit,
    #[error(
        "the surface cannot be torn open there: a single point needs at least two faces around \
         it, and no edge with more than two"
    )]
    CannotRip,
    #[error("not possible while both sides are edited at once; use edit.setMirror to end that")]
    NotWithMirror,
    #[error("no way over the surface leads from one to the other")]
    NotConnected,
    #[error("the object has no such effect at place {index}, counted from 0")]
    ModifierNotFound { index: u32 },
    #[error("an object can have at most {max} effects")]
    TooManyModifiers { max: usize },
    #[error(
        "an effect of the object would lean afterwards; make the effect permanent, remove it, or \
         keep the rotation"
    )]
    ModifierLeans,
    /// An effect broke off while it was calculated.
    #[error("the effect could not be calculated")]
    ModifierFailed,
    #[error("the effect needs another object: name it in its value `with`")]
    NoPartner,
    #[error("an object cannot give itself its shape, also not by way of others")]
    ShapesItself,
    /// Nobody can say what is inside of it.
    #[error("object {0:?} is not closed all around; use mesh.closeHoles, or thicken it")]
    NotClosed(ObjectId),
    #[error("the objects do not touch each other, so there is nothing to cut or to share")]
    NotTouching,
    #[error("these objects cannot be combined; move one of them a little")]
    CannotCombine,
    #[error("a text needs at least one letter")]
    TextEmpty,
    #[error("a text has at most {max} letters")]
    TextTooLong { max: usize },
    #[error("there is no shape for the letter {letter:?}")]
    LetterUnknown { letter: char },
    #[error(
        "this is no text, or its shape has been changed since; only what comes from text.add can \
         be written anew"
    )]
    NotText,
    #[error("the line goes around nothing: an outline needs 3 to 10000 corners around an area")]
    OutlineEmpty,
    #[error("the last step is not a {0}")]
    NotAdjustable(&'static str),
    #[error("not a command: {0}")]
    InvalidCommand(String),
}

/// The form in which an error leaves the core.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorReport {
    /// Stable name for programs, e.g. `shape.sizeOutOfRange`.
    pub code: &'static str,
    /// i18n key of the text for the user. Several codes may share one text.
    pub message_key: &'static str,
    /// Values to fill into the text.
    pub params: BTreeMap<&'static str, ErrorParam>,
}

/// Lengths stay `f32` here: widened to `f64` the limit 0.000001 would reach the user as
/// 0.0000009999999974752427.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(untagged)]
pub enum ErrorParam {
    Count(u64),
    Length(f32),
    Letter(char),
}

impl CoreError {
    pub fn report(&self) -> ErrorReport {
        use ErrorParam::{Count, Length, Letter};

        let (code, message_key, params) = match *self {
            Self::Mesh(ref error) => (error.code(), "error.mesh.invalid", vec![]),
            Self::Shape(ShapeError::SizeOutOfRange { min, max, .. }) => (
                "shape.sizeOutOfRange",
                "error.shape.sizeOutOfRange",
                vec![("min", Length(min)), ("max", Length(max))],
            ),
            Self::Shape(ShapeError::SegmentsOutOfRange { segments, min, max }) => (
                "shape.segmentsOutOfRange",
                "error.shape.segmentsOutOfRange",
                vec![
                    ("segments", Count(segments.into())),
                    ("min", Count(min.into())),
                    ("max", Count(max.into())),
                ],
            ),
            Self::File(ref error) => (
                error.code(),
                match error {
                    FileError::NotPolyfinch => "error.file.notPolyfinch",
                    FileError::TooNew { .. } => "error.file.tooNew",
                    FileError::TooLarge => "error.file.tooLarge",
                    FileError::UnknownContent(_) => "error.file.unknownContent",
                    _ => "error.file.damaged",
                },
                match *error {
                    FileError::TooNew { version, supported } => {
                        vec![("version", Count(version)), ("supported", Count(supported))]
                    }
                    FileError::DuplicateId { id }
                    | FileError::WrongId { id }
                    | FileError::ImpossibleObject { id }
                    | FileError::ImpossibleMaterial { id }
                    | FileError::Mesh { id, .. } => vec![("id", Count(id))],
                    _ => vec![],
                },
            ),
            Self::Journal(JournalError::Unreadable) => {
                ("journal.unreadable", "error.journal.unreadable", vec![])
            }
            Self::Journal(JournalError::TooNew { version, supported }) => (
                "journal.tooNew",
                "error.journal.tooNew",
                vec![("version", Count(version)), ("supported", Count(supported))],
            ),
            Self::Journal(JournalError::WrongDocument) => (
                "journal.wrongDocument",
                "error.journal.wrongDocument",
                vec![],
            ),
            Self::Import(ref error) => error.report(),
            Self::Image(ImageError::NotAnImage) => {
                ("image.notAnImage", "error.image.notAnImage", vec![])
            }
            Self::Image(ImageError::Damaged) => ("image.damaged", "error.image.damaged", vec![]),
            Self::Image(ImageError::WrongSize { real, .. }) => (
                "image.wrongSize",
                "error.image.wrongSize",
                vec![
                    ("width", Count(real[0].into())),
                    ("height", Count(real[1].into())),
                ],
            ),
            Self::Image(ImageError::TooLarge) => (
                "image.tooLarge",
                "error.image.tooLarge",
                vec![
                    ("megabytes", Count(MAX_IMAGE_BYTES as u64 / 1024 / 1024)),
                    ("side", Count(MAX_IMAGE_SIDE.into())),
                ],
            ),
            Self::Image(ImageError::OpacityOutOfRange) => (
                "image.opacityOutOfRange",
                "error.image.opacityOutOfRange",
                vec![],
            ),
            Self::Image(ImageError::NotFound { id }) => (
                "document.imageNotFound",
                "error.document.corrupt",
                vec![("id", Count(id.0))],
            ),
            Self::Image(ImageError::NoImage) => ("image.none", "error.image.none", vec![]),
            Self::Image(ImageError::NoGeometry) => {
                ("image.noGeometry", "error.image.noGeometry", vec![])
            }
            Self::ObjectNotFound(id) => (
                "document.objectNotFound",
                "error.document.objectNotFound",
                vec![("id", Count(id.0))],
            ),
            Self::MeshNotFound(id) => (
                "document.meshNotFound",
                "error.document.corrupt",
                vec![("id", Count(id.0))],
            ),
            Self::GroupNotFound(id) => (
                "document.groupNotFound",
                "error.document.groupNotFound",
                vec![("id", Count(id.0))],
            ),
            Self::MaterialNotFound(id) => (
                "document.materialNotFound",
                "error.document.materialNotFound",
                vec![("id", Count(id.0))],
            ),
            Self::AlreadyGrouped => ("group.already", "error.group.already", vec![]),
            Self::NotGrouped => ("group.none", "error.group.none", vec![]),
            Self::FollowsItself => ("object.followsItself", "error.object.followsItself", vec![]),
            Self::NotClosed(id) => (
                "combine.notClosed",
                "error.combine.notClosed",
                vec![("id", Count(id.0))],
            ),
            Self::NotTouching => ("combine.notTouching", "error.combine.notTouching", vec![]),
            Self::CannotCombine => ("combine.impossible", "error.combine.impossible", vec![]),
            Self::NotAttached => ("object.notAttached", "error.object.notAttached", vec![]),
            Self::NothingToRepeat => (
                "session.nothingToRepeat",
                "error.session.nothingToRepeat",
                vec![],
            ),
            Self::ObjectOutOfRange => ("object.outOfRange", "error.object.outOfRange", vec![]),
            Self::NothingSelected => ("selection.empty", "error.selection.empty", vec![]),
            Self::TooFewSelected { needed } => (
                "selection.tooFew",
                "error.selection.tooFew",
                vec![("needed", Count(needed as u64))],
            ),
            Self::NameTooLong { max } => (
                "object.nameTooLong",
                "error.object.nameTooLong",
                vec![("max", Count(max as u64))],
            ),
            Self::OutlineEmpty => ("outline.empty", "error.outline.empty", vec![]),
            Self::TextEmpty => ("text.empty", "error.text.empty", vec![]),
            Self::TextTooLong { max } => (
                "text.tooLong",
                "error.text.tooLong",
                vec![("max", Count(max as u64))],
            ),
            Self::LetterUnknown { letter } => (
                "text.letterUnknown",
                "error.text.letterUnknown",
                vec![("letter", Letter(letter))],
            ),
            Self::NotText => ("text.none", "error.text.none", vec![]),
            Self::UnknownFormat(_) => ("format.unknown", "error.format.unknown", vec![]),
            Self::NothingToExport => ("export.empty", "error.export.empty", vec![]),
            Self::ExportTooLarge => ("export.tooLarge", "error.export.tooLarge", vec![]),
            Self::NotEditing => ("edit.notEditing", "error.edit.notEditing", vec![]),
            Self::HiddenObject => ("edit.hiddenObject", "error.edit.hiddenObject", vec![]),
            Self::NoSuchElement => ("edit.noSuchElement", "error.edit.noSuchElement", vec![]),
            Self::NoElements => ("edit.nothingSelected", "error.edit.nothingSelected", vec![]),
            Self::NeedsEdges => ("edit.needsEdges", "error.edit.needsEdges", vec![]),
            Self::NeedsFaces => ("edit.needsFaces", "error.edit.needsFaces", vec![]),
            Self::TooFewPoints { needed } => (
                "edit.tooFewPoints",
                "error.edit.tooFewPoints",
                vec![("needed", Count(needed as u64))],
            ),
            Self::NothingChanges => ("edit.nothingChanges", "error.edit.nothingChanges", vec![]),
            Self::NothingLeft => ("edit.nothingLeft", "error.edit.nothingLeft", vec![]),
            Self::NoRim => ("edit.noRim", "error.edit.noRim", vec![]),
            Self::CannotDissolve => ("edit.cannotDissolve", "error.edit.cannotDissolve", vec![]),
            Self::CannotFill => ("edit.cannotFill", "error.edit.cannotFill", vec![]),
            Self::NeedsEvenLine => ("edit.needsEvenLine", "error.edit.needsEvenLine", vec![]),
            Self::CannotBridge => ("edit.cannotBridge", "error.edit.cannotBridge", vec![]),
            Self::NoHoles => ("edit.noHoles", "error.edit.noHoles", vec![]),
            Self::AngleOutOfRange => ("edit.angleOutOfRange", "error.edit.angleOutOfRange", vec![]),
            Self::BendOutOfRange => ("edit.bendOutOfRange", "error.edit.bendOutOfRange", vec![]),
            Self::NeedsSmooth => ("edit.needsSmooth", "error.edit.needsSmooth", vec![]),
            Self::CutsOutOfRange { max } => (
                "edit.cutsOutOfRange",
                "error.edit.cutsOutOfRange",
                vec![("max", Count(max.into()))],
            ),
            Self::NotDivided => ("edit.notDivided", "error.edit.notDivided", vec![]),
            Self::TooManyFaces => ("edit.tooManyFaces", "error.edit.tooManyFaces", vec![]),
            Self::NoLoop => ("edit.noLoop", "error.edit.noLoop", vec![]),
            Self::NoQuads => ("edit.noQuads", "error.edit.noQuads", vec![]),
            Self::SlideOutOfRange => ("edit.slideOutOfRange", "error.edit.slideOutOfRange", vec![]),
            Self::CannotSlide => ("edit.cannotSlide", "error.edit.cannotSlide", vec![]),
            Self::NoDirection => ("edit.noDirection", "error.edit.noDirection", vec![]),
            Self::KnifeUnclear => ("edit.knifeUnclear", "error.edit.knifeUnclear", vec![]),
            Self::KnifeCrosses => ("edit.knifeCrosses", "error.edit.knifeCrosses", vec![]),
            Self::KnifeReturns => ("edit.knifeReturns", "error.edit.knifeReturns", vec![]),
            Self::KnifeRingOnMirror => (
                "edit.knifeRingOnMirror",
                "error.edit.knifeRingOnMirror",
                vec![],
            ),
            Self::KnifeCutsNothing => (
                "edit.knifeCutsNothing",
                "error.edit.knifeCutsNothing",
                vec![],
            ),
            Self::CannotBevel => ("edit.cannotBevel", "error.edit.cannotBevel", vec![]),
            Self::SegmentsOutOfRange { max } => (
                "edit.segmentsOutOfRange",
                "error.edit.segmentsOutOfRange",
                vec![("max", Count(max.into()))],
            ),
            Self::CannotSpin => ("edit.cannotSpin", "error.edit.cannotSpin", vec![]),
            Self::AcrossAxis => ("edit.acrossAxis", "error.edit.acrossAxis", vec![]),
            Self::TurnOutOfRange { max } => (
                "edit.turnOutOfRange",
                "error.edit.turnOutOfRange",
                vec![("max", Count(max.into()))],
            ),
            Self::LeanOutOfRange { max } => (
                "edit.leanOutOfRange",
                "error.edit.leanOutOfRange",
                vec![("max", Count(max.into()))],
            ),
            Self::SameAxis => ("edit.sameAxis", "error.edit.sameAxis", vec![]),
            Self::NotSymmetric => ("edit.notSymmetric", "error.edit.notSymmetric", vec![]),
            Self::NegativeFactor => ("edit.negativeFactor", "error.edit.negativeFactor", vec![]),
            Self::ValueOutOfRange { min, max } => (
                "edit.valueOutOfRange",
                "error.edit.valueOutOfRange",
                vec![("min", Length(min)), ("max", Length(max))],
            ),
            Self::NothingFound => ("edit.nothingFound", "error.edit.nothingFound", vec![]),
            Self::NeedsTwo => ("edit.needsTwo", "error.edit.needsTwo", vec![]),
            Self::CannotSplit => ("edit.cannotSplit", "error.edit.cannotSplit", vec![]),
            Self::CannotRip => ("edit.cannotRip", "error.edit.cannotRip", vec![]),
            Self::NotWithMirror => ("edit.notWithMirror", "error.edit.notWithMirror", vec![]),
            Self::NotConnected => ("edit.notConnected", "error.edit.notConnected", vec![]),
            Self::ModifierNotFound { .. } => {
                ("modifier.notFound", "error.modifier.notFound", vec![])
            }
            Self::TooManyModifiers { max } => (
                "modifier.tooMany",
                "error.modifier.tooMany",
                vec![("max", Count(max as u64))],
            ),
            Self::ModifierLeans => ("modifier.leans", "error.modifier.leans", vec![]),
            Self::ModifierFailed => ("modifier.failed", "error.modifier.failed", vec![]),
            Self::NoPartner => ("modifier.noPartner", "error.modifier.noPartner", vec![]),
            Self::ShapesItself => (
                "modifier.shapesItself",
                "error.modifier.shapesItself",
                vec![],
            ),
            Self::Busy => ("session.busy", "error.session.busy", vec![]),
            Self::NotAdjustable(_) => (
                "session.notAdjustable",
                "error.session.notAdjustable",
                vec![],
            ),
            Self::InvalidCommand(_) => ("command.invalid", "error.command.invalid", vec![]),
        };
        ErrorReport {
            code,
            message_key,
            params: params.into_iter().collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_has_the_shape_the_window_expects() {
        let error = CoreError::from(ShapeError::SizeOutOfRange {
            size: f32::NAN,
            min: 0.000_001,
            max: 1000.0,
        });
        let json = serde_json::to_string(&error.report()).unwrap();
        assert_eq!(
            json,
            r#"{"code":"shape.sizeOutOfRange","messageKey":"error.shape.sizeOutOfRange","params":{"max":1000.0,"min":0.000001}}"#
        );
    }

    #[test]
    fn mesh_errors_keep_their_own_code_but_share_one_text() {
        let report = CoreError::from(MeshError::PointNotFinite { point: 3 }).report();
        assert_eq!(report.code, "mesh.pointNotFinite");
        assert_eq!(report.message_key, "error.mesh.invalid");
    }
}
