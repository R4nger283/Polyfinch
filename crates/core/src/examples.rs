//! A small scene and one working example of every command. The tests use them, and the catalogue
//! shows them to other programs: whoever adds a command has to add its example here.

use std::sync::Arc;

use crate::arrange::{AlignTo, Axis};
use crate::clip::Clip;
use crate::command::{Command, ImportedMaterial, ImportedObject};
use crate::document::{Document, GroupId, ObjectId};
use crate::edit::{
    AxisSide, BisectKeep, Combining, ElementKind, ElementTrait, Elements, ExtrudeWay, Falloff,
    KnifePlace, MergeAt, OriginAt, Repair, SelectBy, SelectHow, Sight, SimilarBy, Soft,
    TriangleWay,
};
use crate::error::CoreError;
use crate::frames::Around;
use crate::image::{Facing, Image, ImageBytes, ImageDepth, ImageLook};
use crate::material::{Color, MaterialId, MaterialLook, Paint};
use crate::modifiers::{Beside, End, Modifier, WallSide};
use crate::outline::{Outline, OutlineBody};
use crate::picking::Ray;
use crate::screen::ScreenView;
use crate::shapes::Shape;
use crate::surfaces::{Footing, Side};
use crate::text::{Text, TextAlign};
use crate::texture::{Maps, Texture};
use crate::transform::Transform;
use crate::unwrap::Layout;

const CUBE: Shape = Shape::Cube { size: 1.0 };

/// 20 m x 10 m around the origin, on 200 x 100 pixels.
const FROM_ABOVE: ScreenView = {
    const DOWN: [f64; 3] = [0.0, 0.0, -1.0];
    const fn ray(x: f64, y: f64) -> Ray {
        Ray {
            origin: [x, y, 50.0],
            direction: DOWN,
        }
    }
    ScreenView {
        corners: [
            ray(-10.0, 5.0),
            ray(10.0, 5.0),
            ray(10.0, -5.0),
            ray(-10.0, -5.0),
        ],
        size: [200.0, 100.0],
        sight: Sight {
            eye: None,
            direction: DOWN,
            through: false,
        },
    }
};

/// Five cubes. The first two are a group, and the third one follows the first.
pub(crate) fn scene() -> Result<(Document, [ObjectId; 5], GroupId), CoreError> {
    let mut document = Document::default();
    let mut ids = [ObjectId(0); 5];
    let places = [0.0, 2.0, 5.0, 6.5, 12.0];
    let names = ["Seat", "Back", "Cushion", "Table", "Lamp"];
    for ((id, x), text) in ids.iter_mut().zip(places).zip(names) {
        let position = [x, 0.0, x + 1.0];
        *id = document.add_mesh_object(CUBE.name_key(), CUBE.mesh()?, Transform::at(position));
        let (object, text) = (*id, text.into());
        Command::RenameObject { object, text }.apply(&mut document)?;
    }
    let (objects, text) = (ids[..2].to_vec(), "Chair".into());
    Command::CreateGroup { objects, text }.apply(&mut document)?;
    let (objects, to) = (vec![ids[2]], ids[0]);
    Command::AttachObjects { objects, to }.apply(&mut document)?;
    let group = document.group_infos().first().map(|group| group.id);
    Ok((document, ids, group.ok_or(CoreError::NotGrouped)?))
}

/// A pyramid that `count` objects share.
pub(crate) fn import_command(count: usize) -> Result<Command, CoreError> {
    let cone = Shape::Cone {
        radius: 0.5,
        height: 1.0,
        segments: 4,
    };
    let object = |number| ImportedObject {
        name: "Roof".into(),
        mesh: 0,
        transform: Transform::at([number as f32, 0.0, 0.0]),
        materials: vec![Some(0)],
    };
    let tiles = ImportedMaterial {
        name: "Tiles".into(),
        look: MaterialLook {
            color: Color([0xb0, 0x4a, 0x32]),
            ..MaterialLook::default()
        },
    };
    Ok(Command::ImportObjects {
        meshes: vec![cone.mesh()?],
        objects: (0..count).map(object).collect(),
        materials: vec![tiles],
        images: vec![],
        group: (count > 1).then(|| "Roofs".into()),
    })
}

/// A red one with a picture that is 20 cm wide.
pub(crate) fn saved_material() -> Result<Clip, CoreError> {
    let mut document = Document::default();
    let image = document.add_image(Arc::new(Image::new(ImageBytes::from(PIXEL))?));
    let texture = Texture {
        image,
        size: [0.2; 2],
        turn: 0.0,
        shift: [0.0; 2],
        maps: Maps::default(),
    };
    let look = MaterialLook {
        texture: Some(texture),
        ..RED
    };
    document.new_material(None, look)?;
    Ok(document.into())
}

/// A PNG of one grey pixel.
pub(crate) const PIXEL: &[u8] = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\x00\x00\x00\x01\x00\x00\x00\x01\x08\x00\x00\x00\x00:~\x9bU\x00\x00\x00\nIDATx\x9cch\x00\x00\x00\x82\x00\x81w\xcdr\xb6\x00\x00\x00\x00IEND\xaeB`\x82";

fn text_command() -> Command {
    Command::AddText {
        text: Text {
            words: "Ayşe".to_owned(),
            size: 0.5,
            depth: 0.2,
            align: TextAlign::Center,
        },
        position: [-4.0, 0.0, 0.0],
    }
}

/// The front of a house, 20 cm thick, which stands behind everything else.
fn gable_command() -> Command {
    Command::AddOutline {
        outline: Outline {
            corners: vec![[-1.0, 0.0], [1.0, 0.0], [1.0, 1.5], [0.0, 2.5], [-1.0, 1.5]],
            body: OutlineBody::Thick { height: 0.2 },
        },
        position: [0.0, 6.0, 0.0],
        degrees: [90.0, 0.0, 0.0],
    }
}

/// A cup that is open at the top: its half begins and ends on the axis.
fn cup_command() -> Command {
    Command::AddOutline {
        outline: Outline {
            corners: vec![[0.0, 0.0], [0.03, 0.0], [0.04, 0.09], [0.0, 0.09]],
            body: OutlineBody::Turned {
                segments: 48,
                wall: Some(0.004),
            },
        },
        position: [3.5, -1.0, 0.0],
        degrees: [0.0; 3],
    }
}

pub(crate) fn image_command() -> Command {
    Command::AddImage {
        data: ImageBytes::from(PIXEL),
        text: "Plan".into(),
        pixels: Some([1, 1]),
        position: [0.0, 3.0, 1.0],
        width: 2.0,
        facing: Facing::Front,
        look: ImageLook::default(),
    }
}

/// The seat gets a twin 1.5 m to its left.
pub(crate) const TWIN: Modifier = Modifier::Mirror {
    axis: Axis::X,
    keep: AxisSide::Positive,
    offset: -0.75,
};

/// The upper half stands on its head.
const HOURGLASS: Modifier = Modifier::Mirror {
    axis: Axis::Z,
    keep: AxisSide::Positive,
    offset: 0.25,
};

/// Four of them, each one 20 cm higher and right behind the one before.
const STAIRS: Modifier = Modifier::Repeat {
    count: 4,
    beside: Beside::Back,
    gap: [0.0, 0.0, 0.2],
    join: true,
};

/// Twelve around a place 3 m to the left.
const CIRCLE: Modifier = Modifier::RepeatAround {
    count: 12,
    axis: Axis::Z,
    angle: std::f32::consts::TAU,
    center: [-3.0, 0.0, 0.0],
    rise: 0.0,
    join: true,
};

/// Bright red, and as shiny as new plastic.
const RED: MaterialLook = MaterialLook {
    color: Color([0xd0, 0x34, 0x2c]),
    metallic: 0.0,
    roughness: 0.3,
    glow: 0.0,
    glow_color: None,
    transparency: 0.0,
    texture: None,
};

const GOLD: MaterialLook = MaterialLook {
    color: Color([0xff, 0xc3, 0x56]),
    metallic: 1.0,
    roughness: 0.2,
    ..RED
};

/// What has to be done in [`scene`] before an example works: commands that change the points,
/// edges and faces need an object that is being edited and something selected. Nothing for the
/// others.
pub(crate) fn before(command: &Command, ids: [ObjectId; 5]) -> Vec<Command> {
    let [_, _, _, table, _] = ids;
    let start = Command::StartEditing {
        object: table,
        kind: ElementKind::Faces,
    };
    let select = |elements| Command::SelectElements {
        elements,
        how: SelectHow::Replace,
    };
    let top = || select(Elements::Faces(vec![1]));
    match command {
        Command::SetImageLook { .. } | Command::ImagesToPlanes { .. } => vec![image_command()],
        Command::SetText { .. } => vec![text_command()],
        Command::FillGap { .. } => vec![
            start,
            top(),
            Command::DeleteElements {},
            select(Elements::Edges(vec![[4, 5], [5, 6], [6, 7], [4, 7]])),
        ],
        Command::BridgeEdges { .. } => {
            let (thickness, depth, each) = (0.25, 0.0, false);
            let inset = Command::InsetFaces {
                thickness,
                depth,
                each,
            };
            vec![start, select(Elements::Faces(vec![0, 1])), inset]
        }
        Command::MergeNearPoints { .. } => {
            let (factor, pivot) = ([0.0; 3], [6.5, 0.0, 8.0]);
            vec![
                start,
                top(),
                Command::ResizeElements {
                    factor,
                    pivot,
                    soft: None,
                },
            ]
        }
        Command::DeleteLoose {} => {
            let (distance, way, direction) = (0.5, ExtrudeWay::Together, None);
            let pull = Command::ExtrudeElements {
                distance,
                way,
                direction,
            };
            vec![start, select(Elements::Points(vec![6])), pull]
        }
        Command::CloseHoles { .. } => vec![start, top(), Command::DeleteElements {}],
        Command::RepairObjects { .. } => {
            let open = Command::DeleteElements {};
            vec![start, top(), open, Command::StopEditing {}]
        }
        Command::DissolveFlat { .. } => {
            vec![start, top(), Command::SubdivideElements { cuts: 2 }]
        }
        Command::Bisect { .. } => vec![start],
        Command::Symmetrize { .. } => {
            let (offset, soft) = ([0.25, 0.0, 0.0], None);
            vec![start, top(), Command::MoveElements { offset, soft }]
        }
        Command::DissolveElements {} => vec![start, select(Elements::Faces(vec![1, 2]))],
        Command::FixFacing {} => vec![start, top(), Command::FlipFaces {}],
        // Four points alone are as far from their middle as each other.
        Command::UnsubdivideFaces { .. } | Command::ElementsToSphere { .. } => {
            vec![start, top(), Command::SubdivideElements { cuts: 1 }]
        }
        Command::JoinTriangles { .. } => {
            let (way, height) = (TriangleWay::Corners, 0.0);
            vec![start, top(), Command::Triangulate { way, height }]
        }
        Command::WeldPoints { .. } => vec![start, select(Elements::Points(vec![6]))],
        Command::SelectPath {} => vec![start, select(Elements::Faces(vec![0, 1]))],
        Command::SelectEvery { .. } => vec![start, select(Elements::Faces(vec![1, 2]))],
        Command::SetMaterial { .. }
        | Command::RenameMaterial { .. }
        | Command::RemoveMaterial { .. }
        | Command::PaintObjects { .. } => vec![Command::AddMaterial {
            text: "Red".into(),
            look: RED,
        }],
        Command::MakeUnique { objects } => vec![Command::DuplicateObjects {
            objects: objects.clone(),
            offset: [0.0, 3.0, 0.0],
            linked: true,
        }],
        Command::SetModifier { objects, .. }
        | Command::SetModifierEnabled { objects, .. }
        | Command::RemoveModifier { objects, .. }
        | Command::MakeModifierPermanent { objects, .. } => vec![Command::AddModifier {
            objects: objects.clone(),
            modifier: TWIN,
        }],
        Command::MoveModifier { objects, .. } => {
            let add = |modifier| Command::AddModifier {
                objects: objects.clone(),
                modifier,
            };
            vec![add(TWIN), add(HOURGLASS)]
        }
        _ if command.needs_editing() => vec![start, top()],
        _ => vec![],
    }
}

/// Each works on its own in [`scene`], after what [`before`] says, and changes something there.
pub(crate) fn commands(ids: [ObjectId; 5], group: GroupId) -> Result<Vec<Command>, CoreError> {
    let [seat, back, cushion, table, lamp] = ids;
    let (object, objects) = (seat, vec![seat]);
    // The one that `before` adds.
    let red = MaterialId(group.0 + 1);
    let three = vec![cushion, table, lamp];
    Ok(vec![
        // The first seven add something and need no object.
        Command::AddObject {
            shape: Shape::Torus {
                radius: 1.0,
                tube_radius: 0.25,
                segments: 8,
                tube_segments: 6,
            },
            position: [1.0, 2.0, 3.0],
            on: None,
        },
        import_command(2)?,
        Command::PasteObjects {
            clip: scene()?.0.into(),
            offset: [0.0, 4.0, 0.0],
        },
        Command::AddSaved {
            clip: scene()?.0.into(),
            name: "Living room".into(),
            offset: [0.0, -4.0, 0.0],
        },
        image_command(),
        gable_command(),
        cup_command(),
        text_command(),
        Command::SetText {
            // The text that `before` adds: its geometry got the id between.
            object: ObjectId(group.0 + 2),
            words: Some("Ayşe and Ece".to_owned()),
            size: Some(0.75),
            depth: None,
            align: Some(TextAlign::Left),
        },
        Command::SetImageLook {
            // The picture that `before` adds: its geometry and its bytes got the two ids between.
            objects: vec![ObjectId(group.0 + 3)],
            opacity: Some(0.5),
            depth: Some(ImageDepth::Behind),
            mirrored: None,
            locked: Some(true),
        },
        Command::ImagesToPlanes {
            // The same.
            objects: vec![ObjectId(group.0 + 3)],
        },
        Command::DuplicateObjects {
            objects: vec![seat, back],
            offset: [0.0, 3.0, 0.0],
            linked: true,
        },
        Command::PlaceObjects {
            objects: vec![lamp],
            at: [0.0, -1.0, 0.5],
            on: Footing {
                facing: [0.0, -1.0, 0.0],
                along: None,
                turn: 0.0,
            },
            side: Some(Side::Bottom),
            depth: 0.0,
        },
        Command::AlignObjects {
            objects: three.clone(),
            axis: Axis::X,
            to: AlignTo::Center,
            anchor: Some(table),
        },
        Command::DistributeObjects {
            objects: three,
            axis: Axis::X,
        },
        Command::CreateGroup {
            objects: vec![table, lamp],
            text: "Corner".into(),
        },
        Command::DissolveGroups {
            objects: vec![seat, back],
        },
        Command::RenameGroup {
            group,
            text: "Armchair".into(),
        },
        Command::AttachObjects {
            objects: vec![back],
            to: cushion,
        },
        Command::DetachObjects {
            objects: vec![cushion],
        },
        Command::MoveObjects {
            objects: objects.clone(),
            offset: [0.5, 0.0, 0.0],
        },
        Command::RotateObjects {
            objects: vec![seat, back],
            axis: [0.0, 0.0, 1.0],
            angle: std::f32::consts::FRAC_PI_2,
            pivot: [1.0, 0.0, 0.0],
            around: Around::Pivot,
            axes: None,
            axes_of: None,
        },
        Command::ResizeObjects {
            objects: objects.clone(),
            factor: [2.0, 1.0, 0.5],
            pivot: [0.0; 3],
            around: Around::Pivot,
            axes: None,
            axes_of: None,
        },
        Command::ResizeWhole {
            objects: objects.clone(),
            factor: 0.1,
            pivot: [0.0; 3],
        },
        Command::SetPosition {
            object,
            position: [1.0, -2.0, 0.5],
        },
        Command::SetRotation {
            object,
            degrees: [0.0, 0.0, 45.0],
        },
        Command::SetTransform {
            object,
            transform: Transform::at([9.0, 0.0, 0.0]),
        },
        Command::SetSize {
            object,
            size: [0.45, 0.45, 0.04],
        },
        Command::DropToGround {
            objects: objects.clone(),
        },
        Command::RenameObject {
            object,
            text: "Wooden seat".into(),
        },
        Command::JoinObjects {
            objects: vec![seat, back],
            into: seat,
        },
        Command::CombineObjects {
            objects: vec![seat, back],
            into: seat,
            how: Combining::Join,
        },
        Command::SetOrigin {
            objects: objects.clone(),
            at: OriginAt::Center,
        },
        Command::ApplyTransform {
            objects: objects.clone(),
            position: true,
            rotation: true,
            scale: true,
        },
        Command::MakeUnique {
            objects: objects.clone(),
        },
        Command::SetObjectsSmooth {
            objects: objects.clone(),
            smooth: true,
        },
        Command::SmoothByAngle {
            objects: objects.clone(),
            angle: 0.52,
        },
        Command::AddMaterial {
            text: "Gold".into(),
            look: GOLD,
        },
        Command::SetMaterial {
            material: red,
            look: GOLD,
        },
        Command::RenameMaterial {
            material: red,
            text: "Seat cover".into(),
        },
        Command::RemoveMaterial { material: red },
        Command::PaintObjects {
            objects: vec![seat, back],
            paint: Paint::Material(red),
        },
        Command::TextureObjects {
            objects: vec![table, seat],
            data: ImageBytes::from(PIXEL),
            map: None,
        },
        Command::PaintPoints {
            object,
            view: FROM_ABOVE,
            path: vec![[95.0, 50.0], [105.0, 52.5]],
            radius: 20.0,
            strength: 0.8,
            color: Some(Color([0x2e, 0x7d, 0x32])),
        },
        Command::PaintObjectsSaved {
            objects: vec![table, seat],
            clip: saved_material()?,
            name: "Rust".into(),
        },
        Command::UnwrapObjects {
            objects: vec![table, seat],
            layout: Layout::Square,
        },
        Command::PackPlaces {
            objects: vec![table, seat],
        },
        Command::RefineObjects {
            objects: vec![table, seat],
            spacing: 0.1,
        },
        Command::RepairObjects {
            objects: vec![table],
            repair: Repair::CloseHoles,
        },
        Command::AddModifier {
            objects: objects.clone(),
            modifier: TWIN,
        },
        Command::AddModifier {
            objects: objects.clone(),
            modifier: STAIRS,
        },
        Command::AddModifier {
            objects: objects.clone(),
            modifier: CIRCLE,
        },
        Command::AddModifier {
            objects: objects.clone(),
            modifier: Modifier::SmoothSurface { level: 2 },
        },
        Command::AddModifier {
            objects: vec![table],
            modifier: Modifier::Thicken {
                thickness: 0.02,
                side: WallSide::Inside,
            },
        },
        Command::AddModifier {
            objects: vec![table],
            modifier: Modifier::RoundEdges {
                width: 0.02,
                segments: 3,
                angle: std::f32::consts::FRAC_PI_6,
            },
        },
        Command::AddModifier {
            objects: vec![table],
            modifier: Modifier::Bend {
                end: End::Right,
                angle: 0.5,
                direction: 0.0,
                steps: 12,
            },
        },
        Command::AddModifier {
            objects: vec![table],
            modifier: Modifier::Twist {
                end: End::Top,
                angle: 0.5,
                steps: 12,
            },
        },
        Command::AddModifier {
            objects: vec![table],
            modifier: Modifier::Taper {
                end: End::Top,
                size: 0.8,
            },
        },
        Command::AddModifier {
            objects: vec![table],
            modifier: Modifier::Simplify { share: 0.5 },
        },
        Command::AddModifier {
            objects: vec![table],
            modifier: Modifier::Triangulate,
        },
        Command::AddModifier {
            objects: vec![table],
            modifier: Modifier::MergeNear { distance: 0.001 },
        },
        Command::AddModifier {
            objects: vec![seat],
            modifier: Modifier::Combine {
                with: Some(back),
                how: Combining::Join,
            },
        },
        Command::SetModifier {
            objects: objects.clone(),
            index: 0,
            modifier: HOURGLASS,
        },
        Command::SetModifierEnabled {
            objects: objects.clone(),
            index: 0,
            enabled: false,
        },
        Command::MoveModifier {
            objects: objects.clone(),
            index: 1,
            to: 0,
        },
        Command::RemoveModifier {
            objects: objects.clone(),
            index: 0,
        },
        Command::MakeModifierPermanent {
            objects: objects.clone(),
            index: 0,
        },
        Command::StartEditing {
            object: table,
            kind: ElementKind::Faces,
        },
        Command::StopEditing {},
        Command::SelectElements {
            elements: Elements::Edges(vec![[4, 5], [6, 7]]),
            how: SelectHow::Replace,
        },
        Command::SelectBy { by: SelectBy::More },
        Command::SelectKind {
            kind: ElementKind::Points,
        },
        Command::SelectTrait {
            which: ElementTrait::SharpEdges,
            angle: 0.5,
        },
        Command::SelectSimilar {
            by: SimilarBy::Size,
            difference: 0.01,
            angle: 0.02,
        },
        Command::SelectPath {},
        Command::SelectEvery { step: 2, first: 0 },
        Command::SetMirror { on: true },
        Command::MoveElements {
            offset: [0.0, 0.0, 0.25],
            soft: Some(Soft {
                radius: 0.5,
                falloff: Falloff::Smooth,
                connected: false,
            }),
        },
        Command::RotateElements {
            axis: [1.0, 0.0, 0.0],
            angle: std::f32::consts::FRAC_PI_6,
            pivot: [6.5, 0.0, 8.5],
            soft: None,
        },
        Command::ResizeElements {
            factor: [0.5, 0.5, 1.0],
            pivot: [6.5, 0.0, 8.5],
            soft: None,
        },
        Command::ShearElements {
            along: Axis::X,
            up: Axis::Z,
            angle: std::f32::consts::FRAC_PI_6,
            pivot: [6.5, 0.0, 7.5],
            soft: None,
        },
        Command::InflateElements {
            distance: 0.1,
            soft: None,
        },
        Command::RelaxElements {
            strength: 0.5,
            repeats: 2,
            rim: false,
            soft: None,
        },
        Command::ElementsToSphere {
            share: 1.0,
            soft: None,
        },
        Command::ScatterElements {
            distance: 0.05,
            seed: 7,
            soft: None,
        },
        Command::Triangulate {
            way: TriangleWay::Center,
            height: 0.2,
        },
        Command::JoinTriangles {
            bend: 0.5,
            slant: 0.5,
        },
        Command::SplitElements {},
        Command::RipElements {
            offset: [0.0, 0.0, 0.25],
        },
        Command::ExtrudeElements {
            distance: 0.3,
            way: ExtrudeWay::Together,
            direction: None,
        },
        // A pipe bend: a quarter turn around the right side of the upper face.
        Command::SpinElements {
            angle: std::f32::consts::FRAC_PI_2,
            steps: 8,
            axis: [0.0, 1.0, 0.0],
            pivot: Some([7.0, 0.0, 8.5]),
            rise: 0.0,
        },
        Command::InsetFaces {
            thickness: 0.1,
            depth: 0.0,
            each: false,
        },
        Command::WeldPoints { to: 7 },
        Command::MergePoints {
            at: MergeAt::Center,
        },
        Command::FillGap { grid: false },
        Command::BridgeEdges { cuts: 1, twist: 0 },
        Command::MergeNearPoints { distance: 0.0001 },
        Command::DeleteLoose {},
        Command::CloseHoles { most_edges: 0 },
        Command::DissolveFlat { angle: 0.1 },
        Command::SubdivideElements { cuts: 1 },
        Command::UnsubdivideFaces { cuts: 1 },
        Command::CutLoop {
            edge: Some([4, 5]),
            cuts: 1,
            slide: 0.5,
        },
        Command::Bisect {
            place: [6.5, 0.0, 8.25],
            direction: [1.0, 0.0, 1.0],
            keep: BisectKeep::Back,
            close: true,
        },
        Command::Symmetrize {
            axis: Axis::X,
            keep: AxisSide::Positive,
        },
        Command::Knife {
            path: vec![
                KnifePlace::Point { point: 4 },
                KnifePlace::Face {
                    face: 1,
                    place: [6.75, 0.0, 8.5],
                },
                KnifePlace::Edge {
                    edge: [6, 7],
                    share: 0.5,
                },
            ],
            eye: None,
            direction: [0.0, 0.0, -1.0],
        },
        Command::SlideEdges { amount: 0.25 },
        Command::SlidePoints {
            direction: [0.0, 0.0, -1.0],
            amount: 0.25,
        },
        Command::BevelEdges {
            width: 0.1,
            segments: 3,
        },
        Command::DeleteElements {},
        Command::DissolveElements {},
        Command::FlipFaces {},
        Command::FixFacing {},
        Command::SetFacesSmooth { smooth: true },
        Command::PaintFaces {
            paint: Paint::Look(RED),
            faces: None,
        },
        Command::TextureFaces {
            data: ImageBytes::from(PIXEL),
            map: None,
            faces: None,
        },
        Command::PaintFacesSaved {
            clip: saved_material()?,
            name: "Rust".into(),
            faces: None,
        },
        Command::MarkSharp { sharp: true },
        Command::SetSeam { is_seam: true },
        Command::TransformPlaces {
            offset: [0.25, 0.1],
            angle: 0.5,
            factor: [2.0, 2.0],
        },
        Command::SeparateFaces {},
        Command::SetHole {
            objects: objects.clone(),
            hole: true,
        },
        Command::SetVisible {
            objects: objects.clone(),
            visible: false,
        },
        Command::SetSelection {
            objects: objects.clone(),
        },
        Command::DeleteObjects { objects },
    ])
}
