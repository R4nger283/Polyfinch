//! Where something that is being moved can dock: corners, edges and faces of everything that
//! stays where it is. Only reads the document.

mod blinds;

use std::collections::BTreeSet;
use std::sync::Arc;

use glam::DVec3;
use serde::{Deserialize, Serialize};

use crate::document::{Document, Object, ObjectId};
use crate::edit::{Elements, Sight, Topology, nearest_to_line};
use crate::error::CoreError;
use crate::mesh::{MeshData, sides};
use crate::picking::{Line, LocalSpace, Ray, first_face_of};
use blinds::{Blinds, Seen, View};

/// What a moved part docks at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum SnapTo {
    Corner,
    /// Anywhere along it, but its middle attracts more.
    Edge,
    /// Anywhere on it, or on the ground.
    Face,
}

/// What the rest of the edited object does while the selection moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum SnapRest {
    /// The faces at the selection stretch, everything else stays.
    Stretches,
    /// All of it stays: the selection is pulled out of it.
    Stays,
    /// More of it may move than what is selected, as with a soft selection.
    ComesAlong,
}

/// Lines of sight that go down less than this for every metre see the ground from its side. It
/// is as good as the horizon there, and what docks at it would be gone.
const SHALLOWEST: f64 = 0.1;

/// An object, or the part of the edited one, that stays where it is.
struct Fixed<'a> {
    mesh: &'a MeshData,
    space: LocalSpace,
    /// What is being dragged of it, and the points of that; none if all of it stays.
    dragged: Option<Arc<Elements>>,
    moving: Vec<bool>,
    /// Whether the faces at these points move with them.
    stretches: bool,
}

impl Fixed<'_> {
    fn moves(&self, point: u32) -> bool {
        self.moving.get(point as usize).copied().unwrap_or(false)
    }

    fn place(&self, point: u32) -> DVec3 {
        let point = self.mesh.points().get(point as usize);
        let point = point.copied().unwrap_or_default();
        self.space.point_out(DVec3::from(point.map(f64::from)))
    }

    /// Whether the face itself is pulled out, as `Marks` sees it. That all of its corners move is
    /// not enough: so they do between two opposite sides of a box.
    fn is_dragged(&self, face: u32) -> bool {
        let points = self.mesh.face(face as usize).unwrap_or_default();
        match self.dragged.as_deref() {
            None => false,
            Some(Elements::Points(_)) => points.iter().all(|&point| self.moves(point)),
            Some(Elements::Edges(list)) => {
                sides(points).all(|side| list.binary_search(&side).is_ok())
            }
            Some(Elements::Faces(list)) => list.binary_search(&face).is_ok(),
        }
    }

    fn stays(&self, face: &[u32]) -> bool {
        !self.stretches || !face.iter().any(|&point| self.moves(point))
    }

    fn first_face(&self, origin: DVec3, direction: DVec3, limit: f64) -> Option<(f64, u32)> {
        let line = Line {
            origin: self.space.point_in(origin),
            direction: self.space.direction_in(direction),
        };
        first_face_of(self.mesh, line, limit, |face| self.stays(face))
    }
}

/// The first face of all that a line meets, and where: in lengths of `way`, less than `limit`.
fn first_of<'a, 'b>(
    fixed: &'a [Fixed<'b>],
    start: DVec3,
    way: DVec3,
    limit: f64,
) -> Option<(f64, &'a Fixed<'b>, u32)> {
    fixed.iter().fold(None, |nearest, object| {
        let limit = nearest.map_or(limit, |(distance, ..)| distance);
        let found = object.first_face(start, way, limit);
        found.map_or(nearest, |(distance, face)| Some((distance, object, face)))
    })
}

impl Document {
    /// The place nearest to a line of sight at which the selection can dock. `reach` is how far
    /// beside the line a corner or an edge may be, as in `element_query`.
    ///
    /// While dragging, ask the document from before the drag: what is being dragged leaves things
    /// behind where it began, and those must not hold it back.
    pub fn snap_query(
        &self,
        ray: Ray,
        to: SnapTo,
        reach: f64,
        sight: Sight,
        rest: SnapRest,
    ) -> Result<Option<[f64; 3]>, CoreError> {
        let origin = DVec3::from(ray.origin);
        let Some(direction) = DVec3::from(ray.direction).try_normalize() else {
            return Ok(None);
        };
        if !origin.is_finite() {
            return Ok(None);
        }
        let fixed = self.fixed(rest)?;
        if to == SnapTo::Face {
            let down = -origin.z / direction.z;
            let is_ground = down > 0.0 && direction.z.abs() >= SHALLOWEST;
            let ground = if is_ground { down } else { f64::INFINITY };
            let nearest = match first_of(&fixed, origin, direction, ground) {
                // Still on what is being pulled out, and not on something behind it.
                Some((_, object, face)) if object.is_dragged(face) => return Ok(None),
                Some((distance, ..)) => distance,
                None => ground,
            };
            let place = origin + direction * nearest;
            return Ok(nearest.is_finite().then(|| place.into()));
        }

        let view = View::new(origin, direction, reach, sight.eye.is_none());
        let measure = |seen: Seen| view.nearness(&seen).map(|aside| (aside, seen));
        // Every point once, though each has several edges and faces.
        let seen = fixed.iter().map(|object| {
            let points = 0..object.mesh.point_count() as u32;
            points.map(|point| view.see(object.place(point))).collect()
        });
        let seen: Vec<Vec<Seen>> = seen.collect();
        let mut near = vec![];
        for (object, seen) in fixed.iter().zip(&seen) {
            if to == SnapTo::Corner {
                let points = seen.iter().zip(0..);
                let points = points.filter(|&(_, point)| !object.moves(point));
                near.extend(points.filter_map(|(&seen, _)| measure(seen)));
                continue;
            }
            let edges = object.mesh.faces().flat_map(sides);
            let edges = edges.chain(object.mesh.loose_edges().iter().copied());
            let seen = |ends: [u32; 2]| match ends.map(|end| seen.get(end as usize)) {
                [Some(a), Some(b)] => Some([a, b]),
                _ => None,
            };
            let edges = edges.filter(|ends| !ends.iter().any(|&end| object.moves(end)));
            // Nearly all edges of a fine mesh are left out here, before anything costly.
            let edges = edges
                .filter(|&ends| seen(ends).is_some_and(|ends| !view.is_beside(ends.into_iter())));
            // Every edge once, though two faces have it.
            let mut edges: Vec<[u32; 2]> = edges.map(|[a, b]| [a.min(b), a.max(b)]).collect();
            edges.sort_unstable();
            edges.dedup();
            for [a, b] in edges.into_iter().filter_map(seen) {
                let (a, b) = (a.place, b.place);
                let found = measure(view.see(nearest_to_line(a, b, origin, direction)));
                let middle = measure(view.see(a.midpoint(b)));
                near.extend(found.map(|found| match middle {
                    // As near as the edge itself, or it would lose to edges beside it.
                    Some((_, middle)) => (found.0, middle),
                    None => found,
                }));
            }
        }
        // Of those that are practically at the same place on the screen, the front one.
        let step = |aside: f64| (aside / reach * 8.0).floor();
        near.sort_by(|(a, one), (b, other)| {
            let steps = step(*a).total_cmp(&step(*b));
            steps.then(one.along.total_cmp(&other.along))
        });
        if sight.through || near.is_empty() {
            return Ok(near.first().map(|(_, seen)| seen.place.into()));
        }
        let faces = fixed.iter().zip(&seen).flat_map(|(object, seen)| {
            let corner = move |&point: &u32| seen.get(point as usize);
            let faces = object.mesh.faces().filter(move |face| object.stays(face));
            faces.map(move |face| face.iter().filter_map(corner))
        });
        let mut blinds = Blinds::new(view, faces);
        let first = near.iter().find(|(_, seen)| !blinds.hide(seen));
        Ok(first.map(|(_, seen)| seen.place.into()))
    }

    /// The point of the selection that comes nearest to a place: the one that docks.
    pub fn snap_source(&self, near: [f64; 3]) -> Result<Option<[f64; 3]>, CoreError> {
        let near = DVec3::from(near);
        let places: Vec<DVec3> = if let Some(edit) = self.edit() {
            let object = self.object(edit.object)?;
            let mesh = self.mesh(object.mesh)?;
            let space = LocalSpace::of(object);
            let points = points_of(&edit.elements, mesh).into_iter();
            let points = points.filter_map(|point| mesh.points().get(point as usize));
            points
                .map(|point| space.point_out(DVec3::from(point.map(f64::from))))
                .collect()
        } else {
            let mut places = vec![];
            for id in self.moving() {
                let object = self.object(id)?;
                if object.visible {
                    let space = LocalSpace::of(object);
                    let points = self.evaluated(id)?.mesh.points().iter();
                    places.extend(
                        points.map(|point| space.point_out(DVec3::from(point.map(f64::from)))),
                    );
                }
            }
            places
        };
        let away = |place: &DVec3| place.distance_squared(near);
        let nearest = places
            .into_iter()
            .min_by(|a, b| away(a).total_cmp(&away(b)));
        Ok(nearest.map(Into::into))
    }

    /// Selected objects and what follows them.
    fn moving(&self) -> BTreeSet<ObjectId> {
        self.with_followers(self.selection().clone())
    }

    fn fixed(&self, rest: SnapRest) -> Result<Vec<Fixed<'_>>, CoreError> {
        let edited = match self.edit() {
            Some(edit) => {
                let id = self.object(edit.object)?.mesh;
                let mesh = self.mesh(id)?;
                let dragged = match edit.mirror {
                    // Takes long with a fine mesh, and this is asked in every frame of a drag.
                    true => self.all_marked(edit, &Topology::of(mesh)),
                    false => Arc::clone(&edit.elements),
                };
                let mut moving = vec![false; mesh.point_count()];
                for point in points_of(&dragged, mesh) {
                    if let Some(mark) = moving.get_mut(point as usize) {
                        *mark = true;
                    }
                }
                Some((id, dragged, moving))
            }
            None => None,
        };
        let moving = match edited {
            Some(_) => BTreeSet::new(),
            None => self.moving(),
        };
        let mut fixed = vec![];
        for (id, object) in self.seen_objects() {
            if moving.contains(&id) || object.image.is_some() {
                continue;
            }
            let mut mesh = self.evaluated(id)?.mesh;
            let (dragged, marked) = match &edited {
                // Linked copies change together.
                Some((edited, dragged, moving)) if *edited == object.mesh => {
                    if rest == SnapRest::ComesAlong {
                        continue;
                    }
                    // The marks are those of the source, not of what effects make of it.
                    mesh = self.mesh(object.mesh)?;
                    (Some(Arc::clone(dragged)), moving.clone())
                }
                _ => (None, vec![]),
            };
            fixed.push(Fixed {
                space: LocalSpace::of(object as &Object),
                dragged,
                moving: marked,
                stretches: rest == SnapRest::Stretches,
                mesh,
            });
        }
        Ok(fixed)
    }
}

/// In rising order.
fn points_of(elements: &Elements, mesh: &MeshData) -> Vec<u32> {
    let mut points: Vec<u32> = match elements {
        Elements::Points(list) => return list.clone(),
        Elements::Edges(list) => list.iter().flatten().copied().collect(),
        Elements::Faces(list) => {
            let faces = list.iter().filter_map(|&face| mesh.face(face as usize));
            faces.flatten().copied().collect()
        }
    };
    points.sort_unstable();
    points.dedup();
    points
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arrange::Axis;
    use crate::command::Command;
    use crate::edit::{AxisSide, ElementKind, ExtrudeWay, SelectHow};
    use crate::modifiers::Modifier;
    use crate::session::Session;
    use crate::shapes::{Shape, cube, plane_grid};
    use crate::transform::Transform;

    const FLAT: Sight = Sight {
        eye: None,
        direction: [0.0, 1.0, 0.0],
        through: false,
    };

    /// Looks along +Y at (x, z), as from the front in the flat view.
    fn at(x: f64, z: f64) -> Ray {
        Ray {
            origin: [x, -10.0, z],
            direction: [0.0, 1.0, 0.0],
        }
    }

    /// Two cubes of 1 m standing on the ground, at x = 0 and x = 3. The first one is selected.
    fn two_cubes() -> (Document, [ObjectId; 2]) {
        let mut document = Document::default();
        let ids = [0.0, 3.0].map(|x| {
            let mesh = cube(1.0).unwrap();
            document.add_mesh_object("shape.cube", mesh, Transform::at([x, 0.0, 0.0]))
        });
        document.select([ids[0]].into());
        (document, ids)
    }

    fn find(document: &Document, ray: Ray, to: SnapTo) -> Option<[f64; 3]> {
        let rest = SnapRest::Stretches;
        document.snap_query(ray, to, 0.1, FLAT, rest).unwrap()
    }

    #[test]
    fn corners_of_what_stays_attract() {
        let (document, _) = two_cubes();
        let found = find(&document, at(2.55, 0.96), SnapTo::Corner);
        // The front one of the two that are seen at the same place.
        assert_eq!(found, Some([2.5, -0.5, 1.0]));
        assert_eq!(find(&document, at(3.0, 0.5), SnapTo::Corner), None);
        // Its own corners do not.
        assert_eq!(find(&document, at(0.5, 1.0), SnapTo::Corner), None);
    }

    #[test]
    fn effects_do_not_mix_up_what_is_dragged_while_editing() {
        let (document, ids) = two_cubes();
        let mut session = Session::new(document);
        // Cut in half and mirrored it has other points, with other numbers.
        let modifier = Modifier::Mirror {
            axis: Axis::X,
            keep: AxisSide::Negative,
            offset: 0.0,
        };
        let objects = vec![ids[0]];
        let (object, kind) = (ids[0], ElementKind::Points);
        let (elements, how) = (Elements::Points(vec![4, 5, 6, 7]), SelectHow::Replace);
        for command in [
            Command::AddModifier { objects, modifier },
            Command::StartEditing { object, kind },
            Command::SelectElements { elements, how },
        ] {
            session.execute(command).unwrap();
        }
        let find = |x, z| find(session.document(), at(x, z), SnapTo::Corner);
        for x in [-0.5, 0.5] {
            assert_eq!(find(x, 1.0), None);
            assert_eq!(find(x, 0.0), Some([x, -0.5, 0.0]));
        }
        // What the others show attracts, effects included.
        assert_eq!(find(2.5, 1.0), Some([2.5, -0.5, 1.0]));
    }

    #[test]
    fn hidden_corners_attract_only_if_one_can_look_through() {
        let (mut document, _) = two_cubes();
        // A smaller one behind the second.
        let small = cube(0.5).unwrap();
        document.add_mesh_object("shape.cube", small, Transform::at([3.0, 5.0, 0.0]));
        assert_eq!(find(&document, at(2.75, 0.5), SnapTo::Corner), None);
        let through = Sight {
            through: true,
            ..FLAT
        };
        let rest = SnapRest::Stretches;
        let found = document.snap_query(at(2.75, 0.5), SnapTo::Corner, 0.1, through, rest);
        assert_eq!(found.unwrap(), Some([2.75, 4.75, 0.5]));
        // The eye stands behind it, so nothing is in the way.
        let from_behind = Sight {
            eye: Some([3.0, 20.0, 0.5]),
            ..FLAT
        };
        let way = DVec3::new(2.75, 5.25, 0.5) - DVec3::new(3.0, 20.0, 0.5);
        let ray = Ray {
            origin: [3.0, 20.0, 0.5],
            direction: way.into(),
        };
        let found = document.snap_query(ray, SnapTo::Corner, 0.01, from_behind, rest);
        assert_eq!(found.unwrap(), Some([2.75, 5.25, 0.5]));
    }

    #[test]
    fn edges_attract_everywhere_and_most_in_their_middle() {
        let (document, _) = two_cubes();
        let found = find(&document, at(2.7, 1.04), SnapTo::Edge).unwrap();
        assert!(DVec3::from(found).abs_diff_eq(DVec3::new(2.7, -0.5, 1.0), 1e-6));
        let found = find(&document, at(2.96, 1.04), SnapTo::Edge);
        assert_eq!(found, Some([3.0, -0.5, 1.0]));
        assert_eq!(find(&document, at(3.0, 0.7), SnapTo::Edge), None);
    }

    #[test]
    fn faces_and_the_ground_carry_what_is_put_on_them() {
        let (document, _) = two_cubes();
        let from_above = |x: f64| Ray {
            origin: [x, 0.0, 9.0],
            direction: [0.0, 0.0, -2.0],
        };
        let found = find(&document, from_above(3.2), SnapTo::Face);
        assert_eq!(found, Some([3.2, 0.0, 1.0]));
        for x in [0.0, 7.0] {
            let found = find(&document, from_above(x), SnapTo::Face);
            assert_eq!(found, Some([x, 0.0, 0.0]));
        }
        assert_eq!(find(&document, at(7.0, 0.5), SnapTo::Face), None);
    }

    #[test]
    fn followers_move_along_and_hidden_objects_are_not_there() {
        let (mut document, [first, second]) = two_cubes();
        let (objects, to) = (vec![second], first);
        let corner = at(2.5, 1.0);
        let mut hidden = document.clone();
        let (objects, visible) = (objects, false);
        Command::SetVisible {
            objects: objects.clone(),
            visible,
        }
        .apply(&mut hidden)
        .unwrap();
        assert_eq!(find(&hidden, corner, SnapTo::Corner), None);
        Command::AttachObjects { objects, to }
            .apply(&mut document)
            .unwrap();
        document.select([first].into());
        assert_eq!(find(&document, corner, SnapTo::Corner), None);
    }

    #[test]
    fn parts_dock_at_other_parts_of_the_same_object() {
        let (mut document, [first, _]) = two_cubes();
        document.start_editing(first, ElementKind::Points).unwrap();
        let points = cube(1.0).unwrap();
        let number = |place: [f32; 3]| {
            let mut points = points.points().iter();
            points.position(|&point| point == place).unwrap() as u32
        };
        let top = number([-0.5, -0.5, 1.0]);
        Command::SelectElements {
            elements: Elements::Points(vec![top]),
            how: SelectHow::Replace,
        }
        .apply(&mut document)
        .unwrap();
        let far = [-9.0, 0.0, 0.0];
        let source = document.snap_source(far).unwrap();
        assert_eq!(source, Some([-0.5, -0.5, 1.0]));
        // Not itself, but its neighbour and the other cube.
        let found = find(&document, at(-0.5, 1.0), SnapTo::Corner);
        assert_eq!(found, Some([-0.5, 0.5, 1.0]));
        for (x, z) in [(0.5, 1.0), (2.5, 0.0)] {
            let found = find(&document, at(x, z), SnapTo::Corner);
            assert_eq!(found, Some([x, -0.5, z]));
        }
        let rest = SnapRest::ComesAlong;
        let others = |ray| document.snap_query(ray, SnapTo::Corner, 0.1, FLAT, rest);
        assert_eq!(others(at(0.5, 1.0)).unwrap(), None);
        assert!(others(at(2.5, 0.0)).unwrap().is_some());
    }

    /// Upright, and 3 m behind the middle.
    fn wall(side: f32, squares: u32) -> (MeshData, Transform) {
        let upright = Transform::at([0.0, 3.0, 0.5]).with_degrees([90.0, 0.0, 0.0]);
        (plane_grid(side, squares).unwrap(), upright.unwrap())
    }

    #[test]
    fn a_fine_mesh_behind_something_does_not_switch_the_magnet_off() {
        // From far away as in the flat view of the window, from near by, and in perspective.
        let eye = [0.0, -10.0, 0.5];
        let perspective = Sight {
            eye: Some(eye),
            ..FLAT
        };
        let towards = |x: f64, z: f64| Ray {
            origin: eye,
            direction: [x, 9.5, z - 0.5],
        };
        let far = |x: f64, z: f64| Ray {
            origin: [x, -1e6, z],
            direction: [0.0, 1.0, 0.0],
        };
        for squares in [20, 100] {
            let mut document = Document::default();
            let mesh = cube(1.0).unwrap();
            document.add_mesh_object("shape.cube", mesh, Transform::default());
            let (mesh, place) = wall(0.98, squares);
            document.add_mesh_object("shape.plane", mesh, place);
            for (x, z) in [(0.47, 0.97), (0.44, 0.94)] {
                for (ray, reach, sight) in [
                    (at(x, z), 0.1, FLAT),
                    (far(x, z), 0.1, FLAT),
                    (towards(x, z), 0.01, perspective),
                ] {
                    let found = |to| {
                        let rest = SnapRest::Stretches;
                        document.snap_query(ray, to, reach, sight, rest).unwrap()
                    };
                    assert_eq!(found(SnapTo::Corner), Some([0.5, -0.5, 1.0]));
                    let [_, y, _] = found(SnapTo::Edge).unwrap();
                    assert!((y + 0.5).abs() < 1e-6, "{squares} {x} {z}: {y}");
                }
            }
            // Where nothing but the hidden mesh is near, there is nothing to dock at.
            for ray in [at(0.0, 0.5), far(0.0, 0.5)] {
                assert_eq!(find(&document, ray, SnapTo::Corner), None);
                assert_eq!(find(&document, ray, SnapTo::Edge), None);
            }
        }
    }

    #[test]
    fn a_corner_is_found_through_the_faces_of_a_round_body_in_front() {
        // The other half of the ball is hidden by many faces, one behind the other.
        let ball = Shape::Sphere {
            radius: 0.5,
            segments: 64,
            rings: 48,
        };
        let mut document = Document::default();
        document.add_mesh_object("shape.sphere", ball.mesh().unwrap(), Transform::default());
        let (mesh, place) = wall(0.6, 60);
        document.add_mesh_object("shape.plane", mesh, place);
        for z in [0.3, 0.5, 0.7] {
            let [_, y, _] = find(&document, at(0.01, z), SnapTo::Corner).unwrap();
            assert!(y < 0.0, "{y} at a height of {z}");
        }
    }

    /// A round body of long thin sides before a very fine one, seen from slightly above.
    fn thin_sides_before_a_ball() -> (Document, impl Fn(f64) -> Ray, Sight) {
        let (radius, segments) = (1.0, 512);
        let body = Shape::Cylinder {
            radius,
            height: 4.0,
            segments,
        };
        let ball = Shape::Sphere {
            radius: 3.0,
            segments: 256,
            rings: 256,
        };
        let mut document = Document::default();
        let behind = Transform::at([0.0, 9.0, 0.0]);
        document.add_mesh_object("shape.cylinder", body.mesh().unwrap(), Transform::default());
        document.add_mesh_object("shape.sphere", ball.mesh().unwrap(), behind);
        let eye = [0.0, -20.0, 5.2];
        let towards = move |z: f64| Ray {
            origin: eye,
            direction: [0.0, 19.0, z - eye[2]],
        };
        let sight = Sight {
            eye: Some(eye),
            ..FLAT
        };
        (document, towards, sight)
    }

    #[test]
    fn a_rim_is_found_as_far_as_the_reach_goes_whatever_is_around_it() {
        let (document, towards, sight) = thin_sides_before_a_ball();
        let reach = 0.014;
        for part in [0.1, 0.3, 0.6, 0.8, 0.95] {
            let ray = towards(4.0 - part * reach * 19.0);
            let find = |to| {
                let found = document.snap_query(ray, to, reach, sight, SnapRest::Stretches);
                found.unwrap()
            };
            let [x, y, z] = find(SnapTo::Corner).expect("the rim");
            assert!(x.abs() < 0.01 && (y + 1.0).abs() < 1e-3, "{part}: {x} {y}");
            assert!((z - 4.0).abs() < 1e-6, "{part}: {z}");
            // On its front: the long edges of the sides are nearer than the rim.
            let [_, y, _] = find(SnapTo::Edge).expect("an edge");
            assert!((y + 1.0).abs() < 1e-3, "{part}: {y}");
        }
    }

    #[test]
    fn a_place_is_hidden_exactly_if_some_face_is_before_it() {
        let turned = |position, degrees| Transform::at(position).with_degrees(degrees).unwrap();
        let ball = Shape::Sphere {
            radius: 0.6,
            segments: 16,
            rings: 9,
        };
        let mut document = Document::default();
        for (mesh, place) in [
            (cube(1.0), turned([0.0, 0.0, 0.2], [20.0, 40.0, 75.0])),
            (ball.mesh(), turned([0.7, 1.5, 0.1], [10.0, 50.0, 5.0])),
            (
                plane_grid(4.0, 9),
                turned([0.2, 3.0, 0.4], [80.0, 7.0, 3.0]),
            ),
            // Goes on behind the nearer eye.
            (
                plane_grid(9.0, 2),
                turned([0.0, 0.0, -0.4], [3.0, 5.0, 0.0]),
            ),
        ] {
            document.add_mesh_object("shape.cube", mesh.unwrap(), place);
        }
        let rest = SnapRest::Stretches;
        let fixed = document.fixed(rest).unwrap();
        let places = fixed.iter().flat_map(|object| {
            let points = 0..object.mesh.point_count() as u32;
            points.map(|point| object.place(point))
        });
        let places: Vec<DVec3> = places.collect();
        let (mut found_at_once, mut found_later, mut hidden) = (0, 0, 0);
        for number in 0..400 {
            let (x, z) = (f64::from(number % 20) * 0.15, f64::from(number / 20) * 0.11);
            let aim = DVec3::new(x - 1.4, 0.3, z);
            for (eye, reach) in [
                (None, 0.25),
                (Some([0.13, -1.7, 0.6]), 0.12),
                (Some([2.1, -14.0, 7.3]), 0.02),
            ] {
                let origin = eye.map_or(aim + DVec3::new(-0.4, -10.0, 0.9), DVec3::from);
                let way = (aim - origin).normalize();
                // The same in the simplest way.
                let near = places.iter().filter_map(|&place| {
                    let along = (place - origin).dot(way);
                    let aside = (place - origin).reject_from_normalized(way).length();
                    let aside = eye.map_or(aside, |_| aside / along);
                    (along > 0.0 && aside <= reach).then_some((aside, along, place))
                });
                let mut near: Vec<(f64, f64, DVec3)> = near.collect();
                let step = |aside: f64| (aside / reach * 8.0).floor();
                near.sort_by(|a, b| step(a.0).total_cmp(&step(b.0)).then(a.1.total_cmp(&b.1)));
                let is_seen = |&(_, along, place): &(f64, f64, DVec3)| {
                    let (start, end) = match eye {
                        Some(_) => (origin, 1.0 - 1e-4),
                        None => (place - way * along, 1.0 - 1e-2 * reach / along),
                    };
                    first_of(&fixed, start, place - start, end).is_none()
                };
                let first = near.iter().position(is_seen);
                let expected = first.map(|first| near[first].2.to_array());

                let ray = Ray {
                    origin: origin.into(),
                    direction: way.into(),
                };
                let sight = Sight { eye, ..FLAT };
                let found = document.snap_query(ray, SnapTo::Corner, reach, sight, rest);
                assert_eq!(found, Ok(expected), "{aim} {eye:?}");
                match first {
                    Some(0) => found_at_once += 1,
                    Some(_) => found_later += 1,
                    None => hidden += near.len().min(1),
                }
            }
        }
        let all = [found_at_once, found_later, hidden];
        assert!(all.iter().all(|&count| count > 20), "{all:?}");
    }

    /// Run with `cargo test --release -p polyfinch-core -- --ignored --nocapture measure`.
    #[test]
    #[ignore = "only measures"]
    fn measure_the_magnet_with_100_000_triangles() {
        let ball = |segments, rings| {
            let radius = 0.5;
            Shape::Sphere {
                radius,
                segments,
                rings,
            }
        };
        let mut scenes = vec![];
        // Beside a corner in front, where all places are hidden, and by a wide reach.
        for (name, front, (x, z), reach) in [
            ("behind a cube, at its corner", cube(1.0), (0.44, 0.94), 0.1),
            ("behind a cube, in its middle", cube(1.0), (0.0, 0.5), 0.49),
            (
                "behind a rough ball",
                ball(24, 12).mesh(),
                (0.03, 0.53),
                0.3,
            ),
            (
                "behind a fine ball",
                ball(256, 200).mesh(),
                (0.01, 0.5),
                0.3,
            ),
        ] {
            let mut document = Document::default();
            document.add_mesh_object("shape.cube", front.unwrap(), Transform::default());
            let (mesh, place) = wall(0.98, 224);
            document.add_mesh_object("shape.plane", mesh, place);
            scenes.push((name, document, at(x, z), reach, FLAT));
        }
        let (document, towards, sight) = thin_sides_before_a_ball();
        scenes.push(("behind thin sides", document, towards(2.0), 0.014, sight));
        for (name, on) in [("while editing", false), ("with the mirror", true)] {
            let mut document = Document::default();
            let (mesh, place) = wall(0.98, 224);
            let id = document.add_mesh_object("shape.plane", mesh, place);
            document.start_editing(id, ElementKind::Faces).unwrap();
            let mut session = Session::new(document);
            if on {
                session.execute(Command::SetMirror { on }).unwrap();
            }
            choose(&mut session, Elements::Faces(vec![5]));
            scenes.push((name, session.document().clone(), at(0.1, 0.5), 0.05, FLAT));
        }
        for (name, document, ray, reach, sight) in scenes {
            for to in [SnapTo::Corner, SnapTo::Edge, SnapTo::Face] {
                let once = |_| {
                    let start = std::time::Instant::now();
                    let rest = SnapRest::Stretches;
                    let found = document.snap_query(ray, to, reach, sight, rest);
                    (start.elapsed(), found.unwrap())
                };
                let (took, found) = (0..5).map(once).min_by_key(|(took, _)| *took).unwrap();
                println!("{name}: {to:?} in {took:?}: {found:?}");
            }
        }
    }

    #[test]
    fn no_edge_within_reach_is_passed_over() {
        // Turned, so that its edges are seen at all angles.
        let turned = Transform::at([0.0, 0.0, 0.5]).with_degrees([20.0, 40.0, 75.0]);
        let mut document = Document::default();
        let id = document.add_mesh_object("shape.cube", cube(1.0).unwrap(), turned.unwrap());
        let object = document.object(id).unwrap();
        let mesh = document.mesh(object.mesh).unwrap();
        let space = LocalSpace::of(object);
        let ends = |[a, b]: [u32; 2]| {
            [a, b]
                .map(|end| space.point_out(DVec3::from(mesh.points()[end as usize].map(f64::from))))
        };
        let edges: Vec<_> = mesh.faces().flat_map(sides).map(ends).collect();
        let eye = [0.3, -4.0, 1.5];
        let (mut hits, mut misses) = (0, 0);
        for (x, z) in (0..40).flat_map(|x| (0..40).map(move |z| (x, z))) {
            let (x, z) = (f64::from(x) * 0.05 - 1.0, f64::from(z) * 0.05 - 0.5);
            let towards = Ray {
                origin: eye,
                direction: [x - eye[0], -eye[1], z - eye[2]],
            };
            for (ray, eye, reach) in [(at(x, z), None, 0.03), (towards, Some(eye), 0.008)] {
                let (origin, way) = (DVec3::from(ray.origin), DVec3::from(ray.direction));
                let way = way.normalize();
                let is_near = |&[a, b]: &[DVec3; 2]| {
                    let place = nearest_to_line(a, b, origin, way) - origin;
                    let aside = place.reject_from_normalized(way).length();
                    aside <= reach * eye.map_or(1.0, |_| place.dot(way))
                };
                let sight = Sight {
                    eye,
                    through: true,
                    ..FLAT
                };
                let rest = SnapRest::Stretches;
                let found = document.snap_query(ray, SnapTo::Edge, reach, sight, rest);
                let expected = edges.iter().any(is_near);
                assert_eq!(found.unwrap().is_some(), expected, "{x} {z} {eye:?}");
                *(if expected { &mut hits } else { &mut misses }) += 1;
            }
        }
        assert!(hits > 200 && misses > 200, "{hits} {misses}");
    }

    fn choose(session: &mut Session, elements: Elements) {
        let how = SelectHow::Replace;
        let select = Command::SelectElements { elements, how };
        session.execute(select).unwrap();
    }

    /// The first cube with its top selected.
    fn top_of_a_cube() -> Session {
        let (mut document, [first, _]) = two_cubes();
        document.start_editing(first, ElementKind::Faces).unwrap();
        let mesh = cube(1.0).unwrap();
        let points = mesh.points();
        let is_top = |face: &[u32]| face.iter().all(|&it| points[it as usize][2] == 1.0);
        let top = mesh.faces().position(is_top).unwrap() as u32;
        let mut session = Session::new(document);
        choose(&mut session, Elements::Faces(vec![top]));
        session
    }

    #[test]
    fn what_is_pulled_out_is_not_held_back_where_it_began() {
        let mut session = top_of_a_cube();
        let dock = |session: &Session, ray, to| {
            let settled = session.settled();
            settled.snap_query(ray, to, 0.1, FLAT, SnapRest::Stays)
        };
        for (what, x) in [(SnapTo::Corner, 0.5), (SnapTo::Edge, 0.0)] {
            // The pointer stands still, 5 cm above where the drag began.
            for _ in 0..4 {
                assert_eq!(dock(&session, at(x, 1.05), what), Ok(None));
                let pull = Command::ExtrudeElements {
                    distance: 0.05,
                    way: ExtrudeWay::Together,
                    direction: None,
                };
                session.preview(pull).unwrap();
            }
            // Other corners attract as before, also those that the object has itself.
            let found = dock(&session, at(2.5, 1.0), SnapTo::Corner);
            assert_eq!(found, Ok(Some([2.5, -0.5, 1.0])));
            let found = dock(&session, at(0.5, 0.0), SnapTo::Corner);
            assert_eq!(found, Ok(Some([0.5, -0.5, 0.0])));
            session.commit();
            let size = session.document().objects().next().unwrap();
            let mesh = session.document().mesh(size.1.mesh).unwrap();
            assert!((mesh.bounds().unwrap().max[2] - 1.05).abs() < 1e-6);
            session.undo().unwrap();
        }
    }

    #[test]
    fn what_is_pulled_out_leaves_the_faces_around_it_in_place() {
        let session = top_of_a_cube();
        let from_above = |x: f64| Ray {
            origin: [x, 0.0, 9.0],
            direction: [0.0, 0.0, -1.0],
        };
        let find = |document: &Document, ray, to, rest| {
            document.snap_query(ray, to, 0.1, FLAT, rest).unwrap()
        };
        let document = session.document();
        // The front of the cube, one of whose edges is pulled out.
        let front = Some([0.0, -0.5, 0.5]);
        let ray = at(0.0, 0.5);
        assert_eq!(find(document, ray, SnapTo::Face, SnapRest::Stays), front);
        assert_eq!(find(document, ray, SnapTo::Face, SnapRest::Stretches), None);
        // Not what lies below the face that the hand still is on.
        assert_eq!(
            find(document, from_above(0.0), SnapTo::Face, SnapRest::Stays),
            None
        );
        let found = find(document, from_above(3.0), SnapTo::Face, SnapRest::Stays);
        assert_eq!(found, Some([3.0, 0.0, 1.0]));

        // The front hides what is behind it while the top is pulled out, but not if it stretches.
        let mut document = document.clone();
        let place = Transform::at([0.0, 3.0, 0.4]);
        document.add_mesh_object("shape.cube", cube(0.2).unwrap(), place);
        let ray = at(0.1, 0.6);
        assert_eq!(find(&document, ray, SnapTo::Corner, SnapRest::Stays), None);
        assert!(find(&document, ray, SnapTo::Corner, SnapRest::Stretches).is_some());
    }

    #[test]
    fn faces_between_two_that_are_pulled_out_can_be_docked_at() {
        let mesh = cube(1.0).unwrap();
        // The face on the far side of an axis, and the one opposite.
        let face = |axis: usize, at: f32| {
            let is_there = |face: &[u32]| {
                let mut points = face.iter().map(|&point| mesh.points()[point as usize]);
                points.all(|point| point[axis] == at)
            };
            mesh.faces().position(is_there).unwrap() as u32
        };
        let sorted = |mut faces: Vec<u32>| {
            faces.sort_unstable();
            faces
        };
        let on = |session: &Session, ray: Ray| {
            let settled = session.settled();
            settled.snap_query(ray, SnapTo::Face, 0.1, FLAT, SnapRest::Stays)
        };
        let from_above = Ray {
            origin: [0.0, 0.0, 9.0],
            direction: [0.0, 0.0, -1.0],
        };
        let from_the_side = |x: f64| Ray {
            origin: [x, 0.0, 0.5],
            direction: [-x, 0.0, 0.0],
        };
        let front = Ok(Some([0.0, -0.5, 0.5]));
        let mut session = top_of_a_cube();
        choose(
            &mut session,
            Elements::Faces(sorted(vec![face(2, 0.0), face(2, 1.0)])),
        );
        assert_eq!(on(&session, at(0.0, 0.5)), front);
        assert_eq!(on(&session, from_above), Ok(None));

        // One side is selected, and the mirror pulls the other one out as well.
        let mut session = top_of_a_cube();
        session.execute(Command::SetMirror { on: true }).unwrap();
        choose(&mut session, Elements::Faces(vec![face(0, 0.5)]));
        assert_eq!(on(&session, at(0.0, 0.5)), front);
        assert_eq!(on(&session, from_above), Ok(Some([0.0, 0.0, 1.0])));
        for x in [2.0, -2.0] {
            assert_eq!(on(&session, from_the_side(x)), Ok(None));
        }

        // Points and edges take a face along if they are all around it.
        let kinds = [ElementKind::Points, ElementKind::Edges];
        for kind in kinds {
            let mut session = top_of_a_cube();
            session.execute(Command::SelectKind { kind }).unwrap();
            assert_eq!(on(&session, from_above), Ok(None), "{kind:?}");
            assert_eq!(on(&session, at(0.0, 0.5)), front, "{kind:?}");
        }
    }

    #[test]
    fn the_ground_seen_from_its_side_attracts_nothing() {
        let (document, _) = two_cubes();
        let down = |slope: f64| Ray {
            origin: [-20.0, -10.0, 1.0],
            direction: [0.0, 1.0, -slope],
        };
        let [_, y, z] = find(&document, down(0.2), SnapTo::Face).unwrap();
        assert!((y + 5.0).abs() < 1e-9 && z.abs() < 1e-9);
        // It would be 490 m away.
        assert_eq!(find(&document, down(0.002), SnapTo::Face), None);
        // A face there is seen well.
        let ray = Ray {
            origin: [3.0, -10.0, 0.5],
            direction: [0.0, 1.0, -0.002],
        };
        assert!(find(&document, ray, SnapTo::Face).is_some());
    }

    #[test]
    fn the_nearest_own_corner_docks() {
        let (mut document, _) = two_cubes();
        let source = document.snap_source([0.4, -0.5, 0.9]).unwrap();
        assert_eq!(source, Some([0.5, -0.5, 1.0]));
        document.select(BTreeSet::new());
        assert_eq!(document.snap_source([0.0; 3]).unwrap(), None);
    }

    #[test]
    fn nonsense_finds_nothing() {
        let (document, _) = two_cubes();
        for value in [f64::NAN, f64::INFINITY, 0.0] {
            let ray = Ray {
                origin: [value, value, value],
                direction: [value, 0.0, 0.0],
            };
            for to in [SnapTo::Corner, SnapTo::Edge, SnapTo::Face] {
                let rest = SnapRest::Stretches;
                assert_eq!(document.snap_query(ray, to, 0.0, FLAT, rest).unwrap(), None);
            }
        }
    }
}
