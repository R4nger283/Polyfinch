//! Which points, edges and faces are under the pointer or inside a selection box. What the object
//! itself hides cannot be selected, unless the user looks through it.

use std::ops::Range;

use glam::{DVec2, DVec3};
use serde::{Deserialize, Serialize};

use super::beam::Beam;
use super::space::{Space, area_normal, exact};
use super::topology::Topology;
use super::{ElementKind, Elements};
use crate::boxes::{BoxTree, around};
use crate::document::Document;
use crate::error::CoreError;
use crate::mesh::{MeshData, sides};
use crate::picking::{Line, Plane, Ray, face_distance, first_face, side_planes};
use crate::screen::nearest_on;

/// How the user looks at the scene.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct Sight {
    /// `null` in the flat view, where all lines of sight run in the same direction.
    pub eye: Option<[f64; 3]>,
    /// Where the camera looks.
    pub direction: [f64; 3],
    /// Whether the object can be seen through, as a wire frame or an X-ray picture.
    pub through: bool,
}

/// What `Document::element_query` has found.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct ElementHit {
    /// Exactly one, or a whole line or row from `loop_query`.
    pub elements: Elements,
    /// Whether all of it is selected already.
    pub selected: bool,
    /// With mirror editing something may be selected only as a mirror image. This is whether it
    /// is selected itself, and follows the hand.
    pub leads: bool,
    /// The place that the line of sight comes nearest to, in the world.
    pub place: [f64; 3],
}

/// The points of an edge, and a place on it in the world.
type EdgePlace = ([u32; 2], [f64; 3]);

impl Document {
    /// The element of the edited object nearest to a line of sight. `reach` says how far away
    /// from it a point or an edge may be: in metres in the flat view, otherwise for every metre
    /// of distance from the eye.
    pub fn element_query(
        &self,
        ray: Ray,
        kind: ElementKind,
        reach: f64,
        sight: Sight,
    ) -> Result<Option<ElementHit>, CoreError> {
        let edit = self.editing()?;
        let object = self.object(edit.object)?;
        let mesh = self.mesh(object.mesh)?;
        let hit = |elements: Elements, place: DVec3| {
            let leads = edit.elements.has_all(&elements);
            // Finding the mirror images takes far longer than all the rest.
            let is_image = || {
                let topology = Topology::of(mesh);
                self.all_marked(edit, &topology).has_all(&elements)
            };
            let may_be_image = edit.mirror && !edit.elements.is_empty() && !leads;
            ElementHit {
                leads,
                selected: leads || may_be_image && edit.elements.kind() == kind && is_image(),
                elements,
                place: place.into(),
            }
        };
        let space = Space::of(object.transform);
        let origin = DVec3::from(ray.origin);
        let Some(direction) = DVec3::from(ray.direction).try_normalize() else {
            return Ok(None);
        };
        if kind == ElementKind::Faces {
            let line = Line {
                origin: space.to_local_exact(origin),
                direction: space.shift(direction),
            };
            let found = first_face(mesh, line, f64::INFINITY);
            return Ok(found.map(|(distance, face)| {
                hit(Elements::Faces(vec![face]), origin + direction * distance)
            }));
        }

        let Some(beam) = Beam::new(mesh, space, ray, reach, sight) else {
            return Ok(None);
        };
        Ok(match kind {
            ElementKind::Points => {
                let found = beam.point();
                found.map(|(point, place)| hit(Elements::Points(vec![point]), place))
            }
            _ => {
                let found = beam.edge();
                found.map(|(ends, place)| hit(Elements::Edges(vec![ends]), place))
            }
        })
    }

    /// The edge under the pointer or right beside it, and the nearest place on it.
    pub(super) fn edge_within_reach(
        &self,
        ray: Ray,
        reach: f64,
        sight: Sight,
    ) -> Result<Option<EdgePlace>, CoreError> {
        let hit = self.element_query(ray, ElementKind::Edges, reach, sight)?;
        Ok(hit.and_then(|hit| match hit.elements {
            Elements::Edges(edges) => Some((*edges.first()?, hit.place)),
            _ => None,
        }))
    }

    /// The same, but in the middle of a face the nearest of its edges.
    pub(super) fn edge_meant(
        &self,
        ray: Ray,
        reach: f64,
        sight: Sight,
    ) -> Result<Option<EdgePlace>, CoreError> {
        let hit = self.element_query(ray, ElementKind::Faces, reach, sight)?;
        let Some(Elements::Faces(faces)) = hit.map(|hit| hit.elements) else {
            return self.edge_within_reach(ray, reach, sight);
        };
        let object = self.object(self.editing()?.object)?;
        let (mesh, space) = (self.mesh(object.mesh)?, Space::of(object.transform));
        let around = faces.first().and_then(|&face| mesh.face(face as usize));
        let origin = DVec3::from(ray.origin);
        let direction = DVec3::from(ray.direction).normalize_or_zero();
        let near = sides(around.unwrap_or_default()).map(|ends| {
            let [a, b] = ends.map(|point| space.to_world(mesh.points()[point as usize]));
            let place = nearest_to_line(a, b, origin, direction);
            let away = (place - origin).reject_from_normalized(direction).length();
            let along = match sight.eye {
                Some(_) => (place - origin).dot(direction).max(f64::MIN_POSITIVE),
                None => 1.0,
            };
            (away / along, ends, place)
        });
        let nearest = near.min_by(|a, b| a.0.total_cmp(&b.0));
        Ok(nearest.map(|(_, ends, place)| (ends, place.into())))
    }

    /// The elements of the edited object between the four lines of sight through the corners of
    /// a box on the screen, given in order around it: points, edges with both ends, and faces
    /// whose middle lies in there.
    pub fn elements_in_box(
        &self,
        corners: [Ray; 4],
        kind: ElementKind,
        sight: Sight,
    ) -> Result<Elements, CoreError> {
        let object = self.object(self.editing()?.object)?;
        let mesh = self.mesh(object.mesh)?;
        let space = Space::of(object.transform);
        let Some(planes) = side_planes(corners) else {
            return Ok(Elements::none(kind));
        };
        let is_inside = |place: DVec3| {
            planes
                .iter()
                .all(|plane: &Plane| plane.height(place) >= 0.0)
        };
        let places: Vec<_> = mesh
            .points()
            .iter()
            .map(|&point| space.to_world(point))
            .collect();
        let place = |point: &u32| places[*point as usize];
        let topology = Topology::of(mesh);
        let blinds = Blinds::new(&topology, space, sight);
        let shows = |(index, place): &(u32, DVec3)| blinds.shows(kind, *index, *place);
        let indices = |found: Vec<(u32, DVec3)>| {
            let seen = found.into_iter().filter(shows);
            seen.map(|(index, _)| index).collect::<Vec<_>>()
        };
        Ok(match kind {
            ElementKind::Points => {
                let points = (0..).zip(places.iter().copied());
                Elements::Points(indices(points.filter(|(_, it)| is_inside(*it)).collect()))
            }
            ElementKind::Edges => {
                let inside = (0..).zip(topology.edges()).filter_map(|(edge, ends)| {
                    let [a, b] = [place(&ends[0]), place(&ends[1])];
                    (is_inside(a) && is_inside(b)).then(|| (edge, a.midpoint(b)))
                });
                let edges = indices(inside.collect()).into_iter();
                Elements::Edges(edges.map(|edge| topology.ends(edge)).collect())
            }
            ElementKind::Faces => {
                let inside = (0..).zip(mesh.faces()).filter_map(|(face, corners)| {
                    let middle = corners.iter().map(place).sum::<DVec3>() / corners.len() as f64;
                    is_inside(middle).then_some((face, middle))
                });
                Elements::Faces(indices(inside.collect()))
            }
        })
    }
}

/// The place between `a` and `b` that comes nearest to a line.
pub(crate) fn nearest_to_line(a: DVec3, b: DVec3, origin: DVec3, direction: DVec3) -> DVec3 {
    let across = |place: DVec3| (place - origin).reject_from_normalized(direction);
    let (start, way) = (across(a), across(b) - across(a));
    let length = way.length_squared();
    if length == 0.0 {
        return a;
    }
    a.lerp(b, (-start.dot(way) / length).clamp(0.0, 1.0))
}

/// What the faces of the object hide from the user.
pub(super) struct Blinds<'a> {
    topology: &'a Topology<'a>,
    shade: Shade,
}

/// The same without the mesh, which every question brings along, so that it can be kept.
pub(super) struct Shade {
    space: Space,
    sight: Sight,
    /// `None` if one can look through.
    tree: Option<Tree>,
    /// Faces nearer to a place than this touch it, for example because the same point is there
    /// twice.
    touching: f64,
    /// A line that comes nearer than this to the rim of a face goes along it.
    rim: f64,
}

impl<'a> Blinds<'a> {
    pub(super) fn new(topology: &'a Topology<'a>, space: Space, sight: Sight) -> Self {
        Self {
            topology,
            shade: Shade::new(topology.mesh, space, sight),
        }
    }

    pub(super) fn shows(&self, kind: ElementKind, index: u32, place: DVec3) -> bool {
        let element = match kind {
            ElementKind::Points => Own::Points([index, index]),
            ElementKind::Edges => Own::Points(self.topology.ends(index)),
            ElementKind::Faces => Own::Face(index),
        };
        self.shade.shows(self.topology.mesh, element, place)
    }
}

/// A place in a face so far from a corner towards the middle is no longer on its rim.
const INSIDE: f64 = 1e-3;
/// How far from an element towards the middle of a face one looks when it lies exactly behind the
/// rim of something else.
const ASIDE: f64 = 1e-2;
/// How much of what still touches is still the rim.
const RIM: f64 = 0.1;
/// The sine of the angle below which a face is seen from the side, like a sheet of paper.
const EDGE_ON: f64 = 1e-5;

/// Which faces an element belongs to: those with both points (twice the same for a single one),
/// or itself.
#[derive(Clone, Copy)]
pub(super) enum Own {
    Points([u32; 2]),
    Face(u32),
}

impl Own {
    fn has(self, mesh: &MeshData, face: u32) -> bool {
        match self {
            Self::Points(ends) => {
                let around = mesh.face(face as usize).unwrap_or_default();
                ends.iter().all(|end| around.contains(end))
            }
            Self::Face(own) => face == own,
        }
    }
}

impl Shade {
    pub(super) fn new(mesh: &MeshData, space: Space, sight: Sight) -> Self {
        let touching = touching(mesh);
        let rim = touching * RIM;
        Self {
            space,
            sight,
            tree: (!sight.through).then(|| Tree::new(mesh, rim)),
            touching,
            rim,
        }
    }

    /// The same faces, looked at from somewhere else.
    pub(super) fn seen_from(self, mesh: &MeshData, space: Space, sight: Sight) -> Self {
        let tree = self.tree.filter(|_| !sight.through);
        match tree {
            Some(_) => Self {
                space,
                sight,
                tree,
                ..self
            },
            None => Self::new(mesh, space, sight),
        }
    }

    /// Looks from the place to the eye. The faces to which the element belongs do not hide it.
    pub(super) fn shows(&self, mesh: &MeshData, element: Own, place: DVec3) -> bool {
        let Some(tree) = &self.tree else {
            return true;
        };
        let (line, range) = line_to_eye(self.space, self.sight, place, self.touching);
        match tree.look(mesh, &line, &range, self.rim, element) {
            Met::Nothing => true,
            Met::Face => false,
            Met::Rims(rims, sides) => self.shows_aside(tree, mesh, element, &line, &rims, &sides),
        }
    }

    /// Straight from above, the corners of a cube lie exactly behind each other, and whether a
    /// line still meets the face there is up to the rounding. So this looks a little beside the
    /// place, on the faces to which the element belongs. What belongs to none is on the rim itself,
    /// in plain sight.
    fn shows_aside(
        &self,
        tree: &Tree,
        mesh: &MeshData,
        element: Own,
        line: &Line,
        rims: &[u32],
        sides: &Sides,
    ) -> bool {
        let mut corners = vec![];
        let mut shows = |face: u32, towards: DVec3| {
            let place = line.origin.lerp(towards, ASIDE);
            let place = self.space.to_world_exact(place);
            let (line, range) = line_to_eye(self.space, self.sight, place, self.touching);
            // Nearly always it is one of the faces around the rim that hides the place, and they
            // are known already: looking for them again takes most of the time.
            let mut is_hidden =
                |other: &u32| *other != face && meets(mesh, &line, &range, *other, &mut corners);
            !rims.iter().any(&mut is_hidden)
                && !tree.is_hit(mesh, &line, &range, |other| other == face)
        };
        let mut is_open = |&face: &u32| {
            let around = mesh.face(face as usize).unwrap_or_default();
            let mut corners = around.iter().map(|&at| exact(mesh.points()[at as usize]));
            match element {
                Own::Points(_) => shows(face, corners.sum::<DVec3>() / around.len() as f64),
                Own::Face(_) => corners.any(|corner| shows(face, corner)),
            }
        };
        sides.is_alone || sides.open.iter().any(&mut is_open)
    }

    /// For each point a face on which it can be seen if nothing is in front of it: rather one that
    /// is turned to the eye than one seen from behind. None if all of them are seen from the side.
    /// Empty if one can look through.
    pub(super) fn faces_shown(&self, mesh: &MeshData) -> Vec<Option<u32>> {
        if self.tree.is_none() {
            return vec![];
        }
        let eye = self
            .sight
            .eye
            .map(|eye| self.space.to_local_exact(eye.into()));
        let back = -self.space.shift(self.sight.direction.into());
        let mut shown = vec![None; mesh.point_count()];
        let mut is_front = vec![false; mesh.point_count()];
        let mut places = vec![];
        for (number, face) in (0..).zip(mesh.faces()) {
            places.clear();
            places.extend(face.iter().map(|&at| exact(mesh.points()[at as usize])));
            let to_eye = eye.map_or(back, |eye| eye - places[0]);
            let normal = area_normal(&places);
            let turn = normal.dot(to_eye);
            if turn.abs() <= normal.length() * to_eye.length() * EDGE_ON {
                continue;
            }
            for &point in face {
                let point = point as usize;
                if shown[point].is_none() || turn > 0.0 && !is_front[point] {
                    shown[point] = Some(number);
                    is_front[point] = turn > 0.0;
                }
            }
        }
        shown
    }

    /// Whether a face can be seen right beside one of its corners. That is clear also where
    /// corners and edges lie exactly behind each other, like those of a cube seen from above.
    pub(super) fn shows_beside(&self, mesh: &MeshData, face: u32, corner: u32) -> bool {
        let place = |point: u32| exact(mesh.points()[point as usize]);
        let corners = mesh.face(face as usize).unwrap_or_default();
        let sum: DVec3 = corners.iter().map(|&point| place(point)).sum();
        let inside = place(corner).lerp(sum / corners.len() as f64, INSIDE);
        self.shows(mesh, Own::Face(face), self.space.to_world_exact(inside))
    }
}

/// Faces nearer to a place than this touch it, for example because the same point is there twice.
pub(super) fn touching(mesh: &MeshData) -> f64 {
    let size = mesh.bounds().unwrap_or_default().size();
    f64::from(size.into_iter().fold(0.0, f32::max)) * 1e-5
}

/// The line from a place to the eye in the object's own space, and the part of it on which a face
/// hides the place.
pub(super) fn line_to_eye(
    space: Space,
    sight: Sight,
    place: DVec3,
    touching: f64,
) -> (Line, Range<f64>) {
    let to_eye = match sight.eye {
        Some(eye) => DVec3::from(eye) - place,
        None => -DVec3::from(sight.direction),
    };
    let line = Line {
        origin: space.to_local_exact(place),
        direction: space.shift(to_eye),
    };
    let end = match sight.eye {
        Some(_) => 1.0,
        None => f64::INFINITY,
    };
    let start = touching / line.direction.length().max(f64::MIN_POSITIVE);
    (line, start..end)
}

/// What a line from a place to the eye comes by.
enum Met {
    Nothing,
    /// It only goes along the rims of these faces.
    Rims(Vec<u32>, Sides),
    Face,
}

/// The faces to which an element belongs, at a place where a line goes by.
struct Sides {
    /// It belongs to none.
    is_alone: bool,
    /// Those that are not seen exactly from the side.
    open: Vec<u32>,
}

/// The faces of a mesh, for lines that look for them.
struct Tree(BoxTree);

impl Tree {
    /// Also finds lines that go by not farther than `slack` away.
    fn new(mesh: &MeshData, slack: f64) -> Self {
        let place = |&point: &u32| exact(mesh.points()[point as usize]);
        let boxes = mesh.faces().map(|face| {
            let (min, max) = around(face.iter().map(place));
            (min - slack, max + slack)
        });
        Self(BoxTree::of(&boxes.collect::<Vec<_>>()))
    }

    fn sides(&self, mesh: &MeshData, line: &Line, element: Own) -> Sides {
        let (mut is_alone, mut open, mut corners) = (true, vec![], vec![]);
        self.0.for_each_near((line.origin, line.origin), |face| {
            if !element.has(mesh, face) {
                return;
            }
            is_alone = false;
            corners.clear();
            let around = mesh.face(face as usize).unwrap_or_default().iter();
            corners.extend(around.map(|&at| exact(mesh.points()[at as usize])));
            let normal = area_normal(&corners);
            let turn = normal.dot(line.direction).abs();
            if turn > normal.length() * line.direction.length() * EDGE_ON {
                open.push(face);
            }
        });
        Sides { is_alone, open }
    }

    /// What the line meets apart from the faces to which the element belongs.
    fn look(
        &self,
        mesh: &MeshData,
        line: &Line,
        range: &Range<f64>,
        rim: f64,
        element: Own,
    ) -> Met {
        let Some(direction) = line.direction.try_normalize() else {
            return Met::Nothing;
        };
        let across = direction.any_orthonormal_pair();
        let length_squared = line.direction.length_squared();
        let (mut corners, mut spots, mut rims) = (vec![], vec![], vec![]);
        let mut sides: Option<Sides> = None;
        let is_hidden = self.0.any_along(line, range, |face| {
            corners.clear();
            let points = mesh.face(face as usize).unwrap_or_default().iter();
            corners.extend(points.map(|&p| exact(mesh.points()[p as usize]) - line.origin));
            spots.clear();
            spots.extend(corners.iter().map(|corner| {
                let spot = DVec2::new(corner.dot(across.0), corner.dot(across.1));
                (spot, corner.dot(line.direction) / length_squared)
            }));
            if goes_by(&spots, rim) {
                return false;
            }
            if let Some(distance) = distance_at_rim(&spots, range, rim) {
                if !range.contains(&distance) || element.has(mesh, face) {
                    return false;
                }
                rims.push(face);
                // Nothing beside the place is seen either if it is all seen from the side.
                let sides = sides.get_or_insert_with(|| self.sides(mesh, line, element));
                return !sides.is_alone && sides.open.is_empty();
            }
            let distance = face_distance(&corners, line.direction, across);
            distance.is_some_and(|distance| range.contains(&distance)) && !element.has(mesh, face)
        });
        match sides {
            _ if is_hidden => Met::Face,
            Some(sides) => Met::Rims(rims, sides),
            None => Met::Nothing,
        }
    }

    /// Whether the line meets a face that does not count as its own.
    fn is_hit(
        &self,
        mesh: &MeshData,
        line: &Line,
        range: &Range<f64>,
        is_own: impl Fn(u32) -> bool,
    ) -> bool {
        let mut corners = vec![];
        self.0.any_along(line, range, |face| {
            meets(mesh, line, range, face, &mut corners) && !is_own(face)
        })
    }
}

/// Whether the line meets this face within the range. `corners` is only room to work in.
fn meets(
    mesh: &MeshData,
    line: &Line,
    range: &Range<f64>,
    face: u32,
    corners: &mut Vec<DVec3>,
) -> bool {
    let Some(direction) = line.direction.try_normalize() else {
        return false;
    };
    let across = direction.any_orthonormal_pair();
    corners.clear();
    let points = mesh.face(face as usize).unwrap_or_default().iter();
    corners.extend(points.map(|&p| exact(mesh.points()[p as usize]) - line.origin));
    let distance = face_distance(corners, line.direction, across);
    distance.is_some_and(|distance| range.contains(&distance))
}

/// A corner as somebody sees it who looks along a line, with the line at (0, 0), and how far along
/// it the corner is.
type Spot = (DVec2, f64);

/// Whether all corners are on one side of the line, so that it cannot meet the face.
fn goes_by(spots: &[Spot], rim: f64) -> bool {
    let places = || spots.iter().map(|(place, _)| *place);
    [DVec2::X, DVec2::Y, DVec2::NEG_X, DVec2::NEG_Y]
        .iter()
        .any(|side| places().all(|place| place.dot(*side) > rim))
}

/// How far along the line it goes by the rim of a face, if it does; rather a place in the range
/// than another one.
fn distance_at_rim(spots: &[Spot], range: &Range<f64>, rim: f64) -> Option<f64> {
    let next = spots.iter().cycle().skip(1);
    let mut found = None;
    for (&(a, from), &(b, to)) in spots.iter().zip(next) {
        let share = nearest_on(a, b, DVec2::ZERO);
        if a.lerp(b, share).length() > rim {
            continue;
        }
        let distance = from + (to - from) * share;
        found = Some(distance);
        if range.contains(&distance) {
            break;
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::Command;
    use crate::edit::SelectHow;
    use crate::shapes::{Shape, cube};
    use crate::transform::Transform;

    fn editing(mesh: MeshData, transform: Transform) -> Document {
        let mut document = Document::default();
        let object = document.add_mesh_object("shape.cube", mesh, transform);
        let started = document.start_editing(object, ElementKind::Points);
        started.unwrap();
        document
    }

    fn look(from: [f64; 3], at: [f64; 3]) -> Ray {
        Ray {
            origin: from,
            direction: (DVec3::from(at) - DVec3::from(from)).into(),
        }
    }

    fn sight(eye: [f64; 3], through: bool) -> Sight {
        Sight {
            eye: Some(eye),
            direction: (-DVec3::from(eye)).into(),
            through,
        }
    }

    const EYE: [f64; 3] = [3.0, -4.0, 3.0];

    #[test]
    fn the_nearest_element_is_found_but_not_a_hidden_one() {
        let document = editing(cube(1.0).unwrap(), Transform::default());
        let find = |at: [f64; 3], kind, through| {
            let found = document.element_query(look(EYE, at), kind, 0.02, sight(EYE, through));
            found.unwrap().map(|hit| hit.elements)
        };
        let points = ElementKind::Points;
        // A little beside the corner in front.
        let front = find([0.51, -0.5, 0.99], points, false);
        assert_eq!(front, Some(Elements::Points(vec![5])));
        assert_eq!(find([0.0, 0.0, 1.0], points, false), None);
        // The corner behind can only be reached through the cube.
        assert_eq!(find([-0.5, 0.5, 0.0], points, false), None);
        let behind = find([-0.5, 0.5, 0.0], points, true);
        assert_eq!(behind, Some(Elements::Points(vec![3])));

        let edges = ElementKind::Edges;
        let edge = find([0.1, -0.5, 1.0], edges, false);
        assert_eq!(edge, Some(Elements::Edges(vec![[4, 5]])));
        let edge = find([-0.5, 0.5, 0.2], edges, false);
        assert_eq!(edge, None);
        let faces = ElementKind::Faces;
        let face = find([0.1, 0.1, 1.0], faces, false);
        assert_eq!(face, Some(Elements::Faces(vec![1])));
        assert_eq!(find([5.0, 5.0, 1.0], faces, false), None);
    }

    #[test]
    fn a_hit_says_where_it_is_and_whether_it_is_selected() {
        let transform = Transform {
            position: [1.0, 0.0, 0.0],
            scale: [2.0, 1.0, 1.0],
            ..Transform::default()
        };
        let mut document = editing(cube(1.0).unwrap(), transform);
        let find = |document: &Document, at, kind| {
            let ray = look(EYE, at);
            let hit = document.element_query(ray, kind, 0.02, sight(EYE, false));
            hit.unwrap().unwrap()
        };
        let top = [0.4, 0.1, 1.0];
        let hit = find(&document, top, ElementKind::Faces);
        assert!(!hit.selected);
        assert!((DVec3::from(hit.place) - DVec3::from(top)).length() < 1e-9);
        let choice = Command::SelectElements {
            elements: Elements::Faces(vec![1, 3]),
            how: SelectHow::Replace,
        };
        choice.apply(&mut document).unwrap();
        assert!(find(&document, top, ElementKind::Faces).selected);
        let edge = find(&document, [0.4, -0.49, 1.0], ElementKind::Edges);
        assert!(!edge.selected, "of another kind");
        assert!((edge.place[1] + 0.5).abs() < 1e-9);
    }

    /// Four lines of sight around a square with this half side, looking at the origin.
    fn around(half: f64) -> [Ray; 4] {
        let ahead = -DVec3::from(EYE).normalize();
        let right = ahead.cross(DVec3::Z).normalize();
        let up = right.cross(ahead);
        let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
        corners.map(|(x, y)| look(EYE, ((right * x + up * y) * half).into()))
    }

    #[test]
    fn a_box_takes_what_can_be_seen() {
        let transform = Transform {
            scale: [1.0, 2.0, 0.5],
            ..Transform::default()
        };
        let document = editing(cube(1.0).unwrap(), transform);
        let count = |kind, through, half| {
            let found = document.elements_in_box(around(half), kind, sight(EYE, through));
            found.unwrap().len()
        };
        // From a corner one point is hidden, with the three edges and three faces at it.
        assert_eq!(count(ElementKind::Points, false, 3.0), 7);
        assert_eq!(count(ElementKind::Edges, false, 3.0), 9);
        assert_eq!(count(ElementKind::Faces, false, 3.0), 3);
        assert_eq!(count(ElementKind::Points, true, 3.0), 8);
        assert_eq!(count(ElementKind::Edges, true, 3.0), 12);
        assert_eq!(count(ElementKind::Faces, true, 3.0), 6);
        assert_eq!(count(ElementKind::Points, true, 0.01), 0);
    }

    #[test]
    fn a_hollow_hides_its_own_inside() {
        // Seen from above, the hole of a ring shows no points of the outer wall, and the flat
        // view agrees with the eye far away.
        let ring = Shape::Torus {
            radius: 1.0,
            tube_radius: 0.3,
            segments: 24,
            tube_segments: 12,
        };
        let document = editing(ring.mesh().unwrap(), Transform::default());
        let eye = [0.0, 0.0, 1e5];
        let down = [0.0, 0.0, -1.0];
        let box_at = |half: f64| {
            let corners = [[-half, -half], [half, -half], [half, half], [-half, half]];
            corners.map(|[x, y]| Ray {
                origin: [x, y, 100.0],
                direction: down,
            })
        };
        let find = |eye| {
            let sight = Sight {
                eye,
                direction: down,
                through: false,
            };
            let found = document.elements_in_box(box_at(2.0), ElementKind::Faces, sight);
            found.unwrap()
        };
        let flat = find(None);
        assert_eq!(flat, find(Some(eye)));
        assert_eq!(flat.len(), 24 * 6);
    }
}
