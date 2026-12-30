//! Selecting with a drawn outline or a round brush. Both are flat shapes on the screen, so what
//! may lie in them is looked at where it appears on the screen. Only reads the document.

use glam::{DMat3, DVec2, DVec3};
use serde::{Deserialize, Serialize};

use crate::document::{Document, ObjectId};
use crate::edit::Sight;
use crate::error::CoreError;
use crate::mesh::MeshData;
use crate::picking::{LocalSpace, Ray};

/// How a rectangle on the screen shows the scene; best the whole view.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct ScreenView {
    /// The lines of sight through its corners: left top, right top, right bottom, left bottom.
    pub corners: [Ray; 4],
    /// Its width and height, for example in pixels. Greater than 0.
    pub size: [f64; 2],
    pub sight: Sight,
}

/// What the user has drawn. Places are x to the right and y down from the left top corner of the
/// rectangle, in the unit of its size; they may lie outside of it. Nothing is found with numbers
/// that are not finite.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum ScreenArea {
    /// A line that is closed from its last to its first point. Where it runs around a place twice
    /// the place is outside again (even-odd rule).
    Outline {
        /// At least three. Of more than 4096 some are left out.
        points: Vec<[f64; 2]>,
    },
    /// Everything that a round brush touches on its way.
    Brush {
        /// At least one; a single point is a dab.
        path: Vec<[f64; 2]>,
        /// 0 or more.
        radius: f64,
    },
}

const MAX_POINTS: usize = 4096;
const MAX_ROWS: usize = 256;

/// Nearer to the eye nothing has a place on the screen; in metres.
const NEAREST: f64 = 1e-6;

/// Puts places of the world on the screen.
pub(crate) struct Screen {
    origin: DVec3,
    /// Ahead, to the right and down, as far as the rectangle goes.
    axes: DMat3,
    inverse: DMat3,
    is_flat: bool,
    size: DVec2,
}

impl Screen {
    /// `None` if the lines of sight do not form a view.
    pub fn of(view: &ScreenView) -> Option<Self> {
        let mut ways = [DVec3::ZERO; 4];
        for (way, ray) in ways.iter_mut().zip(view.corners) {
            *way = DVec3::from(ray.direction).try_normalize()?;
        }
        let [first, second, third, fourth] = ways;
        let (origin, axes) = match view.sight.eye {
            Some(eye) => {
                // The lengths with which the four directions end in one plane, in the corners of
                // a rectangle: first + third = second + fourth.
                let lengths = solve(DMat3::from_cols(second, fourth, -third))? * first;
                let axes = [second * lengths.x - first, fourth * lengths.y - first];
                (DVec3::from(eye), axes)
            }
            None => {
                let [first, second, _, fourth] = view.corners.map(|ray| DVec3::from(ray.origin));
                (first, [second - first, fourth - first])
            }
        };
        let axes = DMat3::from_cols(first, axes[0], axes[1]);
        let size = DVec2::from(view.size);
        let fits = origin.is_finite() && size.is_finite() && size.min_element() > 0.0;
        Some(Self {
            origin: fits.then_some(origin)?,
            axes,
            inverse: solve(axes)?,
            is_flat: view.sight.eye.is_none(),
            size,
        })
    }

    /// The place on the screen as y and z, both times x. Nothing is seen where x is not positive.
    pub fn seen(&self, place: DVec3) -> DVec3 {
        let DVec3 { x, y, z } = self.inverse * (place - self.origin);
        let ahead = match self.is_flat {
            true => 1.0,
            false => x,
        };
        DVec3::new(ahead, y * self.size.x, z * self.size.y)
    }

    /// Start and direction of the line of sight through a place on the screen.
    pub fn line(&self, spot: DVec2) -> (DVec3, DVec3) {
        let DVec2 { x, y } = spot / self.size;
        match self.is_flat {
            true => {
                let aside = self.axes * DVec3::new(0.0, x, y);
                (self.origin + aside, self.axes.x_axis)
            }
            false => (self.origin, self.axes * DVec3::new(1.0, x, y)),
        }
    }
}

fn solve(matrix: DMat3) -> Option<DMat3> {
    let inverse = matrix.inverse();
    (matrix.determinant() != 0.0 && inverse.is_finite()).then_some(inverse)
}

/// Where something appears that [`Screen::seen`] has looked at.
pub(crate) fn spot(seen: DVec3) -> Option<DVec2> {
    (seen.x >= NEAREST).then(|| DVec2::new(seen.y, seen.z) / seen.x)
}

/// The part of a line in front of the eye: how far along it the part begins and ends.
pub(crate) fn part_ahead(a: DVec3, b: DVec3) -> Option<[f64; 2]> {
    let cut = (NEAREST * 2.0 - a.x) / (b.x - a.x);
    match (a.x >= NEAREST, b.x >= NEAREST) {
        (true, true) => Some([0.0, 1.0]),
        (true, false) => Some([0.0, cut]),
        (false, true) => Some([cut, 1.0]),
        (false, false) => None,
    }
}

/// An area, prepared for many questions.
pub(crate) struct Area {
    kind: Kind,
    /// Around everything that can lie in it.
    min: DVec2,
    max: DVec2,
}

enum Kind {
    /// The points and, for every row of the area from top to bottom, the sides that reach into it.
    Outline(Vec<DVec2>, Vec<Vec<u32>>),
    Brush(Vec<DVec2>, f64),
}

impl Area {
    /// `None` if nothing can lie in it.
    pub fn of(area: &ScreenArea) -> Option<Self> {
        let (points, radius) = match area {
            ScreenArea::Outline { points } => (points, 0.0),
            ScreenArea::Brush { path, radius } => (path, *radius),
        };
        let is_finite = points.iter().flatten().all(|value| value.is_finite());
        if !is_finite || !(0.0..f64::INFINITY).contains(&radius) {
            return None;
        }
        let step = points.len().div_ceil(MAX_POINTS).max(1);
        let mut kept: Vec<DVec2> = points.iter().step_by(step).map(|&it| it.into()).collect();
        kept.extend(points.last().map(|&it| DVec2::from(it)));
        kept.dedup();
        let (min, max) = around(&kept)?;
        let (min, max) = (min - radius, max + radius);
        let kind = match area {
            ScreenArea::Outline { .. } => {
                if kept.len() < 3 || (max - min).min_element() <= 0.0 {
                    return None;
                }
                let mut rows = vec![vec![]; kept.len().min(MAX_ROWS)];
                for (side, [a, b]) in (0..).zip(sides_of(&kept)) {
                    let (first, last) = (row(a.y.min(b.y), min, max, rows.len()), a.y.max(b.y));
                    let last = row(last, min, max, rows.len());
                    for row in rows.iter_mut().take(last + 1).skip(first) {
                        row.push(side);
                    }
                }
                Kind::Outline(kept, rows)
            }
            ScreenArea::Brush { .. } => Kind::Brush(kept, radius),
        };
        Some(Self { kind, min, max })
    }

    pub fn is_brush(&self) -> bool {
        matches!(self.kind, Kind::Brush(..))
    }

    pub fn contains(&self, spot: DVec2) -> bool {
        if spot.cmplt(self.min).any() || spot.cmpgt(self.max).any() {
            return false;
        }
        match &self.kind {
            Kind::Outline(points, rows) => {
                let row = rows.get(row(spot.y, self.min, self.max, rows.len()));
                let sides = row.into_iter().flatten();
                let crossed = sides.filter(|&&side| is_crossed(side_of(points, side), spot));
                crossed.count() % 2 == 1
            }
            Kind::Brush(path, radius) => pieces(path).any(|[a, b]| {
                let nearest = a + (b - a) * nearest_on(a, b, spot);
                nearest.distance(spot) <= *radius
            }),
        }
    }

    /// How far along a line it is in the area, or nearest to the way of the brush; `None` if it
    /// never touches the area.
    pub fn touched(&self, a: DVec2, b: DVec2) -> Option<f64> {
        if self.is_beside(a.min(b), a.max(b)) {
            return None;
        }
        match &self.kind {
            Kind::Outline(points, rows) => {
                if self.contains(a) {
                    return Some(0.0);
                }
                let first = row(a.y.min(b.y), self.min, self.max, rows.len());
                let last = row(a.y.max(b.y), self.min, self.max, rows.len());
                let sides = rows.iter().take(last + 1).skip(first).flatten();
                let mut places = sides.filter_map(|&side| {
                    let [c, d] = side_of(points, side);
                    meeting(a, b, c, d)
                });
                places.next()
            }
            Kind::Brush(path, radius) => {
                let near = pieces(path).map(|[c, d]| {
                    if let Some(place) = meeting(a, b, c, d) {
                        return (0.0, place);
                    }
                    let ends = [(0.0, a), (1.0, b)].map(|(place, end)| {
                        let other = c + (d - c) * nearest_on(c, d, end);
                        (other.distance(end), place)
                    });
                    let turns = [c, d].map(|turn| {
                        let place = nearest_on(a, b, turn);
                        ((a + (b - a) * place).distance(turn), place)
                    });
                    let all = ends.into_iter().chain(turns);
                    all.fold((f64::INFINITY, 0.0), |best, it| match it.0 < best.0 {
                        true => it,
                        false => best,
                    })
                });
                let nearest = near.min_by(|a, b| a.0.total_cmp(&b.0))?;
                (nearest.0 <= *radius).then_some(nearest.1)
            }
        }
    }

    /// Whether the area and what an outline goes around have anything in common.
    pub fn meets(&self, outline: &[DVec2]) -> bool {
        let Some((min, max)) = around(outline) else {
            return false;
        };
        if self.is_beside(min, max) {
            return false;
        }
        let (Kind::Outline(points, _) | Kind::Brush(points, _)) = &self.kind;
        // If no side is touched, one is inside the other as a whole, or both are apart.
        sides_of(outline).any(|[a, b]| self.touched(a, b).is_some())
            || points.first().is_some_and(|&first| is_in(outline, first))
    }

    /// Whether the area lies wholly beside a box around these places.
    pub fn is_beside_all(&self, places: &[DVec2]) -> bool {
        around(places).is_none_or(|(min, max)| self.is_beside(min, max))
    }

    pub fn is_beside(&self, min: DVec2, max: DVec2) -> bool {
        max.cmplt(self.min).any() || min.cmpgt(self.max).any()
    }

    /// Places on the way of the brush, close enough to each other to miss nothing.
    pub fn stops(&self) -> Vec<DVec2> {
        let Kind::Brush(path, radius) = &self.kind else {
            return vec![];
        };
        let length: f64 = pieces(path).map(|[a, b]| a.distance(b)).sum();
        let step = (radius / 2.0).max(length / 1000.0).max(f64::MIN_POSITIVE);
        let mut stops = vec![];
        for [a, b] in pieces(path) {
            let count = (a.distance(b) / step).ceil().max(1.0);
            stops.extend((0..=count as usize).map(|index| a.lerp(b, index as f64 / count)));
        }
        stops
    }
}

fn around(points: &[DVec2]) -> Option<(DVec2, DVec2)> {
    let both = points.iter().map(|&point| (point, point));
    both.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
}

/// Of so many rows between `min` and `max`; the first or the last one for places beyond.
fn row(y: f64, min: DVec2, max: DVec2, count: usize) -> usize {
    let row = (y - min.y) / (max.y - min.y) * count as f64;
    (row.max(0.0) as usize).min(count.saturating_sub(1))
}

fn side_of(points: &[DVec2], side: u32) -> [DVec2; 2] {
    let point = |index: usize| points.get(index).copied().unwrap_or_default();
    let side = side as usize;
    [point(side), point((side + 1) % points.len().max(1))]
}

/// All around, from the last to the first as well.
fn sides_of(points: &[DVec2]) -> impl Iterator<Item = [DVec2; 2]> + '_ {
    let next = points.iter().cycle().skip(1);
    points.iter().zip(next).map(|(&a, &b)| [a, b])
}

/// From the first to the last; a single point is a piece without length.
fn pieces(path: &[DVec2]) -> impl Iterator<Item = [DVec2; 2]> + '_ {
    let next = path
        .iter()
        .skip(1)
        .chain(path.last().filter(|_| path.len() == 1));
    path.iter().zip(next).map(|(&a, &b)| [a, b])
}

/// Whether a line from the place to the right meets the side.
fn is_crossed([a, b]: [DVec2; 2], place: DVec2) -> bool {
    (a.y > place.y) != (b.y > place.y)
        && place.x < a.x + (b.x - a.x) * ((place.y - a.y) / (b.y - a.y))
}

pub(crate) fn is_in(outline: &[DVec2], place: DVec2) -> bool {
    let crossed = sides_of(outline).filter(|&side| is_crossed(side, place));
    crossed.count() % 2 == 1
}

/// How far from `a` to `b` the place is that comes nearest to `point`.
pub(crate) fn nearest_on(a: DVec2, b: DVec2, point: DVec2) -> f64 {
    let way = b - a;
    let place = (point - a).dot(way) / way.length_squared();
    match place.is_finite() {
        true => place.clamp(0.0, 1.0),
        false => 0.0,
    }
}

/// How far from `a` to `b` the line crosses the one from `c` to `d`.
fn meeting(a: DVec2, b: DVec2, c: DVec2, d: DVec2) -> Option<f64> {
    let (way, other) = (b - a, d - c);
    let across = way.perp_dot(other);
    let along = (c - a).perp_dot(other) / across;
    let along_other = (c - a).perp_dot(way) / across;
    // Parallel lines give numbers that are not finite and in no range.
    let is_met = (0.0..=1.0).contains(&along) && (0.0..=1.0).contains(&along_other);
    is_met.then_some(along)
}

impl Document {
    /// Visible objects of which any part, hidden behind others or not, lies in an area on the
    /// screen, like in `box_query`. A brush finds no reference pictures: they have to be inside
    /// as a whole, but it asks for its way in pieces.
    pub fn objects_in_area(
        &self,
        view: ScreenView,
        area: &ScreenArea,
    ) -> Result<Vec<ObjectId>, CoreError> {
        let (Some(screen), Some(area)) = (Screen::of(&view), Area::of(area)) else {
            return Ok(vec![]);
        };
        let mut found = vec![];
        for (id, object) in self.seen_objects() {
            let mesh = self.evaluated(id)?.mesh;
            let space = LocalSpace::of(object);
            // Like in the box: a picture often lies behind everything else.
            let is_found = match object.image {
                Some(card) => {
                    let can_be_found = !card.look.locked && !area.is_brush();
                    can_be_found && is_covered(mesh, &space, &screen, &area)
                }
                None => is_touched(mesh, &space, &screen, &area),
            };
            if is_found {
                found.push(id);
            }
        }
        Ok(found)
    }
}

/// Whether all points are in the area.
fn is_covered(mesh: &MeshData, space: &LocalSpace, screen: &Screen, area: &Area) -> bool {
    let place = |point: &[f32; 3]| spot(screen.seen(space.point_out(point.map(f64::from).into())));
    let mut points = mesh.points().iter();
    points.all(|point| place(point).is_some_and(|spot| area.contains(spot)))
}

fn is_touched(mesh: &MeshData, space: &LocalSpace, screen: &Screen, area: &Area) -> bool {
    let seen = |point: [f32; 3]| screen.seen(space.point_out(point.map(f64::from).into()));
    let Some(bounds) = mesh.bounds() else {
        return false;
    };
    let corners = (0..8).map(|corner: usize| {
        let side = |axis: usize| match corner >> axis & 1 {
            0 => bounds.min[axis],
            _ => bounds.max[axis],
        };
        spot(seen(std::array::from_fn(side)))
    });
    // Without all corners in front of the eye nothing can be said about the box.
    let corners: Option<Vec<_>> = corners.collect();
    let around = corners.and_then(|corners| around(&corners));
    if around.is_some_and(|(min, max)| area.is_beside(min, max)) {
        return false;
    }

    let points: Vec<_> = mesh.points().iter().map(|&point| seen(point)).collect();
    let place = |point: &u32| points.get(*point as usize).copied().unwrap_or_default();
    let mut outline = vec![];
    for face in mesh.faces() {
        outline.clear();
        for (a, b) in face.iter().zip(face.iter().cycle().skip(1)) {
            let (a, b) = (place(a), place(b));
            // Where a face goes behind the eye it ends at the edge of what can be seen.
            if let Some(part) = part_ahead(a, b) {
                outline.extend(part.into_iter().filter_map(|at| spot(a.lerp(b, at))));
            }
        }
        if area.meets(&outline) {
            return true;
        }
    }
    mesh.loose_edges().iter().any(|[a, b]| {
        let (a, b) = (place(a), place(b));
        let ends = part_ahead(a, b).map(|part| part.map(|at| spot(a.lerp(b, at))));
        matches!(ends, Some([Some(a), Some(b)]) if area.touched(a, b).is_some())
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::shapes::Shape;
    use crate::transform::Transform;

    /// 200 x 100 pixels from above, 10 pixels for a metre, with the origin in the middle.
    pub fn flat_view(through: bool) -> ScreenView {
        let down = [0.0, 0.0, -1.0];
        let corners = [[-10.0, 5.0], [10.0, 5.0], [10.0, -5.0], [-10.0, -5.0]];
        ScreenView {
            corners: corners.map(|[x, y]| Ray {
                origin: [x, y, 50.0],
                direction: down,
            }),
            size: [200.0, 100.0],
            sight: Sight {
                eye: None,
                direction: down,
                through,
            },
        }
    }

    /// The same size, looking from an eye at the origin.
    pub fn deep_view(eye: [f64; 3], through: bool) -> ScreenView {
        let from = DVec3::from(eye);
        let ahead = -from.normalize();
        let right = ahead.cross(DVec3::Z).normalize();
        let up = right.cross(ahead);
        let corners = [[-1.0, 0.5], [1.0, 0.5], [1.0, -0.5], [-1.0, -0.5]];
        ScreenView {
            // The lines may begin in front of the eye and be of any length.
            corners: corners.map(|[x, y]| {
                let way = ahead + (right * x + up * y) * 0.6;
                Ray {
                    origin: (from + way * 0.1).into(),
                    direction: (way * (2.0 + x)).into(),
                }
            }),
            size: [200.0, 100.0],
            sight: Sight {
                eye: Some(eye),
                direction: ahead.into(),
                through,
            },
        }
    }

    pub fn outline(points: &[[f64; 2]]) -> ScreenArea {
        ScreenArea::Outline {
            points: points.to_vec(),
        }
    }

    pub fn brush(path: &[[f64; 2]], radius: f64) -> ScreenArea {
        let path = path.to_vec();
        ScreenArea::Brush { path, radius }
    }

    fn rectangle([x, y]: [f64; 2], [width, height]: [f64; 2]) -> [[f64; 2]; 4] {
        [
            [x, y],
            [x + width, y],
            [x + width, y + height],
            [x, y + height],
        ]
    }

    /// The lines of sight through the corners, for the queries that take a box.
    fn rays(view: &ScreenView, corners: [[f64; 2]; 4]) -> [Ray; 4] {
        let screen = Screen::of(view).unwrap();
        corners.map(|corner| {
            let (origin, direction) = screen.line(corner.into());
            Ray {
                origin: origin.into(),
                direction: direction.into(),
            }
        })
    }

    fn cubes(places: &[[f32; 3]]) -> (Document, Vec<ObjectId>) {
        let mut document = Document::default();
        let cube = Shape::Cube { size: 1.0 }.mesh().unwrap();
        let add = |&place| {
            let place = Transform::at(place);
            document.add_mesh_object("shape.cube", cube.clone(), place)
        };
        let ids = places.iter().map(add).collect();
        (document, ids)
    }

    #[test]
    fn places_are_where_the_lines_of_sight_go() {
        for view in [flat_view(true), deep_view([3.0, -4.0, 3.0], true)] {
            let screen = Screen::of(&view).unwrap();
            for corner in [[0.0, 0.0], [200.0, 0.0], [200.0, 100.0], [37.0, 81.0]] {
                let (origin, way) = screen.line(corner.into());
                let seen = spot(screen.seen(origin + way * 3.0)).unwrap();
                assert!(seen.abs_diff_eq(corner.into(), 1e-9), "{seen}");
            }
            // The corners are the given lines.
            for (ray, corner) in view.corners.iter().zip(rectangle([0.0; 2], [200.0, 100.0])) {
                let place = DVec3::from(ray.origin) + DVec3::from(ray.direction) * 5.0;
                let seen = spot(screen.seen(place)).unwrap();
                assert!(seen.abs_diff_eq(corner.into(), 1e-9), "{seen}");
            }
        }
        let behind = Screen::of(&deep_view([3.0, 0.0, 0.0], true)).unwrap();
        assert_eq!(spot(behind.seen(DVec3::new(9.0, 0.0, 0.0))), None);
    }

    #[test]
    fn a_rectangle_finds_the_same_objects_as_a_box() {
        let places: Vec<_> = (0..60_i16)
            .map(|index| {
                let index = f32::from(index);
                [
                    (index * 3.7) % 17.0 - 8.0,
                    (index * 5.3) % 11.0 - 5.0,
                    index % 4.0,
                ]
            })
            .collect();
        let (document, _) = cubes(&places);
        let mut seen = 0;
        for view in [flat_view(true), deep_view([3.0, -4.0, 3.0], true)] {
            for step in 0..40 {
                let step = f64::from(step);
                let start = [(step * 37.3) % 190.0, (step * 17.9) % 90.0];
                let corners = rectangle(start, [3.0 + step, 2.0 + step / 2.0]);
                let boxed = document.box_query(rays(&view, corners)).unwrap();
                let drawn = document.objects_in_area(view, &outline(&corners)).unwrap();
                assert_eq!(boxed, drawn, "{corners:?}");
                seen += drawn.len();
            }
        }
        assert!(seen > 50, "{seen}");
    }

    #[test]
    fn outlines_may_bend_inwards_and_cross_themselves() {
        // At 50, 100 and 150 pixels from the left, in the middle of the height.
        let (document, ids) = cubes(&[[-5.0, 0.0, 0.0], [0.0; 3], [5.0, 0.0, 0.0]]);
        let find = |area: &ScreenArea| document.objects_in_area(flat_view(false), area).unwrap();
        // A "U" that goes around below the middle one.
        let around = [
            [30.0, 20.0],
            [70.0, 20.0],
            [70.0, 80.0],
            [130.0, 80.0],
            [130.0, 20.0],
            [170.0, 20.0],
            [170.0, 95.0],
            [30.0, 95.0],
        ];
        assert_eq!(find(&outline(&around)), [ids[0], ids[2]]);
        // Two rounds around the middle one: outside again.
        let mut twice = rectangle([80.0, 30.0], [40.0, 40.0]).to_vec();
        assert_eq!(find(&outline(&twice)), [ids[1]]);
        twice.extend(rectangle([78.0, 28.0], [44.0, 44.0]));
        assert_eq!(find(&outline(&twice)), []);
        // Wholly inside of the top of the cube, and wholly around everything.
        let tiny = rectangle([99.0, 49.0], [2.0, 2.0]);
        assert_eq!(find(&outline(&tiny)), [ids[1]]);
        let all = rectangle([-50.0, -50.0], [300.0, 200.0]);
        assert_eq!(find(&outline(&all)), ids);
    }

    #[test]
    fn a_brush_touches_what_is_near_its_way() {
        let (document, ids) = cubes(&[[-5.0, 0.0, 0.0], [0.0; 3], [5.0, 0.0, 0.0]]);
        let find = |path: &[[f64; 2]], radius| {
            let found = document.objects_in_area(flat_view(false), &brush(path, radius));
            found.unwrap()
        };
        assert_eq!(find(&[[100.0, 50.0]], 1.0), [ids[1]]);
        // The side of the cube is at 105.
        assert_eq!(find(&[[110.0, 50.0]], 4.9), []);
        assert_eq!(find(&[[110.0, 50.0]], 5.1), [ids[1]]);
        // From one stop to the next it does not jump over anything.
        assert_eq!(find(&[[0.0, 50.0], [200.0, 50.0]], 0.0), ids);
        assert_eq!(find(&[[0.0, 40.0], [120.0, 40.0]], 6.0), ids[..2]);
        assert_eq!(find(&[[100.0, 0.0], [0.0, 0.0]], 6.0), []);
    }

    #[test]
    fn faces_that_reach_behind_the_eye_are_found() {
        let mut document = Document::default();
        let ground = Shape::Plane {
            size: 100.0,
            segments: 1,
        };
        let ground = ground.mesh().unwrap();
        let id = document.add_mesh_object("shape.plane", ground, Transform::default());
        let view = deep_view([3.0, -4.0, 3.0], false);
        let below = outline(&rectangle([90.0, 60.0], [10.0, 10.0]));
        assert_eq!(document.objects_in_area(view, &below).unwrap(), [id]);
        let dab = brush(&[[100.0, 60.0]], 2.0);
        assert_eq!(document.objects_in_area(view, &dab).unwrap(), [id]);
    }

    #[test]
    fn useless_input_finds_nothing() {
        let (document, _) = cubes(&[[0.0; 3]]);
        let view = flat_view(true);
        let all = rectangle([-50.0, -50.0], [300.0, 200.0]);
        for area in [
            outline(&[]),
            outline(&all[..2]),
            outline(&[[100.0, 50.0]; 9]),
            outline(&[[0.0, 0.0], [f64::NAN, 9.0], [200.0, 200.0]]),
            brush(&[], 5.0),
            brush(&[[100.0, 50.0]], -1.0),
            brush(&[[100.0, 50.0]], f64::NAN),
            brush(&[[100.0, f64::INFINITY]], 1.0),
        ] {
            assert_eq!(document.objects_in_area(view, &area).unwrap(), []);
        }
        let same = ScreenView {
            corners: [view.corners[0]; 4],
            ..view
        };
        let empty = ScreenView {
            size: [0.0, 100.0],
            ..view
        };
        for view in [same, empty] {
            let found = document.objects_in_area(view, &outline(&all));
            assert_eq!(found.unwrap(), []);
        }
    }

    #[test]
    fn long_outlines_are_thinned_and_survive_json() {
        let (document, ids) = cubes(&[[0.0; 3], [5.0, 0.0, 0.0]]);
        let circle = (0..50_000).map(|index| {
            let (y, x) = (f64::from(index) / 50_000.0 * std::f64::consts::TAU).sin_cos();
            [100.0 + 20.0 * x, 50.0 + 20.0 * y]
        });
        let circle = outline(&circle.collect::<Vec<_>>());
        let found = document.objects_in_area(flat_view(true), &circle);
        assert_eq!(found.unwrap(), ids[..1]);
        for area in [outline(&[[1.0, 2.0]]), brush(&[[1.0, 2.0]], 3.0)] {
            let json = serde_json::to_string(&area).unwrap();
            assert_eq!(serde_json::from_str::<ScreenArea>(&json).unwrap(), area);
        }
        let json = serde_json::to_string(&brush(&[[1.0, 2.0]], 3.0)).unwrap();
        assert_eq!(json, r#"{"kind":"brush","path":[[1.0,2.0]],"radius":3.0}"#);
    }

    #[test]
    fn a_long_stroke_touches_what_its_pieces_touch() {
        // Winds across the screen, stands still for a while, and goes up and down.
        let way = |step: u32| {
            let step = f64::from(step);
            let wave = (step * 0.31).sin() * 30.0 + (step * 0.07).cos() * 12.0;
            [
                15.0 + step.min(120.0),
                50.0 + if step < 150.0 {
                    wave
                } else {
                    1.5 * (step - 170.0)
                },
            ]
        };
        let path: Vec<_> = (0..200).map(way).collect();
        for radius in [0.0, 0.4, 6.0] {
            let whole = Area::of(&brush(&path, radius)).unwrap();
            let alone = path.windows(2);
            let alone: Vec<_> = alone
                .map(|it| Area::of(&brush(it, radius)).unwrap())
                .collect();
            let (mut inside, mut touched) = (0, 0);
            for step in 0..4000 {
                let length = if step % 5 == 0 { 90.0 } else { 3.0 };
                let step = f64::from(step);
                let a = DVec2::new((step * 7.3) % 200.0, (step * 3.1) % 100.0);
                let b = a + DVec2::from_angle(step) * length;
                assert_eq!(
                    whole.contains(a),
                    alone.iter().any(|it| it.contains(a)),
                    "{a}"
                );
                let place = whole.touched(a, b);
                let places: Vec<_> = alone.iter().map(|it| it.touched(a, b)).collect();
                assert_eq!(
                    place.is_some(),
                    places.iter().any(Option::is_some),
                    "{a} {b}"
                );
                assert!(place.is_none() || places.contains(&place), "{a} {b}");
                inside += u32::from(whole.contains(a));
                touched += u32::from(place.is_some());
            }
            assert!(
                touched > 500 && (inside > 100 || radius < 1.0),
                "{inside} {touched}"
            );
        }
    }
}
