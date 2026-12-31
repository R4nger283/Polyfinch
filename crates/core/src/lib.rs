//! Polyfinch core: the document and its geometry, without any user interface.
//!
//! Conventions: right-handed, Z up, a model faces -Y, 1 unit = 1 metre, positions are `f32`,
//! and a face is seen from the front when its corners run counter-clockwise.

#![forbid(unsafe_code)]

mod ahead;
mod arrange;
mod boxes;
#[cfg(feature = "catalog")]
mod catalog;
mod clip;
mod coat;
mod command;
mod counts;
mod cutting;
mod directions;
mod document;
mod drawing;
mod edit;
mod errands;
mod error;
mod evaluate;
#[cfg(any(test, feature = "catalog"))]
mod examples;
mod file;
mod frames;
mod image;
pub mod io;
mod journal;
mod listing;
mod magnet;
mod material;
mod mesh;
mod mesh_json;
mod modifiers;
mod outline;
mod patterns;
mod pen;
mod picking;
mod placement;
mod printing;
#[cfg(test)]
mod random_tests;
mod relations;
mod render;
mod repeat;
mod saved_material;
mod screen;
mod session;
pub mod shapes;
mod sharing;
mod surfaces;
mod table;
mod text;
mod texture;
mod transform;
mod triangulate;
mod unwrap;

pub use ahead::make_ahead;
pub use arrange::{AlignTo, Axis};
#[cfg(feature = "catalog")]
pub use catalog::{CommandExample, command_examples, command_schema};
pub use clip::Clip;
pub use command::{Command, ImportedMaterial, ImportedObject};
pub use counts::{Counter, Counts, SceneCounts};
pub use cutting::Role;
pub use directions::FaceDirections;
pub use document::{
    Difference, Document, GroupId, ImageId, MeshId, ModifierInfo, Object, ObjectId, ObjectInfo,
    ObjectName,
};
pub use drawing::{Drawing, Drawn, EditUpdate, More, RenderPart, Room, Wanted};
pub use edit::{
    AxisSide, BisectKeep, Combining, CutHit, Edit, EditBuffers, EditInfo, EditPart, ElementHit,
    ElementKind, Elements, ExtrudeWay, Falloff, Fineness, FlatBox, FlatInfo, FlatView, KnifeHit,
    KnifePlace, MergeAt, OriginAt, PartName, PointRails, Repair, SelectBy, SelectHow, Sight,
    SlideRail, Soft, SoftArea,
};
pub use errands::Calculator;
pub use error::{CoreError, ErrorParam, ErrorReport};
pub use evaluate::Evaluated;
pub use file::{FORMAT_VERSION, FileError, Packing, Parcel, Source, repack, thumbnail};
pub use frames::{Around, Axes};
pub use image::{
    Card, Facing, Image, ImageBytes, ImageDepth, ImageError, ImageFormat, ImageInfo, ImageLook,
    NewImage,
};
pub use journal::{JOURNAL_VERSION, JournalError};
pub use listing::{Listed, ObjectUpdate};
pub use magnet::{SnapRest, SnapTo};
pub use material::{
    Color, LookChange, Material, MaterialId, MaterialInfo, MaterialLook, Paint, PaintHit, Palette,
};
pub use mesh::{Bounds, EdgeLook, EdgeMark, FaceLook, Look, MarkedEdge, MeshData, MeshError};
pub use modifiers::{Beside, End, Modifier, ModifierProblem, StackedModifier, WallSide};
pub use outline::{Outline, OutlineBody};
pub use patterns::Pattern;
pub use picking::{Ray, RayHit};
pub use printing::{
    PrintCheck, PrintFinding, PrintFlaw, PrintOptions, PrintPlace, PrintReport, fits_plate,
};
pub use relations::{Group, GroupInfo};
pub use render::RenderBuffers;
pub use screen::{ScreenArea, ScreenView};
pub use session::{
    Change, ChangeKind, HistoryInfo, HistoryLimits, HistorySteps, Recovery, Session,
};
pub use surfaces::{Footing, Rest, Side, Surface};
pub use text::{Text, TextAlign};
pub use texture::{Texture, TextureAdjustment, TextureChange};
pub use transform::Transform;
pub use unwrap::{Laid, Layout, Unwrapped, unwrap};
