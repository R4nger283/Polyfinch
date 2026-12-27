//! Repairs what modelling and importing leave behind. The tools look at what is selected first;
//! if there is nothing to do for them, or nothing is selected, at the whole object: most tools
//! leave something selected, and nobody who looks for holes thinks of that.

use std::collections::{HashMap, HashSet, VecDeque};

use glam::{DVec3, I64Vec3};

use super::dissolve::{Joined, join_faces};
use super::draft::Draft;
use super::merge::{collapse, sorted};
use super::space::area_normal;
use super::topology::{Sets, Topology};
use super::{ElementKind, Elements, Outcome, Work};
use crate::error::CoreError;
use crate::mesh::{FaceLook, MeshData};
use crate::shapes::{SIZE_RANGE, ShapeError};

/// Makes one point out of those that lie no farther apart than `distance`, in metres.
pub(crate) fn merge_near(work: &Work, distance: f32) -> Result<Outcome, CoreError> {
    if !SIZE_RANGE.contains(&distance) {
        return Err(ShapeError::SizeOutOfRange {
            size: distance,
            min: *SIZE_RANGE.start(),
            max: *SIZE_RANGE.end(),
        }
        .into());
    }
    let selected = work.marks.point_list();
    let all: Vec<_> = (0..work.topology.mesh.point_count() as u32).collect();
    for points in [selected, all] {
        if let Some(target) = near_ones(work, &points, f64::from(distance)) {
            return collapse(work, &points, &target, false);
        }
    }
    Err(CoreError::NothingChanges)
}

/// The same with a whole object, as it is seen when it is stretched by `scale`.
pub(crate) fn merge_all_near(
    mesh: &MeshData,
    scale: [f32; 3],
    distance: f32,
) -> Result<MeshData, CoreError> {
    let topology = Topology::of(mesh);
    let work = Work::on_all(&topology, scale, &Elements::none(ElementKind::Points));
    Ok(merge_near(&work, distance)?.mesh)
}

/// Makes one point out of those of these that lie no farther apart than `distance`.
pub(super) fn stitch(
    work: &Work,
    points: &[u32],
    distance: f64,
) -> Option<Result<Outcome, CoreError>> {
    let target = near_ones(work, points, distance)?;
    Some(collapse(work, points, &target, false))
}

/// For every point the one that it becomes; `None` if all stay what they are. With a mirror the
/// points of one side look for theirs, and their images become the images of those.
fn near_ones(work: &Work, points: &[u32], reach: f64) -> Option<Vec<u32>> {
    let mut target: Vec<u32> = (0..work.topology.mesh.point_count() as u32).collect();
    let mut kept: HashMap<I64Vec3, Vec<(u32, DVec3)>> = HashMap::new();
    let mut found = false;
    let image = |point: u32| {
        let image = work.image(point);
        image.filter(|image| points.binary_search(image).is_ok())
    };
    let meets_image = |point: u32| {
        let image = image(point).map(|image| work.place(image));
        image.is_some_and(|image| image.distance(work.place(point)) <= reach)
    };
    let is_repeated = |point: u32| match image(point) {
        Some(image) if work.follows(point) == work.follows(image) => image < point,
        Some(_) => work.follows(point),
        None => false,
    };
    // Whatever meets in the mirror first: it stays there, and others may join it from both sides.
    let ones = points.iter().copied().filter(|&point| !is_repeated(point));
    let (middle, beside): (Vec<_>, Vec<_>) = ones.partition(|&point| meets_image(point));
    let mut waiting: VecDeque<_> = middle.into_iter().chain(beside).collect();
    let mut is_alone = HashSet::new();
    while let Some(point) = waiting.pop_front() {
        let own = image(point).filter(|_| !is_alone.contains(&point));
        let is_middle = own.is_some() && meets_image(point);
        let place = match is_middle {
            true => work.place_in_mirror(point),
            false => work.place(point),
        };
        // Twice as large as the reach: what is near lies in this cell or in the one beside it on
        // the nearer side, for each axis.
        let cell = place / (2.0 * reach);
        let here = cell.floor().as_i64vec3();
        let side = (cell - cell.floor()).map(|part| if part < 0.5 { -1.0 } else { 1.0 });
        let side = side.as_i64vec3();
        let near = (0..8).filter_map(|corner| {
            let steps = I64Vec3::new(corner & 1, corner >> 1 & 1, corner >> 2 & 1);
            // A file may put a point so far away that no cell has a number beside its own.
            kept.get(&here.wrapping_add(steps * side))
        });
        let near = near.flatten();
        let near = near.map(|&(other, there)| (place.distance(there), other));
        let near = near.filter(|(away, _)| *away <= reach);
        let nearest = near.min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let mut keep = |point: u32, place: DVec3| {
            let cell = (place / (2.0 * reach)).floor().as_i64vec3();
            kept.entry(cell).or_default().push((point, place));
        };
        if let Some((_, nearest)) = nearest {
            target[point as usize] = nearest;
            found = true;
            match (own.filter(|&own| own != point), image(nearest)) {
                (Some(own), Some(there)) => target[own as usize] = target[there as usize],
                // Over there it has nothing that corresponds to it.
                (Some(own), None) => {
                    is_alone.insert(own);
                    waiting.push_back(own);
                }
                _ => {}
            }
        } else {
            keep(point, place);
            match own.filter(|&own| own != point) {
                Some(own) if is_middle => {
                    target[own as usize] = point;
                    found = true;
                }
                Some(own) => keep(own, work.place(own)),
                None => {}
            }
        }
    }
    found.then_some(target)
}

/// Removes edges without a face and points without an edge.
pub(crate) fn delete_loose(work: &Work) -> Result<Outcome, CoreError> {
    let topology = work.topology;
    let mut draft = Draft::new(topology);
    for face in 0..topology.mesh.face_count() as u32 {
        draft.keep_face(face);
    }
    let is_alone = |&point: &u32| topology.edges_at(point).is_empty();
    let alone: Vec<_> = (0..topology.mesh.point_count() as u32)
        .filter(is_alone)
        .collect();
    if alone.is_empty() && topology.mesh.loose_edges().is_empty() {
        return Err(CoreError::NothingChanges);
    }
    for point in alone {
        draft.forget_point(point);
    }
    let mesh = draft.finish()?.mesh;
    Ok(Outcome::with_nothing(mesh, work.kind))
}

/// Closes holes with one face each. If `most_edges` is not 0, larger ones stay open.
pub(crate) fn close_holes(work: &Work, most_edges: u32) -> Result<Outcome, CoreError> {
    let (topology, marks) = (work.topology, &work.marks);
    let mut seen: HashSet<_> = (0..topology.mesh.face_count() as u32)
        .map(|face| sorted(topology.points(face)))
        .collect();
    let mut holes = holes(work);
    holes.retain(|hole| {
        let is_small = most_edges == 0 || hole.outline.len() <= most_edges as usize;
        is_small && seen.insert(sorted(&hole.outline))
    });
    let is_selected = |hole: &Hole| {
        let mut edges = hole.sides.iter().map(|&side| topology.edge(side));
        edges.any(|edge| marks.has_edge(edge))
    };
    if holes.iter().any(is_selected) {
        holes.retain(is_selected);
    }
    if holes.is_empty() {
        return Err(CoreError::NoHoles);
    }

    let mut draft = Draft::with_edges(topology);
    for face in 0..topology.mesh.face_count() as u32 {
        draft.keep_face(face);
    }
    let first_new = draft.face_count();
    for hole in holes {
        let faces = hole.sides.iter().map(|&side| topology.face(side) as usize);
        let look = FaceLook::instead_of(faces.map(|face| topology.mesh.face_look(face)));
        draft.push(&hole.outline, look);
    }
    let new = (first_new..draft.face_count()).collect();
    Ok(Outcome::with_faces(draft.finish()?.mesh, new, work.kind))
}

struct Hole {
    /// The sides of the faces around it, each named by its corner.
    sides: Vec<u32>,
    /// The corners of the face that closes it.
    outline: Vec<u32>,
}

fn holes(work: &Work) -> Vec<Hole> {
    let topology = work.topology;
    let is_open = |side: u32| topology.sides(topology.edge(side)).len() == 1;
    let mut is_used = vec![false; topology.mesh.corner_count()];
    let mut holes = vec![];
    for start in 0..topology.mesh.corner_count() as u32 {
        if is_used[start as usize] || !is_open(start) {
            continue;
        }
        let Some(sides) = around_hole(work, start, &is_open, &mut is_used) else {
            continue;
        };
        let ends = sides
            .iter()
            .map(|&side| topology.point(topology.next(side)));
        let outline: Vec<_> = ends.collect();
        // One that touches itself in a point has no single face that fits.
        let is_simple = outline.len() > 2 && sorted(&outline).len() == outline.len();
        if is_simple && !is_rim_of_sheet(work, &sides, &outline) {
            holes.push(Hole { sides, outline });
        }
    }
    holes
}

/// In the order in which a face that closes the hole runs. `None` if three faces meet somewhere
/// at its rim, or neighbours that face opposite ways.
fn around_hole(
    work: &Work,
    start: u32,
    is_open: &dyn Fn(u32) -> bool,
    is_used: &mut [bool],
) -> Option<Vec<u32>> {
    let topology = work.topology;
    let (mut sides, mut side) = (vec![], start);
    loop {
        if std::mem::replace(&mut is_used[side as usize], true) {
            return None;
        }
        sides.push(side);
        // The new face runs against its neighbour, so it goes on where that one's side begins:
        // from face to face around the point until the surface ends again.
        let mut next = topology.previous(side);
        while !is_open(next) {
            let [a, b] = topology.joined_sides(topology.edge(next))?;
            next = topology.previous(if a == next { b } else { a });
        }
        if next == start {
            return Some(sides);
        }
        side = next;
    }
}

/// Closing it would only lay a second face on the back of those around it.
fn is_rim_of_sheet(work: &Work, sides: &[u32], outline: &[u32]) -> bool {
    let places: Vec<_> = outline.iter().map(|&point| work.place(point)).collect();
    let lid = area_normal(&places).normalize_or_zero();
    let mut faces = sides.iter().map(|&side| work.topology.face(side));
    faces.all(|face| work.face_normal(face).normalize_or_zero().dot(lid) < -0.99)
}

/// Joins neighbouring faces that lie in one plane, up to `angle` in radians, and takes points out
/// of straight edges.
pub(crate) fn dissolve_flat(work: &Work, angle: f32) -> Result<Outcome, CoreError> {
    if !(0.0..=std::f32::consts::FRAC_PI_2).contains(&angle) {
        return Err(CoreError::AngleOutOfRange);
    }
    // Not exactly 0: the places of the points are rounded.
    let most = f64::from(angle).max(1e-3).cos();
    let marks = &work.marks;
    if marks.points.contains(&true) {
        let is_in = |face| marks.has_face(face);
        match join_flat(work, &is_in, &marks.point_list(), most) {
            Err(CoreError::CannotDissolve) => {}
            result => return result,
        }
    }
    let all: Vec<_> = (0..work.topology.mesh.point_count() as u32).collect();
    join_flat(work, &|_| true, &all, most).map_err(|error| match error {
        CoreError::CannotDissolve => CoreError::NothingChanges,
        error => error,
    })
}

fn join_flat(
    work: &Work,
    is_in: &dyn Fn(u32) -> bool,
    points: &[u32],
    most: f64,
) -> Result<Outcome, CoreError> {
    let topology = work.topology;
    let count = topology.mesh.face_count();
    let normals: Vec<_> = (0..count as u32)
        .map(|face| work.face_normal(face).normalize_or_zero())
        .collect();
    let mut groups = Sets::new(count);
    let mut pieces = Pieces {
        work,
        of_face: vec![None; count],
        at_point: vec![None; topology.mesh.point_count()],
    };
    let images = work.face_images();
    let image = |face: u32| images[face as usize].0;
    // What lies across the mirror first, always a face together with its mirror image. The other
    // pieces grow on the leading side and are repeated on the other one.
    for is_across in [true, false] {
        for start in (0..count as u32).filter(|&face| is_in(face)) {
            let (own, is_first) = images[start as usize];
            let is_meant = if is_across { own.is_some() } else { is_first };
            if pieces.of_face[start as usize].is_some() || !is_meant {
                continue;
            }
            let normal: DVec3 = match is_across {
                true => work
                    .along_mirror(normals[start as usize])
                    .normalize_or_zero(),
                false => normals[start as usize],
            };
            let fits = |face: u32| {
                is_in(face)
                    && topology.mesh.slot(face as usize) == topology.mesh.slot(start as usize)
                    && normals[face as usize].dot(normal) >= most
                    && match is_across {
                        true => image(face).is_some_and(is_in),
                        false => image(face).is_some() == own.is_some() && images[face as usize].1,
                    }
            };
            let mut taken = vec![];
            let mut waiting = VecDeque::from([start]);
            // A face that does not fit yet comes back with its next neighbour.
            while let Some(face) = waiting.pop_front() {
                let other = image(face).filter(|&other| is_across && other != face);
                let both = [Some(face), other];
                // A piece across the mirror begins with a face that touches its mirror image.
                if !fits(face) || !pieces.take(start, both, taken.is_empty()) {
                    continue;
                }
                for face in both.into_iter().flatten() {
                    taken.push(face);
                    for corner in topology.corners(face) {
                        if let Some([a, b]) = topology.joined_sides(topology.edge(corner)) {
                            waiting.push_back(topology.face(if a == corner { b } else { a }));
                        }
                    }
                }
            }
            for &face in &taken {
                groups.join(face, start);
            }
            if let (Some(first), false) = (own, is_across) {
                for face in taken.into_iter().filter_map(image) {
                    pieces.of_face[face as usize] = Some(first);
                    groups.join(face, first);
                }
            }
        }
    }
    let Joined { mesh, .. } = join_faces(work, &mut groups, points, Some(most))?;
    Ok(Outcome::with_nothing(mesh, work.kind))
}

/// Flat pieces of the surface, each named after its first face. None of them has a hole, so that
/// one face can take the place of each.
struct Pieces<'a> {
    work: &'a Work<'a>,
    of_face: Vec<Option<u32>>,
    /// The last piece that has come to a point.
    at_point: Vec<Option<u32>>,
}

impl Pieces<'_> {
    /// Adds one face, or two that belong together: both or none.
    fn take(&mut self, piece: u32, faces: [Option<u32>; 2], is_new: bool) -> bool {
        let mut is_first = is_new;
        let mut before = vec![];
        for face in faces.into_iter().flatten() {
            let is_free = self.of_face[face as usize].is_none();
            if !is_free || !is_first && !self.can_take(piece, face) {
                for (face, points) in before.into_iter().rev() {
                    self.of_face[face as usize] = None;
                    for (point, piece) in points {
                        self.at_point[point as usize] = piece;
                    }
                }
                return false;
            }
            is_first = false;
            self.of_face[face as usize] = Some(piece);
            let points = self.work.topology.points(face).iter();
            let points = points.map(|&point| {
                let old = self.at_point[point as usize].replace(piece);
                (point, old)
            });
            before.push((face, points.collect::<Vec<_>>()));
        }
        true
    }

    /// Whether a face touches the piece along one single line and nowhere else.
    fn can_take(&self, piece: u32, face: u32) -> bool {
        let topology = self.work.topology;
        let is_shared = |corner: u32| {
            let sides = topology.joined_sides(topology.edge(corner));
            sides.is_some_and(|[a, b]| {
                let other = topology.face(if a == corner { b } else { a });
                self.of_face[other as usize] == Some(piece)
            })
        };
        let mut lines = 0;
        for corner in topology.corners(face) {
            let (before, after) = (is_shared(topology.previous(corner)), is_shared(corner));
            let is_touching = self.at_point[topology.point(corner) as usize] == Some(piece);
            if is_touching && !before && !after {
                return false;
            }
            lines += u32::from(after && !before);
        }
        lines == 1
    }
}
