//! Where a picture lies on the faces of a changed mesh ("UV coordinates").
//!
//! No tool has to know about this. A face that a tool leaves behind lies inside an old one, stands
//! for an old one that has gone elsewhere, or is new altogether:
//!
//! 1. Inside an old face the picture stays where it is, however that one was cut.
//! 2. What has moved away takes its part of the picture along.
//! 3. Next to them the picture goes on across the edge, as if the new face were folded out flat.
//!    The walls of something pulled out get a picture that way, not one line of it stretched.
//!
//! Mean value coordinates: M. S. Floater, "Mean value coordinates", Computer Aided Geometric
//! Design 20 (2003).

use std::borrow::Cow;
use std::collections::BTreeSet;

use glam::{DVec2, DVec3};

use super::topology::Topology;
use crate::mesh::MeshData;

/// Why a point of the new mesh belongs to one of the old mesh.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Origin {
    /// Takes the place of an old point, or lies there a second time.
    Copy(u32),
    /// Cuts an old edge.
    On([u32; 2]),
    /// Lies in an old face.
    In(u32),
    New,
}

/// Faces that have been written: the arrays of a mesh.
#[derive(Clone, Copy)]
pub(crate) struct Faces<'a> {
    pub points: &'a [[f32; 3]],
    pub starts: &'a [u32],
    pub corners: &'a [u32],
}

/// Those that a tool has written.
pub(super) struct Written<'a, F: Fn(u32) -> Origin> {
    pub faces: Faces<'a>,
    pub origin: F,
    /// Whether points that go elsewhere in their own faces look there like on their old place.
    pub keeps_paint: bool,
}

/// What counts as the same place, measured by the size of a face.
const NEAR: f64 = 1e-4;
/// A face whose part of the picture is this much smaller than it should be has only a line of it.
const THIN: f64 = 1e-2;

/// The places of the corners of a face, as soon as they are known.
pub(crate) type Laid = Option<Vec<DVec2>>;

impl Faces<'_> {
    pub(super) fn count(&self) -> usize {
        self.starts.len().saturating_sub(1)
    }

    pub(super) fn face(&self, face: usize) -> &[u32] {
        let start = self.starts[face] as usize;
        &self.corners[start..self.starts[face + 1] as usize]
    }

    fn place(&self, point: u32) -> DVec3 {
        place(self.points, point)
    }
}

/// One place in the picture for each new corner. `old` has them.
pub(super) fn carry(
    old: &Topology<'_>,
    new: &Written<'_, impl Fn(u32) -> Origin>,
) -> Vec<[f32; 2]> {
    let faces = 0..new.faces.count();
    let laid = faces.map(|face| inside_old(old, new, face)).collect();
    lay_rest(new.faces, laid, || usual_scale(old))
}

/// Lays out those faces that are not known yet, beside those that are. `scale` says how much of the
/// picture a metre shows on faces that touch nothing.
pub(crate) fn lay_rest(
    new: Faces<'_>,
    mut laid: Vec<Laid>,
    scale: impl FnOnce() -> f64,
) -> Vec<[f32; 2]> {
    if laid.iter().any(Option::is_none) {
        fold_out(new, &mut laid);
    }
    let scale = laid.iter().any(Option::is_none).then(scale);
    let places = laid
        .into_iter()
        .enumerate()
        .flat_map(|(face, laid)| laid.unwrap_or_else(|| alone(new, face, scale.unwrap_or(1.0))));
    places.map(|place| place.as_vec2().to_array()).collect()
}

/// One face with its part of the picture, laid out flat in its own plane.
pub(crate) struct Picture {
    plane: Plane,
    size: f64,
    /// How far its own corners are from the plane.
    warp: f64,
    /// Its corners in the plane and in the picture.
    flat: Vec<DVec2>,
    uvs: Vec<DVec2>,
}

/// The same for a face of the old mesh.
struct OldFace<'a> {
    old: &'a Topology<'a>,
    face: u32,
    picture: Picture,
}

/// How much the corners of a face count at a place in it.
pub(super) enum Shares {
    /// It is this one.
    Corner(usize),
    /// Between two of them, so far from the first to the second.
    Side([usize; 2], f64),
    /// For each corner; together they may be anything but 0.
    All(Vec<f64>),
}

struct Plane {
    middle: DVec3,
    along: DVec3,
    across: DVec3,
    normal: DVec3,
}

impl Plane {
    /// Nothing for a face without an area.
    fn of(corners: &[DVec3]) -> Option<Self> {
        let middle = corners.iter().sum::<DVec3>() / corners.len() as f64;
        let normal = area(corners, middle).try_normalize()?;
        let along = normal.any_orthonormal_vector();
        Some(Self {
            middle,
            along,
            across: normal.cross(along),
            normal,
        })
    }

    fn flat(&self, place: DVec3) -> DVec2 {
        let from = place - self.middle;
        DVec2::new(from.dot(self.along), from.dot(self.across))
    }

    fn height(&self, place: DVec3) -> f64 {
        (place - self.middle).dot(self.normal)
    }
}

impl<'a> OldFace<'a> {
    fn new(old: &'a Topology<'a>, face: u32) -> Option<Self> {
        let places = old.points(face).iter().map(|&at| old_place(old, at));
        let uvs = old.corners(face).map(|corner| old_uv(old, corner));
        let picture = Picture::new(&places.collect::<Vec<_>>(), uvs.collect())?;
        Some(Self { old, face, picture })
    }

    fn number(&self, point: u32) -> Option<usize> {
        self.old
            .points(self.face)
            .iter()
            .position(|&it| it == point)
    }

    /// Where a new point is in the picture if it has not left its place on the edge of this face.
    fn on_edge(&self, origin: Origin, place: DVec3) -> Option<DVec2> {
        let Picture { uvs, size, .. } = &self.picture;
        let is_near = |other: DVec3| place.distance(other) <= NEAR * size;
        match origin {
            Origin::Copy(point) => {
                let number = self.number(point)?;
                is_near(old_place(self.old, point)).then(|| uvs[number])
            }
            Origin::On([a, b]) => {
                let (first, last) = (self.number(a)?, self.number(b)?);
                let [from, to] = [a, b].map(|end| old_place(self.old, end));
                let share = share_of(from, to, place);
                let is_there = is_near(from.lerp(to, share));
                is_there.then(|| uvs[first].lerp(uvs[last], share))
            }
            Origin::In(_) | Origin::New => None,
        }
    }
}

impl Picture {
    /// Nothing for a face without an area.
    fn new(places: &[DVec3], uvs: Vec<DVec2>) -> Option<Self> {
        let plane = Plane::of(places)?;
        let flat: Vec<_> = places.iter().map(|&at| plane.flat(at)).collect();
        let heights = places.iter().map(|&at| plane.height(at).abs());
        Some(Self {
            size: flat.iter().map(|at| at.length()).fold(0.0, f64::max),
            warp: heights.fold(0.0, f64::max),
            plane,
            flat,
            uvs,
        })
    }

    /// Only for [`shares`](Self::shares).
    pub(super) fn empty(places: &[DVec3]) -> Option<Self> {
        Self::new(places, vec![])
    }

    /// Nothing for places beside the face.
    pub(super) fn shares(&self, place: DVec3) -> Option<Shares> {
        self.shares_at(self.plane.flat(place))
    }

    /// The same from the corners of a mesh.
    pub(crate) fn of(places: &[DVec3], uvs: &[[f32; 2]]) -> Option<Self> {
        let uvs = uvs.iter().map(|uv| DVec2::from_array(uv.map(f64::from)));
        Self::new(places, uvs.collect())
    }

    /// What it shows at a place in the plane of this face, also beside it.
    pub(crate) fn at(&self, place: DVec3) -> DVec2 {
        let place = self.plane.flat(place);
        self.between(place).unwrap_or_else(|| self.beyond(place))
    }

    /// Nothing for places that are not inside.
    fn between(&self, place: DVec2) -> Option<DVec2> {
        let place = match self.shares_at(place)? {
            Shares::Corner(corner) => self.uvs[corner],
            Shares::Side([a, b], share) => self.uvs[a].lerp(self.uvs[b], share),
            Shares::All(shares) => {
                let parts = self.uvs.iter().zip(&shares);
                let sum: DVec2 = parts.map(|(&uv, &share)| uv * share).sum();
                sum / shares.iter().sum::<f64>()
            }
        };
        place.is_finite().then_some(place)
    }

    /// Mean value coordinates.
    fn shares_at(&self, place: DVec2) -> Option<Shares> {
        let count = self.flat.len();
        let near = NEAR * self.size;
        let from: Vec<_> = self.flat.iter().map(|&corner| corner - place).collect();
        if let Some(corner) = from.iter().position(|it| it.length() <= near) {
            return Some(Shares::Corner(corner));
        }
        let mut turned = 0.0;
        // Half the tangent of the angle in which each side is seen.
        let mut halves = Vec::with_capacity(count);
        for (number, &a) in from.iter().enumerate() {
            let next = (number + 1) % count;
            let b = from[next];
            let share = (-a).dot(b - a) / (b - a).length_squared().max(f64::MIN_POSITIVE);
            let on_side = (0.0..=1.0).contains(&share) && a.lerp(b, share).length() <= near;
            if on_side {
                return Some(Shares::Side([number, next], share));
            }
            let (cross, dot) = (a.perp_dot(b), a.dot(b));
            turned += cross.atan2(dot);
            // Both corners in one direction, seen from beside a dent: no angle.
            let half = (a.length() * b.length() - dot) / cross;
            halves.push(if half.is_finite() { half } else { 0.0 });
        }
        if turned < std::f64::consts::PI {
            return None;
        }
        let shares = from.iter().enumerate().map(|(number, a)| {
            let before = halves[(number + count - 1) % count];
            (before + halves[number]) / a.length()
        });
        Some(Shares::All(shares.collect()))
    }

    /// The picture goes on beside the face as it does inside, as straight as possible.
    fn beyond(&self, place: DVec2) -> DVec2 {
        let count = self.flat.len() as f64;
        let middle = self.flat.iter().sum::<DVec2>() / count;
        let shown = self.uvs.iter().sum::<DVec2>() / count;
        let (mut xx, mut xy, mut yy) = (0.0, 0.0, 0.0);
        let (mut along, mut across) = (DVec2::ZERO, DVec2::ZERO);
        for (&corner, &uv) in self.flat.iter().zip(&self.uvs) {
            let from = corner - middle;
            xx += from.x * from.x;
            xy += from.x * from.y;
            yy += from.y * from.y;
            along += (uv - shown) * from.x;
            across += (uv - shown) * from.y;
        }
        let whole = xx * yy - xy * xy;
        let from = place - middle;
        let place = shown
            + (along * yy - across * xy) * (from.x / whole)
            + (across * xx - along * xy) * (from.y / whole);
        if place.is_finite() { place } else { shown }
    }

    pub(super) fn is_flat_with(&self, places: &[DVec3]) -> bool {
        let mut all = places.iter();
        all.all(|&place| self.plane.height(place).abs() <= self.warp + NEAR * self.size)
    }
}

/// The picture on a new face that lies in an old one or stands for it.
fn inside_old(old: &Topology<'_>, new: &Written<'_, impl Fn(u32) -> Origin>, face: usize) -> Laid {
    let corners = new.faces.face(face);
    let origins: Vec<_> = corners.iter().map(|&point| (new.origin)(point)).collect();
    if let Some(kept) = kept(old, new, corners, &origins) {
        return Some(kept);
    }
    let places: Vec<_> = corners
        .iter()
        .map(|&point| new.faces.place(point))
        .collect();
    let sources = sources(old, &origins);
    let most = sources.first()?.1;
    let sources = sources.iter().take_while(|(_, count)| *count == most);
    let sources = sources.filter_map(|&(source, _)| OldFace::new(old, source));
    let sources: Vec<_> = sources.collect();
    let in_place = sources
        .iter()
        .find(|source| source.picture.is_flat_with(&places));
    if let Some(source) = in_place {
        if let Some(copy) = moved_as_a_whole(source, &origins, &places) {
            return Some(copy);
        }
        let place = |(&origin, &place): (&Origin, &DVec3)| {
            source
                .on_edge(origin, place)
                .unwrap_or_else(|| source.picture.at(place))
        };
        return Some(origins.iter().zip(&places).map(place).collect());
    }
    // It has left the plane: every corner takes along what it had.
    sources
        .iter()
        .find_map(|source| taken_along(source, &origins, &places))
}

/// Most faces are still where they have been.
fn kept(
    old: &Topology<'_>,
    new: &Written<'_, impl Fn(u32) -> Origin>,
    corners: &[u32],
    origins: &[Origin],
) -> Laid {
    let &Origin::Copy(first) = origins.first()? else {
        return None;
    };
    let mut around = old.corners_at(first).iter();
    let start = *around.find(|&&corner| {
        let mut at = corner;
        let is_here = |&origin: &Origin| {
            let is_it = origin == Origin::Copy(old.point(at));
            at = old.next(at);
            is_it
        };
        old.corners(old.face(corner)).len() == origins.len() && origins.iter().all(is_here)
    })?;
    let mut at = start;
    let uvs = corners.iter().map(|&point| {
        let has_moved =
            new.faces.points[point as usize] != old.mesh.points()[old.point(at) as usize];
        let uv = old_uv(old, at);
        at = old.next(at);
        (!has_moved).then_some(uv)
    });
    uvs.collect()
}

/// Old faces that have corners of this one, those with most of them first.
fn sources(old: &Topology<'_>, origins: &[Origin]) -> Vec<(u32, usize)> {
    let mut found: Vec<(u32, usize)> = vec![];
    for &origin in origins {
        let mut count = |face: u32| match found.iter_mut().find(|(it, _)| *it == face) {
            Some((_, count)) => *count += 1,
            None => found.push((face, 1)),
        };
        let around = |point: u32| old.corners_at(point).iter().map(|&corner| old.face(corner));
        match origin {
            Origin::Copy(point) => around(point).for_each(count),
            Origin::On([a, b]) => around(a)
                .filter(|&face| old.points(face).contains(&b))
                .for_each(count),
            Origin::In(face) => count(face),
            Origin::New => {}
        }
    }
    found.sort_unstable_by_key(|&(face, count)| (std::cmp::Reverse(count), face));
    found
}

/// A copy of a whole face, of the same shape, shows the same part of the picture wherever it is.
fn moved_as_a_whole(source: &OldFace<'_>, origins: &[Origin], places: &[DVec3]) -> Laid {
    let Picture {
        uvs: shown, size, ..
    } = &source.picture;
    if origins.len() != shown.len() {
        return None;
    }
    let mut uvs = Vec::with_capacity(origins.len());
    let mut before = Vec::with_capacity(origins.len());
    for &origin in origins {
        let Origin::Copy(point) = origin else {
            return None;
        };
        uvs.push(shown[source.number(point)?]);
        before.push(old_place(source.old, point));
    }
    let is_same = (1..places.len()).all(|number| {
        [number - 1, 0].into_iter().all(|other| {
            let now = places[number].distance(places[other]);
            (now - before[number].distance(before[other])).abs() <= NEAR * size
        })
    });
    is_same.then_some(uvs)
}

/// Every corner keeps its place in the picture, unless only a line of it would be left.
fn taken_along(source: &OldFace<'_>, origins: &[Origin], places: &[DVec3]) -> Laid {
    let Picture {
        uvs: shown, flat, ..
    } = &source.picture;
    let own = |origin: Origin, place: DVec3| match origin {
        Origin::Copy(point) => Some(shown[source.number(point)?]),
        Origin::On([a, b]) => {
            let (first, last) = (source.number(a)?, source.number(b)?);
            let [from, to] = [a, b].map(|end| old_place(source.old, end));
            let share = share_of(from, to, place);
            Some(shown[first].lerp(shown[last], share))
        }
        Origin::In(face) => (face == source.face).then(|| source.picture.at(place)),
        Origin::New => None,
    };
    let known: Vec<_> = origins
        .iter()
        .zip(places)
        .map(|(&origin, &place)| own(origin, place))
        .collect();
    if known.iter().flatten().count() < 2 {
        return None;
    }
    let uvs: Vec<_> = known
        .into_iter()
        .zip(origins.iter().zip(places))
        .map(|(known, (&origin, &place))| known.unwrap_or_else(|| elsewhere(source, origin, place)))
        .collect();
    let old_share = flat_area(shown).abs() / flat_area(flat).abs();
    let middle = places.iter().sum::<DVec3>() / places.len() as f64;
    let wanted = old_share * area(places, middle).length();
    (flat_area(&uvs).abs() >= THIN * wanted).then_some(uvs)
}

/// The place of a corner that the source does not have: one that this point has in another face,
/// if the picture goes on there.
fn elsewhere(source: &OldFace<'_>, origin: Origin, place: DVec3) -> DVec2 {
    let expected = source.picture.at(place);
    let Origin::Copy(point) = origin else {
        return expected;
    };
    let old = source.old;
    let others = old.corners_at(point).iter();
    let others = others.map(|&corner| old_uv(old, corner));
    let nearest = others.min_by(|a, b| a.distance(expected).total_cmp(&b.distance(expected)));
    let shown = &source.picture.uvs;
    let shown = shown.iter().map(|uv| uv.distance(shown[0]));
    let reach = shown.fold(0.0, f64::max);
    nearest
        .filter(|uv| uv.distance(expected) <= 0.5 * reach)
        .unwrap_or(expected)
}

/// A side of a face with its lower point first, and the face.
type Side = ([u32; 2], usize);

/// The sides of the faces around that have these two ends.
fn sides_between(sides: &[Side], [a, b]: [u32; 2]) -> impl Iterator<Item = &Side> {
    let edge = [a.min(b), a.max(b)];
    let first = sides.partition_point(|(it, _)| *it < edge);
    sides[first..].iter().take_while(move |(it, _)| *it == edge)
}

/// The two ends of each side of a face.
fn ends(corners: &[u32]) -> impl Iterator<Item = [u32; 2]> {
    let next = corners.iter().cycle().skip(1);
    corners.iter().zip(next).map(|(&a, &b)| [a, b])
}

/// Lays out what is left beside what is there already, one ring of faces after the other.
fn fold_out(new: Faces<'_>, laid: &mut [Laid]) {
    let faces = 0..laid.len();
    let mut sides: Vec<Side> = faces
        .clone()
        .flat_map(|face| ends(new.face(face)).map(move |[a, b]| ([a.min(b), a.max(b)], face)))
        .collect();
    sides.sort_unstable();
    let mut ring: BTreeSet<_> = faces.filter(|&face| laid[face].is_none()).collect();
    while !ring.is_empty() {
        let found: Vec<_> = ring
            .iter()
            .filter_map(|&face| Some((face, beside(new, laid, &sides, face)?)))
            .collect();
        ring.clear();
        // For all others nothing has changed.
        for (face, _) in &found {
            let around = ends(new.face(*face)).flat_map(|edge| sides_between(&sides, edge));
            ring.extend(around.map(|&(_, other)| other));
        }
        for (face, places) in found {
            laid[face] = Some(places);
        }
        ring.retain(|&face| laid[face].is_none());
    }
}

fn beside(new: Faces<'_>, laid: &[Laid], sides: &[Side], face: usize) -> Laid {
    let corners = new.face(face);
    let places: Vec<_> = corners.iter().map(|&point| new.place(point)).collect();
    let normal = Plane::of(&places)?.normal;
    (0..corners.len()).find_map(|side| {
        let (a, b) = (side, (side + 1) % corners.len());
        sides_between(sides, [corners[a], corners[b]]).find_map(|&(_, other)| {
            let shown = laid[other].as_ref()?;
            let find = |point: u32| {
                let number = new.face(other).iter().position(|&it| it == point);
                number.map(|number| shown[number])
            };
            let (from, to) = (find(corners[a])?, find(corners[b])?);
            let length = places[a].distance(places[b]);
            let along = (to - from) / length;
            if !along.is_finite() || along.length_squared() <= f64::from(f32::MIN_POSITIVE) {
                return None;
            }
            // In a mirrored picture everything lies on the other side.
            let turn = if flat_area(shown) < 0.0 { -1.0 } else { 1.0 };
            let across = along.perp() * turn;
            let axis = (places[b] - places[a]) / length;
            let inwards = normal.cross(axis);
            let lay = |place: &DVec3| {
                let there = *place - places[a];
                from + along * there.dot(axis) + across * there.dot(inwards)
            };
            Some(places.iter().map(lay).collect())
        })
    })
}

/// For a face that touches nothing with a picture: seen straight on, at the usual scale.
fn alone(new: Faces<'_>, face: usize, scale: f64) -> Vec<DVec2> {
    let places: Vec<_> = new
        .face(face)
        .iter()
        .map(|&point| new.place(point))
        .collect();
    let normal = Plane::of(&places).map_or(DVec3::Z, |plane| plane.normal);
    let steep = normal.abs();
    let look = |place: DVec3| match () {
        () if steep.z >= steep.x && steep.z >= steep.y => DVec2::new(place.x, place.y),
        () if steep.x >= steep.y => DVec2::new(place.y * normal.x.signum(), place.z),
        () => DVec2::new(-place.x * normal.y.signum(), place.z),
    };
    places
        .into_iter()
        .map(|place| look(place) * scale)
        .collect()
}

/// How much of the picture there is on a metre of the old mesh.
fn usual_scale(old: &Topology<'_>) -> f64 {
    let (mut shown, mut real) = (0.0, 0.0);
    for face in 0..old.mesh.face_count() as u32 {
        let places: Vec<_> = old
            .points(face)
            .iter()
            .map(|&at| old_place(old, at))
            .collect();
        let uvs: Vec<_> = old
            .corners(face)
            .map(|corner| old_uv(old, corner))
            .collect();
        real += area(&places, places[0]).length();
        shown += flat_area(&uvs).abs();
    }
    let scale = (shown / real).sqrt();
    if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    }
}

fn place(points: &[[f32; 3]], point: u32) -> DVec3 {
    DVec3::from_array(points[point as usize].map(f64::from))
}

fn old_place(old: &Topology<'_>, point: u32) -> DVec3 {
    place(old.mesh.points(), point)
}

fn old_uv(old: &Topology<'_>, corner: u32) -> DVec2 {
    let uv = old.mesh.uvs().get(corner as usize).copied();
    DVec2::from_array(uv.unwrap_or_default().map(f64::from))
}

/// How far along the way from one place to another a third one is, from 0 to 1.
pub(super) fn share_of(from: DVec3, to: DVec3, place: DVec3) -> f64 {
    let way = to - from;
    let share = (place - from).dot(way) / way.length_squared();
    if share.is_finite() {
        share.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// As long as the face is large, and at right angles to it.
fn area(corners: &[DVec3], middle: DVec3) -> DVec3 {
    let next = corners.iter().cycle().skip(1);
    let pairs = corners.iter().zip(next);
    pairs
        .map(|(&a, &b)| (a - middle).cross(b - middle))
        .sum::<DVec3>()
        / 2.0
}

/// Negative if the corners go round the other way.
fn flat_area(corners: &[DVec2]) -> f64 {
    let Some(&first) = corners.first() else {
        return 0.0;
    };
    let next = corners.iter().cycle().skip(1);
    let pairs = corners.iter().zip(next);
    pairs
        .map(|(&a, &b)| (a - first).perp_dot(b - first))
        .sum::<f64>()
        / 2.0
}

/// The places that a mesh has, or a plain view of every face from its own side if it has none: for
/// one that is joined with others that show a picture.
pub(crate) fn uvs_or_plain(mesh: &MeshData) -> Cow<'_, [[f32; 2]]> {
    if !mesh.uvs().is_empty() {
        return mesh.uvs().into();
    }
    let faces = Faces {
        points: mesh.points(),
        starts: mesh.face_starts(),
        corners: mesh.corners(),
    };
    plain(faces).into()
}

pub(crate) fn plain(faces: Faces<'_>) -> Vec<[f32; 2]> {
    let places = (0..faces.count()).flat_map(|face| alone(faces, face, 1.0));
    places.map(|place| place.as_vec2().to_array()).collect()
}
