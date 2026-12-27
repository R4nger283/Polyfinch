//! How much there is, for the statistics in the window.

use std::collections::BTreeMap;
use std::sync::{Arc, Weak};

use serde::{Deserialize, Serialize};

use crate::document::{Document, MeshId, Object, ObjectId};
use crate::edit::Corners;
use crate::error::CoreError;
use crate::mesh::MeshData;

/// Linked copies count as often as they are seen; reference pictures count as objects only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct Counts {
    pub objects: u32,
    // Many copies of a large mesh are more than 32 bits can count.
    #[cfg_attr(test, ts(type = "number"))]
    pub points: u64,
    #[cfg_attr(test, ts(type = "number"))]
    pub edges: u64,
    #[cfg_attr(test, ts(type = "number"))]
    pub faces: u64,
    #[cfg_attr(test, ts(type = "number"))]
    pub triangles: u64,
}

impl Counts {
    fn add(&mut self, other: Self) {
        self.objects += other.objects;
        self.points += other.points;
        self.edges += other.edges;
        self.faces += other.faces;
        self.triangles += other.triangles;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct SceneCounts {
    /// Everything, including what is hidden.
    pub scene: Counts,
    /// The selected objects; while one is being edited, its selected parts.
    pub selected: Counts,
}

/// Counts scenes one after the other. Finding the edges of a mesh takes a while, so it remembers
/// them for as long as the mesh stays the same.
#[derive(Debug, Default)]
pub struct Counter {
    /// The pointer names the mesh: as long as it is here, no other one can get its address.
    edges: BTreeMap<MeshId, (Weak<MeshData>, u64)>,
}

impl Counter {
    pub fn count(&mut self, document: &Document) -> Result<SceneCounts, CoreError> {
        let known = std::mem::take(&mut self.edges);
        let mut counts = SceneCounts::default();
        for (id, object) in document.objects() {
            let own = self.of((id, object), document, &known)?;
            counts.scene.add(own);
            if document.edit().is_none() && document.selection().contains(&id) {
                counts.selected.add(own);
            }
        }
        if let Some(parts) = document.selected_parts()? {
            counts.selected = parts;
        }
        Ok(counts)
    }

    fn of(
        &mut self,
        (id, object): (ObjectId, &Object),
        document: &Document,
        known: &BTreeMap<MeshId, (Weak<MeshData>, u64)>,
    ) -> Result<Counts, CoreError> {
        if object.image.is_some() {
            return Ok(Counts {
                objects: 1,
                ..Counts::default()
            });
        }
        let shown = document.evaluated(id)?;
        let is_same = |(mesh, _): &&(Weak<MeshData>, u64)| {
            std::ptr::eq(mesh.as_ptr(), Arc::as_ptr(shown.mesh))
        };
        let counted = self.edges.get(&shown.id).or_else(|| known.get(&shown.id));
        let edges = match counted.filter(is_same) {
            Some(&(_, edges)) => edges,
            None => Corners::of(shown.mesh).edge_count(shown.mesh) as u64,
        };
        let mesh = Arc::downgrade(shown.mesh);
        self.edges.insert(shown.id, (mesh, edges));
        Ok(Counts {
            objects: 1,
            points: shown.mesh.point_count() as u64,
            edges,
            faces: shown.mesh.face_count() as u64,
            triangles: shown.mesh.triangle_count() as u64,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::Command;
    use crate::document::ObjectId;
    use crate::edit::{ElementKind, Elements, SelectHow};
    use crate::session::Session;
    use crate::shapes::{Shape, cube};
    use crate::transform::Transform;

    fn numbers(counts: Counts) -> [u64; 5] {
        let Counts {
            objects,
            points,
            edges,
            faces,
            triangles,
        } = counts;
        [u64::from(objects), points, edges, faces, triangles]
    }

    /// Also compares with a counter that remembers nothing.
    fn count(counter: &mut Counter, session: &Session) -> [[u64; 5]; 2] {
        let counts = counter.count(session.document()).unwrap();
        assert_eq!(Counter::default().count(session.document()), Ok(counts));
        [numbers(counts.scene), numbers(counts.selected)]
    }

    const CUBE: [u64; 5] = [1, 8, 12, 6, 12];
    const NOTHING: [u64; 5] = [0; 5];

    #[test]
    fn an_empty_scene_has_nothing() {
        let counts = Counter::default().count(&Document::default());
        assert_eq!(counts, Ok(SceneCounts::default()));
    }

    #[test]
    fn copies_count_again_and_hidden_objects_too() {
        let mut session = Session::new(Document::with_starting_cube().unwrap());
        let mut counter = Counter::default();
        assert_eq!(count(&mut counter, &session), [CUBE, NOTHING]);
        let first = session.document().object_ids().next().unwrap();
        for linked in [true, false] {
            let copy = Command::DuplicateObjects {
                objects: vec![first],
                offset: [2.0, 0.0, 0.0],
                linked,
            };
            session.execute(copy).unwrap();
        }
        let three = CUBE.map(|count| 3 * count);
        assert_eq!(count(&mut counter, &session), [three, CUBE]);
        let hide = Command::SetVisible {
            objects: session.document().object_ids().collect(),
            visible: false,
        };
        session.execute(hide).unwrap();
        assert_eq!(count(&mut counter, &session), [three, NOTHING]);
    }

    #[test]
    fn changed_geometry_is_counted_again_also_after_undo() {
        let mut session = Session::new(Document::with_starting_cube().unwrap());
        let mut counter = Counter::default();
        let object = session.document().object_ids().next().unwrap();
        edit(&mut session, object, Elements::Faces(vec![1]));
        let one_face = [1, 4, 4, 1, 2];
        assert_eq!(count(&mut counter, &session), [CUBE, one_face]);
        session.execute(Command::DeleteElements {}).unwrap();
        let open = [1, 8, 12, 5, 10];
        assert_eq!(count(&mut counter, &session)[0], open);
        session.undo().unwrap();
        assert_eq!(count(&mut counter, &session), [CUBE, one_face]);
        session.redo().unwrap();
        assert_eq!(count(&mut counter, &session)[0], open);
    }

    #[test]
    fn selected_parts_bring_along_what_lies_between_them() {
        let mut session = Session::new(Document::with_starting_cube().unwrap());
        let mut counter = Counter::default();
        let object = session.document().object_ids().next().unwrap();
        for (elements, selected) in [
            (Elements::Points(vec![0]), [1, 1, 0, 0, 0]),
            (Elements::Points(vec![4, 5, 6, 7]), [1, 4, 4, 1, 2]),
            (Elements::Edges(vec![[4, 5]]), [1, 2, 1, 0, 0]),
            (Elements::Points(vec![]), [1, 0, 0, 0, 0]),
        ] {
            edit(&mut session, object, elements);
            assert_eq!(count(&mut counter, &session), [CUBE, selected]);
        }
    }

    #[test]
    fn faces_with_many_corners_are_several_triangles() {
        let shape = Shape::Cylinder {
            radius: 1.0,
            height: 1.0,
            segments: 16,
        };
        let mut document = Document::default();
        let mesh = shape.mesh().unwrap();
        document.add_mesh_object("shape.cylinder", mesh, Transform::default());
        let session = Session::new(document);
        let all = [1, 32, 48, 18, 16 * 2 + 2 * 14];
        assert_eq!(count(&mut Counter::default(), &session)[0], all);
    }

    #[test]
    fn only_what_is_still_there_is_remembered() {
        let mut document = Document::with_starting_cube().unwrap();
        let mut counter = Counter::default();
        counter.count(&document).unwrap();
        assert_eq!(counter.edges.len(), 1);
        document.replace_with_test_grid(2).unwrap();
        let grid = counter.count(&document).unwrap().scene;
        assert_eq!((numbers(grid), counter.edges.len()), ([1, 9, 12, 4, 8], 1));
    }

    #[test]
    fn a_mesh_changed_in_place_is_not_mistaken_for_the_old_one() {
        let mut mesh = Arc::new(cube(1.0).unwrap());
        let mut document = Document::default();
        let id = document.add_mesh(Arc::clone(&mesh));
        let mut counter = Counter::default();
        document.add_object(Object {
            name: crate::document::ObjectName::new("shape.cube", None),
            transform: Transform::default(),
            visible: true,
            mesh: id,
            palette: crate::material::Palette::default(),
            image: None,
            hole: false,
            group: None,
            follows: None,
            modifiers: vec![],
        });
        assert_eq!(counter.count(&document).unwrap().scene.edges, 12);
        *Arc::make_mut(&mut mesh) = crate::shapes::plane_grid(1.0, 1).unwrap();
        document.replace_mesh(id, mesh);
        assert_eq!(counter.count(&document).unwrap().scene.edges, 4);
    }

    fn edit(session: &mut Session, object: ObjectId, elements: Elements) {
        let kind = elements.kind();
        if session.document().edit().map(|edit| edit.elements.kind()) != Some(kind) {
            session
                .execute(Command::StartEditing { object, kind })
                .unwrap();
        }
        let how = SelectHow::Replace;
        let select = Command::SelectElements { elements, how };
        session.execute(select).unwrap();
        assert!(matches!(
            kind,
            ElementKind::Points | ElementKind::Edges | ElementKind::Faces
        ));
    }
}
