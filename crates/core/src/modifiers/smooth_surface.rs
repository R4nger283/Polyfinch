//! The effect that turns a rough shape into a curved surface: the rule of Catmull and Clark, by
//! which every face becomes one square for each of its corners and all points move to a weighted
//! average of what is around them.

use glam::DVec3;

use crate::coat::{between, mixed};
use crate::edit::Topology;
use crate::error::CoreError;
use crate::mesh::{FaceLook, Look, MarkedEdge, MeshData};

/// Two are enough for most shapes, and each one makes four times as many faces.
pub(super) const MAX_LEVEL: u32 = 4;

/// `level` times in a row. Wires and loose points stay as they are, or go along with the surface
/// to which they are tied.
pub(super) fn smooth_surface(old: &MeshData, level: u32) -> Result<MeshData, CoreError> {
    let mut mesh = once(old)?;
    for _ in 1..level {
        mesh = once(&mesh)?;
    }
    Ok(mesh)
}

/// The new points are rounded one by one and what is not needed any more goes at once: at the
/// highest level this decides whether the memory of a small computer is enough.
fn once(old: &MeshData) -> Result<MeshData, CoreError> {
    let topology = Topology::of(old);
    let middles: Vec<_> = old.faces().map(|face| middle_of(old, face)).collect();

    // The surface does not go on smoothly across these. An edge without faces is no part of it.
    let is_end = is_end(&topology);
    // The new points: first the old ones, then one in every face, then one on every edge of a face.
    let mut points = Vec::with_capacity(old.point_count() + old.face_count() + is_end.len());
    let rounded = |place: DVec3| <[f32; 3]>::from(place.as_vec3());
    let moved = |point| rounded(moved(&topology, &middles, &is_end, point));
    points.extend((0..old.point_count() as u32).map(moved));
    points.extend(middles.iter().copied().map(rounded));
    // The paint does not move with the points: it stays as sharp as it was.
    let mut coats = old.coats().to_vec();
    let is_painted = !coats.is_empty();
    if is_painted {
        let middle = |face: &[u32]| mixed(face.iter().map(|&it| (old.coat(it as usize), 1.0)));
        coats.extend(old.faces().map(middle));
    }
    let mut on_edge = vec![0; topology.edge_count()];
    for edge in 0..topology.edge_count() as u32 {
        let sides = topology.sides(edge);
        if sides.is_empty() {
            continue;
        }
        let [a, b] = topology.ends(edge).map(|end| place_of(old, end));
        let middle = (a + b) / 2.0;
        let place = match (is_end[edge as usize], sides) {
            (false, &[one, other]) => {
                let faces = [one, other].map(|side| middles[topology.face(side) as usize]);
                (middle + (faces[0] + faces[1]) / 2.0) / 2.0
            }
            _ => middle,
        };
        on_edge[edge as usize] = points.len() as u32;
        points.push(rounded(place));
        if is_painted {
            let [a, b] = topology.ends(edge).map(|end| old.coat(end as usize));
            coats.push(between(a, b, 0.5));
        }
    }
    drop((middles, is_end));

    let count = old.corner_count();
    let mut corners = Vec::with_capacity(count * 4);
    let mut face_looks = Vec::with_capacity(count);
    for face in 0..old.face_count() as u32 {
        let around = topology.corners(face);
        // Smooth, whatever it was before.
        let look = FaceLook {
            smooth: true,
            ..old.face_look(face as usize)
        };
        face_looks.extend(around.clone().map(|_| look));
        let mut before = on_edge[topology.edge(around.end - 1) as usize];
        for corner in around {
            let after = on_edge[topology.edge(corner) as usize];
            let middle = old.point_count() as u32 + face;
            corners.extend([topology.point(corner), after, middle, before]);
            before = after;
        }
    }
    let starts = (0..=count as u32).map(|face| face * 4).collect();
    let uvs = uvs(old);
    // The new points come after the old ones, so the lower ends are sorted already.
    let mut marks: Vec<MarkedEdge> = Vec::with_capacity(old.edge_marks().len() * 2);
    for &([a, b], mark) in old.edge_marks() {
        if let Some(edge) = topology.edge_between(a, b) {
            let middle = on_edge[edge as usize];
            marks.extend([([a, middle], mark), ([b, middle], mark)]);
        }
    }
    marks.sort_unstable();
    drop((topology, on_edge));
    let mesh = MeshData::new(points, starts, corners)?;
    Ok(mesh
        .with_loose_edges(old.loose_edges().to_vec())?
        .with_face_looks(face_looks)?
        .with_edge_marks(marks)?
        .with_uvs_laid(uvs, old.laid())?
        .with_coats(coats)?)
}

/// The picture is cut like the faces and does not move: it keeps its rim, also at the seams.
fn uvs(old: &MeshData) -> Vec<[f32; 2]> {
    let mut uvs = Vec::with_capacity(old.uvs().len() * 4);
    let half = |a: [f32; 2], b: [f32; 2]| [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
    for face in 0..old.face_count() {
        let own = old.uvs_of(face);
        let Some(&last) = own.last() else {
            return vec![];
        };
        let sum = |axis: usize| own.iter().map(|uv| f64::from(uv[axis])).sum::<f64>();
        let middle = [0, 1].map(|axis| (sum(axis) / own.len() as f64) as f32);
        let mut before = half(last, own[0]);
        for (number, &uv) in own.iter().enumerate() {
            let after = half(uv, own[(number + 1) % own.len()]);
            uvs.extend([uv, after, middle, before]);
            before = after;
        }
    }
    uvs
}

fn place_of(mesh: &MeshData, point: u32) -> DVec3 {
    mesh.points()[point as usize].map(f64::from).into()
}

fn middle_of(mesh: &MeshData, face: &[u32]) -> DVec3 {
    let sum: DVec3 = face.iter().map(|&point| place_of(mesh, point)).sum();
    sum / face.len() as f64
}

/// For every edge whether the surface ends or breaks there: at an opening, where more than two
/// faces meet, and where the edge is marked as sharp.
fn is_end(topology: &Topology) -> Vec<bool> {
    let edges = 0..topology.edge_count() as u32;
    let mut is_end: Vec<_> = edges.map(|edge| topology.sides(edge).len() != 2).collect();
    for [a, b] in topology.mesh.edges_that_look(Look::Sharp) {
        if let Some(edge) = topology.edge_between(a, b) {
            is_end[edge as usize] = true;
        }
    }
    is_end
}

/// Where an old point goes.
fn moved(topology: &Topology, middles: &[DVec3], is_end: &[bool], point: u32) -> DVec3 {
    let place = place_of(topology.mesh, point);
    let faces = topology.corners_at(point);
    if faces.is_empty() {
        return place;
    }
    let other_end = |edge: u32| {
        let [a, b] = topology.ends(edge);
        place_of(topology.mesh, if a == point { b } else { a })
    };
    let edges = topology.edges_at(point).iter().copied();
    let edges = edges.filter(|&edge| !topology.sides(edge).is_empty());
    let mut ends = edges.clone().filter(|&edge| is_end[edge as usize]);
    match (ends.next(), ends.next(), ends.next()) {
        // Along the rim, only the rim counts, so that two parts with the same rim still fit.
        (Some(a), Some(b), None) => place * 0.75 + (other_end(a) + other_end(b)) / 8.0,
        // Where three of them meet there is a corner.
        (Some(_), Some(_), Some(_)) => place,
        _ => {
            let count = edges.clone().count() as f64;
            let ways: DVec3 = edges.map(|edge| (place + other_end(edge)) / 2.0).sum();
            let around: DVec3 = faces
                .iter()
                .map(|&it| middles[topology.face(it) as usize])
                .sum();
            // Between two faces only, the rule would push the point away from its neighbours.
            let weight = count.max(3.0);
            let sum = around / faces.len() as f64 + ways / count * 2.0;
            (sum + place * (weight - 3.0)) / weight
        }
    }
}
