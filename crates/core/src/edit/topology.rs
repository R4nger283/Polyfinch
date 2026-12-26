//! Who is next to whom in a mesh: a read-only table, built in one go. Edges that one, two or any
//! number of faces share are all the same to it.
//!
//! `MeshData` has checked every index before, so the ones in here lead somewhere.

use std::sync::{Arc, OnceLock};

use crate::mesh::MeshData;

/// Many short lists in two arrays.
#[derive(Debug, Default)]
pub(crate) struct Lists {
    starts: Vec<u32>,
    items: Vec<u32>,
}

impl Lists {
    /// Sorts `(list, item)` pairs into `count` lists; the order within each list is kept.
    fn new(count: usize, pairs: impl Iterator<Item = (u32, u32)> + Clone) -> Self {
        let mut starts = vec![0_u32; count + 1];
        for (list, _) in pairs.clone() {
            starts[list as usize + 1] += 1;
        }
        for list in 0..count {
            starts[list + 1] += starts[list];
        }
        let mut next = starts.clone();
        let mut items = vec![0; starts[count] as usize];
        for (list, item) in pairs {
            let place = &mut next[list as usize];
            items[*place as usize] = item;
            *place += 1;
        }
        Self { starts, items }
    }

    fn get(&self, list: u32) -> &[u32] {
        let list = list as usize;
        &self.items[self.starts[list] as usize..self.starts[list + 1] as usize]
    }
}

/// The corners at every point, for whoever looks at one point after the other and at nothing
/// farther away. A [`Topology`] of a large mesh needs six times the memory.
#[derive(Debug)]
pub(crate) enum Corners {
    /// Somebody has the whole table anyway.
    Known(Arc<Links>),
    Own(Lists),
}

impl Corners {
    pub fn of(mesh: &MeshData) -> Self {
        let own = || Lists::new(mesh.point_count(), mesh.corners().iter().copied().zip(0..));
        mesh.links().map_or_else(|| Self::Own(own()), Self::Known)
    }

    /// One for each face around the point, in rising order.
    pub fn at(&self, point: u32) -> &[u32] {
        match self {
            Self::Known(links) => links.corners_of_point.get(point),
            Self::Own(lists) => lists.get(point),
        }
    }

    /// How many corners there are at all points before each one, and finally at all of them.
    pub fn starts(&self) -> &[u32] {
        match self {
            Self::Known(links) => &links.corners_of_point.starts,
            Self::Own(lists) => &lists.starts,
        }
    }

    /// The face that a corner of `mesh` belongs to.
    pub fn face(&self, mesh: &MeshData, corner: u32) -> u32 {
        if let Self::Known(links) = self {
            return links.face_of_corner[corner as usize];
        }
        // In most meshes all faces have the same number of corners, and this finds it at once.
        let starts = mesh.face_starts();
        let guess = u64::from(corner) * mesh.face_count() as u64 / mesh.corner_count() as u64;
        let is_there = |face: usize| starts[face] <= corner && corner < starts[face + 1];
        if is_there(guess as usize) {
            return guess as u32;
        }
        starts.partition_point(|&start| start <= corner) as u32 - 1
    }

    /// The same as [`Topology::edge_count`].
    pub fn edge_count(&self, mesh: &MeshData) -> usize {
        if let Self::Known(links) = self {
            return links.edges.len();
        }
        // Each edge is counted at its lower point.
        let mut count = mesh.loose_edges().len();
        let mut others = Vec::new();
        for point in 0..mesh.point_count() as u32 {
            others.clear();
            for &corner in self.at(point) {
                let face = self.face(mesh, corner) as usize;
                let around = mesh.face_starts()[face]..mesh.face_starts()[face + 1];
                let is_last = corner + 1 == around.end;
                let next = if is_last { around.start } else { corner + 1 };
                let is_first = corner == around.start;
                let previous = if is_first { around.end } else { corner } - 1;
                let ends = [next, previous].map(|corner| mesh.corners()[corner as usize]);
                others.extend(ends.into_iter().filter(|&other| other > point));
            }
            others.sort_unstable();
            others.dedup();
            count += others.len();
        }
        count
    }
}

/// A corner also stands for one side of its face: the one that leads to the next corner.
pub(crate) struct Topology<'a> {
    pub mesh: &'a MeshData,
    links: Arc<Links>,
}

/// The table without its mesh, for whoever wants to keep it ([`Topology::of`]).
#[derive(Debug)]
pub(crate) struct Links {
    /// Lower point first, in rising order. Also the loose ones.
    edges: Vec<[u32; 2]>,
    edge_of_corner: Vec<u32>,
    face_of_corner: Vec<u32>,
    corners_of_edge: Lists,
    corners_of_point: Lists,
    edges_of_point: Lists,
    /// See [`Topology::open_edge_count`].
    open_edges: OnceLock<usize>,
}

impl Links {
    fn of(mesh: &MeshData) -> Self {
        let corners = mesh.corners();
        let point_count = mesh.point_count();
        let mut face_of_corner = Vec::with_capacity(corners.len());
        let mut sides = Vec::with_capacity(corners.len());
        for (face, around) in (0_u32..).zip(mesh.faces()) {
            face_of_corner.extend(around.iter().map(|_| face));
            sides.extend(crate::mesh::sides(around));
        }

        // Sides with the same lower point first, so that only short lists are left to sort.
        let low = |side: &[u32; 2]| side[0];
        let loose = mesh.loose_edges();
        let by_low = Lists::new(point_count, sides.iter().map(low).zip(0..));
        let loose_by_low = Lists::new(point_count, loose.iter().map(low).zip(0..));
        let mut edges = Vec::with_capacity(corners.len() / 2 + loose.len());
        let mut edge_of_corner = vec![0; corners.len()];
        let mut here = Vec::new();
        for point in 0..point_count as u32 {
            here.clear();
            let of_faces = by_low.get(point).iter();
            here.extend(of_faces.map(|&corner| (sides[corner as usize][1], Some(corner))));
            let alone = loose_by_low.get(point).iter();
            here.extend(alone.map(|&edge| (loose[edge as usize][1], None)));
            here.sort_unstable();
            for &(high, corner) in &here {
                if edges.last() != Some(&[point, high]) {
                    edges.push([point, high]);
                }
                if let Some(corner) = corner {
                    edge_of_corner[corner as usize] = edges.len() as u32 - 1;
                }
            }
        }

        let ends = edges.iter().zip(0_u32..);
        let ends = ends.flat_map(|(&[a, b], edge)| [(a, edge), (b, edge)]);
        Self {
            corners_of_edge: Lists::new(edges.len(), edge_of_corner.iter().copied().zip(0..)),
            corners_of_point: Lists::new(point_count, corners.iter().copied().zip(0..)),
            edges_of_point: Lists::new(point_count, ends),
            open_edges: OnceLock::new(),
            edges,
            edge_of_corner,
            face_of_corner,
        }
    }
}

impl<'a> Topology<'a> {
    /// Costs nothing as long as somebody keeps the table of this mesh or of one in which only
    /// points are elsewhere.
    pub fn of(mesh: &'a MeshData) -> Self {
        let links = mesh.links().unwrap_or_else(|| {
            let links = Arc::new(Links::of(mesh));
            mesh.remember_links(&links);
            links
        });
        Self { mesh, links }
    }

    pub fn links(&self) -> Arc<Links> {
        self.links.clone()
    }

    pub fn edge_count(&self) -> usize {
        self.links.edges.len()
    }

    /// The two ends, the lower one first.
    pub fn ends(&self, edge: u32) -> [u32; 2] {
        self.links.edges[edge as usize]
    }

    pub fn edges(&self) -> &[[u32; 2]] {
        &self.links.edges
    }

    pub fn edge_between(&self, a: u32, b: u32) -> Option<u32> {
        let found = self.links.edges.binary_search(&[a.min(b), a.max(b)]);
        found.ok().map(|edge| edge as u32)
    }

    /// Which point a corner is.
    pub fn point(&self, corner: u32) -> u32 {
        self.mesh.corners()[corner as usize]
    }

    pub fn face(&self, corner: u32) -> u32 {
        self.links.face_of_corner[corner as usize]
    }

    /// The edge from this corner to the next one.
    pub fn edge(&self, corner: u32) -> u32 {
        self.links.edge_of_corner[corner as usize]
    }

    /// The corners of a face; they are always neighbours in the arrays.
    pub fn corners(&self, face: u32) -> std::ops::Range<u32> {
        let starts = self.mesh.face_starts();
        starts[face as usize]..starts[face as usize + 1]
    }

    pub fn next(&self, corner: u32) -> u32 {
        let around = self.corners(self.face(corner));
        if corner + 1 == around.end {
            around.start
        } else {
            corner + 1
        }
    }

    pub fn previous(&self, corner: u32) -> u32 {
        let around = self.corners(self.face(corner));
        if corner == around.start {
            around.end - 1
        } else {
            corner - 1
        }
    }

    /// The points of a face in order.
    pub fn points(&self, face: u32) -> &'a [u32] {
        let around = self.corners(face);
        &self.mesh.corners()[around.start as usize..around.end as usize]
    }

    /// The corners whose side this edge is: one for each face that has it.
    pub fn sides(&self, edge: u32) -> &[u32] {
        self.links.corners_of_edge.get(edge)
    }

    /// All corners at this point, one for each face around it.
    pub fn corners_at(&self, point: u32) -> &[u32] {
        self.links.corners_of_point.get(point)
    }

    pub fn edges_at(&self, point: u32) -> &[u32] {
        self.links.edges_of_point.get(point)
    }

    /// The two corners if exactly two faces share the edge and agree on which side is the front.
    pub fn joined_sides(&self, edge: u32) -> Option<[u32; 2]> {
        match *self.sides(edge) {
            [a, b] if self.point(a) != self.point(b) => Some([a, b]),
            _ => None,
        }
    }

    /// Whether the surface ends or splits there.
    pub fn is_open(&self, edge: u32) -> bool {
        self.joined_sides(edge).is_none()
    }

    /// Counted once: the window asks after every step of a drag, in which only points move.
    pub fn open_edge_count(&self) -> usize {
        let count = || (0..self.edge_count() as u32).filter(|&edge| self.is_open(edge));
        *self.links.open_edges.get_or_init(|| count().count())
    }
}

/// Sets that are joined step by step (union-find). The lowest member names each set.
pub(crate) struct Sets(Vec<u32>);

impl Sets {
    pub fn new(count: usize) -> Self {
        Self((0..count as u32).collect())
    }

    pub fn find(&mut self, item: u32) -> u32 {
        let mut root = item;
        while self.0[root as usize] != root {
            root = self.0[root as usize];
        }
        let mut item = item;
        while item != root {
            item = std::mem::replace(&mut self.0[item as usize], root);
        }
        root
    }

    pub fn join(&mut self, a: u32, b: u32) {
        let (a, b) = (self.find(a), self.find(b));
        self.0[a.max(b) as usize] = a.min(b);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shapes::cube;

    #[test]
    fn a_cube_has_twelve_edges_with_two_faces_each() {
        let mesh = cube(1.0).unwrap();
        let topology = Topology::of(&mesh);
        assert_eq!(topology.edge_count(), 12);
        for edge in 0..12 {
            let [a, b] = topology.joined_sides(edge).unwrap();
            assert_ne!(topology.face(a), topology.face(b));
            let [low, high] = topology.ends(edge);
            assert!(low < high);
            assert_eq!(topology.edge_between(high, low), Some(edge));
        }
        for point in 0..8 {
            assert_eq!(topology.corners_at(point).len(), 3);
            assert_eq!(topology.edges_at(point).len(), 3);
        }
        for corner in 0..24 {
            assert_eq!(topology.previous(topology.next(corner)), corner);
            assert_eq!(topology.face(topology.next(corner)), topology.face(corner));
            let side = [
                topology.point(corner),
                topology.point(topology.next(corner)),
            ];
            let edge = topology.edge_between(side[0], side[1]);
            assert_eq!(edge, Some(topology.edge(corner)));
        }
        assert_eq!(topology.edge_between(0, 6), None);
    }

    #[test]
    fn three_faces_at_one_edge_and_loose_parts_are_nothing_special() {
        let points = vec![[0.0; 3]; 8];
        let mesh = MeshData::new(points, vec![0, 3, 6, 9], vec![0, 1, 2, 1, 0, 3, 0, 1, 4]);
        let mesh = mesh.unwrap().with_loose_edges(vec![[5, 6], [2, 0], [4, 5]]);
        let mesh = mesh.unwrap();
        let topology = Topology::of(&mesh);
        let shared = topology.edge_between(0, 1).unwrap();
        assert_eq!(topology.sides(shared), [0, 3, 6]);
        assert_eq!(topology.joined_sides(shared), None);
        let loose = topology.edge_between(6, 5).unwrap();
        assert!(topology.sides(loose).is_empty());
        assert_eq!(topology.edges_at(5).len(), 2);
        // An edge of a face is no loose one, whoever says so.
        assert_eq!(mesh.loose_edges(), [[4, 5], [5, 6]]);
        assert!(topology.edges_at(7).is_empty() && topology.corners_at(7).is_empty());
    }

    #[test]
    fn corners_alone_know_as_much_about_a_point_and_how_many_edges_there_are() {
        let fan = MeshData::new(
            vec![[0.0; 3]; 9],
            vec![0, 3, 7, 10, 15],
            vec![0, 1, 2, 1, 0, 3, 4, 0, 1, 5, 6, 2, 1, 0, 7],
        );
        let fan = fan.unwrap().with_loose_edges(vec![[7, 8], [2, 8]]);
        let (radius, segments, rings) = (1.0, 12, 7);
        let ball = crate::shapes::Shape::Sphere {
            radius,
            segments,
            rings,
        };
        for mesh in [fan.unwrap(), cube(1.0).unwrap(), ball.mesh().unwrap()] {
            let alone = Corners::of(&mesh);
            assert!(matches!(alone, Corners::Own(_)));
            let topology = Topology::of(&mesh);
            let known = Corners::of(&mesh);
            assert!(matches!(known, Corners::Known(_)));
            for corners in [alone, known] {
                for point in 0..mesh.point_count() as u32 {
                    assert_eq!(corners.at(point), topology.corners_at(point));
                }
                for corner in 0..mesh.corner_count() as u32 {
                    assert_eq!(corners.face(&mesh, corner), topology.face(corner));
                }
                assert_eq!(corners.edge_count(&mesh), topology.edge_count());
            }
        }
    }

    #[test]
    fn neighbours_with_opposite_fronts_are_not_joined() {
        let mesh = MeshData::new(vec![[0.0; 3]; 4], vec![0, 3, 6], vec![0, 1, 2, 0, 1, 3]);
        let mesh = mesh.unwrap();
        let topology = Topology::of(&mesh);
        let shared = topology.edge_between(0, 1).unwrap();
        assert_eq!(topology.sides(shared).len(), 2);
        assert_eq!(topology.joined_sides(shared), None);
    }

    #[test]
    fn sets_are_named_after_their_lowest_member() {
        let mut sets = Sets::new(6);
        sets.join(4, 2);
        sets.join(5, 4);
        sets.join(1, 3);
        let names: Vec<_> = (0..6).map(|item| sets.find(item)).collect();
        assert_eq!(names, [0, 1, 2, 1, 2, 2]);
    }
}
