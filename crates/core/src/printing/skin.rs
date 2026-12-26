//! What a printer gets to see of a mesh: its surface, as triangles whose points are one wherever
//! they lie in the same place.

use std::collections::BTreeMap;

use glam::DVec3;

use crate::edit::{Body, Sets, Topology, exact, wrong_faces_of};
use crate::mesh::MeshData;

/// Stands for no triangle, and for more than one.
pub(super) const NOBODY: u32 = u32::MAX;

pub(super) struct Skin {
    /// In the measure of the mesh.
    pub points: Vec<DVec3>,
    /// They all look outwards, as far as that can be told, also where the faces do not.
    pub triangles: Vec<[u32; 3]>,
    /// The one triangle beyond each side of a triangle, or [`NOBODY`]. The first side leads from
    /// the first point to the second one.
    pub beyond: Vec<[u32; 3]>,
    /// For every triangle whether everything that it hangs together with is closed: only there an
    /// inside exists.
    pub is_closed: Vec<bool>,
    /// The rim of every opening, edge by edge.
    pub open: Vec<Vec<[u32; 2]>>,
    /// Triangles that show their back to the outside, neighbours together.
    pub wrong: Vec<Vec<u32>>,
}

impl Skin {
    /// `None` for a mesh without a surface.
    pub fn of(mesh: &MeshData) -> Option<Self> {
        let body = Body::of(mesh, exact);
        let flat = body.as_mesh().filter(|flat| flat.face_count() > 0)?;
        let topology = Topology::of(&flat);
        // The corners of a triangle have the numbers from three times its own.
        let place = |corner: u32| ((corner / 3) as usize, (corner % 3) as usize);

        let count = flat.face_count();
        let mut beyond = vec![[NOBODY; 3]; count];
        let mut pieces = Sets::new(count);
        let mut rims = Sets::new(flat.point_count());
        let mut open_edges = vec![];
        for edge in 0..topology.edge_count() as u32 {
            let sides = topology.sides(edge);
            for pair in sides.windows(2) {
                pieces.join(pair[0] / 3, pair[1] / 3);
            }
            if let &[a, b] = sides {
                let ((one, side), (other, other_side)) = (place(a), place(b));
                beyond[one][side] = other as u32;
                beyond[other][other_side] = one as u32;
            }
            // Where four of them meet, two bodies touch.
            if sides.len() % 2 == 1 {
                let [a, b] = topology.ends(edge);
                rims.join(a, b);
                open_edges.push(edge);
            }
        }
        let mut is_open = vec![false; count];
        let mut open: BTreeMap<u32, Vec<_>> = BTreeMap::new();
        for edge in open_edges {
            is_open[pieces.find(topology.sides(edge)[0] / 3) as usize] = true;
            let ends = topology.ends(edge);
            open.entry(rims.find(ends[0])).or_default().push(ends);
        }

        let is_wrong = wrong_faces_of(&topology);
        let mut triangles = body.triangles;
        let mut found = vec![];
        for (number, triangle) in triangles.iter_mut().enumerate() {
            if is_wrong[number] {
                let [a, b, c] = *triangle;
                *triangle = [a, c, b];
                beyond[number].reverse();
                found.push(number as u32);
            }
        }
        let all = 0..count as u32;
        Some(Self {
            wrong: neighbours_together(&found, |triangle| beyond[triangle as usize], count),
            is_closed: all.map(|it| !is_open[pieces.find(it) as usize]).collect(),
            points: body.points,
            open: open.into_values().collect(),
            triangles,
            beyond,
        })
    }
}

/// Parts of some triangles that hang together, in the order of their first ones. `count`: how many
/// triangles there are at all.
fn neighbours_together(
    meant: &[u32],
    beyond: impl Fn(u32) -> [u32; 3],
    count: usize,
) -> Vec<Vec<u32>> {
    if meant.is_empty() {
        return vec![];
    }
    let mut is_meant = vec![false; count];
    for &triangle in meant {
        is_meant[triangle as usize] = true;
    }
    let mut sets = Sets::new(count);
    for &triangle in meant {
        for other in beyond(triangle) {
            if other != NOBODY && is_meant[other as usize] {
                sets.join(triangle, other);
            }
        }
    }
    let mut parts: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for &triangle in meant {
        parts.entry(sets.find(triangle)).or_default().push(triangle);
    }
    parts.into_values().collect()
}
