//! Which side of a face is its front, and how its surface is shown.

use glam::DVec3;

use super::draft::Draft;
use super::space::exact;
use super::{Outcome, Work};
use crate::error::CoreError;
use crate::mesh::MeshData;

/// Turns the front of the selected faces to the back.
pub(crate) fn flip(work: &Work) -> Result<Outcome, CoreError> {
    let faces = work.marks.face_list();
    if faces.is_empty() {
        return Err(CoreError::NeedsFaces);
    }
    with_turned(work, &work.marks.faces)
}

/// Makes neighbouring faces agree and closed bodies face outwards. Looks at the pieces to which
/// the selected faces belong, or at all if none is.
pub(crate) fn fix_facing(work: &Work) -> Result<Outcome, CoreError> {
    let turned = wrong_faces(work);
    match turned.contains(&true) {
        true => with_turned(work, &turned),
        false => Err(CoreError::NothingChanges),
    }
}

/// Shows the selected faces, or all if none is, as parts of a curved surface or as flat ones. Edges
/// keep their own looks.
pub(crate) fn set_smooth(work: &Work, smooth: bool) -> Result<Outcome, CoreError> {
    let mesh = work.topology.mesh;
    let some = work.marks.faces.contains(&true);
    let marks = work.marks.faces.iter().enumerate();
    let marks = marks.map(|(face, marked)| match *marked || !some {
        true => smooth,
        false => mesh.is_smooth(face),
    });
    let mesh = mesh.clone().with_smooth(marks.collect())?;
    if mesh == *work.topology.mesh {
        return Err(CoreError::NothingChanges);
    }
    Ok(unchanged(work, mesh))
}

fn unchanged(work: &Work, mesh: MeshData) -> Outcome {
    Outcome {
        mesh,
        elements: work.marks.elements(work.kind, work.topology),
    }
}

fn with_turned(work: &Work, turned: &[bool]) -> Result<Outcome, CoreError> {
    let topology = work.topology;
    let mut draft = Draft::with_edges(topology);
    for (face, &turned) in (0..).zip(turned) {
        if turned {
            let mut corners = topology.points(face).to_vec();
            // The first corner stays the first.
            if let Some(others) = corners.get_mut(1..) {
                others.reverse();
            }
            draft.push(&corners, topology.mesh.is_smooth(face as usize));
        } else {
            draft.keep_face(face);
        }
    }
    Ok(unchanged(work, draft.finish()?.mesh))
}

fn wrong_faces(work: &Work) -> Vec<bool> {
    let topology = work.topology;
    let count = topology.mesh.face_count();
    let some = work.marks.faces.contains(&true);
    let is_in = |face: u32| !some || work.marks.has_face(face);
    let mut turned = vec![false; count];
    let mut is_done = vec![false; count];
    for start in (0..count as u32).filter(|&face| is_in(face)) {
        if std::mem::replace(&mut is_done[start as usize], true) {
            continue;
        }
        let (mut piece, mut next, mut is_closed) = (vec![start], 0, true);
        while let Some(&face) = piece.get(next) {
            next += 1;
            for corner in topology.corners(face) {
                let &[a, b] = topology.sides(topology.edge(corner)) else {
                    is_closed = false;
                    continue;
                };
                let other = if a == corner { b } else { a };
                let neighbour = topology.face(other);
                if !std::mem::replace(&mut is_done[neighbour as usize], true) {
                    let agrees = topology.point(a) != topology.point(b);
                    turned[neighbour as usize] = turned[face as usize] == agrees;
                    piece.push(neighbour);
                }
            }
        }
        if faces_wrong_way(work, &piece, &turned, is_closed) {
            for face in piece {
                turned[face as usize] ^= true;
            }
        }
    }
    // Where either way is as good as the other one, the first face has decided, and that is
    // another one on each side of a mirror. Nothing is known of those not looked at.
    if let Some(mirror) = &work.mirror {
        for (face, (image, leads)) in (0..).zip(work.face_images()) {
            let image = image.filter(|&image| leads && image != face && is_done[face as usize]);
            if let Some(image) = image.filter(|&image| is_done[image as usize]) {
                let is_alike = mirror.looks_alike(face, image);
                turned[image as usize] = turned[face as usize] == is_alike;
            }
        }
    }
    turned
}

/// Whether a piece whose faces agree with each other is inside out as a whole.
fn faces_wrong_way(work: &Work, piece: &[u32], turned: &[bool], is_closed: bool) -> bool {
    let topology = work.topology;
    let points = topology.mesh.points();
    let place = |point: u32| exact(points[point as usize]);
    let corners = piece.iter().flat_map(|&face| topology.points(face));
    let (sum, count) = corners.fold((DVec3::ZERO, 0.0), |(sum, count), &point| {
        (sum + place(point), count + 1.0)
    });
    let middle = sum / count;
    let (mut volume, mut area) = (0.0, 0.0);
    for &face in piece {
        let corners = topology.points(face).iter();
        let corners: Vec<_> = corners.map(|&point| place(point) - middle).collect();
        let normal = super::space::area_normal(&corners) / 2.0;
        let height = corners.first().map_or(0.0, |corner| corner.dot(normal)) / 3.0;
        volume += if turned[face as usize] {
            -height
        } else {
            height
        };
        area += normal.length();
    }
    // An open piece shows its outside only if it bulges clearly: a ball has 0.094, a cube
    // without a lid 0.06. For the others the majority decides.
    if is_closed || volume.abs() > 0.02 * area.powf(1.5) {
        return volume < 0.0;
    }
    let turned = piece.iter().filter(|&&face| turned[face as usize]).count();
    turned * 2 > piece.len()
}
