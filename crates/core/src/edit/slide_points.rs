//! Slides single points along the edges that end in them. Lines of edges slide as a whole, see
//! `slide.rs`.

use glam::DVec3;
use serde::{Deserialize, Serialize};

use super::elements::Marks;
use super::mirror::{Mirror, flipped};
use super::space::exact;
use super::topology::Topology;
use super::{Outcome, Work};
use crate::document::Document;
use crate::error::CoreError;

/// Where a single point can slide to, for the drag in the window. All in the world.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct PointRails {
    pub from: [f64; 3],
    /// Where it arrives with 1, for every edge at it.
    pub ends: Vec<[f64; 3]>,
}

/// Every selected point goes along that one of its edges that points most nearly into the
/// direction, which is in the world; with an `amount` of 1 all the way to the other end.
pub(crate) fn slide_points(
    work: &Work,
    direction: [f32; 3],
    amount: f32,
) -> Result<Outcome, CoreError> {
    if !(0.0..=1.0).contains(&amount) {
        return Err(CoreError::ValueOutOfRange { min: 0.0, max: 1.0 });
    }
    let direction = exact(direction).try_normalize();
    let direction = direction.ok_or(CoreError::NoDirection)?;
    let marked = work.marks.point_list();
    if marked.is_empty() {
        return Err(CoreError::NoElements);
    }
    let mesh = work.topology.mesh;
    if marked.iter().all(|&point| ends(work, point).is_empty()) {
        return Err(CoreError::CannotSlide);
    }
    let target = |point: u32| {
        let from = exact(mesh.points()[point as usize]);
        let end = end_towards(work, point, work.way_at(point, direction))?;
        let place = from.lerp(end, f64::from(amount));
        // What would go through the mirror stops there.
        Some(match &work.mirror {
            Some(mirror) if work.follows(point) => flipped(mirror.stopped(flipped(place))),
            Some(mirror) => mirror.stopped(place),
            None => place,
        })
    };
    let mut points = mesh.points().to_vec();
    for point in marked {
        // Of two edges that point equally near, both sides have to take the same one. So do two
        // points that lie on each other in the mirror, where neither side leads.
        let is_held = |mirror: &Mirror| mirror.side_at(exact(mesh.points()[point as usize])) == 0.0;
        let image = work.mirror.as_ref().and_then(|mirror| {
            let image = mirror.image(point)?;
            let is_led = work.follows(point) || is_held(mirror) && image < point;
            is_led.then_some(image)
        });
        let place = match image {
            Some(image) => target(image).map(flipped),
            None => target(point),
        };
        if let Some(place) = place {
            points[point as usize] = place.as_vec3().into();
        }
    }
    if points == mesh.points() {
        return Err(CoreError::NothingChanges);
    }
    Ok(Outcome {
        mesh: mesh.with_points(points)?,
        elements: work.marks.elements(work.kind, work.topology),
    })
}

/// The other ends of the edges at a point, in the space of the object. A point in the mirror
/// does not leave it, so it goes there only as far as it can.
fn ends(work: &Work, point: u32) -> Vec<DVec3> {
    let place = |point: u32| exact(work.topology.mesh.points()[point as usize]);
    let from = place(point);
    let mirror = work.mirror.as_ref();
    let is_held = mirror.is_some_and(|mirror| mirror.side_at(from) == 0.0);
    let ends = work.topology.edges_at(point).iter().map(|&edge| {
        let [a, b] = work.topology.ends(edge);
        let end = place(if a == point { b } else { a });
        match is_held {
            true => DVec3 { x: from.x, ..end },
            false => end,
        }
    });
    ends.filter(|&end| end != from).collect()
}

fn end_towards(work: &Work, point: u32, way: DVec3) -> Option<DVec3> {
    let from = exact(work.topology.mesh.points()[point as usize]);
    let mut nearest = 0.0;
    let mut found = None;
    for end in ends(work, point) {
        let likeness = work.space.shift_out(end - from).normalize_or_zero();
        let likeness = likeness.dot(way.normalize_or_zero());
        if likeness > nearest {
            (nearest, found) = (likeness, Some(end));
        }
    }
    found
}

impl Document {
    /// Where the selected point nearest to a place in the world can slide to. `None` if there is
    /// none, and if whole edges are selected: those slide together.
    pub fn point_rails(&self, near: [f64; 3]) -> Result<Option<PointRails>, CoreError> {
        let edit = self.editing()?;
        let mesh = self.mesh(self.object(edit.object)?.mesh)?;
        let topology = Topology::of(mesh);
        let marks = Marks::new(&edit.elements, &topology);
        if marks.edges.contains(&true) {
            return Ok(None);
        }
        let work = self.work(edit, &topology)?;
        let world = |place: DVec3| work.space.to_world_exact(place);
        let points = marks.point_list().into_iter().filter_map(|point| {
            let ends = ends(&work, point);
            let from = world(exact(mesh.points()[point as usize]));
            (!ends.is_empty()).then_some((from, ends))
        });
        let away = |from: DVec3| from.distance_squared(near.into());
        let nearest = points.min_by(|(a, _), (b, _)| away(*a).total_cmp(&away(*b)));
        Ok(nearest.map(|(from, ends)| PointRails {
            from: from.into(),
            ends: ends.into_iter().map(|end| world(end).into()).collect(),
        }))
    }
}
