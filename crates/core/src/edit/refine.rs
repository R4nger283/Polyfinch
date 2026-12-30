//! Divides whole objects evenly, so that there are points everywhere that can hold paint or be
//! pulled. [`subdivide`](super::subdivide) cuts each edge into as many parts; here the parts are as
//! long instead, so that a long thin shape gets no more faces than it needs.
//!
//! A surface that looks curved also becomes so: its new points go to where the curve that one sees
//! is, not onto the flat faces below it. Close to phong tessellation, but with the share that is
//! exact for circles and spheres: T. Boubekeur, M. Alexa, "Phong Tessellation", ACM Transactions on
//! Graphics 27 (2008).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use glam::{DVec2, DVec3, Vec3};
use serde::{Deserialize, Serialize};

use super::draft::Draft;
use super::repair::replace_whole;
use super::space::{area_normal, exact};
use super::subdivide::{Cutter, MAX_FACES, bends_outwards};
use super::topology::{Sets, Topology};
use super::triangles::{TriangleWay, split_to_triangles};
use super::uvs::{Origin, Picture, Shares};
use super::{ElementKind, Elements, Work};
use crate::ahead::Making;
use crate::document::{Document, MeshId, ObjectId};
use crate::error::CoreError;
use crate::mesh::{MeshData, sides};
use crate::render::Curves;
use crate::shapes::SIZE_RANGE;

/// Two sides of a face that are across from each other get as many parts, unless one of them is
/// this much longer.
const UNEQUAL: f64 = 3.0;
/// A part of a face that is not as wide as so many spacings stays whole. A square with sides of one
/// spacing is 1.4 wide.
const WIDE: f64 = 1.5;
/// More corners than this are not all tried as the ends of a cut.
const MANY: usize = 256;
/// A cut has to leave more than this share of the area on both sides.
const SLIVER: f64 = 1e-6;
/// With so many points along its longest side an object is fine enough to be painted.
const ENOUGH: f32 = 24.0;

/// How finely a mesh is to be divided.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Finer {
    /// How long the object is stretched along each of its axes.
    scale: [f32; 3],
    spacing: f32,
}

/// Measured with cubes and balls of up to 4 million faces.
const NANOSECONDS_PER_FACE: f64 = 350.0;

impl Finer {
    /// The mesh itself if it is fine enough.
    pub fn made_of(self, mesh: &MeshData) -> Result<MeshData, CoreError> {
        let new = refined(mesh, self.scale(), f64::from(self.spacing))?;
        Ok(new.unwrap_or_else(|| mesh.clone()))
    }

    /// About how long that takes.
    pub fn nanoseconds(self, mesh: &MeshData) -> u64 {
        let place = |&at: &u32| exact(mesh.points()[at as usize]) * self.scale();
        let mut corners = vec![];
        let area = mesh.faces().map(|face| {
            corners.clear();
            corners.extend(face.iter().map(place));
            area_normal(&corners).length() / 2.0
        });
        let new = area.sum::<f64>() / f64::from(self.spacing).powi(2);
        // What becomes too many faces is refused at once.
        let faces = mesh.face_count() as f64 + new.min(MAX_FACES as f64);
        (faces * NANOSECONDS_PER_FACE) as u64
    }

    fn scale(self) -> DVec3 {
        self.scale.map(f64::from).into()
    }
}

/// What these objects are made of, each only once. Of linked ones the largest says how fine they
/// all become.
pub(crate) fn to_refine(
    document: &Document,
    ids: &BTreeSet<ObjectId>,
    spacing: f32,
) -> Result<BTreeMap<MeshId, Finer>, CoreError> {
    if !SIZE_RANGE.contains(&spacing) {
        let (min, max) = (*SIZE_RANGE.start(), *SIZE_RANGE.end());
        return Err(CoreError::ValueOutOfRange { min, max });
    }
    let mut all = BTreeMap::new();
    for &id in ids {
        let object = document.object(id)?;
        let scale = object.transform.scale.map(f32::abs);
        let known = all.entry(object.mesh).or_insert(Finer { scale, spacing });
        known.scale = Vec3::from(known.scale).max(scale.into()).to_array();
    }
    Ok(all)
}

pub(crate) fn refine(
    document: &mut Document,
    ids: &BTreeSet<ObjectId>,
    spacing: f32,
) -> Result<(), CoreError> {
    let mut is_done = false;
    for (mesh_id, finer) in to_refine(document, ids, spacing)? {
        let mesh = document.mesh(mesh_id)?;
        let new = match document.ahead.find(mesh, Making::Finer(finer)) {
            Some(known) => (known != *mesh).then_some(known),
            None => refined(mesh, finer.scale(), f64::from(spacing))?.map(Arc::new),
        };
        if let Some(new) = new {
            replace_whole(document, mesh_id, new)?;
            is_done = true;
        }
    }
    match is_done {
        true => Ok(()),
        false => Err(CoreError::NothingChanges),
    }
}

/// How far apart the points of an object are.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct Fineness {
    /// Too far for something to be painted on it.
    pub is_coarse: bool,
    /// What `object.refine` should be given to make it finer, in metres.
    pub next_spacing: f32,
}

impl Document {
    /// Of the object itself, not of what its effects make of it.
    pub fn fineness(&self, object: ObjectId) -> Result<Fineness, CoreError> {
        let object = self.object(object)?;
        let mesh = self.mesh(object.mesh)?;
        let scale = DVec3::from(object.transform.scale.map(f64::from)).abs();
        let place = |point: u32| exact(mesh.points()[point as usize]) * scale;
        let mut widest: f64 = 0.0;
        for face in mesh.faces() {
            for [a, b] in sides(face) {
                widest = widest.max(place(a).distance(place(b)));
            }
            if face.len() > 4 {
                let middle = face.iter().map(|&at| place(at)).sum::<DVec3>() / face.len() as f64;
                let apart = face.iter().map(|&at| place(at).distance(middle));
                widest = widest.max(apart.fold(0.0, f64::max) * 2.0 / WIDE);
            }
        }
        let size = mesh.bounds().unwrap_or_default().size().map(f64::from);
        let size = (DVec3::from(size) * scale).max_element();
        let is_coarse = widest * f64::from(ENOUGH) > size;
        let next = match is_coarse {
            true => size / f64::from(ENOUGH) / 2.0,
            false => widest / 2.0,
        };
        Ok(Fineness {
            is_coarse,
            next_spacing: rounded_down(next).clamp(*SIZE_RANGE.start(), *SIZE_RANGE.end()),
        })
    }
}

/// To a number that somebody would type.
fn rounded_down(length: f64) -> f32 {
    // Half of 2 cm is 1 cm, also where 32 bits have made a little less of them.
    let length = length * 1.001;
    if !length.is_normal() || length < 0.0 {
        return 0.0;
    }
    let digit = 10_f64.powf(length.log10().floor());
    let first = [8.0, 6.0, 5.0, 4.0, 3.0, 2.5, 2.0, 1.5, 1.0];
    let fits = first.iter().find(|&&it| it * digit <= length);
    (fits.unwrap_or(&1.0) * digit) as f32
}

/// Into how many parts something so long is cut. What only just does not fit stays: a curve is a
/// little longer than the straight way that was divided, and the same spacing once more should not
/// divide it again.
fn parts_of(length: f64, spacing: f64) -> u32 {
    (length / spacing - 0.05).ceil().max(1.0) as u32
}

/// `None` if everything is fine enough.
fn refined(mesh: &MeshData, scale: DVec3, spacing: f64) -> Result<Option<MeshData>, CoreError> {
    let split = without_bays(mesh, scale, spacing)?;
    let mesh = split.as_ref().unwrap_or(mesh);
    let topology = Topology::of(mesh);
    let nothing = Elements::none(ElementKind::Faces);
    let work = Work::on_all(&topology, [1.0; 3], &nothing);
    let mut cutter = Cutter {
        work: &work,
        draft: Draft::with_edges(&topology),
        cuts: 0,
        points_on: HashMap::new(),
    };
    let mut curve = Curve::of(&topology);
    if curve.is_some() {
        cutter.draft.remember_origins();
    }

    let parts = parts_of_edges(&topology, scale, spacing);
    let points: u64 = parts.iter().map(|&parts| u64::from(parts - 1)).sum();
    if points > MAX_FACES {
        return Err(CoreError::TooManyFaces);
    }
    for (edge, &parts) in (0..).zip(&parts) {
        if parts > 1 {
            cutter.cut(edge, parts);
        }
    }
    for face in 0..mesh.face_count() as u32 {
        let sides: Vec<_> = topology.corners(face).map(|at| cutter.side(at)).collect();
        let is_cut = sides.iter().any(|side| side.len() > 2);
        let cells =
            |side: &[u32], other: &[u32]| (side.len() - 1) as u64 * (other.len() - 1) as u64;
        let is_room_for = |more: u64| u64::from(cutter.draft.face_count()) + more <= MAX_FACES;
        let faces = match &sides[..] {
            [a, b, _, _] | [a, b, _] => cells(a, b),
            _ => 1,
        };
        if !is_room_for(faces) {
            return Err(CoreError::TooManyFaces);
        }
        match &sides[..] {
            [_, _, _] | [_, _, _, _] if !is_cut => cutter.draft.keep_face(face),
            [a, b, c] if a.len() == b.len() && b.len() == c.len() => {
                cutter.triangle([a, b, c], face);
            }
            [a, b, c, d]
                if a.len() == c.len() && b.len() == d.len() && is_even(&topology, face) =>
            {
                cutter.grid([a, b, c, d], face);
            }
            _ if is_even(&topology, face) => tile(&mut cutter, &sides, face, scale, spacing)?,
            _ => {
                let look = cutter.look(face);
                cutter.outline(&sides, look);
            }
        }
    }

    let is_same = split.is_none()
        && cutter.points_on.is_empty()
        && cutter.draft.face_count() as usize == mesh.face_count();
    if is_same {
        return Ok(None);
    }
    // Pictures and paint are carried along on the flat faces; only then the points move.
    let draft = cutter.draft;
    let moved: Vec<_> = match &mut curve {
        None => vec![],
        Some(curve) => draft
            .added()
            .filter_map(|(point, origin)| {
                let place = exact(draft.point(point));
                let to = place + curve.shift(origin, place)?;
                Some((point, to.as_vec3().to_array()))
            })
            .collect(),
    };
    let finished = draft.finish()?;
    if moved.is_empty() {
        return Ok(Some(finished.mesh));
    }
    let mut points = finished.mesh.points().to_vec();
    for (point, to) in moved {
        if let Some(point) = finished.point(point) {
            points[point as usize] = to;
        }
    }
    Ok(Some(finished.mesh.with_points(points)?))
}

/// Large faces that bend inwards somewhere become triangles: a cut straight across could leave
/// them. `None` if there are none.
fn without_bays(
    mesh: &MeshData,
    scale: DVec3,
    spacing: f64,
) -> Result<Option<MeshData>, CoreError> {
    let topology = Topology::of(mesh);
    let is_large = |face: u32| {
        let places = topology.points(face).iter();
        let mut places = places.map(|&at| exact(mesh.points()[at as usize]) * scale);
        let first = places.next().unwrap_or_default();
        let [low, high] = places.fold([first; 2], |[low, high], place| {
            [low.min(place), high.max(place)]
        });
        low.distance(high) > spacing * WIDE
    };
    let faces = 0..mesh.face_count() as u32;
    let faces: Vec<_> = faces
        .filter(|&face| topology.points(face).len() > 3 && is_large(face))
        .filter(|&face| !is_even(&topology, face))
        .collect();
    if faces.is_empty() {
        return Ok(None);
    }
    let work = Work::on_all(&topology, [1.0; 3], &Elements::Faces(faces));
    let split = split_to_triangles(&work, TriangleWay::Corners, 0.0)?;
    Ok(Some(split.mesh))
}

fn is_even(topology: &Topology, face: u32) -> bool {
    let places = topology.points(face).iter();
    let places = places.map(|&at| exact(topology.mesh.points()[at as usize]));
    bends_outwards(&places.collect::<Vec<_>>())
}

/// How many parts each edge gets. Loose ones stay whole: no paint lies on them.
fn parts_of_edges(topology: &Topology, scale: DVec3, spacing: f64) -> Vec<u32> {
    let count = topology.edge_count();
    let place = |point: u32| exact(topology.mesh.points()[point as usize]) * scale;
    let length = |edge: u32| {
        let [a, b] = topology.ends(edge).map(place);
        a.distance(b)
    };
    let lengths: Vec<_> = (0..count as u32).map(length).collect();
    let mut rows = Sets::new(count);
    for face in 0..topology.mesh.face_count() as u32 {
        let edges = topology.corners(face).map(|corner| topology.edge(corner));
        let [a, b, c, d] = edges.collect::<Vec<_>>()[..] else {
            continue;
        };
        for [one, other] in [[a, c], [b, d]] {
            let both = [one, other].map(|edge| lengths[edge as usize]);
            if both[0] <= both[1] * UNEQUAL && both[1] <= both[0] * UNEQUAL {
                rows.join(one, other);
            }
        }
    }
    let row: Vec<_> = (0..count as u32).map(|edge| rows.find(edge)).collect();
    let mut longest = vec![0.0_f64; count];
    for (&row, &length) in row.iter().zip(&lengths) {
        longest[row as usize] = longest[row as usize].max(length);
    }
    let parts = row.iter().zip(0..).map(|(&row, edge)| {
        let is_loose = topology.sides(edge).is_empty();
        let length = if is_loose { 0.0 } else { longest[row as usize] };
        parts_of(length, spacing)
    });
    parts.collect()
}

/// A corner of a part of a face, and where it is in the plane of the face, in metres.
type Rim = Vec<(u32, DVec2)>;

/// Cuts a face that bends outwards everywhere into parts of about the same size, however many
/// points there are on its sides: again and again in two, along the shortest way across.
fn tile(
    cutter: &mut Cutter,
    outline: &[Vec<u32>],
    face: u32,
    scale: DVec3,
    spacing: f64,
) -> Result<(), CoreError> {
    let look = cutter.look(face);
    let places = outline.iter().map(|side| cutter.place(side[0]) * scale);
    let places: Vec<_> = places.collect();
    let Some(normal) = area_normal(&places).try_normalize() else {
        cutter.outline(outline, look);
        return Ok(());
    };
    let along = normal.any_orthonormal_vector();
    let across = normal.cross(along);
    let flat = |point: u32| {
        let from = cutter.place(point) * scale - places[0];
        (point, DVec2::new(from.dot(along), from.dot(across)))
    };
    let corners = outline.iter().flat_map(|side| &side[..side.len() - 1]);
    let whole: Rim = corners.map(|&point| flat(point)).collect();
    let mut open = vec![whole];
    while let Some(piece) = open.pop() {
        let Some((from, to, parts)) = way_across(&piece, spacing) else {
            let corners: Vec<_> = piece.iter().map(|(point, _)| *point).collect();
            cutter.draft.push(&corners, look);
            continue;
        };
        let [start, end] = [piece[from], piece[to]];
        let ends = [start, end].map(|(point, _)| cutter.place(point));
        let line = (1..parts).map(|step| {
            let share = f64::from(step) / f64::from(parts);
            let place = ends[0].lerp(ends[1], share).as_vec3();
            let point = cutter.draft.add_point_in(face, place.into());
            (point, start.1.lerp(end.1, share))
        });
        let line: Rim = line.collect();
        let back = line.iter().rev();
        let one = piece[from..=to].iter().chain(back);
        let other = piece[to..].iter().chain(&piece[..=from]).chain(&line);
        let both: [Rim; 2] = [other.copied().collect(), one.copied().collect()];
        open.extend(both);
        if u64::from(cutter.draft.face_count()) + open.len() as u64 > MAX_FACES {
            return Err(CoreError::TooManyFaces);
        }
    }
    Ok(())
}

/// Where a part of a face is best cut in two: from which corner to which other one, and in how many
/// parts. `None` if it is small enough.
///
/// A cut always has fewer parts than the ways around it, so both sides end up with fewer corners
/// than there were, and it comes to an end.
fn way_across(piece: &[(u32, DVec2)], spacing: f64) -> Option<(usize, usize, u32)> {
    let count = piece.len();
    let step = count.div_ceil(MANY);
    let place = |corner: usize| piece[corner].1 - piece[0].1;
    // Twice the area between the first corner and the way from there to each other one.
    let mut swept = vec![0.0; count];
    for corner in 1..count {
        swept[corner] = swept[corner - 1] + place(corner - 1).perp_dot(place(corner));
    }
    let whole = swept[count - 1];
    let mut widest: f64 = 0.0;
    let mut best: Option<(f64, usize, usize, u32)> = None;
    for from in (0..count).step_by(step) {
        for to in (from + 2..count).step_by(step) {
            let (a, b) = (place(from), place(to));
            let length = a.distance(b);
            widest = widest.max(length);
            let parts = parts_of(length, spacing);
            let around = (to - from).min(count - (to - from));
            let one = swept[to] - swept[from] + b.perp_dot(a);
            let least = one.min(whole - one);
            if parts as usize >= around || least <= whole * SLIVER || least <= 0.0 {
                continue;
            }
            let score = length * length / least;
            if best.is_none_or(|(known, ..)| score < known) {
                best = Some((score, from, to, parts));
            }
        }
    }
    let (_, from, to, parts) = best.filter(|_| widest > spacing * WIDE)?;
    Some((from, to, parts))
}

/// What a surface looks like that is only made of flat faces.
struct Curve<'a> {
    topology: &'a Topology<'a>,
    curves: Curves,
    /// Points in the same face come one after the other.
    last: Option<(u32, Option<Bulge>)>,
}

/// How a curved face stands out from its corners.
struct Bulge {
    sheet: Picture,
    corners: usize,
    /// For two of its corners, four times what the middle between them stands out.
    pairs: Vec<(usize, usize, DVec3)>,
}

/// Bends that turn less than this from one point to the next are rounding errors.
const STRAIGHT: f64 = 1e-5;
/// A curved face with more corners than this is left alone: each is compared with each.
const MANY_CORNERS: usize = 64;

/// Four times what the curve between two points stands out in its middle. It is the part of a
/// circle that leaves both in the direction one sees there. If one of them says that it goes on
/// straight, like at the foot of a cone towards its tip, it does.
fn bend([from, to]: [DVec3; 2], normals: [DVec3; 2]) -> DVec3 {
    let way = to - from;
    let falls = [-way.dot(normals[0]), way.dot(normals[1])];
    let least = STRAIGHT * way.length();
    let is_bent = falls.iter().all(|fall| *fall > least) || falls.iter().all(|fall| *fall < -least);
    if !is_bent {
        return DVec3::ZERO;
    }
    let fall = if falls[0].abs() < falls[1].abs() {
        falls[0]
    } else {
        falls[1]
    };
    let sum = normals[0] + normals[1];
    // The cosine of half the angle between them. Where they are far apart it is no circle any more.
    let turn = (sum.length() / 2.0).max(0.5);
    sum * (fall / (turn * (1.0 + turn)))
}

impl<'a> Curve<'a> {
    /// `None` if all faces look flat.
    fn of(topology: &'a Topology<'a>) -> Option<Self> {
        Some(Self {
            topology,
            curves: Curves::of(topology.mesh)?,
            last: None,
        })
    }

    fn place(&self, point: u32) -> DVec3 {
        exact(self.topology.mesh.points()[point as usize])
    }

    fn normal(&mut self, corner: u32) -> DVec3 {
        let point = self.topology.point(corner);
        exact(self.curves.normal(self.topology.mesh, corner, point))
    }

    /// From a place on a flat face to the curve. `None` if it stays.
    fn shift(&mut self, origin: Origin, place: DVec3) -> Option<DVec3> {
        let shift = match origin {
            Origin::On(ends) => self.on_edge(ends, place),
            Origin::In(face) => self.in_face(face, place)?,
            Origin::Copy(_) | Origin::New => return None,
        };
        (shift != DVec3::ZERO && shift.is_finite()).then_some(shift)
    }

    /// An edge between two surfaces lies on both of them.
    fn on_edge(&mut self, ends: [u32; 2], place: DVec3) -> DVec3 {
        let topology = self.topology;
        let edge = topology.edge_between(ends[0], ends[1]);
        let beside = edge.map(|edge| topology.sides(edge)).unwrap_or_default();
        if beside.len() > 2 {
            return DVec3::ZERO;
        }
        let places = ends.map(|end| self.place(end));
        let mut known: Option<[DVec3; 2]> = None;
        let mut sum = DVec3::ZERO;
        for &corner in beside {
            let mut normals = [corner, topology.next(corner)].map(|it| self.normal(it));
            if topology.point(corner) != ends[0] {
                normals.reverse();
            }
            let is_same =
                |other: [DVec3; 2]| (0..2).all(|end| normals[end].distance(other[end]) < STRAIGHT);
            if !known.is_some_and(is_same) {
                sum += bend(places, normals);
            }
            known = Some(normals);
        }
        let way = places[1] - places[0];
        let share = (place - places[0]).dot(way) / way.length_squared();
        sum * share * (1.0 - share)
    }

    fn in_face(&mut self, face: u32, place: DVec3) -> Option<DVec3> {
        let known = match self.last.take() {
            Some((it, known)) if it == face => known,
            _ => self.bulge(face),
        };
        let shift = known.as_ref().and_then(|bulge| bulge.at(place));
        self.last = Some((face, known));
        shift
    }

    fn bulge(&mut self, face: u32) -> Option<Bulge> {
        let corners = self.topology.corners(face);
        if corners.len() > MANY_CORNERS {
            return None;
        }
        let normals: Vec<_> = corners.map(|corner| self.normal(corner)).collect();
        let points = self.topology.points(face).iter();
        let places: Vec<_> = points.map(|&point| self.place(point)).collect();
        let mut pairs = vec![];
        for b in 1..places.len() {
            for a in 0..b {
                let bend = bend([places[a], places[b]], [normals[a], normals[b]]);
                if bend != DVec3::ZERO {
                    pairs.push((a, b, bend));
                }
            }
        }
        if pairs.is_empty() {
            return None;
        }
        Some(Bulge {
            sheet: Picture::empty(&places)?,
            corners: places.len(),
            pairs,
        })
    }
}

impl Bulge {
    fn at(&self, place: DVec3) -> Option<DVec3> {
        let shares = match self.sheet.shares(place)? {
            Shares::Corner(_) => return None,
            Shares::Side([a, b], share) => {
                let mut shares = vec![0.0; self.corners];
                (shares[a], shares[b]) = (1.0 - share, share);
                shares
            }
            Shares::All(shares) => {
                let sum: f64 = shares.iter().sum();
                shares.iter().map(|share| share / sum).collect()
            }
        };
        let parts = self.pairs.iter();
        Some(
            parts
                .map(|&(a, b, bend)| bend * shares[a] * shares[b])
                .sum(),
        )
    }
}
