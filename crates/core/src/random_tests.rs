//! Every command of the catalogue in long random sequences: on simple and odd shapes, on tiny and
//! huge objects, with groups, followers, linked copies and pictures, and with impossible values.
//! Between the steps there is undo, redo, dragging, adjusting, repeating and saving.
//!
//! A run is a number, so a failure can be repeated: it prints the fewest steps that still fail.
//! What the tools promise about their results stands in `promises.rs`.
//! For a long search, which also says if chance never got a command to work:
//! `POLYFINCH_RUNS=20000 cargo test --release -p polyfinch-core random_tests`,
//! and `POLYFINCH_FIRST` for the number of the first run.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::time::Instant;

use base64::prelude::{BASE64_STANDARD, Engine};
use glam::DVec3;
use serde_json::{Value, json};

use crate::ahead::make_ahead;
use crate::arrange::{AlignTo, Axis};
use crate::clip::Clip;
use crate::command::{Command, ImportedMaterial, ImportedObject};
use crate::counts::Counter;
use crate::document::{Document, ImageId, ObjectId};
use crate::drawing::tests::Window;
use crate::edit::{
    AxisSide, BisectKeep, Combining, ElementKind, ElementTrait, Elements, ExtrudeWay, Falloff,
    KnifePlace, MergeAt, OriginAt, Repair, SelectBy, SelectHow, Sight, SimilarBy, Soft, Topology,
    TriangleWay,
};
use crate::errands::Calculator;
use crate::error::CoreError;
use crate::examples::{self, PIXEL};
use crate::file::Parcel;
use crate::frames::{Around, Axes};
use crate::image::{Facing, ImageBytes, ImageDepth, ImageLook};
use crate::io::{ExportOptions, formats};
use crate::journal::Patch;
use crate::magnet::{SnapRest, SnapTo};
use crate::material::{Color, LookChange, MaterialId, MaterialLook, Paint};
use crate::mesh::{Look, MeshData, sides};
use crate::modifiers::{Beside, End, Modifier, WallSide};
use crate::outline::{Outline, OutlineBody};
use crate::patterns::Pattern;
use crate::picking::Ray;
use crate::printing::PrintOptions;
use crate::screen::{ScreenArea, ScreenView};
use crate::session::Session;
use crate::shapes::{Shape, cube, plane_grid};
use crate::surfaces::{Footing, Side};
use crate::text::{Text, TextAlign};
use crate::texture::{MapKind, Maps, Texture, TextureAdjustment, TextureChange};
use crate::transform::Transform;
use crate::unwrap::Layout;

mod promises;

/// Beyond this a run would only take long.
const MOST_CORNERS: usize = 20_000;
const MOST_OBJECTS: usize = 60;

/// SplitMix64, see `edit/form.rs`.
struct Chance {
    state: u64,
    /// How large the numbers of the current command should be.
    size: f32,
}

impl Chance {
    fn next(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut bits = self.state;
        bits = (bits ^ (bits >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        bits = (bits ^ (bits >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        bits ^ (bits >> 31)
    }

    fn below(&mut self, count: usize) -> usize {
        (self.next() % count.max(1) as u64) as usize
    }

    fn one_in(&mut self, count: usize) -> bool {
        self.below(count) == 0
    }

    fn pick<T: Copy>(&mut self, all: &[T]) -> T {
        all[self.below(all.len())]
    }

    /// From -1 to 1, often a round number, and now and then one that nobody expects.
    fn number(&mut self) -> f32 {
        let odd = [
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::MAX,
            f32::MIN_POSITIVE,
            -1e7,
            1e9,
            1e-9,
        ];
        match self.below(60) {
            0 => self.pick(&odd),
            1..15 => self.pick(&[0.0, -0.0, 0.5, -0.5, 1.0, -1.0, 0.25]),
            _ => self.below(2_000_001) as f32 / 1e6 - 1.0,
        }
    }

    fn positive(&mut self) -> f32 {
        let number = self.number();
        if self.one_in(30) {
            number
        } else {
            number.abs()
        }
    }

    fn length(&mut self) -> f32 {
        self.number() * self.size
    }

    fn numbers(&mut self) -> [f32; 3] {
        std::array::from_fn(|_| self.number())
    }

    fn lengths(&mut self) -> [f32; 3] {
        self.numbers().map(|number| number * self.size)
    }

    fn factors(&mut self) -> [f32; 3] {
        let one = self.positive() * 2.0;
        match self.one_in(2) {
            true => [one; 3],
            false => std::array::from_fn(|_| self.positive() * 2.0),
        }
    }

    fn count(&mut self, most: usize) -> u32 {
        match self.one_in(40) {
            true => self.pick(&[0, 101, 1025, u32::MAX]),
            false => self.below(most + 1) as u32,
        }
    }

    fn object(&mut self, document: &Document) -> ObjectId {
        let ids: Vec<_> = document.object_ids().collect();
        match ids.is_empty() || self.one_in(50) {
            true => ObjectId(self.next() % (document.last_id() + 3)),
            false => self.pick(&ids),
        }
    }

    /// Mostly the reference pictures, for commands that are only for them.
    fn cards(&mut self, document: &Document) -> Vec<ObjectId> {
        match self.one_in(3) {
            true => self.objects(document),
            false => {
                let cards = document.object_ids().filter(|&id| document.is_card(id));
                cards.collect()
            }
        }
    }

    fn objects(&mut self, document: &Document) -> Vec<ObjectId> {
        let all = || document.object_ids().collect::<Vec<_>>();
        match self.below(8) {
            0 => all(),
            1 | 2 => document.selection().iter().copied().collect(),
            3 => {
                let one = self.object(document);
                document.with_groups(&[one]).unwrap_or(vec![one])
            }
            _ => {
                let count = self.below(4);
                (0..count).map(|_| self.object(document)).collect()
            }
        }
    }

    fn soft(&mut self) -> Option<Soft> {
        self.one_in(3).then(|| Soft {
            radius: self.positive() * self.size,
            falloff: self.pick(&[
                Falloff::Smooth,
                Falloff::Round,
                Falloff::Linear,
                Falloff::Sharp,
            ]),
            connected: self.one_in(2),
        })
    }

    fn axis(&mut self) -> Axis {
        self.pick(&[Axis::X, Axis::Y, Axis::Z])
    }

    fn footing(&mut self) -> Footing {
        Footing {
            facing: self.numbers(),
            along: self.one_in(2).then(|| self.numbers()),
            turn: match self.one_in(2) {
                true => 0.0,
                false => self.number() * 3.0,
            },
        }
    }

    fn kind(&mut self) -> ElementKind {
        self.pick(&[ElementKind::Points, ElementKind::Edges, ElementKind::Faces])
    }

    fn elements(&mut self, document: &Document) -> Elements {
        let kind = self.kind();
        let Some(mesh) = edited(document) else {
            return Elements::none(kind);
        };
        let topology = Topology::of(mesh);
        let count = match kind {
            ElementKind::Points => mesh.point_count(),
            ElementKind::Edges => topology.edge_count(),
            ElementKind::Faces => mesh.face_count(),
        };
        if count == 0 {
            return Elements::none(kind);
        }
        let wanted = match self.below(4) {
            0 => 1,
            1 => count,
            _ => 1 + self.below(8),
        };
        let list: Vec<_> = match wanted == count {
            true => (0..count as u32).collect(),
            false => (0..wanted).map(|_| self.below(count) as u32).collect(),
        };
        let list = match self.one_in(60) {
            true => vec![u32::MAX, 3, 3],
            false => list,
        };
        match kind {
            ElementKind::Points => Elements::Points(list),
            ElementKind::Edges => Elements::Edges(
                list.into_iter()
                    .map(|edge| match (edge as usize) < topology.edge_count() {
                        true => topology.ends(edge),
                        false => [edge, 0],
                    })
                    .collect(),
            ),
            ElementKind::Faces => Elements::Faces(list),
        }
    }

    /// A place on the object that is being edited; its own numbers, so sometimes far away.
    fn pivot(&mut self, document: &Document) -> [f32; 3] {
        let object = document.edit().map(|edit| edit.object);
        let object = object.or_else(|| document.object_ids().next());
        let transform = object.and_then(|id| Some(document.object(id).ok()?.transform));
        let mesh = object.and_then(|id| Some(document.mesh_of(id).ok()?.points()));
        match mesh {
            Some(points) if !points.is_empty() && !self.one_in(20) => {
                let place = transform
                    .unwrap_or_default()
                    .apply(points[self.below(points.len())]);
                let aside = match self.one_in(2) {
                    true => [0.0; 3],
                    false => self.lengths(),
                };
                std::array::from_fn(|axis| place[axis] + aside[axis] * 0.5)
            }
            _ => self.lengths(),
        }
    }

    fn knife_path(&mut self, document: &Document) -> Vec<KnifePlace> {
        let Some(mesh) = edited(document) else {
            return vec![];
        };
        let edit = document.edit().map(|edit| edit.object);
        let transform = edit.and_then(|id| Some(document.object(id).ok()?.transform));
        let transform = transform.unwrap_or_default();
        let topology = Topology::of(mesh);
        // Places that lie on neighbouring faces can be joined more often than any others.
        let mut face = self.below(mesh.face_count()) as u32;
        let count = 2 + self.below(3);
        let mut path = vec![];
        for _ in 0..count {
            let Some(corners) = mesh.face(face as usize) else {
                break;
            };
            let at = self.below(corners.len());
            let (a, b) = (corners[at], corners[(at + 1) % corners.len()]);
            path.push(match self.below(5) {
                0 | 1 => KnifePlace::Point { point: a },
                2 | 3 => KnifePlace::Edge {
                    edge: [a, b],
                    share: self.positive().into(),
                },
                _ => {
                    let c = corners[(at + 2) % corners.len()];
                    let shares = [0.3, 0.3 + 0.1 * self.positive()];
                    let [a, b, c] = [a, b, c].map(|it| mesh.points()[it as usize]);
                    let place = std::array::from_fn(|axis| {
                        a[axis] + (b[axis] - a[axis]) * shares[0] + (c[axis] - a[axis]) * shares[1]
                    });
                    let place = transform.apply(place).map(f64::from);
                    KnifePlace::Face { face, place }
                }
            });
            let sides: Vec<_> = topology.corners(face).collect();
            let edge = topology.edge(self.pick(&sides));
            face = topology.face(self.pick(topology.sides(edge)));
        }
        path
    }

    /// Mostly seen from in front of the first face that it touches: a cut that nobody can see
    /// hardly ever leads anywhere.
    fn knife(&mut self, document: &Document, path: Vec<KnifePlace>) -> Command {
        let mut direction = self.numbers().map(f64::from);
        let mut eye = self
            .one_in(3)
            .then(|| self.lengths().map(|it| f64::from(it) * 5.0));
        if let Some((middle, normal)) = in_front_of(document, &path)
            && !self.one_in(4)
        {
            let aside = DVec3::from(direction) * 0.4;
            let way = aside - normal;
            direction = way.into();
            let away = f64::from(self.size) * 4.0;
            eye = eye.map(|_| (middle - way * away).into());
        }
        Command::Knife {
            path,
            eye,
            direction,
        }
    }

    /// Turned and stretched in any way.
    fn transform(&mut self) -> Transform {
        let place = Transform::at(self.lengths());
        let turned = place.with_degrees(self.numbers().map(|it| it * 180.0));
        Transform {
            scale: self.factors(),
            ..turned.unwrap_or(place)
        }
    }

    /// Closed, and inside a single face.
    fn knife_window(&mut self, document: &Document) -> Vec<KnifePlace> {
        let (Some(mesh), Some(edit)) = (edited(document), document.edit()) else {
            return vec![];
        };
        let face = self.below(mesh.face_count());
        let transform = document.object(edit.object).unwrap().transform;
        let corners = mesh.face(face).unwrap_or_default().iter();
        let corners: Vec<_> = corners.map(|&it| mesh.points()[it as usize]).collect();
        let count = corners.len() as f32;
        let middle: [f32; 3] =
            std::array::from_fn(|axis| corners.iter().map(|it| it[axis]).sum::<f32>() / count);
        let share = 0.1 + 0.8 * self.positive();
        let mut path: Vec<_> = corners
            .iter()
            .map(|corner| {
                let share = share * (0.5 + 0.5 * self.positive());
                let place = std::array::from_fn(|axis| {
                    middle[axis] + (corner[axis] - middle[axis]) * share
                });
                KnifePlace::Face {
                    face: face as u32,
                    place: transform.apply(place).map(f64::from),
                }
            })
            .collect();
        path.extend(path.first().copied());
        path
    }

    fn shape(&mut self) -> Shape {
        let size = self.positive() * self.size;
        let other = self.positive() * self.size;
        let mut few = |least: u32| self.count(5).saturating_add(least);
        match few(0) % 11 {
            0 => Shape::Cube { size },
            1 => Shape::Plane {
                size,
                segments: few(1),
            },
            2 => Shape::Sphere {
                radius: size,
                segments: few(3),
                rings: few(2),
            },
            3 => Shape::Icosphere {
                radius: size,
                subdivisions: few(0) % 3,
            },
            4 => Shape::Cylinder {
                radius: size,
                height: other,
                segments: few(3),
            },
            5 => Shape::Cone {
                radius: size,
                height: other,
                segments: few(3),
            },
            6 => Shape::Star {
                radius: size,
                inner_radius: other * 0.5,
                height: other,
                points: few(3),
            },
            7 => Shape::Gear {
                tooth_size: size * 0.1,
                teeth: few(6),
                height: other,
                hole_radius: if few(0) % 2 == 0 { 0.0 } else { size * 0.1 },
            },
            8 => Shape::Screw {
                radius: size,
                length: other * 3.0,
                pitch: size.min(other) * 0.9,
            },
            9 => Shape::Nut {
                screw_radius: size,
                height: size,
                pitch: size * 0.4,
                gap: other * 0.01,
            },
            _ => Shape::Torus {
                radius: size,
                tube_radius: other * 0.3,
                segments: few(3),
                tube_segments: few(3),
            },
        }
    }

    /// The same command as the example, with other values.
    fn like(&mut self, example: &Command, document: &Document) -> Command {
        let one = || document.selection().first().copied();
        match example {
            Command::AddObject { .. } => Command::AddObject {
                shape: self.shape(),
                position: self.lengths(),
                on: self.one_in(2).then(|| self.footing()),
            },
            Command::ImportObjects { .. } => {
                let shape = self.shape().mesh();
                let mut painted = odd_mesh();
                let slots = (0..painted.face_count()).map(|_| self.below(3) as u16);
                painted = painted.with_slots(slots.collect()).unwrap();
                let object = |chance: &mut Self| ImportedObject {
                    name: chance.text("Parça"),
                    // Now and then one that is not there.
                    mesh: if chance.one_in(20) {
                        2
                    } else {
                        chance.below(2) as u32
                    },
                    transform: chance.transform(),
                    // Now and then too few, or one that is not there.
                    materials: match chance.below(8) {
                        0 => vec![Some(0)],
                        1 => vec![Some(2), None, Some(1)],
                        2..=5 => vec![Some(1), None, Some(0)],
                        _ => vec![],
                    },
                };
                let material = |chance: &mut Self| {
                    let mut look = chance.material_look(document);
                    if let Some(texture) = &mut look.texture {
                        // Counted among those that come along. Now and then one that does not.
                        texture.image = ImageId(u64::from(chance.one_in(10)));
                    }
                    ImportedMaterial {
                        name: chance.text("Boya"),
                        look,
                    }
                };
                Command::ImportObjects {
                    meshes: vec![shape.unwrap_or_else(|_| odd_mesh()), painted],
                    objects: (0..self.below(4)).map(|_| object(self)).collect(),
                    materials: vec![material(self), material(self)],
                    images: vec![ImageBytes::from(PIXEL)],
                    group: self.one_in(2).then(|| self.text("Grup")),
                }
            }
            Command::PasteObjects { clip, .. } => {
                let ids = self.objects(document);
                let copied = Session::new(document.clone()).copy(&ids);
                Command::PasteObjects {
                    clip: copied.unwrap_or(clip.clone()),
                    offset: self.lengths(),
                }
            }
            Command::AddSaved { clip, name, .. } => {
                let ids = self.objects(document);
                let kept = Session::new(document.clone()).copy(&ids);
                Command::AddSaved {
                    clip: kept.unwrap_or(clip.clone()),
                    name: self.text(name),
                    offset: self.lengths(),
                }
            }
            Command::AddImage { data, text, .. } => Command::AddImage {
                data: data.clone(),
                text: text.clone(),
                pixels: self.pick(&[None, Some([1, 1])]),
                position: self.lengths(),
                width: self.positive() * self.size,
                facing: self.pick(&[
                    Facing::Front,
                    Facing::Back,
                    Facing::Left,
                    Facing::Right,
                    Facing::Top,
                    Facing::Bottom,
                ]),
                look: self.look(),
            },
            Command::AddText { .. } => Command::AddText {
                text: self.words(),
                position: self.lengths(),
            },
            Command::AddOutline { .. } => Command::AddOutline {
                outline: self.outline(),
                position: self.lengths(),
                degrees: match self.one_in(2) {
                    true => [0.0; 3],
                    false => self.numbers().map(|number| number * 90.0),
                },
            },
            Command::SetText { .. } => {
                let infos = document.object_infos().unwrap();
                let texts = infos.iter().filter(|info| info.text.is_some());
                let texts: Vec<_> = texts.map(|info| info.id).collect();
                let new = self.words();
                Command::SetText {
                    object: match texts.is_empty() || self.one_in(5) {
                        true => self.object(document),
                        false => self.pick(&texts),
                    },
                    words: self.one_in(2).then_some(new.words),
                    size: self.one_in(2).then_some(new.size),
                    depth: self.one_in(2).then_some(new.depth),
                    align: self.one_in(2).then_some(new.align),
                }
            }
            Command::ImagesToPlanes { .. } => Command::ImagesToPlanes {
                objects: self.cards(document),
            },
            Command::SetImageLook { .. } => {
                let look = self.look();
                Command::SetImageLook {
                    objects: self.cards(document),
                    opacity: self.one_in(2).then_some(look.opacity),
                    depth: self.one_in(2).then_some(look.depth),
                    mirrored: self.one_in(2).then_some(look.mirrored),
                    locked: self.one_in(2).then_some(look.locked),
                }
            }
            Command::DuplicateObjects { .. } => Command::DuplicateObjects {
                objects: self.objects(document),
                offset: self.lengths(),
                linked: self.one_in(2),
            },
            Command::PlaceObjects { .. } => Command::PlaceObjects {
                objects: self.objects(document),
                at: self.lengths(),
                on: self.footing(),
                side: self.one_in(2).then(|| {
                    self.pick(&[
                        Side::Bottom,
                        Side::Top,
                        Side::Front,
                        Side::Back,
                        Side::Left,
                        Side::Right,
                    ])
                }),
                depth: match self.one_in(2) {
                    true => 0.0,
                    false => self.length() * 0.1,
                },
            },
            Command::AlignObjects { .. } => Command::AlignObjects {
                objects: self.objects(document),
                axis: self.axis(),
                to: self.pick(&[AlignTo::Min, AlignTo::Center, AlignTo::Max]),
                anchor: self.one_in(3).then(|| self.object(document)),
            },
            Command::DistributeObjects { .. } => Command::DistributeObjects {
                objects: self.objects(document),
                axis: self.axis(),
            },
            Command::CreateGroup { text, .. } => Command::CreateGroup {
                objects: self.objects(document),
                text: text.clone(),
            },
            Command::DissolveGroups { .. } => Command::DissolveGroups {
                objects: self.objects(document),
            },
            Command::RenameGroup { text, .. } => {
                let groups: Vec<_> = document.groups().map(|(id, _)| id).collect();
                match groups.is_empty() {
                    true => example.clone(),
                    false => Command::RenameGroup {
                        group: self.pick(&groups),
                        text: self.text(text),
                    },
                }
            }
            Command::AttachObjects { .. } => Command::AttachObjects {
                objects: self.objects(document),
                to: self.object(document),
            },
            Command::DetachObjects { .. } => Command::DetachObjects {
                objects: self.objects(document),
            },
            Command::MoveObjects { .. } => Command::MoveObjects {
                objects: self.objects(document),
                offset: self.lengths(),
            },
            Command::RotateObjects { .. } => {
                let (around, axes, axes_of) = self.frame(document);
                Command::RotateObjects {
                    objects: self.objects(document),
                    axis: self.numbers(),
                    angle: self.number() * 4.0,
                    pivot: self.lengths(),
                    around,
                    axes,
                    axes_of,
                }
            }
            Command::ResizeObjects { .. } => {
                let (around, axes, axes_of) = self.frame(document);
                Command::ResizeObjects {
                    objects: self.objects(document),
                    factor: self.factors(),
                    pivot: self.lengths(),
                    around,
                    axes,
                    axes_of,
                }
            }
            Command::ResizeWhole { .. } => Command::ResizeWhole {
                objects: self.objects(document),
                factor: self.positive() * 2.0,
                pivot: self.lengths(),
            },
            Command::TextureObjects { data, .. } => Command::TextureObjects {
                objects: self.objects(document),
                data: data.clone(),
                map: self.map_kind(),
            },
            Command::PaintPoints { .. } => {
                let count = 1 + self.below(6);
                let mut spot = |middle: f64| f64::from(self.number()) * 60.0 + middle;
                let path = (0..count).map(|_| [spot(100.0), spot(50.0)]).collect();
                Command::PaintPoints {
                    object: self.object(document),
                    view: self.view(document),
                    path,
                    radius: f64::from(self.positive()) * 40.0,
                    strength: self.positive(),
                    color: (!self.one_in(4)).then(|| self.material_look(document).color),
                }
            }
            Command::PaintObjectsSaved { clip, name, .. } => Command::PaintObjectsSaved {
                objects: self.objects(document),
                clip: self.saved_material(document, clip),
                name: self.text(name),
            },
            Command::UnwrapObjects { .. } => Command::UnwrapObjects {
                objects: self.objects(document),
                layout: self.pick(&[Layout::Pieces, Layout::Square]),
            },
            Command::PackPlaces { .. } => Command::PackPlaces {
                objects: self.objects(document),
            },
            Command::RefineObjects { .. } => Command::RefineObjects {
                objects: self.objects(document),
                // Much finer would only be slow.
                spacing: self.positive().max(0.1) * self.size,
            },
            Command::RepairObjects { .. } => Command::RepairObjects {
                objects: self.objects(document),
                repair: self.pick(&[Repair::CloseHoles, Repair::FixFacing, Repair::JoinPieces]),
            },
            Command::SetPosition { .. } => Command::SetPosition {
                object: self.object(document),
                position: self.lengths(),
            },
            Command::SetRotation { .. } => Command::SetRotation {
                object: self.object(document),
                degrees: self.numbers().map(|it| it * 400.0),
            },
            Command::SetTransform { .. } => Command::SetTransform {
                object: self.object(document),
                transform: self.transform(),
            },
            Command::SetSize { .. } => Command::SetSize {
                object: self.object(document),
                size: self.factors().map(|it| it * self.size),
            },
            Command::DropToGround { .. } => Command::DropToGround {
                objects: self.objects(document),
            },
            Command::RenameObject { text, .. } => Command::RenameObject {
                object: self.object(document),
                text: self.text(text),
            },
            Command::JoinObjects { .. } => {
                let objects = self.objects(document);
                Command::JoinObjects {
                    into: match objects.is_empty() || self.one_in(20) {
                        true => self.object(document),
                        false => self.pick(&objects),
                    },
                    objects,
                }
            }
            Command::CombineObjects { .. } => {
                let objects = self.objects(document);
                Command::CombineObjects {
                    into: match objects.is_empty() || self.one_in(20) {
                        true => self.object(document),
                        false => self.pick(&objects),
                    },
                    objects,
                    how: self.combining(),
                }
            }
            Command::SetOrigin { .. } => Command::SetOrigin {
                objects: self.objects(document),
                at: self.pick(&[OriginAt::Base, OriginAt::Center]),
            },
            Command::ApplyTransform { .. } => Command::ApplyTransform {
                objects: self.objects(document),
                position: self.one_in(2),
                rotation: self.one_in(2),
                scale: self.one_in(2),
            },
            Command::MakeUnique { .. } => Command::MakeUnique {
                objects: self.objects(document),
            },
            Command::SmoothByAngle { .. } => Command::SmoothByAngle {
                objects: self.objects(document),
                angle: self.positive() * 3.2,
            },
            Command::SetObjectsSmooth { .. } => Command::SetObjectsSmooth {
                objects: self.objects(document),
                smooth: self.one_in(2),
            },
            Command::AddModifier { .. } => Command::AddModifier {
                objects: self.objects(document),
                modifier: self.modifier(document),
            },
            Command::SetModifier { .. } => {
                let (objects, index) = self.step(document);
                let object = objects.first().and_then(|&id| document.object(id).ok());
                let old = object.and_then(|it| it.modifiers.get(index as usize));
                let kind = std::mem::discriminant::<Modifier>;
                let mut modifier = self.modifier(document);
                // It must be the same kind.
                for _ in 0..60 {
                    if old.is_none_or(|old| kind(&old.modifier) == kind(&modifier)) {
                        break;
                    }
                    modifier = self.modifier(document);
                }
                Command::SetModifier {
                    objects,
                    index,
                    modifier,
                }
            }
            Command::SetModifierEnabled { .. } => {
                let (objects, index) = self.step(document);
                let enabled = self.one_in(2);
                Command::SetModifierEnabled {
                    objects,
                    index,
                    enabled,
                }
            }
            Command::MoveModifier { .. } => {
                let (objects, index) = self.step(document);
                let to = self.count(2);
                Command::MoveModifier { objects, index, to }
            }
            Command::RemoveModifier { .. } => {
                let (objects, index) = self.step(document);
                Command::RemoveModifier { objects, index }
            }
            Command::MakeModifierPermanent { .. } => {
                let (objects, index) = self.step(document);
                Command::MakeModifierPermanent { objects, index }
            }
            Command::StartEditing { .. } => Command::StartEditing {
                object: match self.one_in(2) {
                    true => one().unwrap_or(self.object(document)),
                    false => self.object(document),
                },
                kind: self.kind(),
            },
            Command::SelectElements { .. } => Command::SelectElements {
                elements: self.elements(document),
                how: self.pick(&[
                    SelectHow::Replace,
                    SelectHow::Replace,
                    SelectHow::Add,
                    SelectHow::Remove,
                    SelectHow::Toggle,
                ]),
            },
            Command::SelectBy { .. } => Command::SelectBy {
                by: self.pick(&[
                    SelectBy::All,
                    SelectBy::Nothing,
                    SelectBy::Invert,
                    SelectBy::Linked,
                    SelectBy::More,
                    SelectBy::Less,
                    SelectBy::Loop,
                    SelectBy::Ring,
                ]),
            },
            Command::SelectKind { .. } => Command::SelectKind { kind: self.kind() },
            Command::SelectTrait { .. } => Command::SelectTrait {
                which: self.pick(&[
                    ElementTrait::OpenEdges,
                    ElementTrait::CrowdedEdges,
                    ElementTrait::Loose,
                    ElementTrait::InteriorFaces,
                    ElementTrait::Triangles,
                    ElementTrait::ManySided,
                    ElementTrait::SharpEdges,
                ]),
                angle: self.positive() * 3.2,
            },
            Command::SelectSimilar { .. } => Command::SelectSimilar {
                by: self.pick(&[SimilarBy::Size, SimilarBy::Direction, SimilarBy::Count]),
                difference: self.positive(),
                angle: self.positive() * 3.2,
            },
            Command::SelectEvery { .. } => Command::SelectEvery {
                step: self.count(5),
                first: self.count(5),
            },
            Command::SetMirror { .. } => Command::SetMirror {
                on: !self.one_in(4),
            },
            Command::MoveElements { .. } => Command::MoveElements {
                offset: self.lengths(),
                soft: self.soft(),
            },
            Command::RotateElements { .. } => Command::RotateElements {
                axis: self.numbers(),
                angle: self.number() * 4.0,
                pivot: self.pivot(document),
                soft: self.soft(),
            },
            Command::ResizeElements { .. } => Command::ResizeElements {
                factor: self.factors(),
                pivot: self.pivot(document),
                soft: self.soft(),
            },
            Command::ShearElements { .. } => Command::ShearElements {
                along: self.axis(),
                up: self.axis(),
                angle: self.number() * 1.6,
                pivot: self.pivot(document),
                soft: self.soft(),
            },
            Command::InflateElements { .. } => Command::InflateElements {
                distance: self.length() * 0.5,
                soft: self.soft(),
            },
            Command::RelaxElements { .. } => Command::RelaxElements {
                strength: self.positive(),
                repeats: self.count(5),
                rim: self.one_in(2),
                soft: self.soft(),
            },
            Command::ElementsToSphere { .. } => Command::ElementsToSphere {
                share: self.positive(),
                soft: self.soft(),
            },
            Command::ScatterElements { .. } => Command::ScatterElements {
                distance: self.positive() * self.size * 0.2,
                seed: self.next() as u32,
                soft: self.soft(),
            },
            Command::Triangulate { .. } => Command::Triangulate {
                way: self.pick(&[TriangleWay::Corners, TriangleWay::Center]),
                height: self.length() * 0.5,
            },
            Command::JoinTriangles { .. } => Command::JoinTriangles {
                bend: self.positive() * 3.2,
                slant: self.positive() * 1.6,
            },
            Command::ExtrudeElements { .. } => Command::ExtrudeElements {
                distance: self.length(),
                way: self.pick(&[
                    ExtrudeWay::Together,
                    ExtrudeWay::EvenThickness,
                    ExtrudeWay::Each,
                ]),
                direction: self.one_in(3).then(|| self.numbers()),
            },
            Command::RipElements { .. } => Command::RipElements {
                offset: self.lengths(),
            },
            Command::SpinElements { .. } => {
                let straight = self.pick(&[[1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0]]);
                let full = std::f32::consts::TAU;
                Command::SpinElements {
                    angle: match self.below(4) {
                        0 => self.pick(&[full, -full]),
                        _ => self.number() * 2.0 * full,
                    },
                    steps: self.count(8),
                    axis: match self.one_in(3) {
                        true => self.numbers(),
                        false => straight,
                    },
                    pivot: (!self.one_in(4)).then(|| self.pivot(document)),
                    rise: match self.one_in(2) {
                        true => self.length(),
                        false => 0.0,
                    },
                }
            }
            Command::InsetFaces { .. } => Command::InsetFaces {
                thickness: self.positive() * self.size * 0.5,
                depth: self.length() * 0.5,
                each: self.one_in(2),
            },
            Command::MergePoints { .. } => Command::MergePoints {
                at: self.pick(&[MergeAt::Center, MergeAt::EachPiece]),
            },
            Command::WeldPoints { .. } => Command::WeldPoints {
                to: self.below(edited(document).map_or(0, MeshData::point_count) + 1) as u32,
            },
            Command::FillGap { .. } => Command::FillGap {
                grid: self.one_in(2),
            },
            Command::BridgeEdges { .. } => Command::BridgeEdges {
                cuts: self.count(3),
                twist: self.below(7) as i32 - 3,
            },
            Command::MergeNearPoints { .. } => Command::MergeNearPoints {
                distance: self.positive() * self.size * 0.3,
            },
            Command::CloseHoles { .. } => Command::CloseHoles {
                most_edges: self.count(8),
            },
            Command::DissolveFlat { .. } => Command::DissolveFlat {
                angle: self.positive() * 1.6,
            },
            Command::SubdivideElements { .. } => Command::SubdivideElements {
                cuts: 1 + self.below(2) as u32,
            },
            Command::UnsubdivideFaces { .. } => Command::UnsubdivideFaces {
                cuts: self.count(3),
            },
            Command::CutLoop { .. } => Command::CutLoop {
                edge: match (self.one_in(2), self.elements(document)) {
                    (true, Elements::Edges(edges)) => edges.first().copied(),
                    _ => None,
                },
                cuts: self.below(4) as u32,
                slide: self.number(),
            },
            Command::Bisect { .. } => Command::Bisect {
                place: self.pivot(document),
                direction: self.numbers(),
                keep: self.pick(&[
                    BisectKeep::Both,
                    BisectKeep::Both,
                    BisectKeep::Front,
                    BisectKeep::Back,
                ]),
                close: self.one_in(2),
            },
            Command::Symmetrize { .. } => Command::Symmetrize {
                axis: self.axis(),
                keep: self.pick(&[AxisSide::Positive, AxisSide::Negative]),
            },
            Command::Knife { .. } => {
                let path = match self.one_in(4) {
                    true => self.knife_window(document),
                    false => self.knife_path(document),
                };
                self.knife(document, path)
            }
            Command::SlideEdges { .. } => Command::SlideEdges {
                amount: self.number(),
            },
            Command::SlidePoints { .. } => Command::SlidePoints {
                direction: self.numbers(),
                amount: self.positive(),
            },
            Command::BevelEdges { .. } => Command::BevelEdges {
                width: self.positive() * self.size * 0.3,
                segments: match self.one_in(40) {
                    true => self.pick(&[0, 32, 33, u32::MAX]),
                    false => 1 + self.below(4) as u32,
                },
            },
            Command::SetFacesSmooth { .. } => Command::SetFacesSmooth {
                smooth: self.one_in(2),
            },
            Command::MarkSharp { .. } => Command::MarkSharp {
                sharp: self.one_in(2),
            },
            Command::SetSeam { .. } => Command::SetSeam {
                is_seam: !self.one_in(3),
            },
            Command::TransformPlaces { .. } => Command::TransformPlaces {
                offset: [self.number(), self.number()],
                angle: self.number() * 4.0,
                factor: [self.positive().max(0.01), self.positive().max(0.01)],
            },
            Command::AddMaterial { text, .. } => Command::AddMaterial {
                text: self.text(text),
                look: self.material_look(document),
            },
            Command::SetMaterial { .. } => Command::SetMaterial {
                material: self.material(document),
                look: self.material_look(document),
            },
            Command::RenameMaterial { text, .. } => Command::RenameMaterial {
                material: self.material(document),
                text: self.text(text),
            },
            Command::RemoveMaterial { .. } => Command::RemoveMaterial {
                material: self.material(document),
            },
            Command::PaintObjects { .. } => Command::PaintObjects {
                objects: self.objects(document),
                paint: self.paint(document),
            },
            Command::PaintFaces { .. } => Command::PaintFaces {
                paint: self.paint(document),
                faces: self.one_in(4).then(|| vec![self.below(8) as u32]),
            },
            Command::TextureFaces { data, .. } => Command::TextureFaces {
                data: data.clone(),
                map: self.map_kind(),
                faces: self.one_in(4).then(|| vec![self.below(8) as u32]),
            },
            Command::PaintFacesSaved { clip, name, .. } => Command::PaintFacesSaved {
                clip: self.saved_material(document, clip),
                name: self.text(name),
                faces: self.one_in(4).then(|| vec![self.below(8) as u32]),
            },
            Command::SetHole { .. } => Command::SetHole {
                objects: self.objects(document),
                hole: !self.one_in(4),
            },
            Command::SetVisible { .. } => Command::SetVisible {
                objects: self.objects(document),
                visible: !self.one_in(3),
            },
            Command::SetSelection { .. } => Command::SetSelection {
                objects: self.objects(document),
            },
            Command::DeleteObjects { .. } => Command::DeleteObjects {
                objects: self.objects(document),
            },
            // Without values, or not known here yet.
            other => other.clone(),
        }
    }

    fn combining(&mut self) -> Combining {
        self.pick(&[Combining::Join, Combining::Cut, Combining::Overlap])
    }

    /// Most often one object that has effects, and the number of one of them: by chance alone
    /// hardly any command would meet one.
    fn step(&mut self, document: &Document) -> (Vec<ObjectId>, u32) {
        let steps = document.objects().map(|(id, it)| (id, it.modifiers.len()));
        let steps: Vec<_> = steps.filter(|(_, count)| *count > 0).collect();
        if steps.is_empty() || self.one_in(4) {
            return (self.objects(document), self.count(2));
        }
        let (id, count) = self.pick(&steps);
        (vec![id], self.below(count) as u32)
    }

    fn modifier(&mut self, document: &Document) -> Modifier {
        let sides = [
            [Beside::Right, Beside::Left, Beside::Back, Beside::Front],
            [Beside::Top, Beside::Bottom, Beside::Nothing, Beside::Right],
        ];
        let count = match self.one_in(30) {
            true => self.pick(&[0, 1, 1000, 10_001, u32::MAX]),
            false => 2 + self.below(4) as u32,
        };
        let join = !self.one_in(3);
        match self.below(13) {
            0 => {
                let gap = self.numbers().map(|it| it * self.size);
                return Modifier::Repeat {
                    count,
                    beside: self.pick(&sides.concat()),
                    gap: if self.one_in(2) { [0.0; 3] } else { gap },
                    join,
                };
            }
            1 => {
                let center = self.numbers().map(|it| it * self.size);
                return Modifier::RepeatAround {
                    count,
                    axis: self.axis(),
                    angle: match self.one_in(2) {
                        true => std::f32::consts::TAU,
                        false => self.numbers()[0] * std::f32::consts::PI,
                    },
                    center: if self.one_in(2) { [0.0; 3] } else { center },
                    rise: if self.one_in(2) { 0.0 } else { self.length() },
                    join,
                };
            }
            2 => {
                let level = match self.one_in(20) {
                    true => self.pick(&[0, 4, 5, u32::MAX]),
                    false => 1 + self.below(2) as u32,
                };
                return Modifier::SmoothSurface { level };
            }
            3 => {
                return Modifier::Thicken {
                    thickness: match self.one_in(20) {
                        true => self.pick(&[0.0, -1.0, 1e-6, 1e6, f32::NAN]),
                        false => self.length().abs(),
                    },
                    side: self.pick(&[WallSide::Inside, WallSide::Outside, WallSide::Both]),
                };
            }
            4 => {
                return Modifier::RoundEdges {
                    width: match self.one_in(20) {
                        true => self.pick(&[0.0, -1.0, 1e-6, 1e6, f32::NAN]),
                        false => self.length().abs() / 4.0,
                    },
                    segments: match self.one_in(20) {
                        true => self.pick(&[0, 32, 33, u32::MAX]),
                        false => 1 + self.below(4) as u32,
                    },
                    angle: self.pick(&[0.0, 0.5, 1.0, 3.2, std::f32::consts::PI]),
                };
            }
            5 => {
                return Modifier::Bend {
                    end: self.end(),
                    angle: self.numbers()[0] * std::f32::consts::TAU,
                    direction: self.numbers()[0] * std::f32::consts::PI,
                    steps: self.steps(),
                };
            }
            6 => {
                return Modifier::Twist {
                    end: self.end(),
                    angle: self.numbers()[0] * 10.0,
                    steps: self.steps(),
                };
            }
            7 => {
                return Modifier::Taper {
                    end: self.end(),
                    size: self.pick(&[0.0, 0.0, 0.3, 1.0, 2.0, 11.0, -1.0, f32::NAN]),
                };
            }
            8 => {
                let share = self.pick(&[0.0, 0.1, 0.5, 0.9, 1.0, 1.1, f32::NAN]);
                return Modifier::Simplify { share };
            }
            9 => return Modifier::Triangulate,
            10 => {
                return Modifier::MergeNear {
                    distance: match self.one_in(20) {
                        true => self.pick(&[0.0, -1.0, 1e-6, 1e6, f32::NAN]),
                        false => self.length().abs() / 4.0,
                    },
                };
            }
            11 => {
                return Modifier::Combine {
                    with: (!self.one_in(8)).then(|| self.object(document)),
                    how: self.combining(),
                };
            }
            _ => {}
        }
        Modifier::Mirror {
            axis: self.axis(),
            keep: self.pick(&[AxisSide::Positive, AxisSide::Negative]),
            offset: match self.one_in(3) {
                true => 0.0,
                false => self.length(),
            },
        }
    }

    fn end(&mut self) -> End {
        let ends = [End::Top, End::Bottom, End::Right, End::Left];
        match self.one_in(3) {
            true => self.pick(&[End::Back, End::Front]),
            false => self.pick(&ends),
        }
    }

    fn steps(&mut self) -> u32 {
        match self.one_in(20) {
            true => self.pick(&[0, 40, 257, u32::MAX]),
            false => 1 + self.below(6) as u32,
        }
    }

    /// Of a window that is turned to what is being edited, or to an object, from any side.
    fn view(&mut self, document: &Document) -> ScreenView {
        let middle = DVec3::from(self.pivot(document).map(f64::from));
        let way = DVec3::from(self.numbers().map(f64::from));
        let way = way.try_normalize().unwrap_or(DVec3::NEG_Z);
        let (right, up) = way.any_orthonormal_pair();
        let size = f64::from(self.size);
        let far = middle - way * size * 3.0;
        let eye = self.one_in(2).then_some(far);
        let corners = [[-1.0, 1.0], [1.0, 1.0], [1.0, -1.0], [-1.0, -1.0]].map(|[x, y]| {
            let aside = (right * 2.0 * x + up * y) * size;
            let (origin, direction) = match eye {
                Some(eye) => (eye, way * size * 3.0 + aside),
                None => (far + aside, way),
            };
            Ray {
                origin: origin.into(),
                direction: direction.into(),
            }
        });
        let sight = Sight {
            eye: eye.map(Into::into),
            direction: way.into(),
            through: self.one_in(2),
        };
        ScreenView {
            corners,
            size: [200.0, 100.0],
            sight,
        }
    }

    fn area(&mut self) -> ScreenArea {
        let mut spots = |count: usize| -> Vec<[f64; 2]> {
            let mut spot = |middle: f64| f64::from(self.number()) * 60.0 + middle;
            (0..count).map(|_| [spot(100.0), spot(50.0)]).collect()
        };
        let (outline, path) = (spots(5), spots(3));
        match self.one_in(2) {
            true => ScreenArea::Outline { points: outline },
            false => ScreenArea::Brush {
                path,
                radius: f64::from(self.positive()) * 40.0,
            },
        }
    }

    fn look(&mut self) -> ImageLook {
        ImageLook {
            opacity: self.positive(),
            depth: self.pick(&[ImageDepth::Scene, ImageDepth::Behind, ImageDepth::Front]),
            mirrored: self.one_in(2),
            locked: self.one_in(3),
        }
    }

    /// Few different ones, so that some are the same.
    fn material_look(&mut self, document: &Document) -> MaterialLook {
        let glow = match self.one_in(3) {
            true => self.positive() * 3.0,
            false => 0.0,
        };
        MaterialLook {
            color: Color(self.pick(&[[0xd0, 0x34, 0x2c], [0, 0x80, 0xff], [0xcc; 3]])),
            glow,
            glow_color: self.one_in(4).then_some(Color([255; 3])),
            metallic: self.pick(&[0.0, 0.0, 1.0]),
            roughness: self.pick(&[0.5, 0.5, 0.2, 1.5]),
            transparency: self.pick(&[0.0, 0.0, 0.0, 0.7]),
            texture: self.one_in(3).then(|| self.texture(document)).flatten(),
        }
    }

    /// With a picture that is there, but for a few times.
    fn texture(&mut self, document: &Document) -> Option<Texture> {
        let ids: Vec<_> = document.images().map(|(id, _)| id).collect();
        let image = match self.one_in(20) {
            true => ImageId(self.below(100) as u64),
            false if ids.is_empty() => return None,
            false => self.pick(&ids),
        };
        Some(Texture {
            image,
            size: [self.positive() * self.size, self.positive() * self.size],
            turn: self.number(),
            shift: [self.number(), self.number()],
            maps: Maps {
                roughness: self.one_in(4).then_some(image),
                bumps: self.one_in(4).then_some(image),
                ..Maps::default()
            },
        })
    }

    /// Mostly none: then the picture is for the colours.
    fn map_kind(&mut self) -> Option<MapKind> {
        let kinds = [
            MapKind::Roughness,
            MapKind::Metallic,
            MapKind::Bumps,
            MapKind::Glow,
        ];
        self.one_in(3).then(|| self.pick(&kinds))
    }

    fn material(&mut self, document: &Document) -> MaterialId {
        let ids: Vec<_> = document.materials().map(|(id, _)| id).collect();
        match ids.is_empty() || self.one_in(20) {
            true => MaterialId(self.below(100) as u64),
            false => self.pick(&ids),
        }
    }

    /// As if one of this document had been kept, or else this one.
    fn saved_material(&mut self, document: &Document, other: &Clip) -> Clip {
        let alone = document.material_alone(self.material(document));
        alone.map_or_else(|_| other.clone(), Clip::from)
    }

    fn paint(&mut self, document: &Document) -> Paint {
        match self.below(8) {
            0 => Paint::Plain,
            1 | 2 => Paint::Material(self.material(document)),
            3 | 4 => Paint::Change(self.look_change(document)),
            5 if self.one_in(4) => Paint::Pattern(self.pick(&Pattern::ALL)),
            _ => Paint::Look(self.material_look(document)),
        }
    }

    fn look_change(&mut self, document: &Document) -> LookChange {
        let look = self.material_look(document);
        let adjustment = TextureAdjustment {
            width: self.one_in(2).then(|| self.positive() * self.size),
            turn: self.one_in(2).then(|| self.number()),
            shift: self.one_in(4).then(|| [self.number(), self.number()]),
        };
        LookChange {
            color: self.one_in(3).then_some(look.color),
            metallic: self.one_in(3).then_some(look.metallic),
            roughness: self.one_in(3).then_some(look.roughness),
            glow: self.one_in(3).then_some(look.glow),
            glow_color: look.glow_color,
            transparency: self.one_in(3).then_some(look.transparency),
            texture: match look.texture {
                Some(texture) => Some(TextureChange::Put(texture)),
                None if self.one_in(8) => Some(TextureChange::Remove),
                None if self.one_in(8) => self.map_kind().map(TextureChange::RemoveMap),
                None => self.one_in(2).then_some(TextureChange::Adjust(adjustment)),
            },
        }
    }

    fn words(&mut self) -> Text {
        let words = ["Ağ", "i:\n%8", "Öß Ω", "8", "", "🙂"];
        Text {
            words: self.pick(&words).to_owned(),
            size: self.positive() * self.size,
            depth: self.positive() * self.size,
            align: self.pick(&[TextAlign::Left, TextAlign::Center, TextAlign::Right]),
        }
    }

    fn outline(&mut self) -> Outline {
        let count = 2 + self.below(8);
        Outline {
            corners: (0..count).map(|_| [self.length(), self.length()]).collect(),
            body: match self.one_in(2) {
                true => OutlineBody::Thick {
                    height: self.positive() * self.size,
                },
                false => OutlineBody::Turned {
                    segments: self.count(12),
                    wall: self.one_in(2).then(|| self.positive() * self.size / 4.0),
                },
            },
        }
    }

    fn text(&mut self, text: &str) -> String {
        let long = "ş".repeat(101);
        self.pick(&[text, "", "  ", "Masa\u{0}\n", &long])
            .to_owned()
    }

    fn frame(&mut self, document: &Document) -> (Around, Option<Axes>, Option<ObjectId>) {
        (
            self.pick(&[Around::Pivot, Around::Middle, Around::Origins]),
            self.pick(&[None, Some(Axes::World), Some(Axes::Own)]),
            self.one_in(3).then(|| self.object(document)),
        )
    }
}

/// The geometry of the object that is being edited.
fn edited(document: &Document) -> Option<&MeshData> {
    let object = document.object(document.edit()?.object).ok()?;
    document.mesh(object.mesh).ok().map(|mesh| &**mesh)
}

/// The middle of the first face that a path touches, and the direction that it faces.
fn in_front_of(document: &Document, path: &[KnifePlace]) -> Option<(DVec3, DVec3)> {
    let mesh = edited(document)?;
    let transform = document.object(document.edit()?.object).ok()?.transform;
    let has = |face: &[u32]| {
        path.iter().any(|place| match place {
            KnifePlace::Point { point } => face.contains(point),
            KnifePlace::Edge { edge, .. } => edge.iter().all(|end| face.contains(end)),
            KnifePlace::Face { .. } => false,
        })
    };
    let given = path.iter().find_map(|place| match place {
        KnifePlace::Face { face, .. } => mesh.face(*face as usize),
        _ => None,
    });
    let face = given
        .or_else(|| mesh.faces().find(|face| has(face)))?
        .iter();
    let place = |&point: &u32| {
        transform
            .apply(mesh.points()[point as usize])
            .map(f64::from)
    };
    let places: Vec<_> = face.map(|point| DVec3::from(place(point))).collect();
    let next = places.iter().cycle().skip(1);
    let sides = places.iter().zip(next);
    let normal: DVec3 = sides
        .map(|(&a, &b)| (a - places[0]).cross(b - places[0]))
        .sum();
    let middle = places.iter().sum::<DVec3>() / places.len() as f64;
    Some((middle, normal.try_normalize()?))
}

/// How large what is being edited is, or else everything.
fn size_of(document: &Document) -> f32 {
    let ids: Vec<_> = match document.edit() {
        Some(edit) => vec![edit.object],
        None => document.object_ids().take(3).collect(),
    };
    let bounds = document.exact_bounds_of(ids).ok().flatten();
    let size = bounds.map_or(1.0, |bounds| bounds.size().into_iter().fold(0.0, f32::max));
    if size > 0.0 { size } else { 1.0 }
}

fn crooked(position: [f32; 3], scale: [f32; 3]) -> Transform {
    let transform = Transform {
        position,
        scale,
        ..Transform::default()
    };
    transform.with_degrees([30.0, 10.0, -50.0]).unwrap()
}

/// Bodies, sheets, wires and points in one: a square with a hole, a fin on it, a wire and a point.
fn odd_mesh() -> MeshData {
    let points = vec![
        [-1.0, -1.0, 0.0],
        [1.0, -1.0, 0.0],
        [1.0, 1.0, 0.0],
        [-1.0, 1.0, 0.0],
        [-0.5, -0.5, 0.0],
        [0.5, -0.5, 0.0],
        [0.5, 0.5, 0.0],
        [-0.5, 0.5, 0.0],
        [0.5, 0.0, 1.0],
        [2.0, 2.0, 2.0],
        [3.0, 2.0, 2.0],
        [0.0, 0.0, 3.0],
    ];
    let faces: [&[u32]; 5] = [
        &[0, 1, 5, 4],
        &[1, 2, 6, 5],
        // Bends inwards.
        &[2, 3, 0, 4, 7, 6],
        &[5, 6, 8],
        &[6, 5, 8],
    ];
    let mut starts = vec![0];
    let mut corners = vec![];
    for face in faces {
        corners.extend_from_slice(face);
        starts.push(corners.len() as u32);
    }
    let mesh = MeshData::new(points, starts, corners).unwrap();
    let mesh = mesh.with_loose_edges(vec![[2, 9], [9, 10]]).unwrap();
    // One that goes around a bend, and those of a fold.
    let looks = [([1, 5], Look::Soft), ([5, 6], Look::Sharp)];
    mesh.with_edge_looks(looks.to_vec()).unwrap()
}

/// Two cubes with an edge in common, where four faces meet.
fn two_cubes() -> MeshData {
    let cube = cube(1.0).unwrap();
    let mut points = cube.points().to_vec();
    points.extend(
        cube.points()[2..]
            .iter()
            .map(|&[x, y, z]| [x, -1.0 - y, -z]),
    );
    let other = |&point: &u32| if point < 2 { point } else { point + 6 };
    let corners = cube.corners().iter();
    let corners = corners.copied().chain(cube.corners().iter().map(other));
    let starts = (0..=12).map(|face| face * 4).collect();
    MeshData::new(points, starts, corners.collect()).unwrap()
}

/// Every face shows a part of a picture, each one another.
fn with_picture(mesh: MeshData) -> MeshData {
    let corners = 0..mesh.corner_count() as u32;
    let uvs = corners.map(|corner| {
        let turn = f64::from(corner) * 2.4;
        [turn.cos(), turn.sin()].map(|it| (it * f64::from(corner % 7)) as f32)
    });
    let uvs = uvs.collect();
    mesh.with_uvs(uvs).unwrap()
}

const SCENES: usize = 8;

fn start(scene: usize) -> Document {
    let mut document = match scene {
        // Groups and followers.
        0 | 1 => examples::scene().unwrap().0,
        _ => Document::default(),
    };
    let mut add = |mesh: MeshData, transform| {
        // Every other scene has pictures on its objects.
        let mesh = match scene % 2 {
            1 => with_picture(mesh),
            _ => mesh,
        };
        document.add_mesh_object("object.unnamed", mesh, transform);
    };
    let round = Shape::Cylinder {
        radius: 0.5,
        height: 1.0,
        segments: 8,
    };
    match scene {
        0 => {}
        1 => add(odd_mesh(), crooked([1.0, 2.0, 0.5], [1.0; 3])),
        2 => {
            add(odd_mesh(), Transform::default());
            add(
                round.mesh().unwrap(),
                crooked([3.0, 0.0, 0.0], [2.0, 0.5, 1.5]),
            );
            add(plane_grid(2.0, 3).unwrap(), Transform::at([-3.0, 0.0, 0.0]));
        }
        // Millimetres, near and far away.
        3 => {
            add(cube(0.002).unwrap(), Transform::at([0.5, 0.0, 0.0]));
            add(odd_mesh(), crooked([100.0, -50.0, 0.0], [0.001; 3]));
        }
        // Kilometres.
        4 => {
            add(cube(2000.0).unwrap(), Transform::default());
            add(
                odd_mesh(),
                crooked([9000.0, 0.0, 0.0], [3000.0, 1000.0, 500.0]),
            );
        }
        // Surfaces of many small faces, and one that branches.
        5 => {
            let torus = Shape::Torus {
                radius: 1.0,
                tube_radius: 0.4,
                segments: 8,
                tube_segments: 6,
            };
            let ball = Shape::Icosphere {
                radius: 0.5,
                subdivisions: 2,
            };
            add(torus.mesh().unwrap(), Transform::default());
            add(ball.mesh().unwrap(), crooked([4.0, 0.0, 0.0], [1.0; 3]));
            add(two_cubes(), crooked([-4.0, 0.0, 0.0], [1.0, 2.0, 0.5]));
        }
        // Far from the origin of the object itself.
        6 => {
            let mesh = round.mesh().unwrap();
            let far = |point: &[f32; 3]| [point[0] + 1000.0, point[1], point[2] - 500.0];
            let points = mesh.points().iter().map(far).collect();
            add(
                mesh.with_points(points).unwrap(),
                crooked([0.0; 3], [1.0; 3]),
            );
        }
        // They shape each other.
        _ => {
            add(cube(1.0).unwrap(), Transform::default());
            add(cube(1.0).unwrap(), Transform::at([0.7, 0.3, 0.3]));
            add(round.mesh().unwrap(), crooked([0.2, 0.0, 0.5], [0.5; 3]));
        }
    }
    let mut session = Session::new(document);
    if scene == 7 {
        let ids: Vec<_> = session.document().object_ids().collect();
        let modifier = Modifier::Combine {
            with: Some(ids[1]),
            how: Combining::Join,
        };
        for command in [
            Command::AddModifier {
                objects: vec![ids[0]],
                modifier,
            },
            Command::SetHole {
                objects: vec![ids[2]],
                hole: true,
            },
            Command::CreateGroup {
                objects: vec![ids[0], ids[2]],
                text: String::new(),
            },
        ] {
            session.execute(command).unwrap();
        }
    }
    let first = session.document().object_ids().last().unwrap();
    if scene % 2 == 1 {
        session.execute(examples::image_command()).unwrap();
    }
    let copy = Command::DuplicateObjects {
        objects: vec![first],
        offset: [0.0, 5.0, 0.0],
        linked: true,
    };
    session.execute(copy).unwrap();
    session.document().clone()
}

#[derive(Debug, Clone)]
enum Action {
    Execute(Command),
    /// Drags and lets go.
    Drag(Vec<Command>),
    /// Drags and gives up.
    Cancel(Command),
    Adjust(Command),
    Repeat,
    Undo,
    Redo,
    Save,
    /// Through the history and back.
    Walk(i32),
    /// Everything that only looks.
    Look(u64),
}

/// What must be true after every step.
fn check(document: &Document) {
    let shown: BTreeSet<_> = document.objects().map(|(_, object)| object.mesh).collect();
    for (id, mesh) in document.meshes() {
        mesh.validate().unwrap();
        assert!(mesh.point_count() > 0, "an empty mesh");
        assert!(shown.contains(&id), "geometry that nobody shows");
        let of_faces: BTreeSet<_> = mesh.faces().flat_map(sides).collect();
        for edge in mesh.loose_edges() {
            assert!(!of_faces.contains(edge), "{edge:?} is not loose");
        }
        let mut others = document.meshes().filter(|(other, _)| *other < id);
        let is_twice = |other: &Arc<MeshData>| other == mesh && !Arc::ptr_eq(other, mesh);
        assert!(!others.any(|(_, it)| is_twice(it)), "twice in memory");
    }
    for (id, object) in document.objects() {
        assert_eq!(object.transform.restored().as_ref(), Ok(&object.transform));
        assert!(document.exact_bounds(id).unwrap().is_some());
        let mesh = document.mesh_of(id).unwrap();
        mesh.validate().unwrap();
        let shown = document.palette_of(id).unwrap();
        assert!(shown.fits(mesh), "a face in a material that is not there");
        assert!(object.palette.fits(document.mesh(object.mesh).unwrap()));
        for id in shown.materials().chain(object.palette.materials()) {
            document.material(id).unwrap();
        }
    }
    let in_use = document.images_in_use();
    for (id, _) in document.images() {
        assert!(in_use.contains(&id), "a picture of nothing");
    }
    let members = document.members();
    for (id, _) in document.groups() {
        assert!(members.contains_key(&id), "an empty group");
    }
    if let Some(edit) = document.edit() {
        assert!(document.object(edit.object).unwrap().visible, "hidden");
        let mesh = edited(document).unwrap();
        let elements = Elements::clone(&edit.elements);
        let checked = elements.clone().checked(&Topology::of(mesh)).unwrap();
        assert_eq!(checked, elements, "the selection is not tidy");
    }
    // Looks at names, relations and pictures as well.
    let file = document.to_file(None).unwrap();
    assert_eq!(&Document::from_file(&file).unwrap(), document);
    document.object_infos().unwrap();
}

struct Run {
    session: Session,
    journal: String,
    file: Option<Vec<u8>>,
    /// How often each command worked.
    worked: BTreeMap<&'static str, usize>,
    /// How often one worked although nothing is different afterwards.
    idle: BTreeMap<&'static str, usize>,
    patient: Patient,
    /// A step took so long that the next ones would as well.
    is_slow: bool,
}

/// Does the same in a session whose effects are calculated elsewhere, by somebody who is slow and
/// unreliable. When their results come must make no difference.
struct Patient {
    session: Session,
    journal: String,
    file: Option<Vec<u8>>,
    calculator: Calculator,
    question: Option<Parcel>,
    chance: Chance,
    window: Window,
}

impl Patient {
    fn new(scene: usize) -> Self {
        let mut session = Session::new(start(scene));
        session.let_effects_wait(0);
        Self {
            session,
            journal: String::new(),
            file: None,
            calculator: Calculator::default(),
            question: None,
            chance: Chance {
                state: scene as u64,
                size: 1.0,
            },
            window: Window::default(),
        }
    }

    fn act(&mut self, action: Action) {
        let session = &mut self.session;
        match action {
            Action::Execute(command) => {
                self.prepare(&command);
                drop(self.session.execute(command));
            }
            Action::Drag(commands) => {
                for command in commands {
                    let _ = self.session.preview(command);
                    self.calculate();
                }
                self.session.commit();
            }
            Action::Cancel(command) => {
                let _ = session.preview(command);
                self.calculate();
                self.session.cancel();
            }
            Action::Adjust(command) => drop(session.adjust_last(command)),
            Action::Repeat => drop(session.repeat_last()),
            Action::Undo => drop(session.undo().unwrap()),
            Action::Redo => drop(session.redo().unwrap()),
            Action::Save => {
                self.file = Some(session.save(None).unwrap());
                session.mark_saved();
            }
            Action::Walk(way) => {
                let (done, undone) = {
                    let steps = session.steps();
                    (steps.done.len() as i32, steps.undone.len() as i32)
                };
                if session.walk(way).unwrap().is_some() {
                    self.calculate();
                    self.session.walk(-way.clamp(-done, undone)).unwrap();
                }
            }
            Action::Look(_) => {}
        }
        self.calculate();
    }

    /// Every other time somebody else calculates what the command needs, before it is carried out.
    fn prepare(&mut self, command: &Command) {
        if self.chance.one_in(2) {
            return;
        }
        // The command itself says what is wrong with it.
        let Ok(Some(question)) = self.session.prepare(command) else {
            return;
        };
        if let Ok(answer) = make_ahead(&question.to_vec()[..], &|_| ()) {
            self.session.take_prepared(&answer.to_vec()[..]).unwrap();
        }
    }

    /// Now and then: asks, answers, or forgets what was asked.
    fn calculate(&mut self) {
        for _ in 0..self.chance.below(4) {
            match self.question.take() {
                Some(_) if self.chance.one_in(6) => {
                    self.session.abandon_errand();
                    self.calculator = Calculator::default();
                }
                Some(question) => self.answer(&question),
                None => self.question = self.session.next_errand().unwrap(),
            }
        }
        self.window.look(self.session.document());
    }

    fn answer(&mut self, question: &Parcel) {
        let answer = self.calculator.answer(&question.to_vec()[..]);
        let answer = answer.unwrap().unwrap();
        let is_overtaken = self.session.is_errand_overtaken();
        let change = self.session.finish_errand(&answer.to_vec()[..]).unwrap();
        assert!(is_overtaken || change.is_some(), "a result that got lost");
    }

    /// Everything but what is shown for the moment.
    fn is_like(&mut self, other: &Session) {
        let (own, others) = (self.session.document(), other.document());
        let [a, b] = [own, others].map(Document::without_results);
        assert_eq!(a, b, "it matters when results come");
        assert_eq!(self.session.steps(), other.steps());
        assert_eq!(self.session.is_modified(), other.is_modified());
        own.object_infos().unwrap();
        self.journal.push_str(&self.session.take_journal());
    }

    fn finish(&mut self, other: &Session) {
        self.journal.push_str(&self.session.take_journal());
        let recovery = Session::default().recover(self.file.as_deref(), &self.journal);
        assert_eq!(recovery.unwrap().lost, 0, "lines of the journal were lost");
        if let Some(question) = self.question.take() {
            self.answer(&question);
        }
        while let Some(question) = self.session.next_errand().unwrap() {
            self.answer(&question);
        }
        // Now also what is shown.
        assert_eq!(self.session.document(), other.document(), "other results");
    }
}

impl Run {
    fn new(scene: usize) -> Self {
        let session = Session::new(start(scene));
        check(session.document());
        Self {
            session,
            journal: String::new(),
            file: None,
            worked: BTreeMap::new(),
            idle: BTreeMap::new(),
            patient: Patient::new(scene),
            is_slow: false,
        }
    }

    fn done(&mut self, name: &'static str) {
        *self.worked.entry(name).or_default() += 1;
        check(self.session.document());
    }

    fn act(&mut self, action: Action) {
        let start = Instant::now();
        self.patient.act(action.clone());
        self.act_alone(action.clone());
        self.patient.is_like(&self.session);
        // No failure, but somebody should have a look: the user would wait for it as well.
        let time = start.elapsed().as_secs();
        if time >= 5 {
            let sizes = self.session.document().object_infos().unwrap();
            let sizes: Vec<_> = sizes.iter().map(|it| it.face_count).collect();
            eprintln!("slow, {time} s with now {sizes:?} faces: {action:?}");
            self.is_slow = true;
        }
    }

    fn act_alone(&mut self, action: Action) {
        let session = &mut self.session;
        let before = session.document().clone();
        let steps = session.steps();
        match action {
            Action::Execute(command) => {
                let name = command.name();
                let mut alone = before.clone();
                let again = command.apply(&mut alone);
                match session.execute(command.clone()) {
                    Ok(_) => {
                        assert_eq!(again, Ok(()));
                        assert_eq!(&alone, session.document(), "another result");
                        let after = session.document().clone();
                        if session.steps().done.len() > steps.done.len() {
                            session.undo().unwrap().unwrap();
                            assert_eq!(session.document(), &before, "undo");
                            session.redo().unwrap().unwrap();
                            assert_eq!(session.document(), &after, "redo");
                        }
                        if after == before {
                            *self.idle.entry(name).or_default() += 1;
                        }
                        self.done(name);
                        promises::check(&command, &before, &after);
                    }
                    Err(error) => {
                        // As text, because NaN in an error is not equal to itself.
                        assert_eq!(format!("{again:?}"), format!("Err({error:?})"));
                        assert!(!error.report().code.is_empty());
                        assert_eq!(session.document(), &before, "changed by an error");
                        assert_eq!(session.steps(), steps);
                    }
                }
            }
            Action::Drag(commands) => {
                let mut last = None;
                for command in commands {
                    let mut wanted = before.clone();
                    let expected = command.apply(&mut wanted);
                    let shown = session.preview(command.clone());
                    let shown = shown.map(drop);
                    assert_eq!(format!("{shown:?}"), format!("{expected:?}"));
                    if expected.is_ok() {
                        assert_eq!(session.document(), &wanted, "dragging adds up");
                        last = Some((command.name(), wanted));
                    }
                }
                session.commit();
                match last {
                    Some((name, wanted)) => {
                        assert_eq!(session.document(), &wanted);
                        self.done(name);
                    }
                    None => assert_eq!(session.document(), &before),
                }
            }
            Action::Cancel(command) => {
                let _ = session.preview(command);
                session.cancel();
                assert_eq!(session.document(), &before);
                assert_eq!(session.steps(), steps);
            }
            Action::Adjust(command) => {
                let (name, stays) = (command.name(), command.stays_adjustable());
                let mut earlier = session.clone();
                earlier.undo().unwrap();
                match session.adjust_last(command) {
                    Ok(_) => {
                        let count = session.steps().done.len();
                        assert!(count.abs_diff(steps.done.len()) <= usize::from(stays));
                        // Without effect it is no step, but one as soon as it has some.
                        match count.cmp(&steps.done.len()) {
                            Ordering::Less => assert_eq!(session.document(), earlier.document()),
                            Ordering::Equal => {}
                            Ordering::Greater => {
                                let after = session.document().clone();
                                session.undo().unwrap().unwrap();
                                assert_eq!(session.document(), &before, "undo");
                                session.redo().unwrap().unwrap();
                                assert_eq!(session.document(), &after, "redo");
                            }
                        }
                        self.done(name);
                    }
                    Err(_) => {
                        assert_eq!(session.document(), &before);
                        assert_eq!(session.steps(), steps);
                    }
                }
            }
            Action::Repeat => {
                if session.repeat_last().is_err() {
                    assert_eq!(session.document(), &before);
                    assert_eq!(session.steps(), steps);
                }
                check(self.session.document());
            }
            Action::Undo => {
                let done = session.undo().unwrap().is_some();
                assert_eq!(done, !steps.done.is_empty());
                check(self.session.document());
            }
            Action::Redo => {
                let done = session.redo().unwrap().is_some();
                assert_eq!(done, !steps.undone.is_empty());
                check(self.session.document());
            }
            Action::Save => {
                let file = session.save(None).unwrap();
                session.mark_saved();
                assert!(!session.is_modified());
                self.file = Some(file);
                self.journal.push_str(&self.session.take_journal());
                self.recovers();
            }
            Action::Walk(way) => {
                let (done, undone) = (steps.done.len() as i32, steps.undone.len() as i32);
                let there = session.walk(way).unwrap().is_some();
                let way = way.clamp(-done, undone);
                assert_eq!(there, way != 0);
                assert_eq!(session.steps().done.len() as i32, done + way);
                if there {
                    session.walk(-way).unwrap();
                }
                assert_eq!(session.document(), &before, "there and back");
                assert_eq!(session.steps(), steps);
            }
            Action::Look(seed) => {
                look(&before, seed);
                // The session remembers what a brush asks again and again.
                let mut chance = Chance {
                    state: seed,
                    size: size_of(&before),
                };
                let (view, kind) = (chance.view(&before), chance.kind());
                for _ in 0..3 {
                    let area = chance.area();
                    let alone = before.elements_in_area(view, &area, kind);
                    assert_eq!(session.elements_in_area(view, &area, kind), alone);
                }
            }
        }
    }

    /// After a crash everything is there again.
    fn recovers(&mut self) {
        self.journal.push_str(&self.session.take_journal());
        let mut other = Session::default();
        let recovery = other.recover(self.file.as_deref(), &self.journal);
        assert_eq!(recovery.unwrap().lost, 0, "lines of the journal were lost");
        assert_eq!(other.document(), self.session.document(), "the journal");
        check(other.document());
    }

    fn finish(mut self, scene: usize) -> Self {
        self.recovers();
        self.patient.finish(&self.session);
        let end = self.session.document().clone();
        let had_undone = !self.session.steps().undone.is_empty();
        while self.session.undo().unwrap().is_some() {}
        assert_eq!(self.session.document(), &start(scene), "not the beginning");
        self.recovers();
        // What was undone and not done again stays undone, so there can be more than before.
        while self.session.redo().unwrap().is_some() {}
        check(self.session.document());
        if !had_undone {
            assert_eq!(self.session.document(), &end, "not the end again");
        }
        self
    }
}

/// Every question that the window asks, with any numbers. The answers are tested elsewhere; here
/// there only has to be one.
fn look(document: &Document, seed: u64) {
    let mut chance = Chance {
        state: seed,
        size: size_of(document),
    };
    let place = chance.pivot(document).map(f64::from);
    let direction = chance.numbers().map(f64::from);
    let far = f64::from(chance.size) * 3.0;
    let origin: [f64; 3] = std::array::from_fn(|axis| place[axis] - direction[axis] * far);
    let ray = Ray { origin, direction };
    let sight = Sight {
        eye: chance.one_in(2).then_some(origin),
        direction,
        through: chance.one_in(2),
    };
    let reach = f64::from(chance.positive()) * far * 0.1;
    let kind = chance.kind();
    let _ = document.ray_query(ray);
    let moved = chance.objects(document);
    let _ = document.surface_query(ray, &moved);
    let _ = document.rest_of(&moved);
    let anchor = chance.one_in(2).then(|| chance.object(document));
    let _ = document.box_to_align(&moved, anchor);
    let _ = document.element_query(ray, kind, reach, sight);
    let _ = document.loop_query(ray, kind, reach, sight);
    let _ = document.cut_query(ray, reach, sight);
    let _ = document.slide_rail(place);
    let _ = document.point_rails(place);
    let _ = document.bevel_room();
    let _ = document.is_inside_out();
    let _ = document.snap_source(place);
    let to = chance.pick(&[SnapTo::Corner, SnapTo::Edge, SnapTo::Face]);
    let rest = [SnapRest::Stretches, SnapRest::Stays, SnapRest::ComesAlong];
    let _ = document.snap_query(ray, to, reach, sight, chance.pick(&rest));
    let hit = document.knife_query(ray, reach, sight);
    let mut path = chance.knife_path(document);
    path.extend(hit.ok().flatten().map(|hit| hit.place));
    let _ = document.knife_line(&path, sight);
    let mut corner = |x: f64, y: f64| Ray {
        origin: [origin[0] + x * far, origin[1] + y * far, origin[2]],
        direction: match chance.one_in(30) {
            true => chance.numbers().map(f64::from),
            false => direction,
        },
    };
    let corners = [
        corner(-1.0, 1.0),
        corner(1.0, 1.0),
        corner(1.0, -1.0),
        corner(-1.0, -1.0),
    ];
    let _ = document.box_query(corners);
    let _ = document.elements_in_box(corners, kind, sight);
    let view = ScreenView {
        corners,
        size: [200.0, 100.0],
        sight,
    };
    for view in [view, chance.view(document)] {
        let area = chance.area();
        let _ = document.objects_in_area(view, &area);
        let _ = document.elements_in_area(view, &area, kind);
    }
    if let Some(soft) = chance.soft() {
        let _ = document.soft_area(soft);
    }
    document.edit_info().unwrap();
    document.edit_buffers().map(drop).unwrap_or_default();
    document.edit_parts(5).unwrap();
    let _ = document.box_around_marked();
    let objects = document.object_ids();
    let shown: BTreeMap<_, _> = objects
        .map(|id| (document.evaluated(id).unwrap().id, id))
        .collect();
    for (mesh, id) in shown {
        document.render_buffers(mesh).unwrap();
        document.face_directions(mesh).unwrap();
        let count = document.mesh_of(id).unwrap().face_count();
        let face = chance.below(count + 1);
        let corners = document.face_corners(id, face as u32);
        assert_eq!(corners.unwrap().is_empty(), face == count);
    }
    document.image_infos();
    document.group_infos();
    Counter::default().count(document).unwrap();
    let _ = document.place_for(&chance.shape(), [chance.length(), chance.length()]);
    for format in formats().iter().filter(|format| format.can_export) {
        let file = document.export(&ExportOptions {
            format: format.id.into(),
            separate: document.object_ids().count().is_multiple_of(2),
            ..ExportOptions::default()
        });
        assert!(matches!(file, Ok(_) | Err(CoreError::NothingToExport)));
    }
    let _ = document.export_measures(None);
    look_at_print(document);
    let ids: Vec<_> = document.object_ids().collect();
    let _ = document.offset_for_copies(&ids);
}

/// Whatever is found points at something, and whatever is offered can be done.
fn look_at_print(document: &Document) {
    let Ok(found) = document.check_print(&PrintOptions::default(), &|_| {}) else {
        return;
    };
    let report = &found.report;
    let numbers = report.size.into_iter().chain(report.thinnest);
    let numbers = numbers.chain(report.findings.iter().filter_map(|finding| finding.amount));
    assert!(
        numbers
            .clone()
            .all(|number| number >= 0.0 && number.is_finite())
    );
    let (mut lines, mut triangles) = (0, 0);
    for finding in &report.findings {
        assert!(!finding.objects.is_empty());
        for place in &finding.places {
            assert_eq!([place.lines[0], place.triangles[0]], [lines, triangles]);
            assert!(place.lines[1] + place.triangles[1] > 0);
            assert!(finding.objects.contains(&place.object));
            lines += place.lines[1];
            triangles += place.triangles[1];
        }
        for repair in &finding.repairs {
            let mut document = document.clone();
            repair.apply(&mut document).unwrap();
            check(&document);
        }
    }
    let marks = [found.lines.len(), found.triangles.len()];
    assert_eq!(marks, [lines, triangles].map(|count| count as usize));
}

fn next_actions(chance: &mut Chance, session: &Session, examples: &[Command]) -> Vec<Action> {
    let document = session.document();
    chance.size = size_of(document);
    if chance.one_in(5) {
        let commands = match edited(document) {
            Some(mesh) => prepared(chance, document, mesh),
            None => prepared_objects(chance, document),
        };
        return commands.into_iter().map(Action::Execute).collect();
    }
    let is_editing = document.edit().is_some();
    let command = |chance: &mut Chance| {
        let wants_editing = is_editing && !chance.one_in(6);
        let start = !is_editing && chance.one_in(4);
        let fits = |command: &&Command| match start {
            true => matches!(command, Command::StartEditing { .. }),
            false => command.needs_editing() == wants_editing,
        };
        let fitting: Vec<_> = examples.iter().filter(fits).collect();
        // Every second one selects something, so that the tools have something to do.
        let select = |command: &&&Command| matches!(command, Command::SelectElements { .. });
        let example = match wants_editing && chance.one_in(3) {
            true => fitting.iter().find(select).copied(),
            false => None,
        };
        let example = example.unwrap_or_else(|| fitting[chance.below(fitting.len())]);
        chance.like(example, document)
    };
    vec![match chance.below(25) {
        0 | 1 => Action::Undo,
        2 => Action::Redo,
        3 => Action::Save,
        4 => Action::Cancel(command(chance)),
        5 => {
            let first = command(chance);
            let others = (0..2).map(|_| chance.like(&first, document));
            let others: Vec<_> = others.collect();
            Action::Drag([vec![first], others].concat())
        }
        6 | 7 => match session.history().adjustable {
            Some(last) => Action::Adjust(chance.like(&last, document)),
            None => Action::Look(chance.next()),
        },
        8 => Action::Repeat,
        24 => Action::Walk(chance.below(9) as i32 - 5),
        9 | 10 => Action::Look(chance.next()),
        _ => Action::Execute(command(chance)),
    }]
}

/// Commands that hardly ever find what they need by chance, after others that see to it.
fn prepared(chance: &mut Chance, document: &Document, mesh: &MeshData) -> Vec<Command> {
    let how = SelectHow::Replace;
    let select = |elements| Command::SelectElements { elements, how };
    let topology = Topology::of(mesh);
    let mut faces = |count: usize| {
        let faces = (0..count).map(|_| chance.below(mesh.face_count()) as u32);
        select(Elements::Faces(faces.collect()))
    };
    let (some, two) = (faces(3), faces(2));
    let point = chance.below(mesh.point_count()) as u32;
    let edge = match topology.edge_count() {
        0 => [0, 0],
        count => topology.ends(chance.below(count) as u32),
    };
    let (this_edge, this_point) = (
        select(Elements::Edges(vec![edge])),
        select(Elements::Points(vec![point])),
    );
    let by = |by| Command::SelectBy { by };
    let as_kind = |kind| Command::SelectKind { kind };
    let all = [as_kind(ElementKind::Faces), by(SelectBy::All)];
    // From here on with the values that chance gives to any of its commands.
    let any = |chance: &mut Chance, example: Command| chance.like(&example, document);
    let (offset, soft, cuts) = (chance.lengths(), None, 1 + chance.below(3) as u32);
    let rip = Command::RipElements { offset };
    let near = Command::MergeNearPoints {
        distance: chance.size * 1e-4,
    };
    let flat = Command::DissolveFlat { angle: 0.02 };
    match chance.below(27) {
        0 => vec![two, Command::SelectPath {}],
        1 => {
            let points = vec![point, chance.below(mesh.point_count()) as u32];
            vec![select(Elements::Points(points)), Command::SelectPath {}]
        }
        2 => {
            let split = Command::Triangulate {
                way: TriangleWay::Corners,
                height: 0.0,
            };
            let (bend, slant) = (chance.positive() * 1.5, chance.positive() * 1.5);
            let join = Command::JoinTriangles { bend, slant };
            [&all[..], &[split, join]].concat()
        }
        3 => vec![
            some,
            Command::DeleteElements {},
            Command::CloseHoles { most_edges: 0 },
        ],
        4 => {
            let (cuts, twist) = (chance.count(3), chance.below(7) as i32 - 3);
            vec![two, Command::BridgeEdges { cuts, twist }]
        }
        5 => {
            let bevel = Command::BevelEdges {
                width: chance.positive() * chance.size * 0.1,
                segments: 1 + chance.below(5) as u32,
            };
            let edges = as_kind(ElementKind::Edges);
            vec![some, by(SelectBy::More), edges, bevel]
        }
        // Divided and undivided, all of it or a part.
        6 | 7 => {
            let undivide = Command::UnsubdivideFaces { cuts };
            let divide = Command::SubdivideElements { cuts };
            let first = match chance.one_in(2) {
                true => all.to_vec(),
                false => vec![some, by(SelectBy::More)],
            };
            [&first[..], &[divide, undivide]].concat()
        }
        // Torn open at a line, at a point and around faces, and closed again.
        8 => vec![this_edge, by(SelectBy::More), rip],
        9 => vec![this_edge, by(SelectBy::Loop), rip],
        10 => vec![this_point, rip],
        11 => {
            let [faces, everything] = all;
            let apart = match chance.one_in(2) {
                true => rip,
                false => Command::SplitElements {},
            };
            vec![some, apart, faces, everything, near]
        }
        12 => {
            let weld = Command::WeldPoints {
                to: match edge {
                    [a, b] if a == point => b,
                    [a, _] => a,
                },
            };
            match chance.one_in(2) {
                true => vec![this_point, weld],
                false => vec![some, weld],
            }
        }
        // Along an edge that is there.
        13 => {
            let [a, b] = edge.map(|end| mesh.points()[end as usize]);
            let direction = std::array::from_fn(|axis| b[axis] - a[axis]);
            let amount = chance.positive();
            vec![
                select(Elements::Points(vec![edge[0]])),
                Command::SlidePoints { direction, amount },
            ]
        }
        // Around one of its own edges, or around an axis beside it.
        14 | 15 => {
            let transform = document.edit().map(|edit| edit.object);
            let transform = document.object(transform.unwrap()).unwrap().transform;
            let [a, b] = edge.map(|end| transform.apply(mesh.points()[end as usize]));
            let straight = std::array::from_fn(|axis| b[axis] - a[axis]);
            let mut spin = any(
                chance,
                Command::SpinElements {
                    angle: 1.0,
                    steps: 1,
                    axis: straight,
                    pivot: Some(a),
                    rise: 0.0,
                },
            );
            if let Command::SpinElements { axis, pivot, .. } = &mut spin
                && chance.one_in(2)
            {
                (*axis, *pivot) = (straight, Some(a));
            }
            let what = match chance.below(3) {
                0 => vec![this_edge],
                1 => vec![some],
                _ => vec![two, by(SelectBy::More)],
            };
            [&what[..], &[spin]].concat()
        }
        // The same line of edges again, now with a gap in it.
        16 => {
            let which = chance.pick(&[SelectBy::Loop, SelectBy::Ring]);
            let every = any(chance, Command::SelectEvery { step: 2, first: 0 });
            vec![this_edge, by(which), every]
        }
        17 => {
            let path = chance.knife_window(document);
            vec![chance.knife(document, path)]
        }
        18 => {
            let (view, area, kind) = (chance.view(document), chance.area(), chance.kind());
            let found = document.elements_in_area(view, &area, kind);
            let select = select(found.unwrap_or(Elements::none(kind)));
            let kind = chance.kind();
            let move_it = Command::MoveElements { offset, soft };
            vec![select, move_it, Command::SelectKind { kind }]
        }
        // An opening, once closed by hand and once with rows of quads.
        19 => {
            let which = ElementTrait::OpenEdges;
            let open = Command::SelectTrait { which, angle: 0.5 };
            let fill = any(chance, Command::FillGap { grid: false });
            vec![some, Command::DeleteElements {}, open, fill]
        }
        // Lines in flat faces, and without them again.
        20 => {
            let [faces, everything] = all;
            let place = chance.pivot(document);
            let cut = Command::Bisect {
                place,
                direction: chance.numbers(),
                keep: BisectKeep::Both,
                close: false,
            };
            vec![everything.clone(), cut, faces, everything, flat]
        }
        // A new line all around, which then slides.
        21 => {
            let (cuts, slide) = (1 + chance.below(3) as u32, chance.number());
            let loops = Command::CutLoop {
                edge: Some(edge),
                cuts,
                slide,
            };
            let amount = chance.number();
            vec![loops, Command::SlideEdges { amount }]
        }
        22 => {
            let inset = Command::InsetFaces {
                thickness: chance.positive() * chance.size * 0.1,
                depth: 0.0,
                each: chance.one_in(2),
            };
            let pull = Command::ExtrudeElements {
                distance: chance.length(),
                way: ExtrudeWay::Together,
                direction: None,
            };
            vec![some, inset, pull]
        }
        23 => {
            let by = chance.pick(&[SimilarBy::Size, SimilarBy::Direction, SimilarBy::Count]);
            let similar = Command::SelectSimilar {
                by,
                difference: 0.01,
                angle: 0.02,
            };
            let first = chance.below(3);
            let first = [this_edge, this_point, some][first].clone();
            vec![first, similar]
        }
        24 => {
            let [faces, everything] = all;
            let flip = Command::FlipFaces {};
            vec![some, flip, faces, everything, Command::FixFacing {}]
        }
        25 => {
            let dissolve = Command::DissolveElements {};
            match chance.one_in(2) {
                true => vec![two, by(SelectBy::More), dissolve],
                false => vec![this_edge, by(SelectBy::Loop), dissolve],
            }
        }
        // Threads and points without a face, and away with them.
        _ => {
            let pull = Command::ExtrudeElements {
                distance: chance.length(),
                way: ExtrudeWay::Together,
                direction: None,
            };
            vec![this_point, pull, Command::DeleteLoose {}]
        }
    }
}

/// The same while nothing is being edited.
fn prepared_objects(chance: &mut Chance, document: &Document) -> Vec<Command> {
    let objects = match chance.one_in(3) {
        true => document.object_ids().collect(),
        false => vec![chance.object(document)],
    };
    let turned = |chance: &mut Chance| Command::SetTransform {
        object: chance.object(document),
        transform: chance.transform(),
    };
    let copies = Command::DuplicateObjects {
        objects: objects.clone(),
        offset: chance.lengths(),
        linked: true,
    };
    let (position, rotation, scale) = (chance.one_in(2), chance.one_in(2), chance.one_in(2));
    let apply = Command::ApplyTransform {
        objects: objects.clone(),
        position,
        rotation,
        scale,
    };
    let kind = chance.kind();
    let object = chance.object(document);
    let add = |chance: &mut Chance| Command::AddModifier {
        objects: objects.clone(),
        modifier: chance.modifier(document),
    };
    // Most often it stands in the object, or half of it does.
    let inside = |chance: &mut Chance| {
        let bounds = document.exact_bounds(object).ok().flatten();
        let bounds = bounds.unwrap_or_default();
        let position = std::array::from_fn(|axis| {
            let part = chance.positive();
            bounds.min[axis] + part * bounds.size()[axis]
        });
        let size = bounds.size().into_iter().fold(0.0, f32::max).max(0.001) * 0.6;
        let shape = match chance.one_in(2) {
            true => Shape::Cube { size },
            false => Shape::Cylinder {
                radius: size / 2.0,
                height: 2.0 * size,
                segments: 7,
            },
        };
        // Its geometry gets the first number.
        let new = ObjectId(document.last_id() + 2);
        (new, Command::add(shape, position))
    };
    match chance.below(11) {
        // Broken before it is repaired: hardly anything has a hole or a turned face by chance.
        10 => {
            // Sometimes there is no such object.
            let mesh = document
                .object(object)
                .and_then(|it| document.mesh(it.mesh));
            let count = mesh.map_or(0, |mesh| mesh.face_count());
            let some = (0..3).map(|_| chance.below(count) as u32).collect();
            let (elements, how) = (Elements::Faces(some), SelectHow::Replace);
            let kind = ElementKind::Faces;
            let (break_it, repair) = match chance.one_in(2) {
                true => (Command::DeleteElements {}, Repair::CloseHoles),
                false => (Command::FlipFaces {}, Repair::FixFacing),
            };
            vec![
                Command::StartEditing { object, kind },
                Command::SelectElements { elements, how },
                break_it,
                Command::StopEditing {},
                Command::RepairObjects { objects, repair },
            ]
        }
        8 => {
            let (new, add_new) = inside(chance);
            let set_hole = Command::SetHole {
                objects: vec![new],
                hole: true,
            };
            let group = Command::CreateGroup {
                objects: vec![object, new],
                text: String::new(),
            };
            let last = match chance.below(3) {
                0 => Command::JoinObjects {
                    objects: vec![object, new],
                    into: object,
                },
                1 => turned(chance),
                _ => apply,
            };
            vec![add(chance), add_new, set_hole, group, last]
        }
        9 => {
            let (new, add_new) = inside(chance);
            let with_new = Command::AddModifier {
                objects: vec![object],
                modifier: Modifier::Combine {
                    with: Some(new),
                    how: chance.combining(),
                },
            };
            let last = match chance.below(3) {
                0 => Command::MakeModifierPermanent {
                    objects: vec![object],
                    index: chance.below(2) as u32,
                },
                1 => turned(chance),
                _ => apply,
            };
            vec![add_new, with_new, add(chance), last]
        }
        5 => vec![
            copies,
            add(chance),
            Command::StartEditing { object, kind },
            turned(chance),
        ],
        6 => {
            let (first, second) = (add(chance), add(chance));
            let index = chance.below(2) as u32;
            let permanent = Command::MakeModifierPermanent { objects, index };
            vec![first, second, copies, permanent]
        }
        7 => {
            let at = chance.pick(&[OriginAt::Base, OriginAt::Center]);
            let add = add(chance);
            vec![copies, add, Command::SetOrigin { objects, at }, apply]
        }
        // Linked copies in different shapes that get their own one again.
        0 => vec![copies, turned(chance), apply],
        1 => vec![copies, Command::MakeUnique { objects }, turned(chance)],
        2 => vec![
            turned(chance),
            apply,
            Command::StartEditing { object, kind },
        ],
        3 => {
            let origin = Command::SetOrigin {
                objects,
                at: chance.pick(&[OriginAt::Base, OriginAt::Center]),
            };
            vec![copies, origin, Command::StartEditing { object, kind }]
        }
        _ => {
            let (view, area) = (chance.view(document), chance.area());
            let found = document.objects_in_area(view, &area).unwrap_or_default();
            let offset = chance.lengths();
            vec![
                Command::SetSelection {
                    objects: found.clone(),
                },
                Command::MoveObjects {
                    objects: found,
                    offset,
                },
            ]
        }
    }
}

fn is_too_large(document: &Document) -> bool {
    let corners: usize = document.meshes().map(|(_, mesh)| mesh.corner_count()).sum();
    // Every mirror can double what is shown.
    let shown = document.object_ids().map(|id| document.mesh_of(id));
    let shown: usize = shown.map(|mesh| mesh.unwrap().corner_count()).sum();
    corners.max(shown) > MOST_CORNERS || document.object_ids().count() > MOST_OBJECTS
}

/// What the panic said.
fn why(panic: &(dyn std::any::Any + Send)) -> String {
    let text = panic.downcast_ref::<String>().cloned();
    let text = text.or_else(|| panic.downcast_ref::<&str>().map(|it| (*it).to_owned()));
    let text = text.unwrap_or_default();
    text.chars().take(600).collect()
}

/// Repeats a run with fewer and fewer steps as long as it still fails.
fn shortest(scene: usize, mut actions: Vec<Action>) -> (Vec<Action>, String) {
    let fails = |actions: &[Action]| {
        let run = || {
            let mut run = Run::new(scene);
            for action in actions {
                run.act(action.clone());
            }
            run.finish(scene);
        };
        catch_unwind(AssertUnwindSafe(run))
            .err()
            .map(|it| why(&*it))
    };
    let mut reason = fails(&actions).unwrap_or("not when it is repeated".into());
    let mut size = actions.len().div_ceil(2);
    while size > 0 {
        let mut at = 0;
        while at < actions.len() {
            let mut fewer = actions.clone();
            fewer.drain(at..(at + size).min(actions.len()));
            match fails(&fewer) {
                Some(text) => (actions, reason) = (fewer, text),
                None => at += size,
            }
        }
        size /= 2;
    }
    (actions, reason)
}

#[test]
fn every_command_in_any_order() {
    let number = |name: &str| std::env::var(name).ok()?.parse::<u64>().ok();
    let first = number("POLYFINCH_FIRST").unwrap_or(0);
    let runs = number("POLYFINCH_RUNS").unwrap_or(150);
    let (_, ids, group) = examples::scene().unwrap();
    let examples = examples::commands(ids, group).unwrap();
    let mut worked: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut idle: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut failures = vec![];
    for seed in first..first + runs {
        let scene = (seed % SCENES as u64) as usize;
        let mut actions = vec![];
        let run = || {
            let mut chance = Chance {
                state: seed.wrapping_mul(0x5851_f42d_4c95_7f2d),
                size: 1.0,
            };
            let mut run = Run::new(scene);
            for _ in 0..5 + chance.below(30) {
                for action in next_actions(&mut chance, &run.session, &examples) {
                    actions.push(action.clone());
                    run.act(action);
                }
                if run.is_slow || is_too_large(run.session.document()) {
                    break;
                }
            }
            run.finish(scene)
        };
        let start = Instant::now();
        let result = catch_unwind(AssertUnwindSafe(run));
        if start.elapsed().as_secs() >= 10 {
            eprintln!("slow, run {seed}");
        }
        match result {
            Ok(run) => {
                for (all, of_run) in [(&mut worked, run.worked), (&mut idle, run.idle)] {
                    for (name, count) in of_run {
                        *all.entry(name).or_default() += count;
                    }
                }
            }
            Err(_) => {
                let (actions, reason) = shortest(scene, actions);
                let text = format!("run {seed}, scene {scene}: {reason}\n{actions:#?}");
                eprintln!("{text}");
                failures.push(text);
                if failures.len() >= 12 {
                    break;
                }
            }
        }
    }
    eprintln!("worked: {worked:?}\nwithout effect: {idle:?}");
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
    // In a short run it is chance, and every new command changes what comes when.
    if runs >= 1000 {
        let missing: Vec<_> = examples
            .iter()
            .map(Command::name)
            .filter(|name| !worked.contains_key(name))
            .collect();
        assert!(missing.is_empty(), "never tested: {missing:?}");
    }
}

/// Where the single values of a stored document are, and its lists.
fn places_in(value: &Value, here: String, places: &mut Vec<String>) {
    match value {
        Value::Object(fields) => {
            for (name, value) in fields {
                places_in(value, format!("{here}/{name}"), places);
            }
        }
        Value::Array(items) => {
            for (index, value) in items.iter().enumerate() {
                places_in(value, format!("{here}/{index}"), places);
            }
            places.push(here);
        }
        _ => places.push(here),
    }
}

/// What a damaged or malicious file could say instead.
fn others_than(value: &Value, chance: &mut Chance) -> Vec<Value> {
    match value {
        Value::Array(items) => {
            let twice = items.iter().chain(items.first()).cloned().collect();
            let backwards = items.iter().rev().cloned().collect();
            vec![json!([]), json!([1e30, 0, 1]), twice, backwards]
        }
        // The numbers of a mesh, or a picture.
        Value::String(text) if text.len() > 20 => {
            let bytes = BASE64_STANDARD.decode(text).unwrap();
            let mut change = |new: [u8; 4]| {
                let mut bytes = bytes.clone();
                let at = 4 * chance.below(bytes.len() / 4);
                bytes[at..at + 4].copy_from_slice(&new);
                json!(BASE64_STANDARD.encode(bytes))
            };
            let floats = [f32::NAN, f32::INFINITY, 1e30, 1e-40, 0.0].map(f32::to_le_bytes);
            let numbers = [0, 1, 2, 3, 5, 7, 11, u32::MAX].map(u32::to_le_bytes);
            let changed = [&floats[..], &numbers, &numbers].concat();
            changed.into_iter().map(&mut change).collect()
        }
        _ => {
            let numbers = [0, 1, 2, 3, 4, 7, 9, 12, 1 << 32, 1 << 52, 1 << 53, u64::MAX];
            let odd = [
                json!(null),
                json!(true),
                json!(false),
                json!(""),
                json!("mesh"),
            ];
            let floats = [-1.0, 0.5, 1e-30, 1e30, 1e300].map(|it| json!(it));
            let numbers = numbers.map(|it| json!(it));
            [&odd[..], &floats, &numbers].concat()
        }
    }
}

/// Such a file is refused, or what is in it can be shown, saved and worked with. Changed below
/// the ZIP file, whose checksums would hide nearly everything.
#[test]
fn a_file_with_any_wrong_value_is_refused_or_harmless() {
    let (_, ids, group) = examples::scene().unwrap();
    let examples = examples::commands(ids, group).unwrap();
    let mut chance = Chance {
        state: 1,
        size: 1.0,
    };
    let (mut opened, mut refused) = (0, 0);
    for scene in [1, 3] {
        let mut session = Session::new(start(scene));
        let object = session.document().object_ids().last().unwrap();
        let (kind, by) = (ElementKind::Edges, SelectBy::All);
        let modifier = Modifier::Mirror {
            axis: Axis::Z,
            keep: AxisSide::Negative,
            offset: 0.25,
        };
        let row = Modifier::Repeat {
            count: 2,
            beside: Beside::Right,
            gap: [0.0, 0.5, 0.0],
            join: true,
        };
        let circle = Modifier::RepeatAround {
            count: 3,
            axis: Axis::Y,
            angle: 1.0,
            center: [0.0, 0.0, 2.0],
            rise: 0.25,
            join: false,
        };
        let effect = |modifier| Command::AddModifier {
            objects: vec![object],
            modifier,
        };
        // Not all of them on one: that would be a large object, calculated anew for every value.
        let other = session.document().object_ids().next().unwrap();
        let effect_on_other = |modifier| Command::AddModifier {
            objects: vec![other],
            modifier,
        };
        let red = MaterialLook {
            color: Color([0xd0, 0x34, 0x2c]),
            glow_color: Some(Color([255; 3])),
            ..MaterialLook::default()
        };
        let picture = |map| Command::TextureObjects {
            objects: vec![other],
            data: ImageBytes::from(PIXEL),
            map,
        };
        // Once is enough: effects take longer with one, and every value calculates them anew.
        if scene == 3 {
            for map in [None, Some(MapKind::Bumps)] {
                session.execute(picture(map)).unwrap();
            }
        }
        for command in [
            Command::StartEditing {
                object,
                kind: ElementKind::Faces,
            },
            Command::SelectElements {
                elements: Elements::Faces(vec![0]),
                how: SelectHow::Replace,
            },
            Command::PaintFaces {
                paint: Paint::Look(red),
                faces: None,
            },
            Command::StopEditing {},
            effect(modifier),
            effect(row),
            effect(circle),
            effect(Modifier::SmoothSurface { level: 1 }),
            effect_on_other(Modifier::MergeNear { distance: 0.001 }),
            effect_on_other(Modifier::Triangulate),
            effect_on_other(Modifier::Simplify { share: 0.5 }),
            effect_on_other(Modifier::Thicken {
                thickness: 0.1,
                side: WallSide::Both,
            }),
            effect_on_other(Modifier::RoundEdges {
                width: 0.01,
                segments: 2,
                angle: 0.5,
            }),
            effect_on_other(Modifier::Bend {
                end: End::Left,
                angle: 0.5,
                direction: 0.5,
                steps: 2,
            }),
            effect_on_other(Modifier::Twist {
                end: End::Top,
                angle: 0.5,
                steps: 2,
            }),
            effect_on_other(Modifier::Taper {
                end: End::Back,
                size: 0.5,
            }),
            effect_on_other(Modifier::Combine {
                with: Some(object),
                how: Combining::Join,
            }),
            Command::SetHole {
                objects: vec![object],
                hole: true,
            },
            Command::StartEditing { object, kind },
            Command::SelectBy { by },
        ] {
            session.execute(command).unwrap();
        }
        let good = Patch::between(&Document::default(), session.document());
        let good = serde_json::to_value(good).unwrap();
        let mut places = vec![];
        places_in(&good, String::new(), &mut places);
        for place in &places {
            for wrong in others_than(good.pointer(place).unwrap(), &mut chance) {
                let what = format!("{place}: {wrong}");
                let mut value = good.clone();
                *value.pointer_mut(place).unwrap() = wrong;
                let patch = serde_json::from_value::<Patch>(value).ok();
                let document = patch.and_then(|it| it.applied_to(&Document::default()).ok());
                let Some(document) = document else {
                    refused += 1;
                    continue;
                };
                opened += 1;
                let use_it = || {
                    let mut session = Session::new(document.clone());
                    let _ = document.edit_info().unwrap();
                    for (id, _) in document.meshes() {
                        document.render_buffers(id).unwrap();
                    }
                    let saves = |document: &Document| {
                        let file = document.to_file(None).unwrap();
                        assert_eq!(&Document::from_file(&file).unwrap(), document);
                    };
                    saves(&document);
                    for _ in 0..4 {
                        let command = &examples[chance.below(examples.len())];
                        let _ = session.execute(command.clone());
                    }
                    let now = session.document();
                    now.object_infos().unwrap();
                    for (_, mesh) in now.meshes() {
                        mesh.validate().unwrap();
                    }
                    for id in now.object_ids() {
                        now.mesh_of(id).unwrap().validate().unwrap();
                    }
                    saves(now);
                };
                let result = catch_unwind(AssertUnwindSafe(use_it));
                assert!(result.is_ok(), "{what}: {}", why(&*result.unwrap_err()));
            }
        }
    }
    eprintln!("{opened} opened, {refused} refused");
    assert!(
        opened > 300 && refused > 1000,
        "{opened} opened, {refused} refused"
    );
}
