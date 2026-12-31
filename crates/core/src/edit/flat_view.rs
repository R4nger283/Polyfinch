//! How the surface of the edited object lies in its picture, for a window that draws it flat.

use glam::DVec2;
use serde::Serialize;

use super::topology::Topology;
use crate::document::Document;
use crate::error::CoreError;
use crate::mesh::MeshData;
use crate::unwrap::{Layout, meets_in_picture, pieces};

/// With more edges than this only the outlines are drawn: a slow computer could not follow a drag.
const MOST_EDGES: usize = 20_000;

/// A box in the picture.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct FlatBox {
    pub min: [f32; 2],
    pub max: [f32; 2],
}

/// What it is, in words.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct FlatInfo {
    /// `null` if the surface has never been laid out.
    pub layout: Option<Layout>,
    /// How many pieces there are.
    pub pieces: u32,
    /// Around everything.
    pub bounds: Option<FlatBox>,
    /// Around the selected faces: `mesh.transformPlaces` turns and sizes around its middle.
    pub selected: Option<FlatBox>,
}

/// The same as lines, to the right and upwards.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FlatView {
    pub info: FlatInfo,
    /// Around the pieces: two ends with two numbers each.
    pub outlines: Vec<f32>,
    /// Between the faces of a piece, in the same way. Empty if there are too many.
    pub lines: Vec<f32>,
    /// The corners of the selected faces, two numbers each.
    pub marked_corners: Vec<f32>,
    /// How many corners each of these faces has.
    pub marked_counts: Vec<u32>,
}

fn box_around<'a>(places: impl Iterator<Item = &'a [f32; 2]>) -> Option<FlatBox> {
    places.fold(None, |found, &[x, y]| {
        let FlatBox { min, max } = found.unwrap_or(FlatBox {
            min: [x, y],
            max: [x, y],
        });
        Some(FlatBox {
            min: [min[0].min(x), min[1].min(y)],
            max: [max[0].max(x), max[1].max(y)],
        })
    })
}

/// Whether the outline of a face goes around a place in the picture.
fn is_inside(around: &[[f32; 2]], place: DVec2) -> bool {
    let next = around.iter().cycle().skip(1);
    let crossings = around.iter().zip(next).filter(|&(&a, &b)| {
        let [a, b] = [a, b].map(|uv| DVec2::from(uv.map(f64::from)) - place);
        // Its line crosses the one that goes to the right from here.
        (a.y > 0.0) != (b.y > 0.0) && {
            let along = a.x + (b.x - a.x) * (a.y / (a.y - b.y));
            along > 0.0
        }
    });
    crossings.count() % 2 == 1
}

fn flat_view(mesh: &MeshData, topology: &Topology, marks: &[bool]) -> FlatView {
    let piece_of = pieces(topology);
    let uv = |corner: u32| mesh.uvs().get(corner as usize).copied().unwrap_or_default();
    let count = topology.edge_count();
    let hangs: Vec<_> = (0..count as u32)
        .map(|edge| meets_in_picture(topology, edge))
        .collect();
    let mut view = FlatView::default();
    for corner in 0..mesh.corner_count() as u32 {
        let other = hangs.get(topology.edge(corner) as usize).copied().flatten();
        let lines = match other {
            None => &mut view.outlines,
            // Each of them once, for its first side.
            Some([first, _]) if first == corner && count <= MOST_EDGES => &mut view.lines,
            Some(_) => continue,
        };
        let [a, b] = [corner, topology.next(corner)].map(uv);
        lines.extend([a[0], a[1], b[0], b[1]]);
    }
    let marked = || (0..mesh.face_count()).filter(|&face| marks.get(face) == Some(&true));
    for face in marked() {
        let around = mesh.uvs_of(face);
        view.marked_corners.extend(around.as_flattened());
        view.marked_counts.push(around.len() as u32);
    }
    let is_first = |&(face, &piece): &(u32, &u32)| face == piece;
    view.info = FlatInfo {
        layout: mesh.laid().map(|laid| laid.layout),
        pieces: (0..).zip(&piece_of).filter(is_first).count() as u32,
        bounds: box_around(mesh.uvs().iter()),
        selected: box_around(marked().flat_map(|face| mesh.uvs_of(face))),
    };
    view
}

impl Document {
    /// The surface of the edited object, flat.
    pub fn flat_view(&self) -> Result<FlatView, CoreError> {
        let edit = self.editing()?;
        let mesh = self.mesh(self.object(edit.object)?.mesh)?;
        if mesh.uvs().is_empty() {
            return Ok(FlatView::default());
        }
        let topology = Topology::of(mesh);
        let work = self.work(edit, &topology)?;
        Ok(flat_view(mesh, &topology, &work.marks.faces))
    }

    /// The faces of the piece of the edited object that lies at a place in the picture; none if
    /// there is nothing. Pieces can lie on each other: then it is the selected one, or with `next`
    /// the one that comes after it.
    pub fn piece_at(&self, place: [f64; 2], next: bool) -> Result<Vec<u32>, CoreError> {
        let edit = self.editing()?;
        let mesh = self.mesh(self.object(edit.object)?.mesh)?;
        let place = DVec2::from(place);
        if mesh.uvs().is_empty() || !place.is_finite() {
            return Ok(vec![]);
        }
        let topology = Topology::of(mesh);
        let work = self.work(edit, &topology)?;
        let piece_of = pieces(&topology);
        let mut found: Vec<_> = (0..mesh.face_count())
            .filter(|&face| is_inside(mesh.uvs_of(face), place))
            .filter_map(|face| piece_of.get(face).copied())
            .collect();
        found.sort_unstable();
        found.dedup();
        let is_marked = |&piece: &u32| {
            let mut faces = piece_of.iter().zip(&work.marks.faces);
            faces.any(|(&it, &mark)| it == piece && mark)
        };
        let marked = found.iter().position(is_marked);
        let chosen = match marked {
            Some(index) if next => (index + 1) % found.len(),
            Some(index) => index,
            None => 0,
        };
        let Some(&chosen) = found.get(chosen) else {
            return Ok(vec![]);
        };
        let faces = (0..).zip(&piece_of).filter(|&(_, &piece)| piece == chosen);
        Ok(faces.map(|(face, _)| face).collect())
    }
}
