//! How the surface of a mesh lies in its picture now, whoever has put it there.

use glam::DVec2;
use serde::{Deserialize, Serialize};

use super::Layout;
use super::packing::{self, Outline};
use crate::edit::{Sets, Topology};
use crate::mesh::MeshData;

/// How the places of a surface have come about. A mesh remembers it, because it cannot always be
/// seen: a piece that somebody has moved, or that has lost some of its faces, may lie anywhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct Laid {
    pub layout: Layout,
    /// Whether somebody has put the pieces there, here or in another program. Nothing but laying
    /// the surface out anew moves them then.
    pub by_hand: bool,
}

impl Laid {
    /// What places look like of which nobody knows more; `None` if there are none. In a square
    /// everything is to the right of zero and above it, and otherwise the pieces lie around it.
    /// Programs that only put them around it did not have a square, so one comes from elsewhere.
    pub fn seen(places: &[[f32; 2]]) -> Option<Self> {
        let nowhere = [DVec2::INFINITY, DVec2::NEG_INFINITY];
        let [low, high] = places.iter().fold(nowhere, |[low, high], uv| {
            let place = DVec2::from(uv.map(f64::from));
            [low.min(place), high.max(place)]
        });
        let edge = 1e-3 * (high - low).max_element();
        let is_around_zero = low.max_element() <= -edge && high.min_element() >= edge;
        let layout = match is_around_zero {
            true => Layout::Pieces,
            false => Layout::Square,
        };
        (!places.is_empty()).then_some(Self {
            layout,
            by_hand: layout == Layout::Square,
        })
    }

    /// Of two surfaces that become one: it lies like the first, and what somebody has done to
    /// either of them is still there.
    pub(crate) fn and(self, other: Self) -> Self {
        Self {
            layout: self.layout,
            by_hand: self.by_hand || other.by_hand,
        }
    }
}

/// How far two corners may be from each other and still count as one, measured by the edge there.
/// Tools calculate the places of a cut face for each part anew.
const NEAR: f64 = 1e-4;

/// The piece of each face: those that hang together in the picture. The lowest face of a piece
/// gives it its number. The mesh must have places.
pub(crate) fn pieces(topology: &Topology) -> Vec<u32> {
    let count = topology.mesh.face_count();
    let mut pieces = Sets::new(count);
    for edge in 0..topology.edge_count() as u32 {
        if let Some([a, b]) = meets_in_picture(topology, edge) {
            pieces.join(topology.face(a), topology.face(b));
        }
    }
    (0..count as u32).map(|face| pieces.find(face)).collect()
}

/// The two sides of an edge if they are at the same place in the picture.
pub(crate) fn meets_in_picture(topology: &Topology, edge: u32) -> Option<[u32; 2]> {
    let place = |corner: u32| {
        let uv = topology.mesh.uvs().get(corner as usize);
        DVec2::from(uv.copied().unwrap_or_default().map(f64::from))
    };
    let [a, b] = topology.joined_sides(edge)?;
    let [from, to] = [a, topology.next(a)].map(place);
    // The other side goes the other way.
    let [end, start] = [b, topology.next(b)].map(place);
    // Numbers of 32 bits are not more exact than that, far from zero.
    let near = NEAR * from.distance(to) + 1e-6 * from.abs().max(to.abs()).max_element();
    (from.distance(start) <= near && to.distance(end) <= near).then_some([a, b])
}

/// The pieces as they are, all beside each other in one square: a place from 0 to 1 for each
/// corner. The mesh must have places.
pub(super) fn arranged(mesh: &MeshData) -> Vec<[f32; 2]> {
    let topology = Topology::of(mesh);
    let piece_of = pieces(&topology);
    let boxes = boxes(mesh, &piece_of);
    let place = |uv: [f32; 2]| DVec2::from(uv.map(f64::from));
    // The lowest face of each piece has its number.
    let numbers: Vec<usize> = (0..piece_of.len())
        .filter(|&face| piece_of[face] as usize == face)
        .collect();
    let mut index_of = vec![0; piece_of.len()];
    let mut outlines = Vec::with_capacity(numbers.len());
    for (index, &piece) in numbers.iter().enumerate() {
        index_of[piece] = index;
        let [low, high] = boxes[piece];
        outlines.push(Outline {
            size: high - low,
            area: 0.0,
            lines: vec![],
        });
    }
    for (face, &piece) in piece_of.iter().enumerate() {
        let outline = &mut outlines[index_of[piece as usize]];
        let [low, _] = boxes[piece as usize];
        let around = mesh.uvs_of(face);
        let mut twice = 0.0;
        for (corner, &uv) in around.iter().enumerate() {
            let a = place(uv) - low;
            let b = place(around[(corner + 1) % around.len()]) - low;
            outline.lines.push([a, b]);
            twice += a.perp_dot(b);
        }
        // Also one that somebody has turned over needs its room.
        outline.area += twice.abs() / 2.0;
    }
    let packed = packing::pack(&outlines);
    let mut places = Vec::with_capacity(mesh.corner_count());
    for (face, &piece) in piece_of.iter().enumerate() {
        let [low, _] = boxes[piece as usize];
        let corner_of_box = packed.places[index_of[piece as usize]];
        for &uv in mesh.uvs_of(face) {
            let place = (place(uv) - low + corner_of_box) / packed.side;
            places.push(place.clamp(DVec2::ZERO, DVec2::ONE).as_vec2().to_array());
        }
    }
    places
}

/// The box around each piece, by its number.
fn boxes(mesh: &MeshData, piece_of: &[u32]) -> Vec<[DVec2; 2]> {
    let mut boxes = vec![[DVec2::INFINITY, DVec2::NEG_INFINITY]; piece_of.len()];
    for (face, &piece) in piece_of.iter().enumerate() {
        let [low, high] = &mut boxes[piece as usize];
        for uv in mesh.uvs_of(face) {
            let place = DVec2::from(uv.map(f64::from));
            (*low, *high) = (low.min(place), high.max(place));
        }
    }
    boxes
}

/// How much of the picture all faces cover together.
pub(super) fn area(mesh: &MeshData) -> f64 {
    let place = |uv: [f32; 2]| DVec2::from(uv.map(f64::from));
    let of_face = |face: usize| {
        let around = mesh.uvs_of(face);
        let next = around.iter().cycle().skip(1);
        let pairs = around.iter().zip(next);
        let twice: f64 = pairs.map(|(&a, &b)| place(a).perp_dot(place(b))).sum();
        twice.abs() / 2.0
    };
    (0..mesh.face_count()).map(of_face).sum()
}
