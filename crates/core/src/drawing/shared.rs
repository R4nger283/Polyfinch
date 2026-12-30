//! The vertices that faces of a curved surface share on the graphics card.

use std::collections::HashMap;
use std::ops::Range;

use super::{RenderPart, With};
use crate::edit::Corners;
use crate::mesh::MeshData;
use crate::render::{Curves, corners_of};
use crate::triangulate::triangulate;

/// Every point of a mesh is a vertex. A vertex has one normal, one slot and one place in the picture,
/// so that is enough where all faces around the point look like one curved surface of one material,
/// and the picture goes on across them. Everywhere else each
/// corner at the point has a vertex of its own: the first one that of the point, and the others
/// come after all points.
///
/// A vertex for every corner would be three to six times as many: as much more memory, and as much
/// more to do for the graphics card.
#[derive(Debug, Clone)]
pub(super) struct Shared {
    /// The points that are not enough, each with the vertex of its second corner.
    split: HashMap<u32, u32>,
    /// The same in the order of these vertices.
    order: Vec<(u32, u32)>,
    count: u32,
    /// For so many the buffers have room.
    room: u32,
    /// Whether vertices have a place in a picture.
    with_uvs: bool,
}

impl Shared {
    /// As if all points were enough, before anybody has looked.
    pub fn new(mesh: &MeshData, with_uvs: bool) -> Self {
        Self {
            split: HashMap::new(),
            order: vec![],
            count: mesh.point_count() as u32,
            room: 0,
            with_uvs,
        }
    }

    pub fn look_at(&mut self, mesh: &MeshData, curves: &mut Curves, points: Range<u32>) {
        for point in points {
            let is_enough = curves.is_one_surface(mesh, point)
                && has_one_slot(mesh, curves, point)
                && (!self.with_uvs || has_one_place(mesh, curves, point));
            if !is_enough {
                self.split(point, curves.corners().at(point).len());
            }
        }
    }

    fn split(&mut self, point: u32, corner_count: usize) {
        self.split.insert(point, self.count);
        self.order.push((point, self.count));
        self.count += corner_count as u32 - 1;
    }

    pub fn count(&self) -> u32 {
        self.count
    }

    /// How many vertices the buffers for this have to hold. A few more than there are: when somebody
    /// bends the surface until an edge becomes sharp, not everything has to be sent again.
    pub fn make_room(&mut self) -> u32 {
        self.room = self.count + self.count / 16 + 64;
        self.room
    }

    pub fn split_count(&self) -> u32 {
        self.order.len() as u32
    }

    /// The end of the run of split points from `first` on that has no more than `most` vertices of
    /// its own, but is not empty.
    pub fn end_of_run(&self, first: u32, most: u32) -> u32 {
        let split = &self.order[first as usize..];
        let ends = split[1..].iter().map(|split| split.1).chain([self.count]);
        let count = ends.take_while(|end| end - split[0].1 <= most).count();
        first + count.max(1) as u32
    }

    /// The vertex of a corner, which is at `point`.
    fn at(&self, corners: &Corners, corner: u32, point: u32) -> u32 {
        let Some(second) = self.split.get(&point) else {
            return point;
        };
        match corners.at(point).partition_point(|&other| other < corner) {
            0 => point,
            number => second + number as u32 - 1,
        }
    }

    /// Looks again at points around which something has moved, and gives those that have been
    /// enough until now. Nobody needs to know of the opposite: one vertex too many does no harm.
    /// `None` if there is no room for all of them.
    pub fn look_again(
        &mut self,
        mesh: &MeshData,
        curves: &mut Curves,
        points: impl Iterator<Item = u32>,
    ) -> Option<Vec<u32>> {
        let first = self.order.len();
        for point in points {
            if !self.split.contains_key(&point) {
                self.look_at(mesh, curves, point..point + 1);
            }
        }
        let new = self.order[first..].iter().map(|split| split.0);
        (self.count <= self.room).then(|| new.collect())
    }

    /// Whether each split point is marked.
    pub fn split_marks(&self, marks: &[bool]) -> Vec<bool> {
        let marks = self.order.iter().map(|&(point, _)| marks[point as usize]);
        marks.collect()
    }
}

fn has_one_slot(mesh: &MeshData, curves: &Curves, point: u32) -> bool {
    if mesh.slot_count() < 2 {
        return true;
    }
    let corners = curves.corners().at(point).iter();
    let mut slots = corners.map(|&corner| slot_at(mesh, curves, corner));
    slots
        .next()
        .is_none_or(|first| slots.all(|slot| slot == first))
}

fn has_one_place(mesh: &MeshData, curves: &Curves, point: u32) -> bool {
    let corners = curves.corners().at(point).iter();
    let mut places = corners.map(|&corner| uv_at(mesh, corner));
    places
        .next()
        .is_none_or(|first| places.all(|place| place == first))
}

/// Everybody who asks has seen that there are some.
fn uv_at(mesh: &MeshData, corner: u32) -> [f32; 2] {
    mesh.uvs()[corner as usize]
}

fn slot_at(mesh: &MeshData, curves: &Curves, corner: u32) -> u16 {
    mesh.slot(curves.corners().face(mesh, corner) as usize)
}

/// What to write for a mesh with such vertices.
impl RenderPart {
    pub(super) fn add_points(
        &mut self,
        mesh: &MeshData,
        curves: &mut Curves,
        shared: &Shared,
        points: Range<u32>,
        with: With,
    ) {
        let has_slots = mesh.slot_count() > 1;
        self.add([points.start, 0, 0], |part| {
            for point in points {
                let first = curves.corners().at(point).first().copied();
                // One at which no face is, is not drawn.
                let normal = first.map_or([0.0; 3], |corner| curves.normal(mesh, corner, point));
                part.positions
                    .extend_from_slice(&mesh.points()[point as usize]);
                part.normals.extend_from_slice(&normal);
                if has_slots {
                    let slot = first.map_or(0, |corner| slot_at(mesh, curves, corner));
                    part.slots.push(f32::from(slot));
                }
                if shared.with_uvs {
                    let place = first.map_or([0.0; 2], |corner| uv_at(mesh, corner));
                    part.uvs.extend_from_slice(&place);
                }
                if with.coats {
                    part.coats.extend(mesh.coat(point as usize));
                }
            }
        });
    }

    /// The other corners at some of the split points.
    pub(super) fn add_split(
        &mut self,
        mesh: &MeshData,
        curves: &mut Curves,
        shared: &Shared,
        places: Range<u32>,
        with: With,
    ) {
        let split = &shared.order[places.start as usize..places.end as usize];
        let Some(&(_, first)) = split.first() else {
            return;
        };
        let has_slots = mesh.slot_count() > 1;
        self.add([first, 0, 0], |part| {
            for &(point, _) in split {
                for number in 1..curves.corners().at(point).len() {
                    let corner = curves.corners().at(point)[number];
                    part.positions
                        .extend_from_slice(&mesh.points()[point as usize]);
                    part.normals
                        .extend_from_slice(&curves.normal(mesh, corner, point));
                    if has_slots {
                        part.slots.push(f32::from(slot_at(mesh, curves, corner)));
                    }
                    if shared.with_uvs {
                        part.uvs.extend_from_slice(&uv_at(mesh, corner));
                    }
                    if with.coats {
                        part.coats.extend(mesh.coat(point as usize));
                    }
                }
            }
        });
    }

    /// Between which vertices the faces and the lines around them are.
    pub(super) fn add_faces(
        &mut self,
        mesh: &MeshData,
        curves: &mut Curves,
        shared: &Shared,
        faces: Range<u32>,
        with: With,
    ) {
        let first = Self::places_of(mesh, faces.start);
        self.add([0, first.index, first.line_end], |part| {
            let (mut places, mut vertices) = (Vec::new(), Vec::new());
            for face in faces {
                let (first, around) = corners_of(mesh, face);
                places.clear();
                places.extend(around.iter().map(|&point| mesh.points()[point as usize]));
                vertices.clear();
                let corners = (first..).zip(around);
                vertices.extend(
                    corners.map(|(corner, &point)| shared.at(curves.corners(), corner, point)),
                );
                let normal = curves.flat_normal(mesh, face).map(f64::from);
                triangulate(&places, normal, |triangle| {
                    let triangle = triangle.map(|corner| vertices[corner as usize]);
                    part.indices.extend_from_slice(&triangle);
                });
                if with.lines {
                    let next = vertices.iter().cycle().skip(1);
                    let lines = vertices.iter().zip(next);
                    part.lines.extend(lines.flat_map(|(&from, &to)| [from, to]));
                }
            }
        });
    }
}
