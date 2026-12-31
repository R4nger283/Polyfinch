//! Solid bodies joined to one, cut out of each other, or reduced to what they share.
//!
//! The hard part, where the surfaces meet, is done by `manifold-rust`. It knows only
//! triangles and closed bodies. Here faces are split before, and what is left of each face is put
//! together again afterwards.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use glam::DVec3;
use manifold_rust::manifold::Manifold;
use manifold_rust::types::{BooleanEngine, Error, MeshGL64, OpType};
use serde::{Deserialize, Serialize};

use super::body::Body;
use super::coats::PaintedFace;
use super::space::{Space, area_normal, exact};
use super::topology::Sets;
use super::uvs::{Picture, uvs_or_plain};
use crate::coat::{BARE, Coat};
use crate::mesh::{EdgeMark, FaceLook, Look, MarkedEdge, MeshData, sides};
use crate::modifiers::MAX_PARTS;
use crate::transform::Transform;
use crate::unwrap::Laid;

/// What becomes of bodies that stand in each other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "catalog", derive(schemars::JsonSchema))]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum Combining {
    /// One body, without the walls inside.
    Join,
    /// The others are cut out of the first one, like holes.
    #[default]
    Cut,
    /// Only what lies in all of them stays.
    Overlap,
}

/// Why bodies cannot be combined.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Flaw {
    /// The first one is not closed, so that nobody can say what is inside of it.
    Open,
    /// One of the others is not closed: which one, counted from 0.
    OtherOpen(usize),
    /// They share nothing.
    Apart,
    /// Nothing would be left.
    NothingLeft,
    /// The pieces of one of them run through each other everywhere.
    TooManyFaces,
    Failed,
}

/// Another body, and where it stands in the world. `M` stands for its geometry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Other<M = Arc<MeshData>> {
    pub mesh: M,
    pub transform: Transform,
    /// For each slot of its faces the one that they get in the first body, or the first one where
    /// nothing is said.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub slots: Vec<u16>,
}

impl<M> Other<M> {
    fn slot(&self, own: u16) -> u16 {
        self.slots.get(usize::from(own)).copied().unwrap_or(0)
    }
}

/// Surfaces that are nearer to each other than this part of the size of the first body are meant
/// to touch. Otherwise a hole that is as deep as the plate is thick would leave a skin that is
/// thinner than an atom.
const TOUCHING: f64 = 1e-6;
/// The same for bodies far away from the origin, where positions are less exact.
const ROUNDING: f64 = 4.0 * f32::EPSILON as f64;
/// How far a corner may stand out of a flat face, as a part of its size.
const FLAT: f64 = 1e-5;
/// Pieces of one body that run through each other may become so many times as many triangles, and
/// always `FEW_TRIANGLES`. Beyond that a body mostly runs through itself everywhere, and every
/// further step multiplies them again: 657 thousand once became 11 million, in minutes and with
/// gigabytes of memory.
const GROWTH: usize = 10;
const FEW_TRIANGLES: usize = 100_000;

/// `None` if nothing changes. The result has the measure of the first one, which stands at
/// `transform`.
pub(crate) fn combine(
    first: &MeshData,
    transform: Transform,
    others: &[Other],
    how: Combining,
) -> Result<Option<MeshData>, Flaw> {
    if others.is_empty() {
        return Ok(None);
    }
    // Everything is calculated in the measure of the world, but around the first body and turned
    // like it: what is flush there has equal numbers, wherever the two of them stand.
    let own = Space::of(Transform {
        scale: transform.scale,
        ..Transform::default()
    });
    let frame = Space::of(Transform {
        scale: [1.0; 3],
        ..transform
    });
    let body = Body::of(first, |point| own.to_world(point));
    let size = body.box_size();
    let far = |transform: &Transform| exact(transform.position).abs().max_element();

    let mut bodies = vec![];
    for (number, other) in others.iter().enumerate() {
        let space = Space::of(other.transform);
        let place = |point| frame.to_local_exact(space.to_world(point));
        let mut new = Body::of(&other.mesh, place);
        let reach = size + far(&transform).max(far(&other.transform));
        let slack = (size * TOUCHING).max(reach * ROUNDING);
        if !new.may_touch(&body, slack) {
            match how {
                Combining::Join => {}
                Combining::Cut => continue,
                Combining::Overlap => return Err(Flaw::Apart),
            }
        }
        new.snap_to(&body, slack);
        bodies.push((number, new));
    }
    if bodies.is_empty() {
        return Ok(None);
    }

    let mut result = body.solid(0)?.ok_or(Flaw::Open)?;
    let operation = match how {
        Combining::Join => OpType::Add,
        Combining::Cut => OpType::Subtract,
        Combining::Overlap => OpType::Intersect,
    };
    for (number, (place, other)) in (1..).zip(&bodies) {
        let other = other.solid(number)?.ok_or(Flaw::OtherOpen(*place))?;
        result = result.boolean_with_engine(&other, operation, BooleanEngine::Exact);
        if result.status() != Error::NoError {
            return Err(Flaw::Failed);
        }
    }
    if result.is_empty() {
        return Err(match how {
            Combining::Overlap => Flaw::Apart,
            _ => Flaw::NothingLeft,
        });
    }
    let mut all = vec![body];
    let mut from = vec![None];
    for (number, body) in bodies {
        all.push(body);
        from.push(others.get(number));
    }
    let slot = |body: usize, own: u16| match from.get(body) {
        Some(Some(other)) => other.slot(own),
        _ => own,
    };
    let mesh = Assembly::of(&result, &all, own, slot).and_then(|it| it.into_mesh(first));
    mesh.map(Some).ok_or(Flaw::Failed)
}

/// A mesh whose pieces stand in each other, as one body without the walls inside. `None` if it has
/// no such pieces, is not closed, or cannot be made one.
pub(crate) fn joined(mesh: &MeshData) -> Option<MeshData> {
    let own = Space::of(Transform::default());
    let body = Body::of(mesh, |point| own.to_world(point));
    let triangles = match body.wrong_triangles() {
        Some(wrong) => body.turned(&wrong).into(),
        None => Cow::from(&body.triangles),
    };
    let whole = body.joined_pieces(0, &triangles).ok()??;
    let is_other = whole.num_tri() != triangles.len();
    let new = is_other.then(|| Assembly::of(&whole, &[body], own, |_, slot| slot))??;
    new.into_mesh(mesh)
}

/// One body out of several that lie in a row. Neighbours first and then their unions: one after the
/// other, a thousand of them would take a thousand times as long as one. `None` if it fails.
///
/// Thin plates through each other become a hundred times as many triangles, so it stops at `most`.
fn whole_of(mut solids: Vec<Manifold>, most: usize) -> Result<Option<Manifold>, Flaw> {
    while solids.len() > 1 {
        let mut count = 0;
        let mut unions = Vec::with_capacity(solids.len().div_ceil(2));
        for pair in solids.chunks(2) {
            let union = match pair {
                [a, b] => a.boolean_with_engine(b, OpType::Add, BooleanEngine::Exact),
                _ => pair[0].clone(),
            };
            count += union.num_tri();
            if count > most {
                return Err(Flaw::TooManyFaces);
            }
            unions.push(union);
        }
        solids = unions;
    }
    let whole = solids.pop();
    Ok(whole.filter(|whole| whole.status() == Error::NoError && !whole.is_empty()))
}

impl Body<'_> {
    fn corners(&self) -> [DVec3; 2] {
        let start = [DVec3::INFINITY, DVec3::NEG_INFINITY];
        let used = self.triangles.as_flattened().iter();
        used.map(|&point| self.points[point as usize])
            .fold(start, |[low, high], point| {
                [low.min(point), high.max(point)]
            })
    }

    fn box_size(&self) -> f64 {
        let [low, high] = self.corners();
        (high - low).max_element().max(0.0)
    }

    fn may_touch(&self, other: &Self, slack: f64) -> bool {
        let ([low, high], [from, to]) = (self.corners(), other.corners());
        low.cmple(to + slack).all() && high.cmpge(from - slack).all()
    }

    /// Moves points into the planes through points of the other body that are as good as there.
    fn snap_to(&mut self, other: &Self, slack: f64) {
        for axis in 0..3 {
            let mut values: Vec<_> = other.points.iter().map(|point| point[axis]).collect();
            values.sort_unstable_by(f64::total_cmp);
            values.dedup();
            for point in &mut self.points {
                let value = point[axis];
                let next = values.partition_point(|it| *it < value);
                let near = [next.checked_sub(1), Some(next)].into_iter().flatten();
                let near = near.filter_map(|at| values.get(at).copied());
                let nearest = near.min_by(|a, b| (a - value).abs().total_cmp(&(b - value).abs()));
                if let Some(nearest) = nearest.filter(|it| (it - value).abs() <= slack) {
                    point[axis] = nearest;
                }
            }
        }
    }

    /// `None` if it is not closed.
    fn solid(&self, number: u32) -> Result<Option<Manifold>, Flaw> {
        let is_fine = |solid: &Manifold| solid.status() == Error::NoError && !solid.is_empty();
        let mut triangles = Cow::from(&self.triangles);
        let mut solid = self.imported(number, &triangles, &self.faces);
        if !is_fine(&solid) {
            // Perhaps only some of its faces look the wrong way.
            let Some(wrong) = self.wrong_triangles() else {
                return Ok(None);
            };
            triangles = self.turned(&wrong).into();
            solid = self.imported(number, &triangles, &self.faces);
        }
        if !is_fine(&solid) {
            return Ok(None);
        }
        if self.is_partly_inside_out(&triangles) {
            return Ok(Some(solid.repair_orientation()));
        }
        if !solid.has_self_intersections() {
            return Ok(Some(solid));
        }
        // Pieces that stand in each other count twice where they overlap, and what is cut out
        // twice would be missing elsewhere.
        let joined = self.joined_pieces(number, &triangles)?;
        Ok(Some(joined.unwrap_or(solid)))
    }

    /// Without the walls that its pieces have inside each other. `None` if there is only one.
    ///
    /// The library has an engine of its own for bodies like this (`Robust`), but it calculates with
    /// fractions and can take a minute for two thousand triangles. The usual one leaves a closed
    /// mesh as well, even where a single piece runs through itself.
    fn joined_pieces(&self, number: u32, triangles: &[[u32; 3]]) -> Result<Option<Manifold>, Flaw> {
        let numbers = |of: &dyn Fn(u32) -> u32, count: usize| {
            let mut sets = Sets::new(count);
            for corners in self.mesh.faces() {
                for sides in corners.windows(2) {
                    sets.join(of(sides[0]), of(sides[1]));
                }
            }
            let first = |face: &u32| self.mesh.face(*face as usize).map_or(0, |it| it[0]);
            let all = self.faces.iter().map(|face| sets.find(of(first(face))));
            all.collect::<Vec<_>>()
        };
        // Two boxes that touch are two pieces, unless they are only closed together.
        let own = numbers(&|point| point, self.mesh.point_count());
        let welded = numbers(&|point| self.point_of[point as usize], self.points.len());
        for piece_of in [own, welded] {
            let mut pieces: BTreeMap<u32, (Vec<[u32; 3]>, Vec<u32>)> = BTreeMap::new();
            for ((triangle, face), piece) in triangles.iter().zip(&self.faces).zip(piece_of) {
                let (triangles, faces) = pieces.entry(piece).or_default();
                triangles.push(*triangle);
                faces.push(*face);
            }
            if pieces.len() < 2 {
                continue;
            }
            let [low, high] = self.corners();
            let axis = (high - low).max_position();
            let along = |triangles: &[[u32; 3]]| self.points[triangles[0][0] as usize][axis];
            let mut pieces: Vec<_> = pieces.into_values().collect();
            pieces.sort_by(|(a, _), (b, _)| along(a).total_cmp(&along(b)));
            let import = |(triangles, faces): (Vec<_>, Vec<_>)| {
                let solid = self.imported(number, &triangles, &faces);
                (solid.status() == Error::NoError && !solid.is_empty()).then_some(solid)
            };
            let solids: Option<Vec<_>> = pieces.into_iter().map(import).collect();
            let most = (GROWTH * triangles.len()).clamp(FEW_TRIANGLES, MAX_PARTS);
            let whole = solids.map(|solids| whole_of(solids, most));
            if let Some(whole) = whole.transpose()?.flatten() {
                return Ok(Some(whole));
            }
        }
        Ok(None)
    }

    fn imported(&self, number: u32, triangles: &[[u32; 3]], faces: &[u32]) -> Manifold {
        let mut points = vec![];
        let mut numbers = HashMap::with_capacity(triangles.len());
        let corners = triangles.as_flattened().iter().map(|&point| {
            *numbers.entry(point).or_insert_with(|| {
                points.extend(self.points[point as usize].to_array());
                points.len() as u64 / 3 - 1
            })
        });
        let tri_verts = corners.collect();
        Manifold::from_mesh_gl64(&MeshGL64 {
            num_prop: 3,
            vert_properties: points,
            tri_verts,
            face_id: faces.iter().map(|&face| u64::from(face)).collect(),
            run_original_id: vec![number],
            ..MeshGL64::default()
        })
    }

    /// Whether one of its pieces has its front inside. That may also be a hollow, which is right.
    fn is_partly_inside_out(&self, triangles: &[[u32; 3]]) -> bool {
        let mut pieces = Sets::new(self.points.len());
        for [a, b, c] in triangles {
            pieces.join(*a, *b);
            pieces.join(*b, *c);
        }
        let mut volumes = vec![0.0; self.points.len()];
        let origin = self.points.first().copied().unwrap_or_default();
        for triangle in triangles {
            let [a, b, c] = triangle.map(|point| self.points[point as usize] - origin);
            volumes[pieces.find(triangle[0]) as usize] += a.dot(b.cross(c));
        }
        volumes.iter().any(|volume| *volume < 0.0)
    }
}

/// The faces of the result, while they are put together.
struct Assembly {
    points: Vec<[f32; 3]>,
    faces: Vec<Vec<u32>>,
    /// The body and the face there that each one is a part of.
    origins: Vec<(u32, u32)>,
    face_looks: Vec<FaceLook>,
    marks: Vec<MarkedEdge>,
    /// For every corner its place in the picture; empty if none of the bodies has one.
    uvs: Vec<[f32; 2]>,
    /// How the first body that has one was laid out.
    laid: Option<Laid>,
    /// For every point its paint; empty if none of the bodies has any.
    coats: Vec<Coat>,
}

impl Assembly {
    /// `slot`: which slot the faces of a body get that had this one there.
    fn of(
        result: &Manifold,
        bodies: &[Body],
        own: Space,
        slot: impl Fn(usize, u16) -> u16,
    ) -> Option<Self> {
        let mesh = result.get_mesh_gl64(-1);
        let width = usize::try_from(mesh.num_prop).ok()?;
        let position = |point: u64| {
            let start = usize::try_from(point).ok()? * width;
            let place = mesh.vert_properties.get(start..start + 3)?;
            let place = own.to_local(DVec3::new(place[0], place[1], place[2]));
            Some(place.map(|value| value + 0.0))
        };

        // One that has several looks comes several times.
        let mut same: HashMap<u64, u64> = HashMap::new();
        for (&from, &to) in mesh.merge_from_vert.iter().zip(&mesh.merge_to_vert) {
            same.insert(from, to);
        }
        let mut points: Vec<[f32; 3]> = vec![];
        let mut numbers: HashMap<u64, u32> = HashMap::new();
        let mut triangles = Vec::with_capacity(mesh.tri_verts.len() / 3);
        for corners in mesh.tri_verts.as_chunks::<3>().0 {
            let mut triangle = [0; 3];
            for (new, &old) in triangle.iter_mut().zip(corners) {
                let mut old = old;
                while let Some(&other) = same.get(&old).filter(|other| **other != old) {
                    old = other;
                }
                *new = match numbers.get(&old) {
                    Some(&number) => number,
                    None => {
                        points.push(position(old)?);
                        let number = u32::try_from(points.len() - 1).ok()?;
                        numbers.insert(old, number);
                        number
                    }
                };
            }
            triangles.push(triangle);
        }

        // Edges that are too short for 32-bit numbers disappear.
        let mut merged = Sets::new(points.len());
        for [a, b] in triangles.iter().flat_map(|corners| sides(corners)) {
            if points[a as usize] == points[b as usize] {
                merged.join(a, b);
            }
        }

        let mut runs = mesh.run_original_id.iter().zip(mesh.run_index.windows(2));
        let mut run = runs.next();
        let mut parts: BTreeMap<(u32, u32), Vec<[u32; 3]>> = BTreeMap::new();
        for (number, triangle) in triangles.iter().enumerate() {
            while run.is_some_and(|(_, ends)| 3 * number as u64 >= ends[1]) {
                run = runs.next();
            }
            let [a, b, c] = triangle.map(|point| merged.find(point));
            if a != b && b != c && a != c {
                let face = u32::try_from(*mesh.face_id.get(number)?).ok()?;
                let origin = (*run?.0, face);
                parts.entry(origin).or_default().push([a, b, c]);
            }
        }

        let mut all = Self {
            points,
            faces: vec![],
            origins: vec![],
            face_looks: vec![],
            marks: vec![],
            uvs: vec![],
            laid: None,
            coats: vec![],
        };
        for ((number, face), parts) in parts {
            let body = bodies.get(number as usize)?;
            let look = body.mesh.face_look(face as usize);
            let look = FaceLook {
                slot: slot(number as usize, look.slot),
                ..look
            };
            for corners in body.put_together(face, parts) {
                all.faces.push(corners);
                all.origins.push((number, face));
                all.face_looks.push(look);
            }
        }
        all.find_marks(bodies);
        all.find_uvs(bodies, own);
        all.find_coats(bodies, own);
        Some(all)
    }

    /// What is left of a face shows what was there before. Where one body cuts into another, the
    /// new walls are faces of its own, turned inside out.
    fn find_uvs(&mut self, bodies: &[Body], own: Space) {
        if bodies.iter().all(|body| body.mesh.uvs().is_empty()) {
            return;
        }
        let laid = bodies.iter().filter_map(|body| body.mesh.laid());
        self.laid = laid.reduce(Laid::and);
        let shown: Vec<_> = bodies.iter().map(|body| uvs_or_plain(body.mesh)).collect();
        // Parts of the same face come one after the other.
        let mut last: Option<((u32, u32), Option<Picture>)> = None;
        for (corners, &origin) in self.faces.iter().zip(&self.origins) {
            if last.as_ref().is_none_or(|(of, _)| *of != origin) {
                let (body, face) = (origin.0 as usize, origin.1 as usize);
                let picture = bodies
                    .get(body)
                    .and_then(|body| body.picture(face, &shown[origin.0 as usize]));
                last = Some((origin, picture));
            }
            let picture = last.as_ref().and_then(|(_, picture)| picture.as_ref());
            self.uvs.extend(corners.iter().map(|&point| {
                let place = own.to_world(self.points[point as usize]);
                picture.map_or([0.0; 2], |it| it.at(place).as_vec2().to_array())
            }));
        }
    }

    /// What is left of a face keeps its paint. Where two bodies meet the first one decides.
    fn find_coats(&mut self, bodies: &[Body], own: Space) {
        if bodies.iter().all(|body| body.mesh.coats().is_empty()) {
            return;
        }
        let mut coats = vec![None; self.points.len()];
        // Parts of the same face come one after the other.
        let mut last: Option<((u32, u32), PaintedFace)> = None;
        for (corners, &origin) in self.faces.iter().zip(&self.origins) {
            let Some(body) = bodies.get(origin.0 as usize) else {
                continue;
            };
            let painted = match last.take() {
                Some((of, painted)) if of == origin => painted,
                _ => PaintedFace::of(body.mesh, origin.1 as usize, |point| body.place(point)),
            };
            for &point in corners {
                let coat = &mut coats[point as usize];
                if coat.is_none() {
                    let place = own.to_world(self.points[point as usize]);
                    *coat = Some(painted.at(place));
                }
            }
            last = Some((origin, painted));
        }
        self.coats = coats.into_iter().map(|it| it.unwrap_or(BARE)).collect();
    }

    /// Edges look as before. Where the surface of one body ends at that of another one there is
    /// an edge, also between two curved surfaces.
    fn find_marks(&mut self, bodies: &[Body]) {
        let marks: Vec<_> = bodies.iter().map(Body::marks).collect();
        let is_plain = marks.iter().all(HashMap::is_empty);
        let is_smooth = |face: usize| self.face_looks[face].smooth;
        if is_plain && !self.face_looks.iter().any(|look| look.smooth) {
            return;
        }
        let mut first_side: HashMap<[u32; 2], usize> = HashMap::new();
        for (face, corners) in self.faces.iter().enumerate() {
            for [a, b] in sides(corners) {
                let Some(other) = first_side.insert([a, b], face) else {
                    continue;
                };
                let ((body, one), (other_body, two)) = (self.origins[face], self.origins[other]);
                let mark = match body == other_body {
                    true => {
                        let faces = (one.min(two), one.max(two));
                        marks[body as usize].get(&faces).copied()
                    }
                    false => (is_smooth(face) && is_smooth(other)).then(|| Look::Sharp.into()),
                };
                self.marks.extend(mark.map(|mark| ([a, b], mark)));
            }
        }
    }

    /// `first` may have edges and points without a face, which nothing can be cut out of.
    fn into_mesh(self, first: &MeshData) -> Option<MeshData> {
        let Self {
            points: all,
            faces,
            mut marks,
            face_looks,
            uvs,
            laid,
            coats: painted,
            ..
        } = self;
        let mut points = vec![];
        let mut numbers = vec![u32::MAX; all.len()];
        let mut number_of = |point: u32, points: &mut Vec<[f32; 3]>| {
            let number = &mut numbers[point as usize];
            if *number == u32::MAX {
                *number = points.len() as u32;
                points.push(all[point as usize]);
            }
            *number
        };
        let (mut starts, mut corners) = (vec![0], vec![]);
        for face in &faces {
            for &point in face {
                corners.push(number_of(point, &mut points));
            }
            starts.push(corners.len() as u32);
        }
        for (edge, _) in &mut marks {
            *edge = edge.map(|point| number_of(point, &mut points));
        }

        let mut is_used = vec![false; first.point_count()];
        for &point in first.corners() {
            is_used[point as usize] = true;
        }
        let mut added = HashMap::new();
        for (point, _) in (0..).zip(&is_used).filter(|(_, is_used)| !**is_used) {
            added.insert(point, points.len() as u32);
            points.push(first.points()[point as usize]);
        }
        let mut edges = vec![];
        for edge in first.loose_edges() {
            edges.push(edge.map(|point| {
                *added.entry(point).or_insert_with(|| {
                    points.push(first.points()[point as usize]);
                    points.len() as u32 - 1
                })
            }));
        }
        let mut coats = vec![];
        if !painted.is_empty() {
            coats.resize(points.len(), BARE);
            for (&number, coat) in numbers.iter().zip(painted) {
                if number != u32::MAX {
                    coats[number as usize] = coat;
                }
            }
            for (&point, &number) in &added {
                coats[number as usize] = first.coat(point as usize);
            }
        }
        let mesh = MeshData::new(points, starts, corners).ok()?;
        let mesh = mesh.with_loose_edges(edges).ok()?;
        let mesh = mesh.with_face_looks(face_looks).ok()?;
        let mesh = mesh.with_edge_marks(marks).ok()?;
        let mesh = mesh.with_uvs_laid(uvs, laid).ok()?;
        mesh.with_coats(coats).ok()
    }
}

impl Body<'_> {
    /// Where a point of the mesh stands.
    fn place(&self, point: u32) -> DVec3 {
        let point = self.point_of.get(point as usize);
        let place = point.and_then(|&point| self.points.get(point as usize));
        place.copied().unwrap_or_default()
    }

    /// A face with its part of the picture, as large as the body stands there.
    fn picture(&self, face: usize, uvs: &[[f32; 2]]) -> Option<Picture> {
        let corners = self.mesh.face(face)?;
        let start = *self.mesh.face_starts().get(face)? as usize;
        let places = corners.iter().map(|&point| {
            let point = *self.point_of.get(point as usize)?;
            self.points.get(point as usize).copied()
        });
        let places: Option<Vec<_>> = places.collect();
        Picture::of(&places?, uvs.get(start..start + corners.len())?)
    }

    /// What is said about its edges, by the two faces there.
    fn marks(&self) -> HashMap<(u32, u32), EdgeMark> {
        let mut marks = HashMap::new();
        if self.mesh.edge_marks().is_empty() {
            return marks;
        }
        let mut first_side = HashMap::new();
        for (face, corners) in (0..).zip(self.mesh.faces()) {
            for [a, b] in sides(corners) {
                let mark = self.mesh.edge_mark(a, b);
                if !mark.says_nothing()
                    && let Some(other) = first_side.insert([a, b], face)
                {
                    marks.insert((face.min(other), face.max(other)), mark);
                }
            }
        }
        marks
    }

    /// Makes as few faces as possible out of what is left of one face. One with a hole cannot be
    /// a single face.
    fn put_together(&self, face: u32, parts: Vec<[u32; 3]>) -> Vec<Vec<u32>> {
        let old = self.mesh.face(face as usize).unwrap_or_default();
        let is_whole = || {
            let new: HashSet<_> = parts.as_flattened().iter().collect();
            parts.len() + 2 == old.len() && new.len() == old.len()
        };
        if parts.len() > 1 && (self.is_flat(old) || is_whole()) {
            outlines(&parts)
        } else {
            parts.into_iter().map(|part| part.to_vec()).collect()
        }
    }

    fn is_flat(&self, corners: &[u32]) -> bool {
        let places = corners.iter().map(|&point| self.point_of[point as usize]);
        let places: Vec<_> = places.map(|point| self.points[point as usize]).collect();
        let Some(normal) = area_normal(&places).try_normalize() else {
            return false;
        };
        let start = places[0];
        let size = places.iter().map(|place| (place - start).length());
        let size = size.fold(0.0, f64::max);
        let mut heights = places.iter().map(|place| (place - start).dot(normal));
        heights.all(|height| height.abs() <= size * FLAT)
    }
}

/// Joins triangles of one plane to outlines that do not touch themselves. Starts with one of them
/// and takes in its neighbours, as long as that works.
fn outlines(triangles: &[[u32; 3]]) -> Vec<Vec<u32>> {
    let mut beside = HashMap::with_capacity(3 * triangles.len());
    for (number, triangle) in triangles.iter().enumerate() {
        for corner in 0..3 {
            let side = [triangle[corner], triangle[(corner + 1) % 3]];
            beside.insert(side, (number, triangle[(corner + 2) % 3]));
        }
    }
    let mut is_done = vec![false; triangles.len()];
    let mut all = vec![];
    for start in 0..triangles.len() {
        if is_done[start] {
            continue;
        }
        is_done[start] = true;
        let [a, b, c] = triangles[start];
        let mut next = HashMap::from([(a, b), (b, c), (c, a)]);
        let mut inside = HashSet::new();
        // The newest side last, which it goes on with.
        let mut open = vec![[c, a], [b, c], [a, b]];
        while let Some([a, b]) = open.pop() {
            if next.get(&a) != Some(&b) {
                continue;
            }
            let Some(&(number, c)) = beside.get(&[b, a]).filter(|(it, _)| !is_done[*it]) else {
                continue;
            };
            if next.get(&b) == Some(&c) && next.len() > 3 {
                next.insert(a, c);
                next.remove(&b);
                inside.insert(b);
                open.push([a, c]);
            } else if next.get(&c) == Some(&a) && next.len() > 3 {
                next.insert(c, b);
                next.remove(&a);
                inside.insert(a);
                open.push([c, b]);
            } else if !next.contains_key(&c) && !inside.contains(&c) {
                next.insert(a, c);
                next.insert(c, b);
                open.extend([[c, b], [a, c]]);
            } else {
                continue;
            }
            is_done[number] = true;
        }
        let first = *next.keys().min().unwrap_or(&a);
        let mut outline = vec![first];
        let mut point = next[&first];
        while point != first {
            outline.push(point);
            point = next[&point];
        }
        all.push(outline);
    }
    all
}

#[cfg(test)]
#[path = "combine_tests.rs"]
mod tests;
