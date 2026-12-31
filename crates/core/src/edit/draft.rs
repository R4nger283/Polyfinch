//! Writes the mesh that a tool leaves behind.

use std::collections::HashSet;

use super::coats;
use super::topology::Topology;
use super::uvs::{self, Faces, Origin, Written};
use crate::coat::Coat;
use crate::error::CoreError;
use crate::mesh::{
    EdgeMark, FaceLook, MarkedEdge, MeshData, MeshError, mark_in, sides, sort_marks,
};

/// Starts with all points of the old mesh and none of its faces and edges. Points that nothing
/// uses any more disappear at the end, except those that stood alone before.
///
/// Edges that are marked as sharp, soft or a seam stay so by themselves if both of their points stay. A
/// tool has to say where its new points come from ([`Draft::add_copy`], [`Draft::add_point_on`]);
/// with [`Draft::add_point`] the marks end there, and the edges go by their angle. From the same
/// answers the new faces learn which part of a picture they show (`uvs.rs`), and the new points
/// what has been painted there (`coats.rs`).
pub(crate) struct Draft<'a> {
    old: &'a Topology<'a>,
    points: Vec<[f32; 3]>,
    starts: Vec<u32>,
    corners: Vec<u32>,
    face_looks: Vec<FaceLook>,
    edges: Vec<[u32; 2]>,
    /// Alone in the old mesh and wanted in the new one.
    alone: HashSet<u32>,
    /// What is said about edges between points of the old mesh.
    marks: Vec<MarkedEdge>,
    /// The same for edges that are new, between points of this one.
    new_marks: Vec<MarkedEdge>,
    /// Where the added points come from; empty if no edge has a mark, no face a picture and no
    /// point paint.
    origins: Vec<Origin>,
    has_origins: bool,
    keeps_paint: bool,
}

/// The new mesh, and what became of the numbers of the points.
pub(crate) struct Finished {
    pub mesh: MeshData,
    /// For every point of the draft its number in the mesh.
    points: Vec<Option<u32>>,
}

impl<'a> Draft<'a> {
    pub fn new(old: &'a Topology<'a>) -> Self {
        let mesh = old.mesh;
        let is_alone = |&point: &u32| old.edges_at(point).is_empty();
        Self {
            old,
            points: mesh.points().to_vec(),
            starts: vec![0],
            corners: Vec::with_capacity(mesh.corner_count()),
            face_looks: Vec::with_capacity(mesh.face_count()),
            edges: vec![],
            alone: (0..mesh.point_count() as u32).filter(is_alone).collect(),
            marks: mesh.edge_marks().to_vec(),
            new_marks: vec![],
            has_origins: !mesh.edge_marks().is_empty()
                || !mesh.uvs().is_empty()
                || !mesh.coats().is_empty(),
            origins: vec![],
            keeps_paint: false,
        }
    }

    /// With the loose edges of the old mesh.
    pub fn with_edges(old: &'a Topology<'a>) -> Self {
        Self {
            edges: old.mesh.loose_edges().to_vec(),
            ..Self::new(old)
        }
    }

    pub fn point(&self, point: u32) -> [f32; 3] {
        self.points[point as usize]
    }

    pub fn move_point(&mut self, point: u32, to: [f32; 3]) {
        self.points[point as usize] = to;
    }

    /// Where the added points come from is wanted, whatever the old mesh is like: ask
    /// [`Draft::added`]. To be called before any is added.
    pub fn remember_origins(&mut self) {
        self.has_origins = true;
    }

    /// Points take their paint along wherever they go. Otherwise those that only slide inside a
    /// face of theirs, as when an edge is rounded, take on what was seen there.
    pub fn keep_paint(&mut self) {
        self.keeps_paint = true;
    }

    /// Empty unless somebody has asked for it before.
    pub fn added(&self) -> impl Iterator<Item = (u32, Origin)> {
        let first = self.old.mesh.point_count() as u32;
        (first..).zip(self.origins.iter().copied())
    }

    /// For a place beside the old mesh: its edges go by their angle.
    pub fn add_point(&mut self, position: [f32; 3]) -> u32 {
        self.add_from(Origin::New, position)
    }

    /// For a place inside an old face, or above it: like [`Draft::add_point`], but faces around it
    /// go on showing what that one does.
    pub fn add_point_in(&mut self, face: u32, position: [f32; 3]) -> u32 {
        self.add_from(Origin::In(face), position)
    }

    /// Stands for a point of the old mesh. An edge between two of them looks like the one between
    /// the old points.
    pub fn add_copy(&mut self, of: u32, position: [f32; 3]) -> u32 {
        self.add_from(Origin::Copy(of), position)
    }

    /// Cuts an edge of the old mesh; the parts go on looking like it. Always name the ends that it
    /// had there, also if it has been cut before: other points added here are none of the old mesh.
    pub fn add_point_on(&mut self, [a, b]: [u32; 2], position: [f32; 3]) -> u32 {
        self.add_from(Origin::On([a.min(b), a.max(b)]), position)
    }

    fn add_from(&mut self, origin: Origin, position: [f32; 3]) -> u32 {
        self.points.push(position);
        if self.has_origins {
            self.origins.push(origin);
        }
        self.points.len() as u32 - 1
    }

    /// Several edges have become one, as if this had been said about an old edge.
    pub fn set_mark(&mut self, a: u32, b: u32, mark: EdgeMark) {
        self.marks.push(([a.min(b), a.max(b)], mark));
    }

    /// For an edge that no old one stands for.
    pub fn mark_new(&mut self, a: u32, b: u32, mark: EdgeMark) {
        self.new_marks.push(([a.min(b), a.max(b)], mark));
    }

    /// For edges in whose place something else comes.
    pub fn forget_mark(&mut self, [a, b]: [u32; 2]) {
        self.marks.retain(|(edge, _)| *edge != [a.min(b), a.max(b)]);
    }

    /// Call it if old points move into others: `target` names for each the one that stays.
    pub fn merge_marks(&mut self, target: &[u32]) {
        for (edge, _) in &mut self.marks {
            let [a, b] = edge.map(|point| target[point as usize]);
            *edge = [a.min(b), a.max(b)];
        }
        self.marks.retain(|([a, b], _)| a != b);
    }

    /// Edges that are still there, that have been cut or copied are marked as before, all others
    /// not at all.
    fn edge_marks(&mut self) -> Vec<MarkedEdge> {
        if self.marks.is_empty() {
            return vec![];
        }
        sort_marks(&mut self.marks);
        let old_count = self.old.mesh.point_count();
        let mut is_end = vec![false; old_count];
        for &point in self.marks.iter().flat_map(|(edge, _)| edge) {
            is_end[point as usize] = true;
        }
        let origin = |point| self.origin(point);
        let mark = |[a, b]: [u32; 2]| match (origin(a), origin(b)) {
            (Origin::Copy(a), Origin::Copy(b)) => {
                let is_known = is_end[a as usize] && is_end[b as usize];
                is_known.then(|| mark_in(&self.marks, a, b)).flatten()
            }
            (Origin::On(edge), Origin::Copy(end)) | (Origin::Copy(end), Origin::On(edge)) => {
                let is_part = edge.contains(&end);
                is_part.then(|| mark_in(&self.marks, edge[0], edge[1]))?
            }
            (Origin::On(edge), Origin::On(other)) if edge == other => {
                mark_in(&self.marks, edge[0], edge[1])
            }
            _ => None,
        };
        let faces = self.starts.windows(2).map(|range| match *range {
            [start, end] => &self.corners[start as usize..end as usize],
            _ => &[],
        });
        let edges = faces.flat_map(sides);
        edges.filter_map(|edge| Some((edge, mark(edge)?))).collect()
    }

    fn origin(&self, point: u32) -> Origin {
        match (point as usize).checked_sub(self.old.mesh.point_count()) {
            None => Origin::Copy(point),
            Some(added) => self.origins.get(added).copied().unwrap_or(Origin::New),
        }
    }

    /// Where the corners are in the picture that lay on the old mesh.
    fn uvs(&self) -> Vec<[f32; 2]> {
        if self.old.mesh.uvs().is_empty() {
            return vec![];
        }
        uvs::carry(self.old, &self.written())
    }

    /// What the points have of the paint that was on the old mesh.
    fn coats(&self) -> Vec<Coat> {
        if self.old.mesh.coats().is_empty() {
            return vec![];
        }
        coats::carry(self.old, &self.written())
    }

    fn written(&self) -> Written<'_, impl Fn(u32) -> Origin> {
        Written {
            faces: Faces {
                points: &self.points,
                starts: &self.starts,
                corners: &self.corners,
            },
            origin: |point| self.origin(point),
            keeps_paint: self.keeps_paint,
        }
    }

    pub fn face_count(&self) -> u32 {
        self.face_looks.len() as u32
    }

    pub fn add_edge(&mut self, a: u32, b: u32) {
        if a != b {
            self.edges.push([a, b]);
        }
    }

    /// Removes a point that nothing uses. The others that stood alone stay.
    pub fn forget_point(&mut self, point: u32) {
        self.alone.remove(&point);
    }

    pub fn keep_point(&mut self, point: u32) {
        self.alone.insert(point);
    }

    /// Takes over a face of the old mesh as it is.
    pub fn keep_face(&mut self, face: u32) {
        self.push(
            self.old.points(face),
            self.old.mesh.face_look(face as usize),
        );
    }

    /// For corners that are known to be different points.
    pub fn push(&mut self, corners: &[u32], look: FaceLook) {
        self.corners.extend_from_slice(corners);
        self.starts.push(self.corners.len() as u32);
        self.face_looks.push(look);
    }

    /// For corners that may have come together. An outline that visits a point twice is taken
    /// apart there; what has fewer than three corners left is no face any more and stays as an
    /// edge. Answers how many faces it became.
    pub fn add_face(&mut self, corners: &[u32], look: FaceLook) -> u32 {
        let before = self.face_count();
        for ring in rings(corners) {
            self.add_ring(&ring, look);
        }
        self.face_count() - before
    }

    fn add_ring(&mut self, ring: &[u32], look: FaceLook) {
        match *ring {
            [] | [_] => {}
            [a, b] => self.add_edge(a, b),
            _ => self.push(ring, look),
        }
    }

    pub fn finish(mut self) -> Result<Finished, CoreError> {
        let mut marks = self.edge_marks();
        let uvs = self.uvs();
        let coats = self.coats();
        let mut used = vec![false; self.points.len()];
        let edges = self.edges.as_flattened().iter();
        for &point in self.corners.iter().chain(edges).chain(&self.alone) {
            used[point as usize] = true;
        }
        let new_marks = self.new_marks.into_iter();
        marks.extend(new_marks.filter(|(edge, _)| edge.iter().all(|&it| used[it as usize])));
        let mut count = 0;
        let points: Vec<_> = used
            .iter()
            .map(|&used| {
                count += u32::from(used);
                used.then(|| count - 1)
            })
            .collect();
        if u32::try_from(self.points.len()).is_err() || u32::try_from(self.corners.len()).is_err() {
            return Err(MeshError::TooLarge.into());
        }

        // Everything in use has a number.
        let number = |point: &u32| points[*point as usize].unwrap_or(0);
        let places = self.points.iter().zip(&used);
        let places = places.filter(|(_, used)| **used).map(|(place, _)| *place);
        let coats = coats.into_iter().zip(&used);
        let coats = coats.filter(|(_, used)| **used).map(|(coat, _)| coat);
        let edges = self.edges.iter().map(|[a, b]| [number(a), number(b)]);
        let mesh = MeshData::new(
            places.collect(),
            self.starts,
            self.corners.iter().map(number).collect(),
        )?;
        let mesh = mesh.with_loose_edges(edges.collect())?;
        let mesh = mesh.with_face_looks(self.face_looks)?;
        for (edge, _) in &mut marks {
            *edge = edge.map(|point| number(&point));
        }
        let mesh = mesh
            .with_edge_marks(marks)?
            .with_uvs_laid(uvs, self.old.mesh.laid())?;
        let mesh = mesh.with_coats(coats.collect())?;
        Ok(Finished { mesh, points })
    }
}

/// Takes an outline apart where it visits a point twice.
pub(crate) fn rings(corners: &[u32]) -> Vec<Vec<u32>> {
    let mut rings = vec![];
    let mut path: Vec<u32> = Vec::with_capacity(corners.len());
    for &corner in corners {
        if let Some(start) = path.iter().position(|&other| other == corner) {
            rings.push(path.drain(start..).collect());
        }
        path.push(corner);
    }
    rings.push(path);
    rings
}

impl Finished {
    /// The new number of a point of the draft; `None` if nothing uses it.
    pub fn point(&self, point: u32) -> Option<u32> {
        self.points.get(point as usize).copied().flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(count: usize) -> MeshData {
        let points = (0..count).map(|i| [i as f32, 0.0, 0.0]).collect();
        MeshData::new(points, vec![0], vec![]).unwrap()
    }

    #[test]
    fn outlines_that_touch_themselves_are_taken_apart() {
        let mesh = flat(7);
        let topology = Topology::of(&mesh);
        for (outline, faces, edges) in [
            (vec![0, 1, 2, 3], vec![vec![0, 1, 2, 3]], vec![]),
            // Two triangles that meet in point 0.
            (
                vec![0, 1, 2, 0, 3, 4],
                vec![vec![0, 1, 2], vec![0, 3, 4]],
                vec![],
            ),
            (vec![0, 1, 1, 2, 2], vec![vec![0, 1, 2]], vec![]),
            // A spike goes out and comes back.
            (vec![0, 1, 2, 1, 3], vec![vec![0, 1, 3]], vec![[1, 2]]),
            (vec![4, 5, 4, 5], vec![], vec![[4, 5]]),
            (vec![6, 6, 6], vec![], vec![]),
        ] {
            let mut draft = Draft::new(&topology);
            assert_eq!(
                draft.add_face(&outline, FaceLook::CURVED) as usize,
                faces.len()
            );
            let mesh = draft.finish().unwrap().mesh;
            let found: Vec<_> = mesh.faces().map(<[u32]>::to_vec).collect();
            assert_eq!(found, faces, "{outline:?}");
            assert_eq!(mesh.loose_edges(), edges, "{outline:?}");
        }
    }

    #[test]
    fn points_disappear_with_the_last_that_used_them() {
        let mesh = MeshData::new(vec![[0.0; 3]; 6], vec![0, 3, 6], vec![0, 1, 2, 2, 1, 3]);
        let mesh = mesh.unwrap().with_loose_edges(vec![[0, 4]]).unwrap();
        let topology = Topology::of(&mesh);
        let mut draft = Draft::with_edges(&topology);
        draft.keep_face(0);
        let finished = draft.finish().unwrap();
        // Point 3 is gone with its face; 5 stood alone and still does.
        assert_eq!(finished.mesh.point_count(), 5);
        assert_eq!((finished.point(3), finished.point(5)), (None, Some(4)));
        assert_eq!(finished.mesh.loose_edges(), [[0, 3]]);
    }

    #[test]
    fn edges_keep_their_look_when_they_are_cut_or_copied() {
        use crate::mesh::Look::{Sharp, Soft};
        let places = (0..4).map(|i| [i as f32, 0.0, 0.0]).collect();
        let mesh = MeshData::new(places, vec![0, 4], vec![0, 1, 2, 3]).unwrap();
        let looks = vec![([0, 1], Sharp), ([2, 3], Soft), ([0, 3], Sharp)];
        let mesh = mesh.with_edge_looks(looks).unwrap();
        let topology = Topology::of(&mesh);
        let mut draft = Draft::new(&topology);
        // It does not matter which end is named first.
        let cut = [([0, 1], 0.25), ([1, 0], 0.5)];
        let cut = cut.map(|(edge, x)| draft.add_point_on(edge, [x, 0.0, 0.0]));
        let copies = [2, 3].map(|point| draft.add_copy(point, [point as f32, 1.0, 0.0]));
        let new = draft.add_point([9.0; 3]);
        draft.push(&[0, cut[0], cut[1], 1, 2, 3], FaceLook::CURVED);
        draft.push(&[2, 3, copies[1], copies[0]], FaceLook::CURVED);
        // Nothing here was an edge before.
        draft.push(&[cut[0], new, copies[0]], FaceLook::CURVED);
        draft.forget_mark([3, 0]);
        let finished = draft.finish().unwrap();
        assert_eq!(finished.point(new), Some(8));
        assert_eq!(
            finished.mesh.edge_looks().collect::<Vec<_>>(),
            [
                ([0, 4], Sharp),
                ([1, 5], Sharp),
                ([2, 3], Soft),
                ([4, 5], Sharp),
                ([6, 7], Soft)
            ]
        );
    }

    #[test]
    fn edges_that_become_one_are_sharp_if_one_of_them_was() {
        use crate::mesh::Look::{Sharp, Soft};
        let mesh = MeshData::new(vec![[0.0; 3]; 5], vec![0, 3, 6], vec![0, 1, 2, 3, 4, 2]);
        let looks = vec![([0, 1], Soft), ([3, 4], Sharp), ([1, 2], Soft)];
        let mesh = mesh.unwrap().with_edge_looks(looks).unwrap();
        let topology = Topology::of(&mesh);
        let mut draft = Draft::new(&topology);
        draft.merge_marks(&[0, 1, 2, 0, 1]);
        draft.push(&[0, 1, 2], FaceLook::CURVED);
        let mesh = draft.finish().unwrap().mesh;
        let looks: Vec<_> = mesh.edge_looks().collect();
        assert_eq!(looks, [([0, 1], Sharp), ([1, 2], Soft)]);
    }
}
