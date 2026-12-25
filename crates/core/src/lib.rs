//! Polyfinch core: the document and its geometry, without any user interface.
//!
//! Conventions: right-handed, Z up, a model faces -Y, 1 unit = 1 metre, positions are `f32`,
//! and a face is seen from the front when its corners run counter-clockwise.

#![forbid(unsafe_code)]

mod arrange;
#[cfg(feature = "catalog")]
mod catalog;
mod clip;
mod command;
mod counts;
mod directions;
mod document;
mod edit;
mod error;
mod evaluate;
#[cfg(any(test, feature = "catalog"))]
mod examples;
mod file;
mod frames;
mod image;
pub mod io;
mod journal;
mod magnet;
mod mesh;
mod mesh_json;
mod picking;
mod placement;
#[cfg(test)]
mod random_tests;
mod relations;
mod render;
mod repeat;
mod screen;
mod session;
pub mod shapes;
mod transform;
mod triangulate;

pub use arrange::{AlignTo, Axis};
#[cfg(feature = "catalog")]
pub use catalog::{CommandExample, command_examples, command_schema};
pub use clip::Clip;
pub use command::{Command, ImportedObject};
pub use counts::{Counter, Counts, SceneCounts};
pub use directions::FaceDirections;
pub use document::{
    Difference, Document, GroupId, ImageId, MeshId, Object, ObjectId, ObjectInfo, ObjectName,
};
pub use edit::{
    AxisSide, BisectKeep, CutHit, Edit, EditBuffers, EditInfo, EditPart, ElementHit, ElementKind,
    Elements, ExtrudeWay, Falloff, KnifeHit, KnifeMemory, KnifePlace, MergeAt, OriginAt, PartName,
    PointRails, SelectBy, SelectHow, Sight, SlideRail, Soft, SoftArea,
};
pub use error::{CoreError, ErrorParam, ErrorReport};
pub use evaluate::Evaluated;
pub use file::{FORMAT_VERSION, FileError, thumbnail};
pub use frames::{Around, Axes};
pub use image::{
    Card, Facing, Image, ImageBytes, ImageDepth, ImageError, ImageFormat, ImageInfo, ImageLook,
    NewImage,
};
pub use journal::{JOURNAL_VERSION, JournalError};
pub use magnet::{SnapRest, SnapTo};
pub use mesh::{Bounds, EdgeLook, Look, MeshData, MeshError};
pub use picking::{Ray, RayHit};
pub use relations::{Group, GroupInfo};
pub use render::RenderBuffers;
pub use screen::{ScreenArea, ScreenView};
pub use session::{
    Change, ChangeKind, HistoryInfo, HistoryLimits, HistorySteps, Recovery, Session,
};
pub use transform::Transform;
