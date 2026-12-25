//! Pulls points onto another one, which stays where it is, so that they are one.

use glam::DVec3;

use super::merge::collapse_at;
use super::mirror::Mirror;
use super::space::exact;
use super::topology::Sets;
use super::{Outcome, Work};
use crate::error::CoreError;

pub(crate) fn weld(work: &Work, to: u32) -> Result<Outcome, CoreError> {
    let mesh = work.topology.mesh;
    let count = mesh.point_count() as u32;
    if to >= count {
        return Err(CoreError::NoSuchElement);
    }
    let marked = work.marks.point_list();
    if marked.is_empty() {
        return Err(CoreError::NoElements);
    }
    // With a mirror the other side goes to the image of the target.
    let image = match &work.mirror {
        Some(mirror) => mirror.image(to),
        None => Some(to),
    };
    let in_mirror = |point: u32| {
        let mirror = work.mirror.as_ref();
        mirror.is_some_and(|mirror| mirror.image(point) == Some(point))
    };
    // Two bodies that touch in the mirror have a point each at one place. Neither is on a side, so
    // nothing tells which of them goes to which target.
    let is_one_of_two = |point: u32| {
        let mirror = work.mirror.as_ref();
        let lies_there = |it: &&Mirror| it.side_at(exact(mesh.points()[point as usize])) == 0.0;
        mirror.filter(lies_there).is_some() && !in_mirror(point)
    };
    let mut sets = Sets::new(mesh.point_count());
    let mut points = marked.clone();
    for &point in &marked {
        let target = match work.follows(point) {
            _ if is_one_of_two(point) => {
                Some(point).filter(|&point| point == to || Some(point) == image)
            }
            true => image,
            false => Some(to),
        };
        // A point in the mirror cannot go to one side only.
        let Some(target) = target.filter(|_| !in_mirror(point) || in_mirror(to)) else {
            return Err(CoreError::NotWithMirror);
        };
        sets.join(point, target);
        points.push(target);
    }
    points.sort_unstable();
    points.dedup();
    let target: Vec<_> = (0..count).map(|point| sets.find(point)).collect();
    if points.iter().all(|&point| target[point as usize] == point) {
        return Err(CoreError::NothingChanges);
    }

    let place = |point: u32| exact(mesh.points()[point as usize]);
    let root = |point: u32| target[point as usize];
    let image = image.unwrap_or(to);
    let is_one = image != to && root(image) == root(to);
    // Nor can a side pass the mirror: its image would come the other way, straight through it.
    let side = |point: u32| {
        let mirror = work.mirror.as_ref();
        let has_image = |mirror: &&Mirror| mirror.image(point).is_some();
        let side = mirror.filter(has_image).map(|it| it.side_at(place(point)));
        side.unwrap_or(0.0)
    };
    let passes = |&point: &u32| match work.follows(point) {
        true => side(point) * side(image) < 0.0,
        false => side(point) * side(to) < 0.0,
    };
    if !is_one && marked.iter().any(passes) {
        return Err(CoreError::NotWithMirror);
    }
    collapse_at(work, &points, &target, true, |point| {
        // Pulled onto its own image: they meet halfway, in the mirror.
        if is_one && point == root(to) {
            let middle = (place(to) + place(image)) / 2.0;
            return Some(DVec3 { x: 0.0, ..middle });
        }
        let found = [to, image].into_iter().find(|&it| root(it) == point);
        found.map(place)
    })
}
