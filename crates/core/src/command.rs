//! Everything that can be done to a document. A command is plain data: it can be stored, sent and
//! repeated, and the same document with the same command always gives the same result.
//!
//! There is no `undo` here. [`crate::Session`] keeps the document from before.
//!
//! Lessons and saved journals contain these names and fields: never rename one, add a new one and
//! keep the old spelling as a serde `alias`.

use std::collections::BTreeSet;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::arrange::{self, AlignTo, Axis};
use crate::clip::{Clip, Geometry};
use crate::document::{Document, GroupId, ImageId, MAX_NAME_LENGTH, Object, ObjectId, ObjectName};
use crate::edit::{
    self, AxisSide, BisectKeep, Combining, ElementKind, ElementTrait, Elements, ExtrudeWay,
    KnifePlace, MergeAt, OriginAt, Rearrangement, Repair, SelectBy, SelectHow, SimilarBy, Soft,
    Stroke, TriangleWay,
};
use crate::error::CoreError;
use crate::frames::{self, Around, Axes};
use crate::image::{self, Facing, Image, ImageBytes, ImageDepth, ImageError, ImageLook, NewImage};
use crate::io::{ImportError, MAX_MATERIALS, MAX_OBJECTS, new_material};
use crate::material::{Color, MATERIAL_NAME, MaterialId, MaterialLook, Paint};
use crate::mesh::MeshData;
use crate::modifiers::{self, Modifier};
use crate::outline::{self, Outline};
use crate::relations::{GROUP_NAME, Group};
use crate::screen::ScreenView;
use crate::shapes::{SIZE_RANGE, Shape};
use crate::surfaces::{self, Footing, Side};
use crate::text::{self, Text, TextAlign, TextChange};
use crate::texture::MapKind;
use crate::transform::Transform;
use crate::unwrap::{self, Layout, Task};

/// i18n key of the default name for objects that are no ready-made shape.
const UNNAMED: &str = "object.unnamed";
/// The same for reference pictures.
const IMAGE: &str = "object.image";

/// One object of `object.import`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "catalog", derive(schemars::JsonSchema))]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct ImportedObject {
    /// At most 100 characters. If the name is taken a number is added; an empty text gives the
    /// default name.
    pub name: String,
    /// Which of the meshes it shows, counted from 0. Objects with the same mesh become linked
    /// copies: editing one edits all.
    pub mesh: u32,
    /// Where it stands, how it is turned and how much it is stretched.
    pub transform: Transform,
    /// For every slot of its mesh which of the materials it has, counted from 0; `null` for none.
    /// Left out if the object has none at all.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(test, ts(optional, as = "Option<Vec<Option<u32>>>"))]
    pub materials: Vec<Option<u32>>,
}

/// One material of `object.import`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "catalog", derive(schemars::JsonSchema))]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct ImportedMaterial {
    /// At most 100 characters. Without a name it goes away with the last object that has it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    #[cfg_attr(test, ts(optional, as = "Option<String>"))]
    pub name: String,
    /// What a surface with it looks like. `image` in its `texture` is one of the pictures that come
    /// along, counted from 0.
    pub look: MaterialLook,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "name",
    content = "params",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
#[cfg_attr(feature = "catalog", derive(schemars::JsonSchema))]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum Command {
    /// Adds a ready-made shape and selects it.
    #[serde(rename = "object.add")]
    AddObject {
        /// What kind and how large.
        shape: Shape,
        /// Where the middle of its base stands, in metres. Z is up, the front faces -Y.
        position: [f32; 3],
        /// How it stands there, if not upright as on the ground: for a place on a wall or on
        /// another surface that is not level.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(test, ts(optional))]
        on: Option<Footing>,
    },
    /// Adds words as a solid body and selects it. They lie on the ground and are read from above,
    /// from left to right along X; turn the object by 90 degrees around X to make them stand.
    #[serde(rename = "text.add")]
    AddText {
        text: Text,
        /// Where the middle of its base lies, in metres.
        position: [f32; 3],
    },
    /// Writes other words, or the same ones in another size. What is left out stays as it is.
    /// Linked copies change too. Works only on what `text.add` has made, and no longer once its
    /// points, edges or faces have been changed.
    #[serde(rename = "text.set")]
    SetText {
        object: ObjectId,
        /// 1 to 250 letters. A line break begins a new line.
        #[serde(default)]
        #[cfg_attr(test, ts(optional))]
        words: Option<String>,
        /// How high a capital letter is, in metres as measured in the scene.
        #[serde(default)]
        #[cfg_attr(test, ts(optional))]
        size: Option<f32>,
        /// How thick the letters are, in metres as measured in the scene.
        #[serde(default)]
        #[cfg_attr(test, ts(optional))]
        depth: Option<f32>,
        /// How several lines stand to each other.
        #[serde(default)]
        #[cfg_attr(test, ts(optional))]
        align: Option<TextAlign>,
    },
    /// Makes a body out of a closed line that is drawn on a flat sheet, and selects it. This is
    /// the way to forms that no ready-made shape has: a star, a house seen from the front, a
    /// vase. It stands exactly where it is drawn.
    #[serde(rename = "outline.add")]
    AddOutline {
        outline: Outline,
        /// Where the origin of the sheet lies, in metres. X goes to the right on it and Y to the
        /// back.
        position: [f32; 3],
        /// Turns the sheet around its origin: around the X, then the Y, then the Z axis of the
        /// world. With `[90, 0, 0]` it stands and is seen from the front. Left out it lies on the
        /// ground, seen from above.
        #[serde(default)]
        #[cfg_attr(test, ts(optional, as = "Option<[f32; 3]>"))]
        degrees: [f32; 3],
    },
    /// Adds objects with their own geometry and selects them. Importing a file ends in this
    /// command. It holds the geometry itself and not the file, so that repeating it depends
    /// neither on the disk nor on how a later version reads the format.
    #[serde(rename = "object.import")]
    ImportObjects {
        /// Points and faces, each mesh once. At least one; no coordinate beyond 1 000 000 m.
        #[cfg_attr(
            feature = "catalog",
            schemars(with = "Vec<crate::mesh_json::MeshArrays>")
        )]
        #[cfg_attr(test, ts(as = "Vec<crate::mesh_json::MeshArrays>"))]
        meshes: Vec<MeshData>,
        /// 1 to 10 000.
        objects: Vec<ImportedObject>,
        /// At most 1000. One that is in the scene already, with the same name and look, is used
        /// again; those that no object has are left out.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[cfg_attr(test, ts(optional, as = "Option<Vec<ImportedMaterial>>"))]
        materials: Vec<ImportedMaterial>,
        /// The pictures on the materials: the unchanged bytes of PNG or JPEG files as base64 text,
        /// with the same limits as for `image.add`. Those that nothing shows are left out.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        // Not in the catalogue: a program that writes text cannot write a picture down.
        #[cfg_attr(feature = "catalog", schemars(skip))]
        #[cfg_attr(test, ts(optional, type = "Array<string>"))]
        images: Vec<ImageBytes>,
        /// The name of a group that they all go into; an empty text gives the default name. Only
        /// for two objects or more.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(test, ts(optional))]
        group: Option<String>,
    },
    /// Adds what was copied from this document or another one, and selects it.
    #[serde(rename = "object.paste")]
    #[cfg_attr(feature = "catalog", schemars(skip))]
    PasteObjects {
        /// Made by `Session::copy`. A program that writes commands itself uses `object.import`.
        #[cfg_attr(test, ts(type = "unknown"))]
        clip: Clip,
        /// From where everything was copied, in metres.
        offset: [f32; 3],
    },
    /// Adds a shape that the user has kept for all projects, and selects it.
    #[serde(rename = "object.addSaved")]
    #[cfg_attr(feature = "catalog", schemars(skip))]
    AddSaved {
        /// Made by `Clip::from_file`.
        #[cfg_attr(test, ts(type = "unknown"))]
        clip: Clip,
        /// What its object or group is called: at most 100 characters. Several things that do not
        /// belong together become a group of this name. An empty text leaves everything as it is.
        name: String,
        /// From where it was when it was kept, in metres.
        offset: [f32; 3],
    },
    /// Adds a reference picture and selects it: a photo, a drawing or a plan that stands in the
    /// scene as a flat card, to model along it. It is an object like any other, but has no
    /// geometry that could be edited or exported.
    // Not in the catalogue, nor is the next one: a program that writes text cannot see a picture,
    // and cannot reasonably write one down either.
    #[serde(rename = "image.add")]
    #[cfg_attr(feature = "catalog", schemars(skip))]
    AddImage {
        /// The unchanged bytes of a PNG or JPEG file as base64 text. At most 20 MB, 16 384 pixels
        /// on each side and 134 217 728 pixels altogether. Stored once, however often it is used.
        #[cfg_attr(test, ts(type = "string"))]
        data: ImageBytes,
        /// At most 100 characters; an empty text gives the default name.
        text: String,
        /// Width and height in pixels as the picture is shown, if they are known. The command is
        /// refused when the picture has another size.
        #[serde(default)]
        #[cfg_attr(test, ts(optional))]
        pixels: Option<[u32; 2]>,
        /// Where the middle of the picture goes, in metres.
        position: [f32; 3],
        /// How wide it is in the scene, in metres: 0.000001 to 1 000 000. The height follows from
        /// the picture.
        width: f32,
        /// From which side the picture is seen the right way round; `front` if it is left out.
        #[serde(default)]
        #[cfg_attr(test, ts(optional, as = "Option<Facing>"))]
        facing: Facing,
        /// How it is shown; as an opaque part of the scene if it is left out.
        #[serde(default)]
        #[cfg_attr(test, ts(optional, as = "Option<ImageLook>"))]
        look: ImageLook,
    },
    /// Changes how reference pictures are shown. What is left out stays as it is, and so do
    /// objects in the list that are no pictures.
    #[serde(rename = "image.setLook")]
    #[cfg_attr(feature = "catalog", schemars(skip))]
    SetImageLook {
        /// At least one of them a picture.
        objects: Vec<ObjectId>,
        /// From 0, invisible, to 1, opaque.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(test, ts(optional))]
        opacity: Option<f32>,
        /// What the picture is drawn over: like other objects, behind everything or over
        /// everything.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(test, ts(optional))]
        depth: Option<ImageDepth>,
        /// Left and right swapped, as in a mirror.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(test, ts(optional))]
        mirrored: Option<bool>,
        /// Whether clicks and selection boxes go through the picture.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(test, ts(optional))]
        locked: Option<bool>,
    },
    /// Turns reference pictures into ordinary flat objects that show the same picture in the same
    /// place and size, so that they can be edited and exported. Objects in the list that are no
    /// pictures stay as they are.
    #[serde(rename = "image.toPlane")]
    #[cfg_attr(feature = "catalog", schemars(skip))]
    ImagesToPlanes {
        /// At least one of them a picture.
        objects: Vec<ObjectId>,
    },
    /// Removes objects from the scene. What is attached to them stays where it is.
    #[serde(rename = "object.delete")]
    DeleteObjects {
        /// At least one.
        objects: Vec<ObjectId>,
    },
    /// Copies objects and selects the copies. Copies of a whole group are a new group.
    #[serde(rename = "object.duplicate")]
    DuplicateObjects {
        /// At least one.
        objects: Vec<ObjectId>,
        /// From each original to its copy, in metres.
        offset: [f32; 3],
        /// Linked copies share their geometry: editing one edits all.
        linked: bool,
    },
    /// Moves objects and everything that is attached to them, like all commands that change where
    /// an object is or how large it is.
    #[serde(rename = "object.move")]
    MoveObjects {
        /// At least one.
        objects: Vec<ObjectId>,
        /// In metres along the axes of the world.
        offset: [f32; 3],
    },
    /// Turns objects together, as if they were one, around a line, or each around its own.
    #[serde(rename = "object.rotate")]
    RotateObjects {
        /// At least one.
        objects: Vec<ObjectId>,
        /// Direction of the line; its length does not matter but must not be 0.
        axis: [f32; 3],
        /// In radians, counter-clockwise when the axis points at the viewer.
        angle: f32,
        /// A point of the line, in metres.
        pivot: [f32; 3],
        /// What stays in place, if not `pivot`, which is not used then.
        #[serde(default, skip_serializing_if = "Around::is_pivot")]
        #[cfg_attr(test, ts(optional, as = "Option<Around>"))]
        around: Around,
        /// Along which axes `axis` is given; usually those of the world. A whole group has no own
        /// ones and takes those of the world.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(test, ts(optional))]
        axes: Option<Axes>,
        /// Along the axes of this object instead of `axes`. It need not be in the list.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "catalog", schemars(with = "ObjectId"))]
        #[cfg_attr(test, ts(optional))]
        axes_of: Option<ObjectId>,
    },
    /// Stretches or shrinks objects, each along its own axes or all along the same. A reference
    /// picture keeps its proportions.
    #[serde(rename = "object.resize")]
    ResizeObjects {
        /// At least one.
        objects: Vec<ObjectId>,
        /// Greater than 0; 1 changes nothing, 2 doubles.
        factor: [f32; 3],
        /// The point that stays in place, in metres.
        pivot: [f32; 3],
        /// What stays in place, if not `pivot`, which is not used then.
        #[serde(default, skip_serializing_if = "Around::is_pivot")]
        #[cfg_attr(test, ts(optional, as = "Option<Around>"))]
        around: Around,
        /// Along which axes `factor` is given; usually each object's own. An object that is turned
        /// against them keeps its right angles and grows along its own axes accordingly.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(test, ts(optional))]
        axes: Option<Axes>,
        /// Along the axes of this object instead of `axes`. It need not be in the list.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "catalog", schemars(with = "ObjectId"))]
        #[cfg_attr(test, ts(optional))]
        axes_of: Option<ObjectId>,
    },
    /// Makes objects larger or smaller as a whole, like a picture of them, together with what is
    /// attached to them. Unlike after `object.resize`, the lengths in their effects have changed as
    /// well, such as the thickness of a wall.
    #[serde(rename = "object.resizeWhole")]
    ResizeWhole {
        /// At least one.
        objects: Vec<ObjectId>,
        /// Greater than 0; 1 changes nothing, 2 doubles.
        factor: f32,
        /// The point that stays in place, in metres.
        pivot: [f32; 3],
    },
    /// Puts an object at a place, keeping its rotation and size.
    #[serde(rename = "object.setPosition")]
    SetPosition {
        object: ObjectId,
        /// Of the object's origin, in metres. The origin of a shape is the middle of its base.
        position: [f32; 3],
    },
    /// Turns an object to an exact rotation around its origin.
    #[serde(rename = "object.setRotation")]
    SetRotation {
        object: ObjectId,
        /// Around the X, then the Y, then the Z axis of the world.
        degrees: [f32; 3],
    },
    /// Replaces position, rotation and stretching at once.
    #[serde(rename = "object.setTransform")]
    SetTransform {
        object: ObjectId,
        transform: Transform,
    },
    /// Gives an object exact measures. A reference picture keeps its proportions: the side that
    /// changes more counts. Effects may not allow every size, as a pipe with a knee is always as
    /// wide as it is high: then the object only comes near to it.
    #[serde(rename = "object.setSize")]
    SetSize {
        object: ObjectId,
        /// In metres along the object's own axes, greater than 0. An axis along which the object
        /// is flat stays flat.
        size: [f32; 3],
    },
    /// Moves each object up or down until its lowest point touches the ground (z = 0). A whole
    /// group and an object with everything attached to it move as one; the same is true for
    /// aligning and distributing.
    #[serde(rename = "object.dropToGround")]
    DropToGround {
        /// At least one.
        objects: Vec<ObjectId>,
    },
    /// Puts objects on a surface, such as the side of another object, and turns them so that one of
    /// their sides lies on it. Several of them, and what is attached to them, keep their places to
    /// each other.
    #[serde(rename = "object.placeOn")]
    PlaceObjects {
        /// At least one.
        objects: Vec<ObjectId>,
        /// Where the middle of that side comes to, in metres.
        at: [f32; 3],
        /// How they stand there.
        on: Footing,
        /// Which side lies on the surface. Left out, the one on which they stand now: the lowest
        /// one, or one that touches something, as on a wall.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(test, ts(optional))]
        side: Option<Side>,
        /// How deep they go into the surface, in metres; negative for above it. 0 if it is left
        /// out.
        #[serde(default, skip_serializing_if = "surfaces::is_zero")]
        #[cfg_attr(test, ts(optional, as = "Option<f32>"))]
        depth: f32,
    },
    /// Lines objects up with one side or the middle of the box around all of them.
    #[serde(rename = "object.align")]
    AlignObjects {
        /// At least two, or one and the anchor.
        objects: Vec<ObjectId>,
        /// The direction in which they move.
        axis: Axis,
        /// Which side ends up in one line.
        to: AlignTo,
        /// The one that stays where it is: the others line up with the box around it alone. It
        /// need not be in the list.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "catalog", schemars(with = "ObjectId"))]
        #[cfg_attr(test, ts(optional))]
        anchor: Option<ObjectId>,
    },
    /// Makes the gaps between neighbouring objects equal. The two outermost ones stay in place.
    #[serde(rename = "object.distribute")]
    DistributeObjects {
        /// At least three.
        objects: Vec<ObjectId>,
        /// The direction in which they move.
        axis: Axis,
    },
    /// Makes objects a group: a click on one of them selects all. Groups in the list become part of
    /// the new one when all of their objects are given.
    #[serde(rename = "group.create")]
    CreateGroup {
        /// At least two.
        objects: Vec<ObjectId>,
        /// At most 100 characters. If the name is taken a number is added; an empty text gives the
        /// default name.
        text: String,
    },
    /// Takes the outermost groups apart whose objects are all given. Objects that are only a part
    /// of their group leave it.
    #[serde(rename = "group.dissolve")]
    DissolveGroups {
        /// At least one that is in a group.
        objects: Vec<ObjectId>,
    },
    /// Names a group, with the same rules as for objects.
    #[serde(rename = "group.rename")]
    RenameGroup {
        group: GroupId,
        /// At most 100 characters; an empty text brings the default name back.
        text: String,
    },
    /// Attaches objects to another one: they move, turn and stretch along with it, but can still
    /// be moved on their own.
    #[serde(rename = "object.attach")]
    AttachObjects {
        /// At least one. What they were attached to before is forgotten.
        objects: Vec<ObjectId>,
        /// Not one of them, and nothing that follows one of them.
        to: ObjectId,
    },
    /// Ends what `object.attach` began. The objects stay where they are.
    #[serde(rename = "object.detach")]
    DetachObjects {
        /// At least one that is attached.
        objects: Vec<ObjectId>,
    },
    /// Names an object. If the name is taken a number is added: "Table" becomes "Table 2".
    #[serde(rename = "object.rename")]
    RenameObject {
        object: ObjectId,
        /// At most 100 characters; an empty text brings the default name back.
        text: String,
    },
    /// Hides objects or shows them again. Hidden ones leave the selection, so that nobody
    /// deletes something without seeing it.
    #[serde(rename = "object.setVisible")]
    SetVisible {
        /// At least one.
        objects: Vec<ObjectId>,
        visible: bool,
    },
    /// Makes holes out of objects, or solid objects again. A hole is cut out of everything solid in
    /// its group, or in the next larger one that has something solid; in no group it does nothing.
    /// So make a hole, let it stand in the object that is to get it, and put the two in a group with
    /// `group.create`. It can still be moved and changed, and is no part of the model itself. What
    /// is cut must be closed all around.
    #[serde(rename = "object.setHole")]
    SetHole {
        /// At least one; no reference pictures.
        objects: Vec<ObjectId>,
        /// `false` makes them solid again.
        hole: bool,
    },
    /// Makes one object out of several. Groups and attached objects stay as they are. Holes that
    /// are among them are cut out of the others for good.
    #[serde(rename = "object.join")]
    JoinObjects {
        /// At least two.
        objects: Vec<ObjectId>,
        /// One of them. It keeps its name, place and origin; the others disappear.
        into: ObjectId,
    },
    /// Makes one solid body out of several that stand in each other: joined without the walls
    /// inside, with the others cut out of it like holes, or only what all of them share. Each has
    /// to be closed all around. Unlike object.join, which only puts them into one object.
    #[serde(rename = "object.combine")]
    CombineObjects {
        /// At least two.
        objects: Vec<ObjectId>,
        /// One of them. It keeps its name, place and origin; the others disappear.
        into: ObjectId,
        /// `join`, `cut` (the others out of `into`) or `overlap`.
        how: Combining,
    },
    /// Moves the origin of each object, the point around which it is placed and turned. The object
    /// itself stays where it is.
    #[serde(rename = "object.setOrigin")]
    SetOrigin {
        /// At least one.
        objects: Vec<ObjectId>,
        at: OriginAt,
    },
    /// Writes the position, rotation or stretching of objects into their geometry and sets it back
    /// to 0, no turn or 1. Nothing visible changes. Linked copies stay linked only if they are in
    /// the list and have the same values.
    #[serde(rename = "object.applyTransform")]
    ApplyTransform {
        /// At least one.
        objects: Vec<ObjectId>,
        /// The origin goes to 0, 0, 0.
        #[serde(default)]
        #[cfg_attr(test, ts(optional, as = "Option<bool>"))]
        position: bool,
        /// The object's own axes become those of the world.
        #[serde(default)]
        #[cfg_attr(test, ts(optional, as = "Option<bool>"))]
        rotation: bool,
        /// The size it has now becomes its normal size.
        #[serde(default)]
        #[cfg_attr(test, ts(optional, as = "Option<bool>"))]
        scale: bool,
    },
    /// Gives linked copies geometry of their own, so that editing one changes no other.
    #[serde(rename = "object.makeUnique")]
    MakeUnique {
        /// At least one that shares its geometry.
        objects: Vec<ObjectId>,
    },
    /// Shows whole objects with smooth surfaces or with flat faces. Sharp edges stay sharp: those
    /// where the surface bends by more than 50 degrees and those of `mesh.markSharp`. The shape
    /// does not change.
    #[serde(rename = "object.setSmooth")]
    SetObjectsSmooth {
        /// At least one.
        objects: Vec<ObjectId>,
        /// `false` shows every face as flat.
        smooth: bool,
    },
    /// Shows whole objects with smooth surfaces, except where they bend by more than an angle: all
    /// those edges are sharp from then on, and no others. The shape does not change.
    #[serde(rename = "object.smoothByAngle")]
    SmoothByAngle {
        /// At least one.
        objects: Vec<ObjectId>,
        /// In radians, 0 (every bend is sharp) to half a turn (none is). 0.52 (30 degrees) suits
        /// most shapes.
        angle: f32,
    },
    /// Adds a material: a colour, and how a surface of it shines. Nothing has it yet; give it to
    /// objects with `object.setMaterial` or to faces with `mesh.setMaterial`. Only needed for one
    /// that is to have a name or to be changed in many places at once: those two can also take a
    /// colour directly.
    #[serde(rename = "material.add")]
    AddMaterial {
        /// At most 100 characters. If another material is called so a number is added. One without
        /// a name disappears together with the last object that has it.
        text: String,
        look: MaterialLook,
    },
    /// Gives a material another look. Everything that has it changes along.
    #[serde(rename = "material.set")]
    SetMaterial {
        material: MaterialId,
        /// All of it: what is left out is as in new grey paint, and not as it was before.
        look: MaterialLook,
    },
    /// Names a material. If the name is taken a number is added: "Red" becomes "Red 2".
    #[serde(rename = "material.rename")]
    RenameMaterial {
        material: MaterialId,
        /// At most 100 characters; an empty text brings the default name back.
        text: String,
    },
    /// Removes a material. What had it is plain again.
    #[serde(rename = "material.remove")]
    RemoveMaterial { material: MaterialId },
    /// Paints whole objects, with one material for all their faces; only with `change` each face
    /// keeps what is not mentioned. Linked copies keep their own.
    #[serde(rename = "object.setMaterial")]
    PaintObjects {
        /// At least one.
        objects: Vec<ObjectId>,
        /// `"plain"`, `{ "material": 12 }`, `{ "look": { "color": "#d0342c" } }`,
        /// `{ "pattern": "brick" }`, or `{ "change": { "roughness": 0.1 } }` to keep the rest.
        paint: Paint,
    },
    /// Puts a picture on whole objects, so that it covers each of them once. Its size and place are
    /// changed afterwards with `object.setMaterial`: `{ "change": { "texture": { "adjust":
    /// { "width": 0.2 } } } }`. Linked copies keep their own look.
    // Not in the catalogue for the same reason as `image.add`, nor is `mesh.setTexture`.
    #[serde(rename = "object.setTexture")]
    #[cfg_attr(feature = "catalog", schemars(skip))]
    TextureObjects {
        /// At least one.
        objects: Vec<ObjectId>,
        /// The unchanged bytes of a PNG or JPEG file as base64 text, with the same limits as for
        /// `image.add`. Stored once, however often it is used.
        #[cfg_attr(test, ts(type = "string"))]
        data: ImageBytes,
        /// What the picture says about the surface, if that is not its colours. It lies like the
        /// picture with the colours, and is multiplied with the number of the material.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(test, ts(optional))]
        map: Option<MapKind>,
    },
    /// Paints an object by hand, with a round brush that moves over the screen. The paint lies on
    /// the points, over the colour of the material; between them one colour goes over into the
    /// other, so it needs an object with enough of them. In one stroke each point is painted once.
    /// Linked copies are painted as well.
    // Not in the catalogue: nobody would describe a view by hand. `object.import` takes paint.
    #[serde(rename = "object.paint")]
    #[cfg_attr(feature = "catalog", schemars(skip))]
    PaintPoints {
        object: ObjectId,
        /// How the user sees it. What the object hides of itself is not painted, unless one can
        /// look through it.
        view: ScreenView,
        /// The way of the middle of the brush, 1 to 4096 places like those of an area on the
        /// screen; a single one is a dab.
        path: Vec<[f64; 2]>,
        /// Greater than 0, in the unit of the size of the view.
        radius: f64,
        /// How much the paint covers in the middle of the brush, up to 1 for all of what is below.
        strength: f32,
        /// Without one the brush takes paint off.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(test, ts(optional))]
        color: Option<Color>,
    },
    /// Paints whole objects with a material that the user has kept for all projects. A picture on
    /// it has its real size, or is smaller on what is smaller than that. Linked copies keep their
    /// own look.
    #[serde(rename = "object.setSavedMaterial")]
    #[cfg_attr(feature = "catalog", schemars(skip))]
    PaintObjectsSaved {
        /// At least one.
        objects: Vec<ObjectId>,
        /// Made by `Session::material_in`.
        #[cfg_attr(test, ts(type = "unknown"))]
        clip: Clip,
        /// What the user calls it: at most 100 characters. An empty text leaves the name that is
        /// in the file.
        name: String,
    },
    /// Lays the surface of whole objects out flat again, like a paper model that is unfolded, for
    /// the pictures on it. That happens by itself the first time; this is for a shape that has
    /// changed much since. It is cut at its seams (`mesh.setSeam`); one without any where it bends
    /// sharply or could not be laid flat. All of it has one scale. A pattern on it stays as large
    /// as it is, and any other picture covers all of it once if the layout is another one than
    /// before. The shape does not change. Works on their own geometry, below effects; linked
    /// copies change along.
    #[serde(rename = "object.unwrap")]
    UnwrapObjects {
        /// At least one.
        objects: Vec<ObjectId>,
        layout: Layout,
    },
    /// Puts the flat pieces of whole objects beside each other into one square, none on another, as
    /// large and as they are turned now (`mesh.transformPlaces`). One without any is laid out first,
    /// like with `object.unwrap`. Works on their own geometry, below effects; linked copies change
    /// along.
    #[serde(rename = "object.packPlaces")]
    PackPlaces {
        /// At least one.
        objects: Vec<ObjectId>,
    },
    /// Divides the surface of whole objects evenly, so that there are points everywhere that can
    /// be painted (`object.paint`) or pulled. What looks curved also becomes rounder. Works on
    /// their own geometry, below effects; linked copies change along, as finely as the largest of
    /// those that were named needs it.
    #[serde(rename = "object.refine")]
    RefineObjects {
        /// At least one. Those that are fine enough stay as they are.
        objects: Vec<ObjectId>,
        /// About how far apart the points are at most, in metres, greater than 0. Nothing is
        /// divided into more than 4 million faces.
        spacing: f32,
    },
    /// Repairs whole objects that are to be solid bodies, for example to be printed. Works on
    /// their own geometry, below effects; linked copies change along.
    #[serde(rename = "object.repair")]
    RepairObjects {
        /// At least one. Those that need nothing stay as they are.
        objects: Vec<ObjectId>,
        repair: Repair,
    },
    /// Puts an effect on objects, after those that they have. An effect is calculated on top of
    /// the geometry and never changes it: editing goes on below, and the result follows. Every
    /// object has its own effects, linked copies too.
    #[serde(rename = "modifier.add")]
    AddModifier {
        /// At least one. An object can have at most 32 effects.
        objects: Vec<ObjectId>,
        modifier: Modifier,
    },
    /// Gives an effect other values.
    #[serde(rename = "modifier.set")]
    SetModifier {
        /// At least one; each must have an effect of this kind at that place.
        objects: Vec<ObjectId>,
        /// The place of the effect in the object's list, counted from 0.
        index: u32,
        /// All values: what is left out gets its default value, not the one from before.
        modifier: Modifier,
    },
    /// Switches an effect on or off. Switched off it does nothing, but keeps its place and its
    /// values.
    #[serde(rename = "modifier.setEnabled")]
    SetModifierEnabled {
        /// At least one.
        objects: Vec<ObjectId>,
        /// The place of the effect in the object's list, counted from 0.
        index: u32,
        /// `false` switches it off.
        enabled: bool,
    },
    /// Moves an effect to another place in the list. The order matters: each effect works on what
    /// those before it have made.
    #[serde(rename = "modifier.move")]
    MoveModifier {
        /// At least one.
        objects: Vec<ObjectId>,
        /// The place of the effect in the object's list, counted from 0.
        index: u32,
        /// The place that it gets, counted without itself.
        to: u32,
    },
    /// Takes an effect away. The geometry below is as it was.
    #[serde(rename = "modifier.remove")]
    RemoveModifier {
        /// At least one.
        objects: Vec<ObjectId>,
        /// The place of the effect in the object's list, counted from 0.
        index: u32,
    },
    /// Writes what an effect and all those before it have made into the geometry, where it can be
    /// edited. Nothing that can be seen changes. The later ones stay, and so do those that are
    /// switched off. An object gets a shape of its own by that, unless all its linked copies go
    /// the same way.
    #[serde(rename = "modifier.makePermanent")]
    MakeModifierPermanent {
        /// At least one.
        objects: Vec<ObjectId>,
        /// The place of the effect in the object's list, counted from 0. It must be switched on.
        index: u32,
    },
    /// Begins to edit the points, edges and faces of one object. All commands that begin with
    /// `mesh.` change the object that is being edited, and linked copies along with it.
    #[serde(rename = "edit.start")]
    StartEditing {
        /// Must not be hidden. It becomes the only selected object.
        object: ObjectId,
        kind: ElementKind,
    },
    /// Ends editing. The object stays selected.
    #[serde(rename = "edit.stop")]
    StopEditing {},
    /// Selects points, edges or faces of the object that is being edited.
    #[serde(rename = "edit.select")]
    SelectElements {
        elements: Elements,
        /// If they are of another kind than what is selected now, they always replace it.
        #[serde(default)]
        #[cfg_attr(test, ts(optional, as = "Option<SelectHow>"))]
        how: SelectHow,
    },
    /// Selects other elements starting from what is selected now.
    #[serde(rename = "edit.selectBy")]
    SelectBy { by: SelectBy },
    /// Goes over to points, edges or faces. What belongs to the selection as a whole stays selected.
    #[serde(rename = "edit.selectKind")]
    SelectKind { kind: ElementKind },
    /// Selects everything in the object that has some trait, instead of what is selected now.
    #[serde(rename = "edit.selectTrait")]
    SelectTrait {
        which: ElementTrait,
        /// Only for `sharpEdges`: in radians, 0 to a quarter turn. Without it 30 degrees.
        #[serde(default = "edit::usual_sharpness")]
        #[cfg_attr(test, ts(optional, as = "Option<f32>"))]
        angle: f32,
    },
    /// Also selects everything that is like one of the selected parts.
    #[serde(rename = "edit.selectSimilar")]
    SelectSimilar {
        by: SimilarBy,
        /// Only for `size`: by which part of it others may differ, 0 to 1. Without it 0.01.
        #[serde(default = "edit::usual_difference")]
        #[cfg_attr(test, ts(optional, as = "Option<f32>"))]
        difference: f32,
        /// Only for `direction`: in radians, 0 to a quarter turn. Without it 1 degree.
        #[serde(default = "edit::usual_angle")]
        #[cfg_attr(test, ts(optional, as = "Option<f32>"))]
        angle: f32,
    },
    /// Selects the shortest way over the surface between two selected points, edges or faces.
    #[serde(rename = "edit.selectPath")]
    SelectPath {},
    /// Keeps only every second, third or later part of each selected row, in the order in which
    /// they lie. Of a patch of faces it keeps a pattern like a chessboard.
    #[serde(rename = "edit.selectEvery")]
    SelectEvery {
        /// 2 to 1000. 2 keeps every second one.
        step: u32,
        /// How many of a row are passed over before the first one, 0 to `step` - 1.
        #[serde(default)]
        #[cfg_attr(test, ts(optional, as = "Option<u32>"))]
        first: u32,
    },
    /// Whatever is done to the edited object from now on also happens on its other side, as in a
    /// mirror that stands in its origin and faces its X axis. Only for an object that has such
    /// sides. Ends when editing ends.
    #[serde(rename = "edit.setMirror")]
    SetMirror {
        /// Whether it begins or ends.
        on: bool,
    },
    /// Moves the selected points, edges or faces.
    #[serde(rename = "mesh.move")]
    MoveElements {
        /// In metres along the axes of the world.
        offset: [f32; 3],
        /// Takes the surroundings along, less and less with the distance. Without it only the
        /// selected parts move.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(test, ts(optional))]
        soft: Option<Soft>,
    },
    /// Turns what is selected around a line.
    #[serde(rename = "mesh.rotate")]
    RotateElements {
        /// Direction of the line; its length does not matter but must not be 0.
        axis: [f32; 3],
        /// In radians, counter-clockwise when the axis points at the viewer.
        angle: f32,
        /// A point of the line, in metres.
        pivot: [f32; 3],
        /// Takes the surroundings along, less and less with the distance. Without it only the
        /// selected parts move.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(test, ts(optional))]
        soft: Option<Soft>,
    },
    /// Stretches or shrinks what is selected along the axes of the object.
    #[serde(rename = "mesh.resize")]
    ResizeElements {
        /// 1 changes nothing, 2 doubles, 0 presses everything into one plane. Not negative.
        factor: [f32; 3],
        /// The point that stays in place, in metres.
        pivot: [f32; 3],
        /// Takes the surroundings along, less and less with the distance. Without it only the
        /// selected parts move.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(test, ts(optional))]
        soft: Option<Soft>,
    },
    /// Makes what is selected lean over: moves it sideways, the farther the higher it lies.
    #[serde(rename = "mesh.shear")]
    ShearElements {
        /// The axis of the world along which it moves.
        #[serde(default = "Axis::x")]
        #[cfg_attr(test, ts(optional, as = "Option<Axis>"))]
        along: Axis,
        /// The axis along which the movement grows; not the same one.
        #[serde(default = "Axis::z")]
        #[cfg_attr(test, ts(optional, as = "Option<Axis>"))]
        up: Axis,
        /// How far an upright line leans over, in radians, less than 89 degrees. With 45 degrees it
        /// moves as far as it is high. Negative leans the other way. Not 0.
        angle: f32,
        /// A point in the world, in metres. What is as high as this along `up` stays in place, and
        /// what is below it moves the other way.
        pivot: [f32; 3],
        /// Takes the surroundings along, less and less with the distance. Without it only the
        /// selected parts move.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(test, ts(optional))]
        soft: Option<Soft>,
    },
    /// Makes what is selected thicker or thinner: moves its faces to their front, all equally far.
    #[serde(rename = "mesh.inflate")]
    InflateElements {
        /// In metres. Negative goes inwards. Not 0.
        distance: f32,
        /// Takes the surroundings along, less and less with the distance. Without it only the
        /// selected parts move.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(test, ts(optional))]
        soft: Option<Soft>,
    },
    /// Evens out dents and bumps: every selected point moves towards the middle of its neighbours.
    #[serde(rename = "mesh.relax")]
    RelaxElements {
        /// Which part of the way a point goes, 0 to 1.
        strength: f32,
        /// How many times, 1 to 100.
        #[serde(default = "edit::once")]
        #[cfg_attr(test, ts(optional, as = "Option<u32>"))]
        repeats: u32,
        /// Also evens out the line of open rims, which otherwise stay as they are.
        #[serde(default)]
        #[cfg_attr(test, ts(optional, as = "Option<bool>"))]
        rim: bool,
        /// Takes the surroundings along, less and less with the distance. Without it only the
        /// selected parts move.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(test, ts(optional))]
        soft: Option<Soft>,
    },
    /// Makes what is selected round like a ball, around its middle.
    #[serde(rename = "mesh.toSphere")]
    ElementsToSphere {
        /// Which part of the way the points go, 0 to 1. 1 is a ball.
        share: f32,
        /// Takes the surroundings along, less and less with the distance. Without it only the
        /// selected parts move.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(test, ts(optional))]
        soft: Option<Soft>,
    },
    /// Moves every selected point a little in a direction of its own, as if by chance.
    #[serde(rename = "mesh.scatter")]
    ScatterElements {
        /// In metres: no point moves farther. Greater than 0.
        distance: f32,
        /// Any number. The same one always gives the same result.
        #[serde(default)]
        #[cfg_attr(test, ts(optional, as = "Option<u32>"))]
        seed: u32,
        /// Takes the surroundings along, less and less with the distance. Without it only the
        /// selected parts move.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(test, ts(optional))]
        soft: Option<Soft>,
    },
    /// Pulls the selected faces out and closes the gap with walls. Without a selected face it pulls
    /// edges out to faces, and without a selected edge points to edges. The new end stays selected.
    #[serde(rename = "mesh.extrude")]
    ExtrudeElements {
        /// In metres. Negative goes the other way, which makes a hollow in a body. Not 0.
        distance: f32,
        /// Only for faces.
        #[serde(default)]
        #[cfg_attr(test, ts(optional, as = "Option<ExtrudeWay>"))]
        way: ExtrudeWay,
        /// Where to in the world, instead of where the faces look. Its length does not matter.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(test, ts(optional))]
        direction: Option<[f32; 3]>,
    },
    /// Pulls what is selected around an axis, step by step, and joins the steps with new faces: a
    /// line of edges beside the axis becomes a vase, a face a ring, a pipe bend or with a rise a
    /// spring. Takes the selected faces, without one the edges, and without an edge the points,
    /// which become lines. A full turn without a rise closes onto itself, and everything new is
    /// selected; otherwise the new end is. Not with `edit.setMirror`.
    #[serde(rename = "mesh.spin")]
    SpinElements {
        /// How far around, in radians. Not 0; negative goes the other way. Without a rise at most
        /// one full turn, which is also what it is without a value; with one up to 100 turns.
        #[serde(default = "edit::full_turn")]
        #[cfg_attr(test, ts(optional, as = "Option<f32>"))]
        angle: f32,
        /// Into how many steps the whole way is divided, up to 1000. Each may be at most 162
        /// degrees, so a full turn needs 3. Without a value 32.
        #[serde(default = "edit::usual_steps")]
        #[cfg_attr(test, ts(optional, as = "Option<u32>"))]
        steps: u32,
        /// The direction of the axis in the world; its length does not matter. Without a value
        /// straight up.
        #[serde(default = "edit::upwards")]
        #[cfg_attr(test, ts(optional, as = "Option<[f32; 3]>"))]
        axis: [f32; 3],
        /// A point on the axis, in the world, in metres. Without it the origin of the object.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(test, ts(optional))]
        pivot: Option<[f32; 3]>,
        /// How far it moves along the axis with every full turn, in metres. Negative goes against
        /// the direction of the axis.
        #[serde(default)]
        #[cfg_attr(test, ts(optional, as = "Option<f32>"))]
        rise: f32,
    },
    /// Makes smaller faces inside the selected ones, with a frame of new faces around them. The
    /// inner faces stay selected.
    #[serde(rename = "mesh.inset")]
    InsetFaces {
        /// Width of the frame in metres, greater than 0. Stops before the inner face vanishes.
        thickness: f32,
        /// How far the inner faces also move out, in metres; negative moves them in.
        #[serde(default)]
        #[cfg_attr(test, ts(optional, as = "Option<f32>"))]
        depth: f32,
        /// A frame around every single face instead of one around neighbouring faces.
        #[serde(default)]
        #[cfg_attr(test, ts(optional, as = "Option<bool>"))]
        each: bool,
    },
    /// Makes one point out of the selected ones. Faces that lose their area disappear.
    #[serde(rename = "mesh.merge")]
    MergePoints {
        #[serde(default)]
        #[cfg_attr(test, ts(optional, as = "Option<MergeAt>"))]
        at: MergeAt,
    },
    /// Pulls the selected points onto another one, which stays where it is: they become one. With
    /// `edit.setMirror` the other side does the same.
    #[serde(rename = "mesh.weld")]
    WeldPoints {
        /// The number of the point that they go to.
        to: u32,
    },
    /// Closes a gap: makes a face inside the selected edges, between two selected edges or through
    /// three or more selected points. Two points are joined by an edge.
    #[serde(rename = "mesh.fill")]
    FillGap {
        /// Many faces with four corners instead of one large face. Only for an even number of
        /// edges.
        #[serde(default)]
        #[cfg_attr(test, ts(optional, as = "Option<bool>"))]
        grid: bool,
    },
    /// Builds new faces between two selected lines of edges, or between two selected faces, which
    /// it opens. Both lines have to be closed, or both open; they may have different numbers of
    /// edges.
    #[serde(rename = "mesh.bridge")]
    BridgeEdges {
        /// How many lines run around the bridge between its ends, 0 to 100.
        #[serde(default)]
        #[cfg_attr(test, ts(optional, as = "Option<u32>"))]
        cuts: u32,
        /// Turns one end by so many points, in either direction. Only for closed lines.
        #[serde(default)]
        #[cfg_attr(test, ts(optional, as = "Option<i32>"))]
        twist: i32,
    },
    /// Makes one point out of those that lie nearly at the same place. Looks at the selected
    /// points; if there are no such among them, at the whole object.
    #[serde(rename = "mesh.mergeNear")]
    MergeNearPoints {
        /// How far apart they may be in metres, at least 0.000001.
        distance: f32,
    },
    /// Removes all edges without a face and all points without an edge.
    #[serde(rename = "mesh.deleteLoose")]
    DeleteLoose {},
    /// Closes holes with one face each: those at which something is selected; if there are none,
    /// all of the object. The outer rim of a flat sheet is no hole.
    #[serde(rename = "mesh.closeHoles")]
    CloseHoles {
        /// Holes with more edges stay open. 0 closes all.
        #[serde(default)]
        #[cfg_attr(test, ts(optional, as = "Option<u32>"))]
        most_edges: u32,
    },
    /// Joins neighbouring faces that lie in one plane and takes points out of straight edges.
    /// Looks at the selected faces; if nothing changes there, at the whole object.
    #[serde(rename = "mesh.dissolveFlat")]
    DissolveFlat {
        /// How far the faces and edges may bend, in radians, 0 to a quarter turn.
        angle: f32,
    },
    /// Cuts the selected edges into equal parts and the selected faces into a grid.
    #[serde(rename = "mesh.subdivide")]
    SubdivideElements {
        /// On every edge, 1 to 100. One cut makes four faces out of one with four corners.
        cuts: u32,
    },
    /// Takes cuts out again, the reverse of `mesh.subdivide`: of the lines that divide the
    /// selected faces evenly only some stay. For faces with four corners in rows and columns, and
    /// for triangles that were cut into smaller ones. In a closed body the number has to fit all
    /// around; in an open grid a narrower row may be left over at the rim.
    #[serde(rename = "mesh.unsubdivide")]
    UnsubdivideFaces {
        /// How many lines disappear between two that stay, 1 to 100. 1 takes out every second
        /// one. The same number as in `mesh.subdivide` brings back what was there before.
        cuts: u32,
    },
    /// Splits the selected faces into triangles.
    #[serde(rename = "mesh.triangulate")]
    Triangulate {
        #[serde(default)]
        #[cfg_attr(test, ts(optional, as = "Option<TriangleWay>"))]
        way: TriangleWay,
        /// Only for `center`: how far the new points stand out, in metres. Negative goes inwards.
        #[serde(default)]
        #[cfg_attr(test, ts(optional, as = "Option<f32>"))]
        height: f32,
    },
    /// Joins selected triangles in pairs to faces with four corners, the flattest and squarest
    /// pairs first.
    #[serde(rename = "mesh.joinTriangles")]
    JoinTriangles {
        /// How much two of them may bend against each other, in radians, 0 to a quarter turn.
        /// Without it 40 degrees.
        #[serde(default = "edit::usual_flaw")]
        #[cfg_attr(test, ts(optional, as = "Option<f32>"))]
        bend: f32,
        /// How much the new corners may differ from right angles; the same range.
        #[serde(default = "edit::usual_flaw")]
        #[cfg_attr(test, ts(optional, as = "Option<f32>"))]
        slant: f32,
    },
    /// Makes the selected faces come loose from the others, within the same object. With edges
    /// selected, the surface opens along them, and one side of the opening is selected. Nothing
    /// moves. Not with `edit.setMirror`.
    #[serde(rename = "mesh.split")]
    SplitElements {},
    /// Tears the surface open and pulls one side away, the one that lies in the direction of the
    /// pull: selected faces come off, the surface opens along selected edges up to their very
    /// ends, or at single points. What was pulled is selected afterwards. Not with
    /// `edit.setMirror`.
    #[serde(rename = "mesh.rip")]
    RipElements {
        /// How far, in the world. With 0 it only opens and stays in place.
        offset: [f32; 3],
    },
    /// Cuts a row of faces with four corners lengthwise, for example once around a body. The new
    /// edges are selected afterwards.
    #[serde(rename = "mesh.cutLoop")]
    CutLoop {
        /// An edge that the new line crosses, by its two points. Without it: all selected edges.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(test, ts(optional))]
        edge: Option<[u32; 2]>,
        /// How many lines side by side, 1 to 100.
        cuts: u32,
        /// 0 spreads them evenly. Towards 1 they move to the second point of the edge, towards -1
        /// to the first one; both are excluded.
        #[serde(default)]
        #[cfg_attr(test, ts(optional, as = "Option<f32>"))]
        slide: f32,
    },
    /// Cuts with a plane: the selected faces, or the whole object if no faces are selected. The new
    /// line of edges is selected afterwards. With mirror editing the mirror image of the plane
    /// cuts as well.
    #[serde(rename = "mesh.bisect")]
    Bisect {
        /// Any place on the plane, in the world.
        place: [f32; 3],
        /// The direction in the world to which the front of the plane faces; not 0, and its
        /// length does not matter.
        direction: [f32; 3],
        /// What stays: both sides, or only the one in front of or behind the plane.
        #[serde(default)]
        #[cfg_attr(test, ts(optional, as = "Option<BisectKeep>"))]
        keep: BisectKeep,
        /// Closes the opening that remains when only one side stays.
        #[serde(default)]
        #[cfg_attr(test, ts(optional, as = "Option<bool>"))]
        close: bool,
    },
    /// Makes the whole object symmetric: cuts it in the middle, at its origin, removes one side
    /// and puts the mirror image of the other one there. What is selected does not matter; the
    /// new side is selected afterwards.
    #[serde(rename = "mesh.symmetrize")]
    Symmetrize {
        /// The object's own axis that runs from one side to the other.
        #[serde(default = "Axis::x")]
        #[cfg_attr(test, ts(optional, as = "Option<Axis>"))]
        axis: Axis,
        /// The side that stays as it is.
        #[serde(default)]
        #[cfg_attr(test, ts(optional, as = "Option<AxisSide>"))]
        keep: AxisSide,
    },
    /// Cuts along a path over the surface. From each place to the next one the cut runs straight as
    /// seen from the eye, over all faces in between. Only what splits a face completely is cut;
    /// loose ends inside a face are left out. A closed path inside a face cuts out a new face, and
    /// what is left around it becomes two faces. What is selected does not matter; the new line of
    /// edges is selected afterwards.
    #[serde(rename = "mesh.knife")]
    Knife {
        /// At least two and at most 1000 places. The numbers are those from before the cut. The
        /// first place again at the end closes the path.
        path: Vec<KnifePlace>,
        /// Where the user looks from, in the world. Without it all lines of sight run in the same
        /// direction, as in a view without perspective.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(test, ts(optional))]
        eye: Option<[f64; 3]>,
        /// The direction in which the user looks, in the world; not 0, and its length does not
        /// matter.
        direction: [f64; 3],
    },
    /// Slides the selected line of edges over the surface, along the edges beside it.
    #[serde(rename = "mesh.slide")]
    SlideEdges {
        /// 1 and -1 go all the way to the next line on one side or the other. Not 0.
        amount: f32,
    },
    /// Slides every selected point by itself along one of its edges: the one that points most
    /// nearly into the direction. A point with no edge that way stays where it is.
    #[serde(rename = "mesh.slidePoints")]
    SlidePoints {
        /// In the world; not 0, and its length does not matter.
        direction: [f32; 3],
        /// Which part of the way to the other end of the edge, more than 0 and at most 1.
        amount: f32,
    },
    /// Takes the sharpness off the selected edges: a strip of new faces lies in place of each
    /// one, and a patch where three or more of them meet. Edges that do not lie between exactly
    /// two faces stay as they are. The new faces are selected afterwards.
    #[serde(rename = "mesh.bevel")]
    BevelEdges {
        /// How far the rims of the strip lie from the old edge, along the faces beside it, in
        /// metres; more than 0. Where there is less room, all strips become as wide as fits.
        width: f32,
        /// How many faces lie side by side in a strip, 1 to 32. 1 is a flat strip, more make it
        /// round.
        segments: u32,
    },
    /// Removes what is selected, along with all faces that need it. Leaves a hole.
    #[serde(rename = "mesh.delete")]
    DeleteElements {},
    /// Removes what is selected and joins the faces around it into one, without a hole.
    #[serde(rename = "mesh.dissolve")]
    DissolveElements {},
    /// Turns the front of the selected faces to the back.
    #[serde(rename = "mesh.flip")]
    FlipFaces {},
    /// Turns faces that are inside out, so that all face outwards; a hollow in a closed body stays
    /// one. Looks at everything that hangs together with the selected faces, or at the whole
    /// object if none is selected.
    #[serde(rename = "mesh.fixFacing")]
    FixFacing {},
    /// Shows the selected faces, or all if none is selected, as parts of a smooth surface or flat.
    #[serde(rename = "mesh.setSmooth")]
    SetFacesSmooth {
        /// `false` shows every face as flat.
        smooth: bool,
    },
    /// Paints the selected faces, or all if none is selected. The others keep what they have.
    /// Linked copies have the same faces, so they are painted too.
    #[serde(rename = "mesh.setMaterial")]
    PaintFaces {
        /// `"plain"`, `{ "material": 12 }`, `{ "look": { "color": "#d0342c" } }`,
        /// `{ "pattern": "brick" }`, or `{ "change": { "roughness": 0.1 } }` to keep the rest.
        paint: Paint,
        /// These faces instead of the selected ones, whether they are selected or not.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(test, ts(optional))]
        faces: Option<Vec<u32>>,
    },
    /// Puts a picture on the selected faces, or on all if none is selected: once over all of them
    /// where they are flat together. The others keep what they have. Linked copies have the same
    /// faces, so they show it too.
    #[serde(rename = "mesh.setTexture")]
    #[cfg_attr(feature = "catalog", schemars(skip))]
    TextureFaces {
        /// The unchanged bytes of a PNG or JPEG file as base64 text, like in `object.setTexture`.
        #[cfg_attr(test, ts(type = "string"))]
        data: ImageBytes,
        /// What the picture says about the surface, like in `object.setTexture`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(test, ts(optional))]
        map: Option<MapKind>,
        /// These faces instead of the selected ones, whether they are selected or not.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(test, ts(optional))]
        faces: Option<Vec<u32>>,
    },
    /// Paints the selected faces, or all if none is selected, with a material that the user has
    /// kept for all projects. The others keep what they have. Linked copies have the same faces, so
    /// they are painted too.
    #[serde(rename = "mesh.setSavedMaterial")]
    #[cfg_attr(feature = "catalog", schemars(skip))]
    PaintFacesSaved {
        /// Made by `Session::material_in`.
        #[cfg_attr(test, ts(type = "unknown"))]
        clip: Clip,
        /// What the user calls it, like in `object.setSavedMaterial`.
        name: String,
        /// These faces instead of the selected ones, whether they are selected or not.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(test, ts(optional))]
        faces: Option<Vec<u32>>,
    },
    /// Smooth surfaces end at the selected edges, as if the shape had a crease there, or go on
    /// across them, however much they bend. With faces selected, their outline becomes sharp, so
    /// that they look like one surface of their own. Flat faces show no difference.
    #[serde(rename = "mesh.markSharp")]
    MarkSharp {
        /// `false` makes the edges look round.
        sharp: bool,
    },
    /// The surface is cut open at the selected edges when it is laid out flat for a picture
    /// (`object.unwrap`), like a garment at its seams. With faces selected, their outline becomes a
    /// seam, so that they become a piece of their own. A shape with seams is cut there and nowhere
    /// else; only where they do not open it yet, like one edge in the middle of a closed body, it
    /// is cut by its shape as well. If it has been laid out before, it is laid out again. Only if
    /// somebody has put the pieces where they are (`mesh.transformPlaces`, or another program),
    /// they stay there until the next `object.unwrap`.
    #[serde(rename = "mesh.setSeam")]
    SetSeam {
        /// `false` takes the marks away.
        is_seam: bool,
    },
    /// Changes where the selected faces lie in the picture on them: first the size, then the turn,
    /// then the place, all of them together around the middle of their box there. Faces beside them
    /// stay where they are in it, so whole pieces between seams are usually meant. The shape does
    /// not change.
    #[serde(rename = "mesh.transformPlaces")]
    TransformPlaces {
        /// To the right and upwards in the picture. In metres on the surface, or in sides of the
        /// square if the layout is one (`object.unwrap`).
        #[serde(default)]
        #[cfg_attr(test, ts(optional, as = "Option<[f32; 2]>"))]
        offset: [f32; 2],
        /// To the left, in radians.
        #[serde(default)]
        #[cfg_attr(test, ts(optional, as = "Option<f32>"))]
        angle: f32,
        /// How many times as wide and as high, from 0.001 to 1000. The picture on the surface gets
        /// smaller where this is larger than 1.
        #[serde(default = "edit::as_large")]
        #[cfg_attr(test, ts(optional, as = "Option<[f32; 2]>"))]
        factor: [f32; 2],
    },
    /// Moves the selected faces into a new object at the same place.
    #[serde(rename = "mesh.separate")]
    SeparateFaces {},
    /// Replaces the selection.
    #[serde(rename = "selection.set")]
    SetSelection {
        /// An empty list selects nothing.
        objects: Vec<ObjectId>,
    },
}

#[cfg(test)]
impl Command {
    /// A new shape that stands upright, as most tests need it.
    pub(crate) fn add(shape: Shape, position: [f32; 3]) -> Self {
        Self::AddObject {
            shape,
            position,
            on: None,
        }
    }
}

impl Command {
    /// The same name as in JSON.
    pub fn name(&self) -> &'static str {
        match self {
            Self::AddObject { .. } => "object.add",
            Self::AddText { .. } => "text.add",
            Self::SetText { .. } => "text.set",
            Self::AddOutline { .. } => "outline.add",
            Self::ImportObjects { .. } => "object.import",
            Self::PasteObjects { .. } => "object.paste",
            Self::AddSaved { .. } => "object.addSaved",
            Self::AddImage { .. } => "image.add",
            Self::SetImageLook { .. } => "image.setLook",
            Self::ImagesToPlanes { .. } => "image.toPlane",
            Self::DeleteObjects { .. } => "object.delete",
            Self::DuplicateObjects { .. } => "object.duplicate",
            Self::MoveObjects { .. } => "object.move",
            Self::RotateObjects { .. } => "object.rotate",
            Self::ResizeObjects { .. } => "object.resize",
            Self::ResizeWhole { .. } => "object.resizeWhole",
            Self::SetPosition { .. } => "object.setPosition",
            Self::SetRotation { .. } => "object.setRotation",
            Self::SetTransform { .. } => "object.setTransform",
            Self::SetSize { .. } => "object.setSize",
            Self::DropToGround { .. } => "object.dropToGround",
            Self::PlaceObjects { .. } => "object.placeOn",
            Self::AlignObjects { .. } => "object.align",
            Self::DistributeObjects { .. } => "object.distribute",
            Self::CreateGroup { .. } => "group.create",
            Self::DissolveGroups { .. } => "group.dissolve",
            Self::RenameGroup { .. } => "group.rename",
            Self::AttachObjects { .. } => "object.attach",
            Self::DetachObjects { .. } => "object.detach",
            Self::RenameObject { .. } => "object.rename",
            Self::SetVisible { .. } => "object.setVisible",
            Self::SetHole { .. } => "object.setHole",
            Self::JoinObjects { .. } => "object.join",
            Self::CombineObjects { .. } => "object.combine",
            Self::SetOrigin { .. } => "object.setOrigin",
            Self::ApplyTransform { .. } => "object.applyTransform",
            Self::MakeUnique { .. } => "object.makeUnique",
            Self::SetObjectsSmooth { .. } => "object.setSmooth",
            Self::SmoothByAngle { .. } => "object.smoothByAngle",
            Self::AddMaterial { .. } => "material.add",
            Self::SetMaterial { .. } => "material.set",
            Self::RenameMaterial { .. } => "material.rename",
            Self::RemoveMaterial { .. } => "material.remove",
            Self::PaintObjects { .. } => "object.setMaterial",
            Self::TextureObjects { .. } => "object.setTexture",
            Self::PaintPoints { .. } => "object.paint",
            Self::PaintObjectsSaved { .. } => "object.setSavedMaterial",
            Self::UnwrapObjects { .. } => "object.unwrap",
            Self::PackPlaces { .. } => "object.packPlaces",
            Self::RefineObjects { .. } => "object.refine",
            Self::RepairObjects { .. } => "object.repair",
            Self::AddModifier { .. } => "modifier.add",
            Self::SetModifier { .. } => "modifier.set",
            Self::SetModifierEnabled { .. } => "modifier.setEnabled",
            Self::MoveModifier { .. } => "modifier.move",
            Self::RemoveModifier { .. } => "modifier.remove",
            Self::MakeModifierPermanent { .. } => "modifier.makePermanent",
            Self::StartEditing { .. } => "edit.start",
            Self::StopEditing {} => "edit.stop",
            Self::SelectElements { .. } => "edit.select",
            Self::SelectBy { .. } => "edit.selectBy",
            Self::SelectKind { .. } => "edit.selectKind",
            Self::SelectTrait { .. } => "edit.selectTrait",
            Self::SelectSimilar { .. } => "edit.selectSimilar",
            Self::SelectPath {} => "edit.selectPath",
            Self::SelectEvery { .. } => "edit.selectEvery",
            Self::SetMirror { .. } => "edit.setMirror",
            Self::MoveElements { .. } => "mesh.move",
            Self::RotateElements { .. } => "mesh.rotate",
            Self::ResizeElements { .. } => "mesh.resize",
            Self::ShearElements { .. } => "mesh.shear",
            Self::InflateElements { .. } => "mesh.inflate",
            Self::RelaxElements { .. } => "mesh.relax",
            Self::ElementsToSphere { .. } => "mesh.toSphere",
            Self::ScatterElements { .. } => "mesh.scatter",
            Self::ExtrudeElements { .. } => "mesh.extrude",
            Self::SpinElements { .. } => "mesh.spin",
            Self::InsetFaces { .. } => "mesh.inset",
            Self::MergePoints { .. } => "mesh.merge",
            Self::WeldPoints { .. } => "mesh.weld",
            Self::FillGap { .. } => "mesh.fill",
            Self::BridgeEdges { .. } => "mesh.bridge",
            Self::MergeNearPoints { .. } => "mesh.mergeNear",
            Self::DeleteLoose {} => "mesh.deleteLoose",
            Self::CloseHoles { .. } => "mesh.closeHoles",
            Self::DissolveFlat { .. } => "mesh.dissolveFlat",
            Self::SubdivideElements { .. } => "mesh.subdivide",
            Self::UnsubdivideFaces { .. } => "mesh.unsubdivide",
            Self::Triangulate { .. } => "mesh.triangulate",
            Self::JoinTriangles { .. } => "mesh.joinTriangles",
            Self::SplitElements {} => "mesh.split",
            Self::RipElements { .. } => "mesh.rip",
            Self::CutLoop { .. } => "mesh.cutLoop",
            Self::Bisect { .. } => "mesh.bisect",
            Self::Symmetrize { .. } => "mesh.symmetrize",
            Self::Knife { .. } => "mesh.knife",
            Self::SlideEdges { .. } => "mesh.slide",
            Self::SlidePoints { .. } => "mesh.slidePoints",
            Self::BevelEdges { .. } => "mesh.bevel",
            Self::DeleteElements {} => "mesh.delete",
            Self::DissolveElements {} => "mesh.dissolve",
            Self::FlipFaces {} => "mesh.flip",
            Self::FixFacing {} => "mesh.fixFacing",
            Self::SetFacesSmooth { .. } => "mesh.setSmooth",
            Self::PaintFaces { .. } => "mesh.setMaterial",
            Self::TextureFaces { .. } => "mesh.setTexture",
            Self::PaintFacesSaved { .. } => "mesh.setSavedMaterial",
            Self::MarkSharp { .. } => "mesh.markSharp",
            Self::SetSeam { .. } => "mesh.setSeam",
            Self::TransformPlaces { .. } => "mesh.transformPlaces",
            Self::SeparateFaces {} => "mesh.separate",
            Self::SetSelection { .. } => "selection.set",
        }
    }

    /// Changes only what is selected, not the model.
    pub fn is_selection(&self) -> bool {
        matches!(
            self,
            Self::SetSelection { .. }
                | Self::StartEditing { .. }
                | Self::StopEditing {}
                | Self::SelectElements { .. }
                | Self::SelectBy { .. }
                | Self::SelectKind { .. }
                | Self::SelectTrait { .. }
                | Self::SelectSimilar { .. }
                | Self::SelectPath {}
                | Self::SelectEvery { .. }
        )
    }

    /// Selects by a rule instead of by hand. That is a step of its own, and the numbers of the
    /// rule can be changed afterwards.
    pub fn is_search(&self) -> bool {
        matches!(
            self,
            Self::SelectTrait { .. }
                | Self::SelectSimilar { .. }
                | Self::SelectPath {}
                | Self::SelectEvery { .. }
        )
    }

    /// Whether other values are offered even after it has changed nothing. An angle that no edge
    /// reaches is no reason to hide the field in which a better one can be typed.
    pub fn stays_adjustable(&self) -> bool {
        matches!(self, Self::SmoothByAngle { .. })
    }

    /// Works on what is selected of the object that is being edited.
    pub fn needs_editing(&self) -> bool {
        let name = self.name();
        name.starts_with("mesh.") || (name.starts_with("edit.") && name != "edit.start")
    }

    /// For showing and announcing: a command without the geometry or picture it carries, which can be many
    /// megabytes. Cannot be carried out if it had some; see [`carries_geometry`].
    ///
    /// [`carries_geometry`]: Self::carries_geometry
    #[must_use]
    pub fn without_geometry(&self) -> Self {
        match self {
            Self::ImportObjects {
                objects,
                materials,
                group,
                ..
            } => Self::ImportObjects {
                meshes: Vec::new(),
                objects: objects.clone(),
                materials: materials.clone(),
                images: Vec::new(),
                group: group.clone(),
            },
            Self::PasteObjects { offset, .. } => Self::PasteObjects {
                clip: Clip::default(),
                offset: *offset,
            },
            Self::AddSaved { name, offset, .. } => Self::AddSaved {
                clip: Clip::default(),
                name: name.clone(),
                offset: *offset,
            },
            Self::PaintObjectsSaved { objects, name, .. } => Self::PaintObjectsSaved {
                objects: objects.clone(),
                clip: Clip::default(),
                name: name.clone(),
            },
            Self::PaintFacesSaved { name, faces, .. } => Self::PaintFacesSaved {
                clip: Clip::default(),
                name: name.clone(),
                faces: faces.clone(),
            },
            Self::AddImage { .. } | Self::TextureObjects { .. } | Self::TextureFaces { .. } => {
                let mut light = self.clone();
                if let Self::AddImage { data, .. }
                | Self::TextureObjects { data, .. }
                | Self::TextureFaces { data, .. } = &mut light
                {
                    *data = ImageBytes::from(&[][..]);
                }
                light
            }
            other => other.clone(),
        }
    }

    /// How much geometry the command brings along. A single picture does not count: a line of the
    /// journal takes it as it is.
    pub(crate) fn geometry_bytes(&self) -> usize {
        let size = |mesh: &MeshData| mesh.bytes_beyond(None);
        match self {
            Self::ImportObjects { meshes, images, .. } => {
                let images = images.iter().map(|image| image.as_slice().len());
                meshes.iter().map(size).chain(images).sum()
            }
            Self::PasteObjects { clip, .. } | Self::AddSaved { clip, .. } => {
                let meshes = clip.document().meshes();
                meshes.map(|(_, mesh)| size(mesh)).sum()
            }
            // A line has room for one picture, and there can be five.
            Self::PaintObjectsSaved { clip, .. } | Self::PaintFacesSaved { clip, .. } => {
                let more = clip.document().images().skip(1);
                more.map(|(_, image)| image.bytes().len()).sum()
            }
            _ => 0,
        }
    }

    pub fn carries_geometry(&self) -> bool {
        matches!(
            self,
            Self::ImportObjects { .. }
                | Self::PasteObjects { .. }
                | Self::AddSaved { .. }
                | Self::AddImage { .. }
                | Self::TextureObjects { .. }
                | Self::TextureFaces { .. }
                | Self::PaintObjectsSaved { .. }
                | Self::PaintFacesSaved { .. }
        )
    }

    /// The file of the picture that it brings along.
    pub(crate) fn picture(&self) -> Option<&ImageBytes> {
        match self {
            Self::AddImage { data, .. }
            | Self::TextureObjects { data, .. }
            | Self::TextureFaces { data, .. } => Some(data),
            _ => None,
        }
    }

    /// Works on a copy: when this fails, `document` may be half changed. Use
    /// [`crate::Session::execute`], which throws such a copy away.
    pub(crate) fn apply(&self, document: &mut Document) -> Result<(), CoreError> {
        #[cfg(debug_assertions)]
        {
            document.results.is_closed = !self.reads_results();
        }
        let before = document.all_meshes().clone();
        let materials = document.materials_in_use();
        self.change(document)?;
        document.drop_abandoned(&materials);
        document.drop_unused_images();
        document.lay_out_textured()?;
        #[cfg(debug_assertions)]
        {
            document.results.is_closed = false;
        }
        document.share_meshes(&before);
        document.refresh_results();
        Ok(())
    }

    /// Whether what it does depends on what effects have made: then nothing may be waiting for a
    /// result when it is carried out. Forgetting one here is noticed by an assertion in
    /// [`Document::evaluated`].
    pub(crate) fn reads_results(&self) -> bool {
        match self {
            // Otherwise they look for the middle of what is there.
            Self::RotateObjects { around, .. } | Self::ResizeObjects { around, .. } => {
                !around.is_pivot()
            }
            Self::SetSize { .. }
            | Self::SetOrigin { .. }
            | Self::ApplyTransform { .. }
            | Self::DropToGround { .. }
            | Self::PlaceObjects { .. }
            | Self::AlignObjects { .. }
            | Self::DistributeObjects { .. }
            | Self::JoinObjects { .. }
            | Self::CombineObjects { .. }
            // Not its own, but those of the objects that an effect needs.
            | Self::MakeModifierPermanent { .. } => true,
            _ => false,
        }
    }

    /// The objects that it is going to divide evenly, and how far apart their points will be. Like
    /// [`lays_out`](Self::lays_out).
    pub(crate) fn refines(
        &self,
        document: &Document,
    ) -> Result<Option<(BTreeSet<ObjectId>, f32)>, CoreError> {
        let Self::RefineObjects { objects, spacing } = self else {
            return Ok(None);
        };
        let ids = document.without_cards(targets(document, objects)?)?;
        Ok(Some((ids, *spacing)))
    }

    /// The objects whose surface it is going to lay out flat, and how. That takes long for large
    /// ones, so somebody may want to do it beforehand. What is missing here is only slow.
    pub(crate) fn lays_out(
        &self,
        document: &Document,
    ) -> Result<(BTreeSet<ObjectId>, Task), CoreError> {
        let edited = || Ok::<_, CoreError>([document.editing()?.object]);
        let ids = match self {
            Self::UnwrapObjects { objects, layout } => {
                let ids = document.without_cards(targets(document, objects)?)?;
                return Ok((ids, Task::LayOut(*layout)));
            }
            Self::PackPlaces { objects } => {
                let ids = document.without_cards(targets(document, objects)?)?;
                return Ok((ids, Task::Arrange));
            }
            Self::TextureObjects { objects, .. } => {
                let ids = document.without_cards(targets(document, objects)?)?;
                document.without_places(ids)?
            }
            Self::TextureFaces { .. } | Self::TransformPlaces { .. } => {
                document.without_places(edited()?)?
            }
            Self::PaintObjectsSaved { objects, clip, .. } if clip.has_texture() => {
                let ids = document.without_cards(targets(document, objects)?)?;
                document.without_places(ids)?
            }
            Self::PaintFacesSaved { clip, .. } if clip.has_texture() => {
                document.without_places(edited()?)?
            }
            Self::PaintObjects { objects, paint } => {
                let ids = document.without_cards(targets(document, objects)?)?;
                document.without_places_for(*paint, ids)?
            }
            Self::PaintFaces { paint, .. } => document.without_places_for(*paint, edited()?)?,
            Self::SetSeam { .. } => {
                let [id] = edited()?;
                let laid = document.mesh(document.object(id)?.mesh)?.laid();
                let laid = laid.filter(|laid| !laid.by_hand);
                let layout = laid.map_or(Layout::Pieces, |laid| laid.layout);
                let ids = laid.map(|_| id).into_iter().collect();
                return Ok((ids, Task::LayOut(layout)));
            }
            _ => BTreeSet::new(),
        };
        Ok((ids, Task::LayOut(Layout::Pieces)))
    }

    fn change(&self, document: &mut Document) -> Result<(), CoreError> {
        match self {
            Self::AddObject {
                shape,
                position,
                on,
            } => {
                let transform = match on {
                    Some(footing) => footing.at(*position)?,
                    None => Transform::at(*position).checked()?,
                };
                let id = document.add_mesh_object(shape.name_key(), shape.mesh()?, transform);
                document.select([id].into());
            }
            Self::AddText { text, position } => {
                let transform = Transform::at(*position).checked()?;
                let id = document.add_mesh_object(text::NAME, text.mesh()?, transform);
                document.select([id].into());
            }
            Self::SetText {
                object,
                words,
                size,
                depth,
                align,
            } => {
                let change = TextChange {
                    words: words.as_deref(),
                    size: *size,
                    depth: *depth,
                    align: *align,
                };
                text::set_text(document, *object, &change)?;
            }
            Self::AddOutline {
                outline,
                position,
                degrees,
            } => {
                let (mesh, transform) = outline.build(*position, *degrees)?;
                let id = document.add_mesh_object(outline::NAME, mesh, transform);
                document.select([id].into());
            }
            Self::ImportObjects {
                meshes,
                objects,
                materials,
                images,
                group,
            } => {
                let looks = (&materials[..], &images[..]);
                let ids = import(document, meshes, objects, looks, group.as_deref())?;
                document.select(ids);
            }
            Self::PasteObjects { clip, offset } => {
                let ids = document.insert(clip.document(), *offset)?;
                if ids.is_empty() {
                    return Err(CoreError::NothingSelected);
                }
                document.select(ids);
            }
            Self::AddSaved { clip, name, offset } => {
                let ids = document.insert_as(clip.document(), *offset, custom_name(name)?)?;
                document.select(ids);
            }
            Self::AddImage {
                data,
                text,
                pixels,
                position,
                width,
                facing,
                look,
            } => {
                let new = NewImage {
                    text: text.clone(),
                    pixels: *pixels,
                    position: *position,
                    width: *width,
                    facing: *facing,
                    look: *look,
                };
                let name = ObjectName::new(IMAGE, custom_name(text)?);
                let id = image::add_card(document, data, &new, name)?;
                document.select([id].into());
            }
            Self::SetImageLook {
                objects,
                opacity,
                depth,
                mirrored,
                locked,
            } => {
                let ids = targets(document, objects)?;
                image::set_look(document, &ids, |look| {
                    look.opacity = opacity.unwrap_or(look.opacity);
                    look.depth = depth.unwrap_or(look.depth);
                    look.mirrored = mirrored.unwrap_or(look.mirrored);
                    look.locked = locked.unwrap_or(look.locked);
                })?;
            }
            Self::ImagesToPlanes { objects } => {
                let ids = targets(document, objects)?;
                document.cards_to_planes(&ids)?;
            }
            Self::DeleteObjects { objects } => {
                let ids = targets(document, objects)?;
                document.remove_objects(&ids);
            }
            Self::DuplicateObjects {
                objects,
                offset,
                linked,
            } => {
                let ids = targets(document, objects)?;
                let geometry = match linked {
                    true => Geometry::Linked,
                    false => Geometry::Own,
                };
                let copies = document.duplicate(&ids, *offset, geometry)?;
                document.select(copies);
            }
            Self::MoveObjects { objects, offset } => {
                transform_each(document, objects, |transform| transform.moved(*offset))?;
            }
            Self::RotateObjects {
                objects,
                axis,
                angle,
                pivot,
                around,
                axes,
                axes_of,
            } => {
                let ids = targets(document, objects)?;
                frames::rotate(
                    document,
                    &ids,
                    (*axis, *angle),
                    (*around, *pivot),
                    (*axes, *axes_of),
                )?;
            }
            Self::ResizeObjects {
                objects,
                factor,
                pivot,
                around,
                axes,
                axes_of,
            } => {
                let ids = targets(document, objects)?;
                frames::resize(
                    document,
                    &ids,
                    *factor,
                    (*around, *pivot),
                    (*axes, *axes_of),
                )?;
            }
            Self::ResizeWhole {
                objects,
                factor,
                pivot,
            } => {
                let ids = targets(document, objects)?;
                for id in document.with_followers(ids) {
                    let transform = document.object(id)?.transform;
                    document.transform_object(id, transform.resized([*factor; 3], *pivot)?)?;
                    modifiers::magnify(document.object_mut(id)?, *factor);
                }
            }
            Self::SetPosition { object, position } => {
                let transform = Transform {
                    position: *position,
                    ..document.object(*object)?.transform
                };
                document.place(*object, transform)?;
            }
            Self::SetRotation { object, degrees } => {
                let transform = document.object(*object)?.transform;
                document.place(*object, transform.with_degrees(*degrees)?)?;
            }
            Self::SetTransform { object, transform } => {
                document.place(*object, *transform)?;
            }
            Self::SetSize { object, size } => {
                let mut transform = document.object(*object)?.transform;
                transform.scale = document.scale_for_size(*object, *size)?;
                document.place(*object, transform)?;
            }
            Self::DropToGround { objects } => {
                let ids = targets(document, objects)?;
                arrange::drop_to_ground(document, &ids)?;
            }
            Self::PlaceObjects {
                objects,
                at,
                on,
                side,
                depth,
            } => {
                let ids = targets(document, objects)?;
                surfaces::place_on(document, &ids, *side, (*at, *depth), on)?;
            }
            Self::AlignObjects {
                objects,
                axis,
                to,
                anchor,
            } => {
                let ids = targets(document, objects)?;
                if let Some(anchor) = anchor {
                    document.object(*anchor)?;
                }
                arrange::align(document, &ids, *axis, *to, *anchor)?;
            }
            Self::DistributeObjects { objects, axis } => {
                let ids = targets(document, objects)?;
                arrange::distribute(document, &ids, *axis)?;
            }
            Self::CreateGroup { objects, text } => {
                let ids = targets(document, objects)?;
                document.make_group(&ids, custom_name(text)?)?;
            }
            Self::DissolveGroups { objects } => {
                let ids = targets(document, objects)?;
                document.dissolve_groups(&ids)?;
            }
            Self::RenameGroup { group, text } => {
                let mut name = ObjectName {
                    custom: custom_name(text)?,
                    ..document.group(*group)?.name.clone()
                };
                name.number = document.free_number(&name, Some(group.0));
                document.group_mut(*group)?.name = name;
            }
            Self::AttachObjects { objects, to } => {
                let ids = targets(document, objects)?;
                document.attach(&ids, *to)?;
            }
            Self::DetachObjects { objects } => {
                let ids = targets(document, objects)?;
                document.detach(&ids)?;
            }
            Self::RenameObject { object, text } => rename(document, *object, text)?,
            Self::SetVisible { objects, visible } => {
                for id in targets(document, objects)? {
                    document.object_mut(id)?.visible = *visible;
                    if !visible {
                        document.deselect(id);
                    }
                }
            }
            Self::SetHole { objects, hole } => {
                let ids = targets(document, objects)?;
                if ids.iter().any(|&id| document.is_card(id)) {
                    return Err(ImageError::NoGeometry.into());
                }
                for id in ids {
                    document.object_mut(id)?.hole = *hole;
                }
            }
            Self::JoinObjects { objects, into } => {
                let ids = targets(document, objects)?;
                if ids.iter().any(|&id| document.is_card(id)) {
                    return Err(ImageError::NoGeometry.into());
                }
                edit::join(document, &ids, *into)?;
            }
            Self::CombineObjects { objects, into, how } => {
                let ids = targets(document, objects)?;
                if ids.iter().any(|&id| document.is_card(id)) {
                    return Err(ImageError::NoGeometry.into());
                }
                edit::combine(document, &ids, *into, *how)?;
            }
            Self::SetOrigin { objects, at } => {
                let ids = document.without_cards(targets(document, objects)?)?;
                edit::set_origin(document, &ids, *at)?;
            }
            Self::ApplyTransform {
                objects,
                position,
                rotation,
                scale,
            } => {
                let ids = document.without_cards(targets(document, objects)?)?;
                let fixed = edit::Fixed {
                    position: *position,
                    rotation: *rotation,
                    scale: *scale,
                };
                edit::apply_transform(document, &ids, fixed)?;
            }
            Self::MakeUnique { objects } => {
                let ids = targets(document, objects)?;
                edit::make_unique(document, &ids)?;
            }
            Self::SetObjectsSmooth { objects, smooth } => {
                let ids = document.without_cards(targets(document, objects)?)?;
                reshape_each(document, &ids, |mesh| edit::set_smooth_all(mesh, *smooth))?;
            }
            Self::SmoothByAngle { objects, angle } => {
                let ids = document.without_cards(targets(document, objects)?)?;
                reshape_each(document, &ids, |mesh| edit::smooth_by_angle(mesh, *angle))?;
            }
            Self::AddMaterial { text, look } => {
                document.new_material(custom_name(text)?, *look)?;
            }
            Self::SetMaterial { material, look } => {
                document.material_mut(*material)?.look = document.checked_look(*look)?;
            }
            Self::RenameMaterial { material, text } => {
                let mut name = ObjectName::new(MATERIAL_NAME, custom_name(text)?);
                name.number = document.free_material_number(&name, Some(*material));
                document.material_mut(*material)?.name = name;
            }
            Self::RemoveMaterial { material } => document.remove_material(*material)?,
            Self::PaintObjects { objects, paint } => {
                let ids = document.without_cards(targets(document, objects)?)?;
                document.paint_objects(&ids, *paint)?;
            }
            Self::TextureObjects { objects, data, map } => {
                let ids = document.without_cards(targets(document, objects)?)?;
                document.texture_objects(&ids, Image::new(data.clone())?, *map)?;
            }
            Self::PaintPoints {
                object,
                view,
                path,
                radius,
                strength,
                color,
            } => {
                let stroke = Stroke {
                    view: *view,
                    path,
                    radius: *radius,
                    strength: *strength,
                    color: *color,
                };
                edit::paint(document, *object, &stroke)?;
            }
            Self::PaintObjectsSaved {
                objects,
                clip,
                name,
            } => {
                let ids = document.without_cards(targets(document, objects)?)?;
                document.paint_objects_saved(&ids, clip, custom_name(name)?)?;
            }
            Self::UnwrapObjects { .. } | Self::PackPlaces { .. } => {
                let (ids, task) = self.lays_out(document)?;
                unwrap::lay_out(document, &ids, task)?;
            }
            Self::RefineObjects { .. } => {
                if let Some((ids, spacing)) = self.refines(document)? {
                    edit::refine(document, &ids, spacing)?;
                }
            }
            Self::RepairObjects { objects, repair } => {
                let ids = document.without_cards(targets(document, objects)?)?;
                edit::repair(document, &ids, *repair)?;
            }
            Self::AddModifier { objects, modifier } => {
                let ids = document.without_cards(targets(document, objects)?)?;
                modifiers::add(document, &ids, *modifier)?;
            }
            Self::SetModifier {
                objects,
                index,
                modifier,
            } => {
                let ids = document.without_cards(targets(document, objects)?)?;
                modifiers::set(document, &ids, *index, *modifier)?;
            }
            Self::SetModifierEnabled {
                objects,
                index,
                enabled,
            } => {
                let ids = document.without_cards(targets(document, objects)?)?;
                modifiers::set_enabled(document, &ids, *index, *enabled)?;
            }
            Self::MoveModifier { objects, index, to } => {
                let ids = document.without_cards(targets(document, objects)?)?;
                modifiers::reorder(document, &ids, *index, *to)?;
            }
            Self::RemoveModifier { objects, index } => {
                let ids = document.without_cards(targets(document, objects)?)?;
                modifiers::remove(document, &ids, *index)?;
            }
            Self::MakeModifierPermanent { objects, index } => {
                let ids = document.without_cards(targets(document, objects)?)?;
                modifiers::make_permanent(document, &ids, *index)?;
            }
            Self::StartEditing { object, kind } => document.start_editing(*object, *kind)?,
            Self::StopEditing {} => {
                document.editing()?;
                document.set_edit(None);
            }
            Self::SelectElements { elements, how } => {
                document.select_elements(elements.clone(), *how)?;
            }
            Self::SetMirror { on } => document.set_mirror(*on)?,
            Self::SelectBy { by } => {
                document.mark(|marked, topology| marked.changed(*by, topology))?;
            }
            Self::SelectKind { kind } => {
                document.mark(|marked, topology| Ok(marked.turned_into(*kind, topology)))?;
            }
            Self::SelectTrait { which, angle } => document.select_trait(*which, *angle)?,
            Self::SelectSimilar {
                by,
                difference,
                angle,
            } => document.select_similar(*by, *difference, *angle)?,
            Self::SelectPath {} => document.select_path()?,
            Self::SelectEvery { step, first } => document.select_every(*step, *first)?,
            Self::MoveElements { offset, soft } => {
                document.edit_mesh(|work| edit::move_points(work, *offset, *soft))?;
            }
            Self::RotateElements {
                axis,
                angle,
                pivot,
                soft,
            } => document
                .edit_mesh(|work| edit::rotate_points(work, *axis, *angle, *pivot, *soft))?,
            Self::ResizeElements {
                factor,
                pivot,
                soft,
            } => document.edit_mesh(|work| edit::resize_points(work, *factor, *pivot, *soft))?,
            Self::ShearElements {
                along,
                up,
                angle,
                pivot,
                soft,
            } => {
                document.edit_mesh(|work| edit::shear(work, *along, *up, *angle, *pivot, *soft))?;
            }
            Self::InflateElements { distance, soft } => {
                document.edit_mesh(|work| edit::inflate(work, *distance, *soft))?;
            }
            Self::RelaxElements {
                strength,
                repeats,
                rim,
                soft,
            } => {
                document.edit_mesh(|work| edit::relax(work, *strength, *repeats, *rim, *soft))?;
            }
            Self::ElementsToSphere { share, soft } => {
                document.edit_mesh(|work| edit::to_sphere(work, *share, *soft))?;
            }
            Self::ScatterElements {
                distance,
                seed,
                soft,
            } => document.edit_mesh(|work| edit::scatter(work, *distance, *seed, *soft))?,
            Self::ExtrudeElements {
                distance,
                way,
                direction,
            } => document.edit_mesh(|work| edit::extrude(work, *distance, *way, *direction))?,
            Self::SpinElements {
                angle,
                steps,
                axis,
                pivot,
                rise,
            } => {
                document.edit_mesh(|work| edit::spin(work, *angle, *steps, *axis, *pivot, *rise))?
            }
            Self::InsetFaces {
                thickness,
                depth,
                each,
            } => document.edit_mesh(|work| edit::inset(work, *thickness, *depth, *each))?,
            Self::MergePoints { at } => document.edit_mesh(|work| edit::merge(work, *at))?,
            Self::WeldPoints { to } => document.edit_mesh(|work| edit::weld(work, *to))?,
            Self::FillGap { grid } => document.edit_mesh(|work| edit::fill(work, *grid))?,
            Self::BridgeEdges { cuts, twist } => {
                document.edit_mesh(|work| edit::bridge(work, *cuts, *twist))?;
            }
            Self::MergeNearPoints { distance } => {
                document.edit_mesh(|work| edit::merge_near(work, *distance))?;
            }
            Self::DeleteLoose {} => document.edit_mesh(edit::delete_loose)?,
            Self::CloseHoles { most_edges } => {
                document.edit_mesh(|work| edit::close_holes(work, *most_edges))?;
            }
            Self::DissolveFlat { angle } => {
                document.edit_mesh(|work| edit::dissolve_flat(work, *angle))?;
            }
            Self::SubdivideElements { cuts } => {
                document.edit_mesh(|work| edit::subdivide(work, *cuts))?;
            }
            Self::UnsubdivideFaces { cuts } => {
                document.edit_mesh(|work| edit::unsubdivide(work, *cuts))?;
            }
            Self::Triangulate { way, height } => {
                document.edit_mesh(|work| edit::split_to_triangles(work, *way, *height))?;
            }
            Self::JoinTriangles { bend, slant } => {
                document.edit_mesh(|work| edit::join_triangles(work, *bend, *slant))?;
            }
            Self::SplitElements {} => document.edit_mesh(edit::split)?,
            Self::RipElements { offset } => document.edit_mesh(|work| edit::rip(work, *offset))?,
            Self::CutLoop { edge, cuts, slide } => {
                document.edit_mesh(|work| edit::cut_loop(work, *edge, *cuts, *slide))?;
            }
            Self::Bisect {
                place,
                direction,
                keep,
                close,
            } => {
                document.edit_mesh(|work| edit::bisect(work, *place, *direction, *keep, *close))?
            }
            Self::Symmetrize { axis, keep } => {
                document.edit_mesh(|work| edit::symmetrize(work, *axis, *keep))?;
            }
            Self::Knife {
                path,
                eye,
                direction,
            } => document.edit_mesh(|work| edit::knife(work, path, *eye, *direction))?,
            Self::SlideEdges { amount } => document.edit_mesh(|work| edit::slide(work, *amount))?,
            Self::SlidePoints { direction, amount } => {
                document.edit_mesh(|work| edit::slide_points(work, *direction, *amount))?;
            }
            Self::BevelEdges { width, segments } => {
                document.edit_mesh(|work| edit::bevel(work, *width, *segments))?;
            }
            Self::DeleteElements {} => document.edit_mesh(edit::delete)?,
            Self::DissolveElements {} => document.edit_mesh(edit::dissolve)?,
            Self::FlipFaces {} => document.edit_mesh(edit::flip)?,
            Self::FixFacing {} => document.edit_mesh(edit::fix_facing)?,
            Self::SetFacesSmooth { smooth } => {
                document.edit_mesh(|work| edit::set_smooth(work, *smooth))?;
            }
            Self::PaintFaces { paint, faces } => document.paint_faces(*paint, faces.as_deref())?,
            Self::TextureFaces { data, map, faces } => {
                document.texture_faces(Image::new(data.clone())?, *map, faces.as_deref())?;
            }
            Self::PaintFacesSaved { clip, name, faces } => {
                document.paint_faces_saved(clip, custom_name(name)?, faces.as_deref())?;
            }
            Self::MarkSharp { sharp } => {
                document.edit_mesh(|work| edit::mark_sharp(work, *sharp))?;
            }
            Self::SetSeam { is_seam } => {
                document.edit_mesh(|work| edit::mark_seams(work, *is_seam))?;
                let (ids, task) = self.lays_out(document)?;
                unwrap::lay_out(document, &ids, task)?;
            }
            Self::TransformPlaces {
                offset,
                angle,
                factor,
            } => {
                let rearrangement = Rearrangement {
                    offset: *offset,
                    angle: *angle,
                    factor: *factor,
                };
                document.lay_out_first(document.editing()?.object)?;
                document.edit_mesh(|work| edit::rearrange_places(work, rearrangement))?;
            }
            Self::SeparateFaces {} => edit::separate(document)?,
            Self::SetSelection { objects } => {
                let ids = existing(document, objects)?;
                document.select(ids);
            }
        }
        Ok(())
    }
}

/// Without duplicates and in a fixed order; every object must exist.
fn existing(document: &Document, ids: &[ObjectId]) -> Result<BTreeSet<ObjectId>, CoreError> {
    ids.iter()
        .map(|&id| document.object(id).map(|_| id))
        .collect()
}

fn targets(document: &Document, ids: &[ObjectId]) -> Result<BTreeSet<ObjectId>, CoreError> {
    if ids.is_empty() {
        return Err(CoreError::NothingSelected);
    }
    existing(document, ids)
}

/// Changes the geometry of these objects; those that share one share the new one as well.
fn reshape_each(
    document: &mut Document,
    ids: &BTreeSet<ObjectId>,
    change: impl Fn(&MeshData) -> Result<MeshData, CoreError>,
) -> Result<(), CoreError> {
    for &id in ids {
        let id = document.object(id)?.mesh;
        let new = change(document.mesh(id)?)?;
        if new != **document.mesh(id)? {
            document.replace_mesh(id, Arc::new(new));
        }
    }
    Ok(())
}

/// Also changes what is attached to the objects.
fn transform_each(
    document: &mut Document,
    ids: &[ObjectId],
    change: impl Fn(Transform) -> Result<Transform, CoreError>,
) -> Result<(), CoreError> {
    let ids = targets(document, ids)?;
    for id in document.with_followers(ids) {
        let object = document.object_mut(id)?;
        object.transform = change(object.transform)?;
    }
    Ok(())
}

fn import(
    document: &mut Document,
    meshes: &[MeshData],
    objects: &[ImportedObject],
    (materials, images): (&[ImportedMaterial], &[ImageBytes]),
    group: Option<&str>,
) -> Result<BTreeSet<ObjectId>, CoreError> {
    if objects.is_empty() {
        return Err(ImportError::Empty.into());
    }
    if objects.len() > MAX_OBJECTS {
        return Err(ImportError::TooManyObjects { max: MAX_OBJECTS }.into());
    }
    if materials.len() > MAX_MATERIALS {
        let problem = format!("more than {MAX_MATERIALS} materials");
        return Err(CoreError::InvalidCommand(problem));
    }
    // Before its parts, so that it is the one without a number if they have the same name.
    let group = match group {
        Some(_) if objects.len() < 2 => return Err(CoreError::TooFewSelected { needed: 2 }),
        Some(name) => Some(document.add_group(Group {
            name: ObjectName::new(GROUP_NAME, custom_name(name)?),
            parent: None,
        })),
        None => None,
    };
    let is_near = |value: &f32| value.abs() <= *SIZE_RANGE.end();
    // Meshes that nobody uses must not stay in the document.
    let mut ids = vec![None; meshes.len()];
    // Neither must materials.
    let mut known = vec![None; materials.len()];
    let mut find = |document: &mut Document, number: u32| {
        let number = number as usize;
        let (Some(material), Some(known)) = (materials.get(number), known.get_mut(number)) else {
            let problem = format!("there is no material {number}");
            return Err(CoreError::InvalidCommand(problem));
        };
        if let Some(id) = *known {
            return Ok(id);
        }
        let mut look = material.look;
        if let Some(texture) = &mut look.texture {
            *texture = texture.with_images(|ImageId(number)| {
                let image = usize::try_from(number).ok().and_then(|it| images.get(it));
                let image = image.ok_or_else(|| {
                    CoreError::InvalidCommand(format!("there is no picture {number}"))
                })?;
                let image = Image::new(image.clone())?;
                Ok::<_, CoreError>(document.add_image(Arc::new(image)))
            })?;
        }
        let look = document.checked_look(look)?;
        let material = new_material(custom_name(&material.name)?, look);
        Ok(*known.insert(document.find_or_add_material(&material)))
    };
    let mut added = Vec::with_capacity(objects.len());
    for object in objects {
        let number = object.mesh as usize;
        let (Some(mesh), Some(id)) = (meshes.get(number), ids.get_mut(number)) else {
            let problem = format!("there is no mesh {number}");
            return Err(CoreError::InvalidCommand(problem));
        };
        let id = match *id {
            Some(id) => id,
            None if mesh.face_count() == 0 => return Err(ImportError::Empty.into()),
            None if !mesh.points().iter().flatten().all(is_near) => {
                return Err(CoreError::ObjectOutOfRange);
            }
            // Copies the pointers to the arrays, not the arrays.
            None => *id.insert(document.add_mesh(Arc::new(mesh.clone()))),
        };
        if !object.materials.is_empty() && object.materials.len() < mesh.slot_count() {
            let problem = format!("mesh {number} has {} slots", mesh.slot_count());
            return Err(CoreError::InvalidCommand(problem));
        }
        let slots = object.materials.iter();
        let slots = slots.map(|number| number.map(|it| find(document, it)).transpose());
        let slots = slots.collect::<Result<Vec<_>, _>>()?;
        added.push(Object {
            name: ObjectName::new(UNNAMED, custom_name(&object.name)?),
            transform: object.transform.checked()?,
            visible: true,
            mesh: id,
            modifiers: vec![],
            palette: slots.into(),
            image: None,
            hole: false,
            group,
            follows: None,
        });
    }
    Ok(document.add_objects(added))
}

/// `None` for an empty text, which stands for the default name.
fn custom_name(text: &str) -> Result<Option<String>, CoreError> {
    let text = text.trim();
    if text.chars().count() > MAX_NAME_LENGTH {
        return Err(CoreError::NameTooLong {
            max: MAX_NAME_LENGTH,
        });
    }
    Ok((!text.is_empty()).then(|| text.to_owned()))
}

fn rename(document: &mut Document, id: ObjectId, text: &str) -> Result<(), CoreError> {
    let mut name = ObjectName {
        custom: custom_name(text)?,
        ..document.object(id)?.name.clone()
    };
    name.number = document.free_number(&name, Some(id.0));
    document.object_mut(id)?.name = name;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::ObjectInfo;
    use crate::examples;
    use crate::texture::{Maps, Texture};

    const CUBE: Shape = Shape::Cube { size: 1.0 };

    fn run(document: &mut Document, command: Command) {
        command.apply(document).unwrap();
    }

    fn add(document: &mut Document, position: [f32; 3]) -> ObjectId {
        run(
            document,
            Command::AddObject {
                shape: CUBE,
                position,
                on: None,
            },
        );
        *document.selection().first().unwrap()
    }

    fn info(document: &Document, id: ObjectId) -> ObjectInfo {
        let infos = document.object_infos().unwrap();
        infos.into_iter().find(|info| info.id == id).unwrap()
    }

    fn scene() -> (Document, [ObjectId; 5], GroupId) {
        examples::scene().unwrap()
    }

    fn import_command(count: usize) -> Command {
        examples::import_command(count).unwrap()
    }

    fn all_commands(ids: [ObjectId; 5], group: GroupId) -> Vec<Command> {
        examples::commands(ids, group).unwrap()
    }

    #[test]
    fn every_command_survives_json_under_its_own_name() {
        for command in all_commands([1, 2, 3, 4, 5].map(ObjectId), GroupId(6)) {
            let json = serde_json::to_string(&command).unwrap();
            assert!(
                json.starts_with(&format!(r#"{{"name":"{}","#, command.name())),
                "{json}"
            );
            assert_eq!(serde_json::from_str::<Command>(&json).unwrap(), command);
        }
    }

    #[test]
    fn misspelled_commands_are_refused() {
        for json in [
            r#"{"name":"object.explode","params":{}}"#,
            r#"{"name":"object.delete","params":{}}"#,
            r#"{"name":"object.delete","params":{"objects":[1],"force":true}}"#,
            r#"{"name":"object.add","params":{"shape":{"kind":"cube","size":1,"x":1},"position":[0,0,0]}}"#,
        ] {
            assert!(serde_json::from_str::<Command>(json).is_err(), "{json}");
        }
    }

    #[test]
    fn every_command_gives_the_same_result_twice() {
        let (start, ids, group) = scene();
        for command in all_commands(ids, group) {
            let mut start = start.clone();
            for before in examples::before(&command, ids) {
                run(&mut start, before);
            }
            let [mut a, mut b] = [start.clone(), start.clone()];
            run(&mut a, command.clone());
            run(&mut b, command.clone());
            assert_eq!(a, b);
            assert_ne!(a, start, "the example does nothing: {command:?}");
        }
    }

    #[test]
    fn commands_refuse_missing_objects_and_empty_lists() {
        let missing = ObjectId(99);
        let commands = all_commands([missing; 5], GroupId(99));
        // The first eight add something and need no object.
        for command in commands.into_iter().skip(8) {
            if matches!(
                command,
                Command::RenameGroup { .. }
                    | Command::SetImageLook { .. }
                    | Command::ImagesToPlanes { .. }
                    | Command::SetText { .. }
                    | Command::AddMaterial { .. }
                    | Command::SetMaterial { .. }
                    | Command::RenameMaterial { .. }
                    | Command::RemoveMaterial { .. }
            ) {
                continue;
            }
            let mut document = Document::with_starting_cube().unwrap();
            let expected = match command.needs_editing() {
                true => CoreError::NotEditing,
                false => CoreError::ObjectNotFound(missing),
            };
            let result = command.apply(&mut document);
            assert_eq!(result, Err(expected), "{command:?}");
        }
        let command = Command::DeleteObjects { objects: vec![] };
        assert_eq!(
            command.apply(&mut Document::default()),
            Err(CoreError::NothingSelected)
        );
    }

    #[test]
    fn a_new_shape_is_placed_selected_and_numbered() {
        let mut document = Document::default();
        let first = add(&mut document, [0.0; 3]);
        let second = add(&mut document, [3.0, 0.0, 0.0]);
        assert_eq!(document.selection(), &[second].into());
        assert_eq!(info(&document, first).name.number, 1);
        let second = info(&document, second);
        assert_eq!((second.name.number, second.selected), (2, true));
        assert_eq!(second.bounds_min, [2.5, -0.5, 0.0]);
    }

    #[test]
    fn imported_objects_are_selected_numbered_and_share_geometry() {
        let mut document = Document::default();
        add(&mut document, [0.0; 3]);
        run(&mut document, import_command(2));
        run(&mut document, import_command(1));
        let infos = document.object_infos().unwrap();
        let shown = infos.iter().skip(1).map(|info| {
            let name = &info.name;
            (name.custom.as_deref(), name.number, info.selected)
        });
        let roof = Some("Roof");
        let expected = [(roof, 1, false), (roof, 2, false), (roof, 3, true)];
        assert_eq!(shown.collect::<Vec<_>>(), expected);
        assert_eq!(infos[1].mesh_id, infos[2].mesh_id);
        assert_ne!(infos[1].mesh_id, infos[3].mesh_id);
        assert_eq!(infos[2].transform.position, [1.0, 0.0, 0.0]);

        // Taking the name away leaves a default name that every language has.
        let object = infos[1].id;
        let text = String::new();
        run(&mut document, Command::RenameObject { object, text });
        assert_eq!(info(&document, object).name.key, "object.unnamed");
    }

    #[test]
    fn many_imported_objects_are_named_quickly_and_like_single_ones() {
        let mut document = Document::default();
        for text in ["Roof 2", "Roof"] {
            let object = add(&mut document, [0.0; 3]);
            let text = text.into();
            run(&mut document, Command::RenameObject { object, text });
        }
        let start = std::time::Instant::now();
        run(&mut document, import_command(MAX_OBJECTS));
        // Far above the real time; looking at all names for each object takes minutes.
        assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
        let infos = document.object_infos().unwrap();
        let numbers: Vec<u32> = infos.iter().skip(2).map(|info| info.name.number).collect();
        // "Roof 2" is somebody's whole name.
        assert_eq!(numbers[..3], [3, 4, 5]);
        assert_eq!(numbers.last(), Some(&(MAX_OBJECTS as u32 + 2)));
    }

    #[test]
    fn impossible_imports_are_refused() {
        let change = |change: fn(&mut Vec<MeshData>, &mut Vec<ImportedObject>)| {
            let mut command = import_command(2);
            if let Command::ImportObjects {
                meshes, objects, ..
            } = &mut command
            {
                change(meshes, objects);
            }
            command.apply(&mut Document::default())
        };
        let far = || MeshData::new(vec![[2e6; 3]; 3], vec![0, 3], vec![0, 1, 2]).unwrap();
        let bare = || MeshData::new(vec![[0.0; 3]], vec![0], vec![]).unwrap();
        assert_eq!(
            change(|_, objects| objects.clear()),
            Err(ImportError::Empty.into())
        );
        assert_eq!(
            change(|_, objects| *objects = vec![objects[0].clone(); MAX_OBJECTS + 1]),
            Err(ImportError::TooManyObjects { max: MAX_OBJECTS }.into())
        );
        assert!(matches!(
            change(|_, objects| objects[1].mesh = 1),
            Err(CoreError::InvalidCommand(_))
        ));
        assert_eq!(
            change(|_, objects| objects[1].name = "ş".repeat(101)),
            Err(CoreError::NameTooLong { max: 100 })
        );
        assert_eq!(
            change(|_, objects| objects[1].transform.scale[0] = -1.0),
            Err(CoreError::ObjectOutOfRange)
        );
        let mut command = import_command(1);
        for (mesh, expected) in [
            (far(), CoreError::ObjectOutOfRange),
            (bare(), ImportError::Empty.into()),
        ] {
            if let Command::ImportObjects { meshes, .. } = &mut command {
                *meshes = vec![mesh];
            }
            assert_eq!(command.apply(&mut Document::default()), Err(expected));
        }
    }

    #[test]
    fn imported_materials_are_those_of_the_scene_if_they_are_the_same() {
        let change = |change: fn(&mut Vec<MeshData>, &mut ImportedObject, &mut Vec<_>)| {
            let mut command = import_command(1);
            if let Command::ImportObjects {
                meshes,
                objects,
                materials,
                ..
            } = &mut command
            {
                change(meshes, &mut objects[0], materials);
            }
            command
        };
        let mut document = Document::default();
        run(&mut document, import_command(2));
        run(&mut document, import_command(1));
        assert_eq!(document.materials().count(), 1);
        // The same name for something else gets a number, and what nobody has is left out.
        let other = change(|_, object, materials: &mut Vec<ImportedMaterial>| {
            materials.push(materials[0].clone());
            materials[1].look.metallic = 1.0;
            materials.push(materials[1].clone());
            materials[2].name = "Unused".into();
            object.materials = vec![Some(1)];
        });
        run(&mut document, other);
        let names = document.materials().map(|(_, material)| &material.name);
        let names: Vec<_> = names.map(|it| (it.custom.as_deref(), it.number)).collect();
        assert_eq!(names, [(Some("Tiles"), 1), (Some("Tiles"), 2)]);

        let before = document.clone();
        let mut refused = |command: Command| {
            let answer = command.apply(&mut document);
            assert!(answer.is_err(), "{answer:?}");
            document = before.clone();
        };
        refused(change(|_, object, _| object.materials = vec![Some(1)]));
        refused(change(|_, _, materials| materials[0].look.metallic = 2.0));
        refused(change(|_, _, materials| {
            materials[0].name = "ş".repeat(101);
        }));
        refused(change(|_, _, materials| {
            *materials = vec![materials[0].clone(); MAX_MATERIALS + 1];
        }));
        // A slot without a place in the list.
        refused(change(|meshes, _, _| {
            let slots = (0..meshes[0].face_count() as u16).collect();
            meshes[0] = meshes[0].clone().with_slots(slots).unwrap();
        }));
    }

    #[test]
    fn imported_materials_bring_their_pictures() {
        let import = |number: u64, picture: &[u8]| {
            let mut command = import_command(2);
            if let Command::ImportObjects {
                materials, images, ..
            } = &mut command
            {
                materials[0].look.texture = Some(Texture {
                    image: ImageId(number),
                    size: [0.5, 0.25],
                    turn: 0.0,
                    shift: [0.0; 2],
                    maps: Maps::default(),
                });
                // Nobody shows the first one.
                *images = vec![[7; 9][..].into(), picture.into()];
            }
            command
        };
        let mut document = Document::default();
        run(&mut document, import(1, examples::PIXEL));
        run(&mut document, import(1, examples::PIXEL));
        assert_eq!(document.images().count(), 1);
        assert_eq!(document.materials().count(), 1);
        let (_, material) = document.materials().next().unwrap();
        let texture = material.look.texture.unwrap();
        assert_eq!(texture.size, [0.5, 0.25]);
        let image = document.image(texture.image).unwrap();
        assert_eq!(image.bytes(), examples::PIXEL);
        // The shape came without places for it.
        for id in document.object_ids() {
            let mesh = document.mesh_of(id).unwrap();
            assert_eq!(mesh.uvs().len(), mesh.corner_count());
        }

        for command in [
            import(2, examples::PIXEL),
            import(u64::MAX, examples::PIXEL),
            import(1, b"no picture"),
        ] {
            let answer = command.apply(&mut document.clone());
            assert!(answer.is_err(), "{answer:?}");
        }
        let command = import(1, examples::PIXEL);
        let json = serde_json::to_string(&command).unwrap();
        assert_eq!(serde_json::from_str::<Command>(&json).unwrap(), command);
        let light = serde_json::to_string(&command.without_geometry()).unwrap();
        assert!(!light.contains("images"), "{light}");
        assert!(command.geometry_bytes() > examples::PIXEL.len());
    }

    #[test]
    fn meshes_that_nobody_uses_are_left_out() {
        let mut command = import_command(1);
        if let Command::ImportObjects {
            meshes, objects, ..
        } = &mut command
        {
            *meshes = vec![meshes[0].clone(), meshes[0].clone(), meshes[0].clone()];
            objects[0].mesh = 2;
        }
        let mut document = Document::default();
        run(&mut document, command);
        assert_eq!(document.difference(&Document::default()).meshes.len(), 1);
    }

    #[test]
    fn imported_parts_can_come_as_one_group() {
        let mut document = Document::default();
        run(&mut document, import_command(3));
        let groups = document.group_infos();
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].name.custom.as_deref(), Some("Roofs"));
        let infos = document.object_infos().unwrap();
        assert!(infos.iter().all(|info| info.group == Some(groups[0].id)));

        let mut alone = import_command(1);
        if let Command::ImportObjects { group, .. } = &mut alone {
            *group = Some(String::new());
        }
        let refused = alone.apply(&mut document).unwrap_err();
        assert_eq!(refused, CoreError::TooFewSelected { needed: 2 });
    }

    #[test]
    fn only_geometry_is_left_out_when_a_command_is_announced() {
        let import = import_command(2);
        assert!(import.carries_geometry());
        let light = import.without_geometry();
        assert!(serde_json::to_string(&light).unwrap().len() < 600);
        assert_eq!(light.name(), "object.import");
        for command in all_commands([1, 2, 3, 4, 5].map(ObjectId), GroupId(6)) {
            if !command.carries_geometry() {
                assert_eq!(command.without_geometry(), command);
            }
        }
    }

    #[test]
    fn free_numbers_are_used_again() {
        let mut document = Document::default();
        let first = add(&mut document, [0.0; 3]);
        add(&mut document, [0.0; 3]);
        run(
            &mut document,
            Command::DeleteObjects {
                objects: vec![first],
            },
        );
        let third = add(&mut document, [0.0; 3]);
        assert_eq!(info(&document, third).name.number, 1);
    }

    #[test]
    fn copies_are_independent_unless_linked() {
        for linked in [false, true] {
            let mut document = Document::default();
            let original = add(&mut document, [0.0; 3]);
            run(
                &mut document,
                Command::DuplicateObjects {
                    objects: vec![original, original],
                    offset: [2.0, 0.0, 0.0],
                    linked,
                },
            );
            assert_eq!(document.selection().len(), 1);
            let copy = info(&document, *document.selection().first().unwrap());
            assert_eq!(copy.mesh_id == info(&document, original).mesh_id, linked);
            assert_eq!(
                (copy.name.number, copy.transform.position),
                (2, [2.0, 0.0, 0.0])
            );

            // Deleting one of the two must not take the geometry of the other away.
            run(
                &mut document,
                Command::DeleteObjects {
                    objects: vec![original],
                },
            );
            assert!(document.render_buffers(copy.mesh_id).is_ok());
        }
    }

    #[test]
    fn deleting_the_last_user_removes_the_mesh() {
        let mut document = Document::default();
        let id = add(&mut document, [0.0; 3]);
        let mesh = info(&document, id).mesh_id;
        run(&mut document, Command::DeleteObjects { objects: vec![id] });
        assert_eq!(
            document.render_buffers(mesh),
            Err(CoreError::MeshNotFound(mesh))
        );
        assert!(document.selection().is_empty());
    }

    #[test]
    fn the_size_is_the_real_one_and_flat_sides_stay_flat() {
        let mut document = Document::default();
        let id = add(&mut document, [0.0; 3]);
        run(
            &mut document,
            Command::RotateObjects {
                objects: vec![id],
                axis: [0.0, 0.0, 1.0],
                angle: 1.0,
                pivot: [0.0; 3],
                around: Around::Pivot,
                axes: None,
                axes_of: None,
            },
        );
        let size = [0.4, 2.0, 0.05];
        run(&mut document, Command::SetSize { object: id, size });
        assert_eq!(info(&document, id).size, size);

        run(
            &mut document,
            Command::AddObject {
                shape: Shape::Plane {
                    size: 1.0,
                    segments: 1,
                },
                position: [0.0; 3],
                on: None,
            },
        );
        let plane = *document.selection().first().unwrap();
        let size = [3.0, 2.0, 5.0];
        run(
            &mut document,
            Command::SetSize {
                object: plane,
                size,
            },
        );
        assert_eq!(info(&document, plane).size, [3.0, 2.0, 0.0]);

        let nothing = Command::SetSize {
            object: id,
            size: [0.0, 1.0, 1.0],
        };
        assert_eq!(
            nothing.apply(&mut document),
            Err(CoreError::ObjectOutOfRange)
        );
    }

    #[test]
    fn a_turned_object_lands_exactly_on_the_ground() {
        let mut document = Document::default();
        let id = add(&mut document, [0.0, 0.0, 5.0]);
        run(
            &mut document,
            Command::RotateObjects {
                objects: vec![id],
                axis: [1.0, 1.0, 0.0],
                angle: 0.8,
                pivot: [0.0; 3],
                around: Around::Pivot,
                axes: None,
                axes_of: None,
            },
        );
        run(&mut document, Command::DropToGround { objects: vec![id] });
        let transform = info(&document, id).transform;
        let points = document.mesh_of(id).unwrap().points();
        let lowest = points
            .iter()
            .map(|&point| transform.apply(point)[2])
            .fold(f32::INFINITY, f32::min);
        assert!(lowest.abs() < 1e-6, "{lowest}");
    }

    #[test]
    fn names_can_be_changed_and_taken_back() {
        let mut document = Document::default();
        let ids = [add(&mut document, [0.0; 3]), add(&mut document, [0.0; 3])];
        let rename = |object, text: &str| Command::RenameObject {
            object,
            text: text.into(),
        };
        for id in ids {
            run(&mut document, rename(id, "  Masa ayağı "));
        }
        let name = info(&document, ids[1]).name;
        assert_eq!(
            (name.custom.as_deref(), name.number),
            (Some("Masa ayağı"), 2)
        );
        // Its own number does not count as taken.
        run(&mut document, rename(ids[1], "Masa ayağı"));
        assert_eq!(info(&document, ids[1]).name.number, 2);

        run(&mut document, rename(ids[1], " "));
        let name = info(&document, ids[1]).name;
        assert_eq!((name.custom, name.number), (None, 1));

        assert_eq!(
            rename(ids[0], &"ş".repeat(101)).apply(&mut document),
            Err(CoreError::NameTooLong { max: 100 })
        );
    }

    #[test]
    fn a_shown_name_never_means_two_objects() {
        let mut document = Document::default();
        let ids: Vec<_> = (0..4).map(|_| add(&mut document, [0.0; 3])).collect();
        for (&object, text) in ids.iter().zip(["Masa 2", "Masa", "Masa", "Masa 2"]) {
            let text = text.into();
            run(&mut document, Command::RenameObject { object, text });
        }
        let numbers = ids.iter().map(|&id| {
            let name = info(&document, id).name;
            (name.custom.unwrap(), name.number)
        });
        let expected = [("Masa 2", 1), ("Masa", 1), ("Masa", 3), ("Masa 2", 2)];
        let expected = expected.map(|(text, number)| (text.to_owned(), number));
        assert_eq!(numbers.collect::<Vec<_>>(), expected);
    }

    #[test]
    fn exact_places_and_rotations_leave_the_rest_alone() {
        let mut document = Document::default();
        let object = add(&mut document, [5.0, 5.0, 5.0]);
        let size = [2.0, 1.0, 1.0];
        run(&mut document, Command::SetSize { object, size });
        let degrees = [0.0, 0.0, 90.0];
        run(&mut document, Command::SetRotation { object, degrees });
        let position = [1.0, 0.0, 0.0];
        run(&mut document, Command::SetPosition { object, position });
        let info = info(&document, object);
        assert_eq!((info.transform.position, info.size), (position, size));
        assert!((info.degrees[2] - 90.0).abs() < 1e-3);
        // The long side now lies along Y.
        assert!((info.bounds_max[1] - 1.0).abs() < 1e-5, "{info:?}");
    }

    #[test]
    fn hiding_takes_an_object_out_of_the_selection() {
        let mut document = Document::default();
        let id = add(&mut document, [0.0; 3]);
        let set_visible = |visible| Command::SetVisible {
            objects: vec![id],
            visible,
        };
        run(&mut document, set_visible(false));
        assert!(document.selection().is_empty());
        run(&mut document, set_visible(true));
        assert!(document.selection().is_empty());
    }
}
