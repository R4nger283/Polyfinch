//! What the window needs to draw and to describe the object that is being edited.

use glam::DVec3;
use serde::{Deserialize, Serialize};

use super::ElementKind;
use super::extrude::pulling_way;
use super::space::{Space, area_normal};
use super::topology::Topology;
use crate::counts::Counts;
use crate::document::{Document, ObjectId};
use crate::error::CoreError;
use crate::material::{MaterialId, Palette};
use crate::mesh::{Look, MeshData};
use crate::render::face_normal;
use crate::triangulate::triangulate;
use crate::unwrap::Laid;

/// The object that is being edited, in numbers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct EditInfo {
    pub object: ObjectId,
    pub kind: ElementKind,
    /// Whether everything also happens on the other side of the object. The middle, the box and
    /// the direction are those of the side that follows the hand.
    pub mirror: bool,
    /// How many are selected, of that kind.
    pub selected: u32,
    pub selected_points: u32,
    pub selected_faces: u32,
    pub points: u32,
    pub edges: u32,
    pub faces: u32,
    /// Edges at which the surface ends or splits: a body with none of them is closed.
    pub open_edges: u32,
    /// Edges that are marked as sharp. Smooth surfaces end there.
    pub sharp_edges: u32,
    /// Edges at which the surface is cut open when it is laid out flat for a picture.
    pub seam_edges: u32,
    /// How the surface has been laid out for a picture. `null` if it has not.
    pub laid: Option<Laid>,
    /// The middle of what is selected, in the world.
    pub middle: Option<[f32; 3]>,
    /// The box around what is selected, in the world.
    pub bounds_min: Option<[f32; 3]>,
    pub bounds_max: Option<[f32; 3]>,
    /// Where `mesh.extrude` pulls to, one metre long. `null` if parts of it go different ways.
    pub direction: Option<[f32; 3]>,
    /// What the selected faces are painted with, or all if none is selected: each material once,
    /// and `null` for plain.
    pub materials: Vec<Option<MaterialId>>,
}

/// Those of the marked faces, or of all if none is marked.
fn materials_of(mesh: &MeshData, palette: &Palette, marks: &[bool]) -> Vec<Option<MaterialId>> {
    let mut is_there = vec![mesh.slot_count() < 2 || palette.is_plain(); 1];
    is_there.resize(mesh.slot_count(), false);
    if !is_there[0] {
        let all = !marks.contains(&true);
        for (face, _) in marks.iter().enumerate().filter(|(_, mark)| all || **mark) {
            is_there[usize::from(mesh.slot(face))] = true;
        }
    }
    let slots = (0u16..).zip(is_there).filter(|(_, is_there)| *is_there);
    let mut materials: Vec<_> = slots.map(|(slot, _)| palette.material(slot)).collect();
    materials.sort_unstable();
    materials.dedup();
    materials
}

/// How one part is called in `edit.select`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum PartName {
    /// A point or a face.
    Number(u32),
    /// An edge, as the two points that it joins.
    Ends([u32; 2]),
}

/// One point, edge or face, for somebody who cannot see it. All places are in the world.
#[derive(Debug, Clone, PartialEq)]
pub struct EditPart {
    pub name: PartName,
    pub selected: bool,
    /// Of the box around it.
    pub middle: [f32; 3],
    /// Of the box around it.
    pub size: [f32; 3],
    /// Where the front of a face looks, one metre long. `None` for all others.
    pub facing: Option<[f32; 3]>,
}

/// Flat arrays for the graphics card, in the object's own space. All numbers count points.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct EditBuffers {
    /// Three numbers for each point.
    pub points: Vec<f32>,
    /// 1 for each selected point, otherwise 0.
    pub marked_points: Vec<f32>,
    /// Two for each edge.
    pub edges: Vec<u32>,
    pub marked_edges: Vec<u32>,
    /// Edges at which the surface ends or splits.
    pub open_edges: Vec<u32>,
    /// Edges that are marked as sharp.
    pub sharp_edges: Vec<u32>,
    /// Edges that are marked as seams.
    pub seam_edges: Vec<u32>,
    /// Three for each triangle of the selected faces.
    pub marked_triangles: Vec<u32>,
}

impl Document {
    /// `None` while no object is being edited.
    pub fn edit_info(&self) -> Result<Option<EditInfo>, CoreError> {
        let Some(edit) = self.edit() else {
            return Ok(None);
        };
        let object = self.object(edit.object)?;
        let topology = Topology::of(self.mesh(object.mesh)?);
        let work = self.work(edit, &topology)?;
        let selected = match work.kind {
            ElementKind::Points => &work.marks.points,
            ElementKind::Edges => &work.marks.edges,
            ElementKind::Faces => &work.marks.faces,
        };
        let count = |marks: &[bool]| marks.iter().filter(|mark| **mark).count() as u32;
        let bounds = self.box_around_marked()?;
        let (min, max) = (bounds.map(|it| it.min), bounds.map(|it| it.max));
        let middle = bounds.map(|bounds| {
            std::array::from_fn(|axis| f32::midpoint(bounds.min[axis], bounds.max[axis]))
        });
        Ok(Some(EditInfo {
            object: edit.object,
            kind: work.kind,
            selected: count(selected),
            selected_points: count(&work.marks.points),
            selected_faces: count(&work.marks.faces),
            points: topology.mesh.point_count() as u32,
            edges: topology.edge_count() as u32,
            faces: topology.mesh.face_count() as u32,
            open_edges: topology.open_edge_count() as u32,
            sharp_edges: topology.mesh.edges_that_look(Look::Sharp).count() as u32,
            seam_edges: topology.mesh.seams().count() as u32,
            laid: topology.mesh.laid(),
            middle,
            bounds_min: min,
            bounds_max: max,
            mirror: edit.mirror,
            direction: pulling_way(&work).map(|way: DVec3| way.as_vec3().into()),
            materials: materials_of(topology.mesh, &object.palette, &work.marks.faces),
        }))
    }

    /// How much of the edited object is selected; `None` while no object is being edited.
    pub(crate) fn selected_parts(&self) -> Result<Option<Counts>, CoreError> {
        let Some(edit) = self.edit() else {
            return Ok(None);
        };
        let topology = Topology::of(self.mesh(self.object(edit.object)?.mesh)?);
        let marks = self.work(edit, &topology)?.marks;
        let count = |marks: &[bool]| marks.iter().filter(|mark| **mark).count() as u64;
        let faces = marks.face_list().into_iter();
        Ok(Some(Counts {
            objects: 1,
            points: count(&marks.points),
            edges: count(&marks.edges),
            faces: count(&marks.faces),
            triangles: faces
                .map(|face| topology.points(face).len() as u64 - 2)
                .sum(),
        }))
    }

    /// The points, edges or faces of the object that is being edited, but not more than `most`:
    /// first those that are selected. Empty while no object is being edited.
    pub fn edit_parts(&self, most: usize) -> Result<Vec<EditPart>, CoreError> {
        let Some(edit) = self.edit() else {
            return Ok(vec![]);
        };
        let object = self.object(edit.object)?;
        let topology = Topology::of(self.mesh(object.mesh)?);
        let marks = self.work(edit, &topology)?.marks;
        let space = Space::of(object.transform);
        let kind = edit.elements.kind();
        let (count, is_marked): (usize, &dyn Fn(u32) -> bool) = match kind {
            ElementKind::Points => (topology.mesh.point_count(), &|it| marks.has_point(it)),
            ElementKind::Edges => (topology.edge_count(), &|it| marks.has_edge(it)),
            ElementKind::Faces => (topology.mesh.face_count(), &|it| marks.has_face(it)),
        };
        let all = 0..count as u32;
        let marked = all.clone().filter(|&it| is_marked(it));
        let others = all.filter(|&it| !is_marked(it));
        let part = |index: u32| {
            let (name, points) = match kind {
                ElementKind::Points => (PartName::Number(index), vec![index]),
                ElementKind::Edges => {
                    let ends = topology.ends(index);
                    (PartName::Ends(ends), ends.to_vec())
                }
                ElementKind::Faces => (PartName::Number(index), topology.points(index).to_vec()),
            };
            let place = |point| space.to_world(topology.mesh.points()[point as usize]);
            let corners: Vec<_> = points.into_iter().map(place).collect();
            let far = DVec3::INFINITY;
            let min = corners.iter().fold(far, |min, corner| min.min(*corner));
            let max = corners.iter().fold(-far, |max, corner| max.max(*corner));
            let facing = (kind == ElementKind::Faces).then(|| area_normal(&corners));
            EditPart {
                name,
                selected: is_marked(index),
                middle: min.midpoint(max).as_vec3().into(),
                size: (max - min).as_vec3().into(),
                facing: facing
                    .and_then(DVec3::try_normalize)
                    .map(|way| way.as_vec3().into()),
            }
        };
        Ok(marked.chain(others).take(most).map(part).collect())
    }

    pub fn edit_buffers(&self) -> Result<EditBuffers, CoreError> {
        Ok(self.edit_buffers_and_faces()?.0)
    }

    /// Also the faces that count as selected.
    pub(crate) fn edit_buffers_and_faces(&self) -> Result<(EditBuffers, Vec<u32>), CoreError> {
        let edit = self.editing()?;
        let mesh = self.mesh(self.object(edit.object)?.mesh)?;
        let topology = Topology::of(mesh);
        let marks = self.work(edit, &topology)?.marks;
        let mut buffers = EditBuffers {
            points: mesh.points().as_flattened().to_vec(),
            marked_points: marks
                .points
                .iter()
                .map(|&it| f32::from(u8::from(it)))
                .collect(),
            edges: topology.edges().as_flattened().to_vec(),
            sharp_edges: mesh.edges_that_look(Look::Sharp).flatten().collect(),
            seam_edges: mesh.seams().flatten().collect(),
            ..EditBuffers::default()
        };
        for edge in 0..topology.edge_count() as u32 {
            if marks.has_edge(edge) {
                buffers.marked_edges.extend(topology.ends(edge));
            }
            if topology.is_open(edge) {
                buffers.open_edges.extend(topology.ends(edge));
            }
        }
        let faces = marks.face_list();
        let marked = faces.iter().map(|&face| topology.points(face));
        buffers.marked_triangles = triangles_of(mesh, marked);
        Ok((buffers, faces))
    }
}

/// Three points for each triangle of the faces.
pub(crate) fn triangles_of<'a>(
    mesh: &MeshData,
    faces: impl Iterator<Item = &'a [u32]>,
) -> Vec<u32> {
    let (mut triangles, mut positions) = (vec![], vec![]);
    for corners in faces {
        positions.clear();
        positions.extend(corners.iter().map(|&point| mesh.points()[point as usize]));
        let normal = face_normal(&positions).map(f64::from);
        triangulate(&positions, normal, |triangle| {
            triangles.extend(triangle.map(|corner| corners[corner as usize]));
        });
    }
    triangles
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::Command;
    use crate::edit::{Elements, SelectHow};
    use crate::session::Session;

    #[test]
    fn the_window_learns_what_is_selected() {
        let mut session = Session::new(Document::with_starting_cube().unwrap());
        assert_eq!(session.document().edit_info(), Ok(None));
        let object = session.document().object_ids().next().unwrap();
        let start = Command::StartEditing {
            object,
            kind: ElementKind::Faces,
        };
        session.execute(start).unwrap();
        let info = |session: &Session| session.document().edit_info().unwrap().unwrap();
        assert_eq!(info(&session).middle, None);
        assert_eq!(info(&session).direction, None);
        let select = |elements| Command::SelectElements {
            elements,
            how: SelectHow::Replace,
        };
        session.execute(select(Elements::Faces(vec![1]))).unwrap();
        let now = info(&session);
        assert_eq!((now.points, now.edges, now.faces), (8, 12, 6));
        assert_eq!(
            (now.selected, now.selected_points, now.open_edges),
            (1, 4, 0)
        );
        assert_eq!(now.middle, Some([0.0, 0.0, 1.0]));
        assert_eq!(now.direction, Some([0.0, 0.0, 1.0]));

        let buffers = session.document().edit_buffers().unwrap();
        assert_eq!(buffers.points.len(), 24);
        assert_eq!(buffers.marked_points[4..], [1.0; 4]);
        assert_eq!((buffers.edges.len(), buffers.marked_edges.len()), (24, 8));
        assert_eq!(buffers.marked_triangles, [4, 5, 6, 4, 6, 7]);

        session.execute(Command::DeleteElements {}).unwrap();
        assert_eq!(info(&session).open_edges, 4);
        let buffers = session.document().edit_buffers().unwrap();
        assert_eq!(buffers.open_edges.len(), 8);
        // An edge that ends in the air is pulled on along its face.
        let rim = Elements::Edges(vec![[4, 5]]);
        session.execute(select(rim)).unwrap();
        assert_eq!(info(&session).direction, Some([0.0, 0.0, 1.0]));
    }
}
