//! Which side of a face is its front, and how its surface is shown.

use std::collections::HashMap;

use glam::DVec3;

use super::draft::Draft;
use super::space::exact;
use super::topology::Topology;
use super::{ElementKind, Elements, Outcome, Work};
use crate::boxes::around;
use crate::document::Document;
use crate::error::CoreError;
use crate::mesh::MeshData;
use crate::picking::crossing;

impl Document {
    /// Whether the edited object shows its inner side as a whole, which only a closed body can.
    pub fn is_inside_out(&self) -> Result<bool, CoreError> {
        let Some(edit) = self.edit() else {
            return Ok(false);
        };
        let mesh = self.mesh(self.object(edit.object)?.mesh)?;
        let Some(bounds) = mesh.bounds() else {
            return Ok(false);
        };
        // Counted from a corner of the box, so that a body far from its origin loses no digits.
        let origin = exact(bounds.min);
        let place = |&point: &u32| exact(mesh.points()[point as usize]) - origin;
        let part = |face: &[u32]| match face {
            [first, rest @ ..] => {
                let (first, next) = (place(first), rest.iter().skip(1));
                let sides = rest.iter().zip(next);
                sides
                    .map(|(a, b)| first.dot(place(a).cross(place(b))))
                    .sum()
            }
            [] => 0.0,
        };
        let enclosed = mesh.faces().map(part).sum::<f64>() / 6.0;
        let room = (exact(bounds.max) - origin).element_product();
        Ok(enclosed < -1e-6 * room)
    }
}

/// Turns the front of the selected faces to the back.
pub(crate) fn flip(work: &Work) -> Result<Outcome, CoreError> {
    let faces = work.marks.face_list();
    if faces.is_empty() {
        return Err(CoreError::NeedsFaces);
    }
    with_turned(work, &work.marks.faces)
}

/// Makes neighbouring faces agree and closed bodies face outwards; hollows in them stay hollow.
/// Looks at the pieces to which the selected faces belong, or at all if none is.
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

impl Document {
    /// Which faces of the edited object a tool means that changes all if none is selected.
    pub(crate) fn meant_faces(&self) -> Result<Vec<bool>, CoreError> {
        let edit = self.editing()?;
        let topology = Topology::of(self.mesh(self.object(edit.object)?.mesh)?);
        let faces = self.work(edit, &topology)?.marks.faces;
        Ok(match faces.contains(&true) {
            true => faces,
            false => vec![true; faces.len()],
        })
    }
}

fn unchanged(work: &Work, mesh: MeshData) -> Outcome {
    Outcome {
        mesh,
        elements: work.marks.elements(work.kind, work.topology),
    }
}

/// Turns these faces around.
pub(super) fn with_turned(work: &Work, turned: &[bool]) -> Result<Outcome, CoreError> {
    let topology = work.topology;
    let mut draft = Draft::with_edges(topology);
    for (face, &turned) in (0..).zip(turned) {
        if turned {
            let mut corners = topology.points(face).to_vec();
            // The first corner stays the first.
            if let Some(others) = corners.get_mut(1..) {
                others.reverse();
            }
            draft.push(&corners, topology.mesh.face_look(face as usize));
        } else {
            draft.keep_face(face);
        }
    }
    Ok(unchanged(work, draft.finish()?.mesh))
}

/// The same as [`wrong_faces`] for a whole mesh.
pub(crate) fn wrong_faces_of(topology: &Topology) -> Vec<bool> {
    let nothing = Elements::none(ElementKind::Faces);
    wrong_faces(&Work::on_all(topology, [1.0; 3], &nothing))
}

/// Which faces show their back to the outside. A piece inside of a closed one may look inwards: it
/// is the skin of a hollow, and in there is the outside.
fn wrong_faces(work: &Work) -> Vec<bool> {
    let count = work.topology.mesh.face_count();
    let mut turned = vec![false; count];
    let pieces = pieces(work, &mut turned);
    let is_turned = pieces_to_turn(work, &pieces, &turned);
    let mut is_known = vec![false; count];
    for (piece, is_turned) in pieces.iter().zip(is_turned) {
        for &face in &piece.faces {
            turned[face as usize] = piece.is_meant && turned[face as usize] != is_turned;
            is_known[face as usize] = piece.is_meant;
        }
    }
    // Where either way is as good as the other one, the first face has decided, and that is
    // another one on each side of a mirror. Nothing is known of those not looked at.
    if let Some(mirror) = &work.mirror {
        for (face, (image, leads)) in (0..).zip(work.face_images()) {
            let image = image.filter(|&image| leads && image != face && is_known[face as usize]);
            if let Some(image) = image.filter(|&image| is_known[image as usize]) {
                let is_alike = mirror.looks_alike(face, image);
                turned[image as usize] = turned[face as usize] == is_alike;
            }
        }
    }
    turned
}

/// Faces that hang together by edges at which only two of them meet.
struct Piece {
    faces: Vec<u32>,
    is_closed: bool,
    /// Whether a face of it is selected, or none at all is.
    is_meant: bool,
    /// Whether it shows its inside once all of its faces agree with the first one.
    is_inside_out: bool,
}

impl Piece {
    /// Whether most of its faces look inwards as they are.
    fn looks_inwards(&self, turned: &[bool]) -> bool {
        let turned = self.faces.iter().filter(|&&face| turned[face as usize]);
        (turned.count() * 2 > self.faces.len()) != self.is_inside_out
    }
}

/// Also says in `turned` which faces have to be turned to agree with the first one of their piece.
fn pieces(work: &Work, turned: &mut [bool]) -> Vec<Piece> {
    let topology = work.topology;
    let some = work.marks.faces.contains(&true);
    let mut is_done = vec![false; turned.len()];
    let mut pieces = vec![];
    for start in 0..turned.len() as u32 {
        if std::mem::replace(&mut is_done[start as usize], true) {
            continue;
        }
        let (mut faces, mut next, mut is_closed) = (vec![start], 0, true);
        while let Some(&face) = faces.get(next) {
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
                    faces.push(neighbour);
                }
            }
        }
        pieces.push(Piece {
            is_meant: !some || faces.iter().any(|&face| work.marks.has_face(face)),
            is_inside_out: faces_wrong_way(work, &faces, turned, is_closed),
            faces,
            is_closed,
        });
    }
    pieces
}

/// For every piece whether all of its faces have to be turned once more after they agree.
fn pieces_to_turn(work: &Work, pieces: &[Piece], turned: &[bool]) -> Vec<bool> {
    let mut is_turned: Vec<bool> = pieces.iter().map(|piece| piece.is_inside_out).collect();
    let closed = (0..pieces.len()).filter(|&piece| pieces[piece].is_closed);
    let closed: Vec<usize> = closed.collect();
    let looks_inwards = |piece: usize| pieces[piece].looks_inwards(turned);
    if !closed.iter().any(|&piece| looks_inwards(piece)) {
        return is_turned;
    }
    let mut ends: HashMap<usize, End> = HashMap::with_capacity(closed.len());
    for (piece, bodies) in bodies_around(work, pieces, &closed) {
        let own = if looks_inwards(piece) { -1 } else { 1 };
        let bodies: Vec<&End> = bodies.iter().filter_map(|body| ends.get(body)).collect();
        let sign = match pieces[piece].is_meant {
            true => {
                // When a body is turned, so is what was made to go with it.
                let nearest = bodies.iter().max_by_key(|body| body.depth);
                let is_led = nearest.is_some_and(|body| body.is_new);
                let wish = if is_led { -own } else { own };
                let layers: i32 = bodies.iter().map(|body| body.sign).sum();
                // There is no less than nothing.
                if layers + wish < 0 { -wish } else { wish }
            }
            false => own,
        };
        is_turned[piece] = pieces[piece].is_inside_out != (sign < 0);
        let end = End {
            sign,
            is_new: sign != own,
            depth: bodies.len(),
        };
        ends.insert(piece, end);
    }
    is_turned
}

/// How a closed piece looks in the end.
struct End {
    /// 1 outwards, -1 inwards.
    sign: i32,
    is_new: bool,
    /// In how many others it lies.
    depth: usize,
}

/// Looking for bodies in bodies ends after so many faces, a second or so; what is left then counts
/// as if it stood alone.
const MOST_LOOKS: usize = 100_000_000;

/// All closed pieces with those in which they lie, which come before them.
fn bodies_around(work: &Work, pieces: &[Piece], closed: &[usize]) -> Vec<(usize, Vec<usize>)> {
    let topology = work.topology;
    let place = |&point: &u32| exact(topology.mesh.points()[point as usize]);
    let corners = |face: u32| topology.points(face).iter().map(place);
    let middle = |face: u32| corners(face).sum::<DVec3>() / topology.points(face).len() as f64;
    // In no direction along which a model is likely to be built.
    let direction = DVec3::new(0.352_1, 0.247_9, 0.902_5);
    let across = direction.normalize().any_orthonormal_pair();
    let is_in = |place: DVec3, body: usize| {
        let mut outline = vec![];
        let is_ahead = |&&face: &&u32| {
            outline.clear();
            outline.extend(corners(face).map(|corner| corner - place));
            let crossing = crossing(&outline, direction, across);
            crossing.is_some_and(|(distance, _)| distance > 0.0)
        };
        pieces[body].faces.iter().filter(is_ahead).count() % 2 == 1
    };

    let boxed = |&piece: &usize| {
        let faces = pieces[piece].faces.iter();
        (piece, around(faces.flat_map(|&face| corners(face))))
    };
    let mut boxes: Vec<_> = closed.iter().map(boxed).collect();
    // From left to right, and of two that begin together the longer one first.
    boxes.sort_by(|(_, a), (_, b)| {
        let begin = a.0.x.total_cmp(&b.0.x);
        begin.then_with(|| b.1.x.total_cmp(&a.1.x))
    });
    let mut looks = 0;
    // Those that have not ended yet.
    let mut open: Vec<usize> = vec![];
    let mut found = Vec::with_capacity(closed.len());
    for (number, &(piece, (min, max))) in boxes.iter().enumerate() {
        open.retain(|&other| boxes[other].1.1.x >= min.x);
        let is_around = |&&other: &&usize| {
            let (body, (low, high)) = boxes[other];
            if looks > MOST_LOOKS || !(low.cmple(min).all() && high.cmpge(max).all()) {
                return false;
            }
            looks += pieces[body].faces.len();
            // One place could lie where the two touch: two of three decide.
            let faces = &pieces[piece].faces;
            let places = [0, faces.len() / 3, faces.len() * 2 / 3].map(|it| middle(faces[it]));
            places.iter().filter(|&&place| is_in(place, body)).count() > 1
        };
        let bodies = open.iter().filter(is_around).map(|&other| boxes[other].0);
        found.push((piece, bodies.collect()));
        open.push(number);
    }
    found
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
