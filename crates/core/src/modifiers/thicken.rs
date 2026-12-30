//! The effect that gives faces a thickness: a second surface beside the first one, and walls
//! between the two wherever the first one ends.

use glam::{DMat3, DVec3, Vec2};

use super::{WallSide, exact};
use crate::edit::{Faces, Sets, Topology, clear_normal, lay_rest};
use crate::mesh::{EdgeLook, MeshData, MeshError};

/// `thickness` is what is seen of an object that is stretched by `scale`. Where the surface bends
/// more sharply than the walls are thick, they run through each other.
pub(super) fn thicken(
    old: &MeshData,
    thickness: f32,
    side: WallSide,
    scale: [f32; 3],
) -> Result<MeshData, MeshError> {
    let topology = &Topology::of(old);
    let scale = exact(scale);
    let places: Vec<_> = old.points().iter().map(|&it| exact(it) * scale).collect();
    let normal = |face: &[u32]| {
        let corners: Vec<_> = face.iter().map(|&it| places[it as usize]).collect();
        clear_normal(&corners, DVec3::ZERO).normalize_or_zero()
    };
    let normals: Vec<_> = old.faces().map(normal).collect();
    let shape = Shape {
        topology,
        places: &places,
        normals: &normals,
    };
    let (mut fans, is_rim) = shape.joined();

    // How far the two surfaces lie in front of the old one.
    let front = match side {
        WallSide::Inside => 0.0,
        WallSide::Outside => f64::from(thickness),
        WallSide::Both => f64::from(thickness) / 2.0,
    };
    let shifts = [front, front - f64::from(thickness)];

    // Every old point that is still needed, then the points of both surfaces.
    let keeps_all = shifts.contains(&0.0);
    let mut is_kept: Vec<_> = (0..old.point_count() as u32)
        .map(|point| keeps_all || topology.corners_at(point).is_empty())
        .collect();
    for &end in old.loose_edges().iter().flatten() {
        is_kept[end as usize] = true;
    }
    let mut points = Vec::with_capacity(old.point_count() * 2);
    // Of which old point each new one is.
    let mut of = Vec::with_capacity(old.point_count() * 2);
    let mut kept = vec![0; old.point_count()];
    for (point, &place) in old.points().iter().enumerate() {
        if is_kept[point] {
            kept[point] = points.len() as u32;
            points.push(place);
            of.push(point);
        }
    }
    let mut surfaces = [(); 2].map(|()| vec![0_u32; old.corner_count()]);
    let mut here: Vec<(u32, Way)> = vec![];
    for point in 0..old.point_count() as u32 {
        here.clear();
        for &corner in topology.corners_at(point) {
            let fan = fans.find(corner);
            let index = here.iter().position(|(other, _)| *other == fan);
            let index = index.unwrap_or_else(|| {
                here.push((fan, Way::NOWHERE));
                here.len() - 1
            });
            let normal = normals[topology.face(corner) as usize];
            here[index].1.add(normal, shape.angle(corner));
        }
        for (surface, shift) in surfaces.iter_mut().zip(shifts) {
            let first = points.len() as u32;
            if shift != 0.0 {
                let place = |(_, way): &(u32, Way)| {
                    let place = places[point as usize] + way.of_all() * shift;
                    (place / scale).as_vec3().to_array()
                };
                points.extend(here.iter().map(place));
                of.resize(points.len(), point as usize);
            }
            for &corner in topology.corners_at(point) {
                let fan = fans.find(corner);
                let index = here.iter().position(|(other, _)| *other == fan);
                surface[corner as usize] = match shift == 0.0 {
                    true => kept[point as usize],
                    false => first + index.unwrap_or_default() as u32,
                };
            }
        }
    }

    let [front, back] = surfaces;
    let rim = is_rim.iter().filter(|&&it| it).count();
    let mut corners = Vec::with_capacity(old.corner_count() * 2 + rim * 4);
    let mut starts = Vec::with_capacity(old.face_count() * 2 + rim + 1);
    starts.push(0);
    let mut face_looks = Vec::with_capacity(starts.capacity());
    let faces = 0..old.face_count() as u32;
    // The old faces keep their numbers.
    for face in faces.clone() {
        corners.extend(topology.corners(face).map(|corner| front[corner as usize]));
        starts.push(corners.len() as u32);
        face_looks.push(old.face_look(face as usize));
    }
    for face in faces.clone() {
        let around = topology.corners(face).rev();
        corners.extend(around.map(|corner| back[corner as usize]));
        starts.push(corners.len() as u32);
        face_looks.push(old.face_look(face as usize));
    }
    for face in faces {
        for corner in topology.corners(face).filter(|&it| is_rim[it as usize]) {
            let [a, b] = [corner, topology.next(corner)].map(|it| it as usize);
            corners.extend([front[b], front[a], back[a], back[b]]);
            starts.push(corners.len() as u32);
            face_looks.push(old.face_look(face as usize));
        }
    }
    let mut looks: Vec<EdgeLook> = Vec::with_capacity(old.edge_looks().len() * 2);
    for &([a, b], look) in old.edge_looks() {
        let edge = topology.edge_between(a, b);
        for &side in edge.map_or(&[][..], |edge| topology.sides(edge)) {
            let ends = [side, topology.next(side)].map(|it| it as usize);
            for surface in [&front, &back] {
                let [a, b] = ends.map(|end| surface[end]);
                looks.push(([a.min(b), a.max(b)], look));
            }
        }
    }
    looks.sort_unstable();
    looks.dedup();
    let wires = old.loose_edges().iter();
    let wires = wires.map(|edge| edge.map(|end| kept[end as usize]));
    // The same picture on both sides; the walls go on where the front ends.
    let uvs = if old.uvs().is_empty() {
        vec![]
    } else {
        let shown = |face: usize| old.uvs_of(face).iter().map(|&uv| Vec2::from(uv).as_dvec2());
        let fronts = (0..old.face_count()).map(|face| Some(shown(face).collect()));
        let backs = (0..old.face_count()).map(|face| Some(shown(face).rev().collect()));
        let walls = std::iter::repeat_n(None, rim);
        let faces = Faces {
            points: &points,
            starts: &starts,
            corners: &corners,
        };
        lay_rest(faces, fronts.chain(backs).chain(walls).collect(), || 1.0)
    };
    let coats = of.into_iter().map(|point| old.coat(point)).collect();
    MeshData::new(points, starts, corners)?
        .with_loose_edges(wires.collect())?
        .with_face_looks(face_looks)?
        .with_edge_looks(looks)?
        .with_uvs(uvs)?
        .with_coats(coats)
}

struct Shape<'a> {
    topology: &'a Topology<'a>,
    /// As it is seen.
    places: &'a [DVec3],
    /// Of the faces, of length 1, or 0 where a face has no area.
    normals: &'a [DVec3],
}

impl Shape<'_> {
    /// Which corners go the same way because their faces hang together, and for every corner
    /// whether the surface ends at the side that begins there.
    fn joined(&self) -> (Sets, Vec<bool>) {
        let topology = self.topology;
        let count = topology.mesh.corner_count();
        let (mut fans, mut is_rim) = (Sets::new(count), vec![true; count]);
        // The two run along their edge in opposite directions.
        let mut join = |[a, b]: [u32; 2]| {
            fans.join(a, topology.next(b));
            fans.join(topology.next(a), b);
            is_rim[a as usize] = false;
            is_rim[b as usize] = false;
        };
        for edge in 0..topology.edge_count() as u32 {
            if topology.sides(edge).len() > 2 {
                self.neighbours(edge).into_iter().for_each(&mut join);
            } else if let Some(sides) = topology.joined_sides(edge) {
                join(sides);
            }
        }
        (fans, is_rim)
    }

    /// Where more than two faces meet in an edge, those hang together that have each other's back
    /// before them, with nothing in between: bodies that touch there stay apart.
    fn neighbours(&self, edge: u32) -> Vec<[u32; 2]> {
        let topology = self.topology;
        let [start, end] = topology.ends(edge);
        let axis = self.places[end as usize] - self.places[start as usize];
        let axis = axis.normalize_or_zero();
        let runs_along = |side: u32| topology.point(side) == start;
        // From the edge into the face.
        let way = |side: u32| {
            let way = self.normals[topology.face(side) as usize].cross(axis);
            if runs_along(side) { way } else { -way }
        };
        let sides = topology.sides(edge);
        let first = way(sides[0]);
        let beside = axis.cross(first);
        // Counter-clockwise around the edge.
        let mut order: Vec<_> = sides
            .iter()
            .map(|&side| {
                let way = way(side);
                (way.dot(beside).atan2(way.dot(first)), side)
            })
            .collect();
        order.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let next = order.iter().cycle().skip(1);
        let pairs = order.iter().zip(next).map(|(&(_, a), &(_, b))| [a, b]);
        pairs
            .filter(|&[a, b]| !runs_along(a) && runs_along(b))
            .collect()
    }

    /// How wide a face opens at a corner.
    fn angle(&self, corner: u32) -> f64 {
        let topology = self.topology;
        let place = |corner: u32| self.places[topology.point(corner) as usize];
        let here = place(corner);
        let ways = [topology.next(corner), topology.previous(corner)];
        let [a, b] = ways.map(|it| place(it) - here);
        match a.length_squared() * b.length_squared() > 0.0 {
            true => a.angle_between(b),
            false => 0.0,
        }
    }
}

/// How a point must move so that all faces around it move by 1.
struct Way {
    /// Sums over the faces, each counting as much as the angle it has there, so that it makes no
    /// difference whether one is cut in two.
    normals: DVec3,
    squares: DMat3,
    angles: f64,
}

/// A spike would fly off without a limit.
const LONGEST: f64 = 5.0;

impl Way {
    /// Not `Default`: that of a matrix is not 0.
    const NOWHERE: Self = Self {
        normals: DVec3::ZERO,
        squares: DMat3::ZERO,
        angles: 0.0,
    };

    /// A face without an area has nothing to say.
    fn add(&mut self, normal: DVec3, angle: f64) {
        if normal == DVec3::ZERO {
            return;
        }
        self.normals += normal * angle;
        let weighted = normal * angle;
        self.squares += DMat3::from_cols(
            normal * weighted.x,
            normal * weighted.y,
            normal * weighted.z,
        );
        self.angles += angle;
    }

    fn of_all(&self) -> DVec3 {
        let lean = self.normals.length() / self.angles;
        // Between two faces back to back only rounding errors are left, which point anywhere.
        if self.angles == 0.0 || lean < 1e-5 {
            return DVec3::ZERO;
        }
        // Halfway between them all: right for two faces and wherever all lean alike.
        let middle = self.normals.normalize() / lean.max(1.0 / LONGEST);
        // From there to the place that suits all of them best. The small part of the unit matrix
        // keeps it from running away along faces that are almost parallel.
        let missing = self.normals - self.squares * middle;
        let stiff = self.squares + DMat3::from_diagonal(DVec3::splat(self.angles * 1e-3));
        (middle + stiff.inverse() * missing).clamp_length_max(LONGEST)
    }
}
