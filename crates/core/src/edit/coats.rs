//! What a changed mesh has of the paint that lay on the old one (`coat.rs`).
//!
//! Like with pictures (`uvs.rs`) no tool has to know about it: what a tool says about its new
//! points is enough. A copy has the paint of its point, unless it has only slid inside a face; a
//! cut in an edge or a place in a face has what was seen there, and everything that is new
//! altogether takes on what is next to it.

use glam::DVec3;

use super::topology::Topology;
use super::uvs::{Faces, Origin, Picture, Shares, Written, share_of};
use crate::coat::{BARE, Coat, between, mixed};
use crate::mesh::{MeshData, sides};

/// The paint of each new point, also of those that nothing uses. `old` has some.
pub(super) fn carry(old: &Topology<'_>, new: &Written<'_, impl Fn(u32) -> Origin>) -> Vec<Coat> {
    let own = |point: u32| old.mesh.coat(point as usize);
    let old_place = |point: u32| exact(old.mesh.points()[point as usize]);
    // Points in the same face mostly come one after the other.
    let mut last: Option<(u32, PaintedFace)> = None;
    let mut open = vec![];
    let mut coats = Vec::with_capacity(new.faces.points.len());
    for (point, &place) in (0..).zip(new.faces.points) {
        coats.push(match (new.origin)(point) {
            Origin::Copy(of) if new.keeps_paint => own(of),
            Origin::Copy(of) => slid(old, of, exact(place)).unwrap_or_else(|| own(of)),
            Origin::On([a, b]) => {
                let share = share_of(old_place(a), old_place(b), exact(place));
                between(own(a), own(b), share)
            }
            Origin::In(face) => {
                let known = match last.take() {
                    Some((it, known)) if it == face => known,
                    _ => PaintedFace::of(old.mesh, face as usize, old_place),
                };
                let coat = known.at(exact(place));
                last = Some((face, known));
                coat
            }
            Origin::New => {
                open.push(point);
                BARE
            }
        });
    }
    spread(new.faces, &mut coats, &open);
    coats
}

/// What was seen where a point is now, if that is in one of the faces it has been a corner of.
fn slid(old: &Topology<'_>, point: u32, place: DVec3) -> Option<Coat> {
    let old_place = |point: u32| exact(old.mesh.points()[point as usize]);
    let coat = |point: u32| old.mesh.coat(point as usize);
    let from = old_place(point);
    let way = place - from;
    if way == DVec3::ZERO {
        return None;
    }
    let corners = old.corners_at(point).iter().copied();
    // Most points leave their faces straight away, or have the same paint all around.
    let near = corners.filter(|&corner| {
        let [next, previous] = [old.next(corner), old.previous(corner)];
        let [a, b] = [next, previous].map(|it| old_place(old.point(it)) - from);
        let normal = a.cross(b);
        let is_beside = way.dot(normal).abs() <= way.length() * normal.length() * 0.5;
        let around = old.points(old.face(corner)).iter();
        is_beside && around.clone().any(|&it| coat(it) != coat(point))
    });
    let mut faces = near.map(|corner| old.face(corner) as usize);
    faces.find_map(|face| PaintedFace::of(old.mesh, face, old_place).inside(place))
}

/// The open points take on what those next to them have, from the nearest ones to the farthest.
fn spread(faces: Faces<'_>, coats: &mut [Coat], open: &[u32]) {
    if open.is_empty() {
        return;
    }
    let mut is_open = vec![false; coats.len()];
    for &point in open {
        is_open[point as usize] = true;
    }
    // An open point, and one that is next to it.
    let mut pairs = vec![];
    for face in 0..faces.count() {
        for [a, b] in sides(faces.face(face)) {
            let both = [[a, b], [b, a]].into_iter();
            pairs.extend(both.filter(|[point, _]| is_open[*point as usize]));
        }
    }
    pairs.sort_unstable();
    pairs.dedup();
    let beside = |point: u32| {
        let start = pairs.partition_point(|pair| pair[0] < point);
        let own = pairs[start..]
            .iter()
            .take_while(move |pair| pair[0] == point);
        own.map(|pair| pair[1])
    };
    let has_known = |&point: &u32| beside(point).any(|it| !is_open[it as usize]);
    let mut wave: Vec<u32> = open.iter().copied().filter(has_known).collect();
    while !wave.is_empty() {
        let found = wave.iter().map(|&point| {
            let known = beside(point).filter(|&it| !is_open[it as usize]);
            mixed(known.map(|it| (coats[it as usize], 1.0)))
        });
        let found: Vec<_> = found.collect();
        for (&point, coat) in wave.iter().zip(found) {
            coats[point as usize] = coat;
            is_open[point as usize] = false;
        }
        let next = wave.iter().flat_map(|&point| beside(point));
        let mut next: Vec<u32> = next.filter(|&it| is_open[it as usize]).collect();
        next.sort_unstable();
        next.dedup();
        wave = next;
    }
}

/// What has been painted there on a face; `place` as the object itself counts.
pub(crate) fn coat_at(mesh: &MeshData, face: usize, place: DVec3) -> Coat {
    if mesh.coats().is_empty() {
        return BARE;
    }
    let point = |point: u32| exact(mesh.points()[point as usize]);
    PaintedFace::of(mesh, face, point).at(place)
}

/// What is seen of the paint anywhere on a face.
pub(crate) struct PaintedFace {
    /// `None` for one without an area.
    sheet: Option<Picture>,
    places: Vec<DVec3>,
    coats: Vec<Coat>,
}

impl PaintedFace {
    /// `place`: where its points are.
    pub fn of(mesh: &MeshData, face: usize, place: impl Fn(u32) -> DVec3) -> Self {
        let corners = mesh.face(face).unwrap_or_default();
        let places: Vec<_> = corners.iter().map(|&point| place(point)).collect();
        Self {
            sheet: Picture::empty(&places),
            coats: corners.iter().map(|&at| mesh.coat(at as usize)).collect(),
            places,
        }
    }

    /// Nothing for a place that is not in the face.
    fn inside(&self, place: DVec3) -> Option<Coat> {
        let sheet = self.sheet.as_ref()?;
        let is_there = sheet.is_flat_with(&[place]) && sheet.shares(place).is_some();
        is_there.then(|| self.at(place))
    }

    pub fn at(&self, place: DVec3) -> Coat {
        if let [first, rest @ ..] = &self.coats[..]
            && rest.iter().all(|coat| coat == first)
        {
            return *first;
        }
        let coat = |corner: usize| self.coats.get(corner).copied().unwrap_or(BARE);
        match self.sheet.as_ref().and_then(|sheet| sheet.shares(place)) {
            Some(Shares::Corner(corner)) => coat(corner),
            Some(Shares::Side([a, b], share)) => between(coat(a), coat(b), share),
            Some(Shares::All(shares)) => mixed(self.coats.iter().copied().zip(shares)),
            // Beside it, the nearest corners count most.
            None => mixed(self.coats.iter().zip(&self.places).map(|(&coat, corner)| {
                let apart = corner.distance_squared(place).max(f64::MIN_POSITIVE);
                (coat, 1.0 / apart)
            })),
        }
    }
}

fn exact(point: [f32; 3]) -> DVec3 {
    point.map(f64::from).into()
}
