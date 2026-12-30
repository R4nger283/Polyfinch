//! What helps against the flaws: commands, of which each was tried on a copy of the document.

use std::rc::Rc;

use glam::DVec3;

use super::crossing;
use super::places;
use super::scene::{Part, Scene};
use super::skin::Skin;
use super::walls;
use crate::command::Command;
use crate::document::{Document, ObjectId};
use crate::edit::Repair;
use crate::modifiers::{Modifier, WallSide};

/// How thick a sheet without any thickness becomes, in metres in the finished print.
const NEW_WALL: f64 = 0.002;
/// So much of the plate is used by what is made smaller to fit on it.
const FULL: f64 = 0.95;
/// An opening is wide if its rim is so long, compared with the side of a square that is as large
/// as the surface. A cup has one; a face that is missing among many is none, and nobody wants to
/// see a wall behind that.
const WIDE: f64 = 0.5;
/// How far a flat opening may bulge, compared with its size.
const FLAT: f64 = 0.05;

/// How much smaller everything has to become. `fit`: what would fill the plate.
pub(super) fn factor_for(fit: f64) -> f64 {
    let factor = fit * FULL;
    let unit = unit_of(factor);
    (factor / unit + 1e-6).floor() * unit
}

/// What two digits of a number are counted in: they are enough, and easier to read.
fn unit_of(value: f64) -> f64 {
    10_f64.powf(value.log10().floor() - 1.0)
}

/// Resizes the whole scene, also what is not printed: pictures and hidden parts go along. Not if
/// something would become too small for that.
pub(super) fn smaller(document: &Document, scene: &Scene, factor: f64) -> Option<Command> {
    let ground = DVec3::new(0.0, 0.0, scene.ground());
    let command = Command::ResizeWhole {
        objects: document.object_ids().collect(),
        factor: factor as f32,
        pivot: (scene.middle + ground).as_vec3().into(),
    };
    after(document, &command).is_some().then_some(command)
}

/// Closes what is open. What looks like a cup or a sheet gets a wall first of all; lids are for
/// holes, and for openings that are flat. `factor`: how much smaller everything is going to be.
pub(super) fn closed(
    document: &Document,
    scene: &Scene,
    objects: &[ObjectId],
    factor: f64,
) -> Vec<Command> {
    let repair = Repair::CloseHoles;
    let lids = |objects| Command::RepairObjects { objects, repair };
    let with_lids = after(document, &lids(objects.to_vec()));
    let (mut wide, mut lidded) = (vec![], vec![]);
    for &id in objects {
        let Some(part) = scene.parts.iter().find(|part| part.object == id) else {
            continue;
        };
        let old = &part.skin;
        let new = with_lids.as_ref().and_then(|new| skin_of(new, id));
        let is_closed = new.as_ref().is_some_and(|new| new.open.is_empty());
        // Where nothing was added, only parts that nearly touched have grown together.
        let is_whole = is_closed
            && new
                .as_ref()
                .is_some_and(|new| area_of(new) < 1.001 * area_of(old));
        if !is_whole && is_wide(part) {
            wide.push(id);
            if is_closed && old.open.iter().all(|rim| is_flat(part, rim)) {
                lidded.push(id);
            }
        } else if new.is_some_and(|new| new.open.len() < old.open.len()) {
            lidded.push(id);
        }
    }

    let thickness = NEW_WALL / factor;
    let unit = unit_of(thickness);
    let modifier = Modifier::Thicken {
        thickness: ((thickness / unit - 1e-6).ceil() * unit).clamp(1e-4, 1.0) as f32,
        side: WallSide::Inside,
    };
    let wall = |objects| Command::AddModifier { objects, modifier };
    if let Some(with_wall) = after(document, &wall(wide.clone())) {
        let is_sound = |skin: Skin| skin.open.is_empty() && skin.wrong.is_empty();
        wide.retain(|&id| skin_of(&with_wall, id).is_some_and(is_sound));
    } else {
        wide.clear();
    }
    let lids = some(lidded).map(|chosen| doable(document, chosen, objects, lids));
    [some(wide).map(wall), lids].into_iter().flatten().collect()
}

pub(super) fn turned(document: &Document, scene: &Scene, objects: &[ObjectId]) -> Option<Command> {
    let repair = Repair::FixFacing;
    let command = |objects| Command::RepairObjects { objects, repair };
    let wrong = |skin: &Skin| -> usize { skin.wrong.iter().map(Vec::len).sum() };
    helping(document, objects, command, |id, new| {
        let old = scene.parts.iter().find(|part| part.object == id);
        let new = skin_of(new, id);
        old.zip(new)
            .is_some_and(|(old, new)| wrong(&new) < wrong(&old.skin))
    })
}

/// Makes one body out of those that pass through themselves.
pub(super) fn joined(document: &Document, objects: &[ObjectId]) -> Option<Command> {
    let repair = Repair::JoinPieces;
    let command = |objects| Command::RepairObjects { objects, repair };
    helping(document, objects, command, |id, new| {
        let (Some(skin), Ok(object)) = (skin_of(new, id), new.object(id)) else {
            return false;
        };
        let scene = Scene::of(vec![(id, Rc::new(skin), object.transform)]);
        scene.is_some_and(|scene| {
            let inner = walls::walls(&scene, 0.0, &|_| {}).inner;
            let cuts = crossing::cuts(&scene, &|_| {});
            places::crossings(&scene, &cuts, &inner).is_empty()
        })
    })
}

/// The command for those of the objects that it helps, judged by the document in which it was done
/// to all of them. Nothing if it helps none.
fn helping(
    document: &Document,
    objects: &[ObjectId],
    command: impl Fn(Vec<ObjectId>) -> Command,
    helps: impl Fn(ObjectId, &Document) -> bool,
) -> Option<Command> {
    let new = after(document, &command(objects.to_vec()))?;
    let helped = objects.iter().copied().filter(|id| helps(*id, &new));
    some(helped.collect()).map(|helped| doable(document, helped, objects, command))
}

/// The command for `chosen`, or else for all of them. An effect can take its shape from another
/// object: then it is that one which has to be repaired, and `chosen` alone would stay as they are.
fn doable(
    document: &Document,
    chosen: Vec<ObjectId>,
    objects: &[ObjectId],
    command: impl Fn(Vec<ObjectId>) -> Command,
) -> Command {
    let only = command(chosen);
    match after(document, &only) {
        Some(_) => only,
        None => command(objects.to_vec()),
    }
}

fn some(objects: Vec<ObjectId>) -> Option<Vec<ObjectId>> {
    (!objects.is_empty()).then_some(objects)
}

/// `None` if the command is not possible.
fn after(document: &Document, command: &Command) -> Option<Document> {
    let mut document = document.clone();
    command.apply(&mut document).ok()?;
    Some(document)
}

fn skin_of(document: &Document, id: ObjectId) -> Option<Skin> {
    Skin::of(document.evaluated(id).ok()?.mesh)
}

/// In the measure of the mesh.
fn area_of(skin: &Skin) -> f64 {
    let area = |triangle: &[u32; 3]| {
        let [a, b, c] = triangle.map(|point| skin.points[point as usize]);
        (b - a).cross(c - a).length() / 2.0
    };
    skin.triangles.iter().map(area).sum()
}

fn is_wide(part: &Part) -> bool {
    let length = |[a, b]: &[u32; 2]| part.place(*a).distance(part.place(*b));
    let around: f64 = part.skin.open.iter().flatten().map(length).sum();
    let area = |triangle: &[u32; 3]| {
        let [a, b, c] = triangle.map(|point| part.place(point));
        (b - a).cross(c - a).length() / 2.0
    };
    let area: f64 = part.skin.triangles.iter().map(area).sum();
    around > WIDE * area.sqrt()
}

/// Whether a lid on an opening lies in one plane, more or less.
fn is_flat(part: &Part, rim: &[[u32; 2]]) -> bool {
    let places = || rim.as_flattened().iter().map(|&point| part.place(point));
    let farthest = |measure: &dyn Fn(DVec3) -> f64| {
        let farther = |a: &DVec3, b: &DVec3| measure(*a).total_cmp(&measure(*b));
        places().max_by(farther).unwrap_or_default()
    };
    let start = places().next().unwrap_or_default();
    let end = farthest(&|place| place.distance(start));
    let along = (end - start).normalize_or_zero();
    let aside = farthest(&|place| (place - start).cross(along).length());
    let normal = along.cross(aside - start).normalize_or_zero();
    let height = |place: DVec3| (place - start).dot(normal).abs();
    height(farthest(&height)) <= FLAT * start.distance(end)
}
