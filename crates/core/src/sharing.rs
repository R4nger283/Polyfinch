//! Equal geometry is kept once, however it came to be equal: five hundred spheres that were added
//! one after the other need the memory of one, and a window can draw them all together. Each mesh
//! keeps its own number, so changing one of them leaves the others alone.

use std::collections::HashMap;
use std::sync::Arc;

use crate::document::{Document, MeshId};
use crate::mesh::MeshData;
use crate::table::Table;

pub(crate) type Meshes = Table<MeshId, Arc<MeshData>>;

/// Different for most meshes that are different, and quick to find.
#[derive(PartialEq, Eq, Hash)]
struct Print([usize; 3], [[u32; 3]; 5]);

impl Print {
    fn of(mesh: &MeshData) -> Self {
        let points = mesh.points();
        let bounds = mesh.bounds().unwrap_or_default();
        let some = |part: usize| points.get(points.len() * part / 7).copied();
        let places = [some(1), some(3), some(5)].map(Option::unwrap_or_default);
        let [a, b, c] = places;
        Self(
            [points.len(), mesh.corner_count(), mesh.face_count()],
            // Zero has two signs, and both are the same place.
            [bounds.min, bounds.max, a, b, c].map(|it| it.map(|it| (it + 0.0).to_bits())),
        )
    }
}

/// Lets everything in `meshes` that is not in `before` share its memory with what is equal.
pub(crate) fn share_equal(meshes: &mut Meshes, before: &Meshes) {
    let mut new = meshes.changed_keys(before, |_, _| false);
    new.retain(|id| meshes.contains_key(id));
    if new.is_empty() {
        return;
    }
    let mut known: HashMap<Print, Vec<Arc<MeshData>>> = HashMap::new();
    let old = meshes
        .iter()
        .filter(|(id, _)| new.binary_search(id).is_err());
    // The old ones first: what is on the graphics card already can stay there.
    let old: Vec<_> = old.map(|(&id, _)| id).collect();
    for id in old.into_iter().chain(new) {
        let Some(mesh) = meshes.get(&id) else {
            continue;
        };
        let alike = known.entry(Print::of(mesh)).or_default();
        let is_same = |other: &&Arc<MeshData>| Arc::ptr_eq(other, mesh) || ***other == **mesh;
        match alike.iter().find(is_same) {
            Some(same) if Arc::ptr_eq(same, mesh) => {}
            Some(same) => drop(meshes.insert(id, Arc::clone(same))),
            None => alike.push(Arc::clone(mesh)),
        }
    }
}

impl Document {
    /// For every mesh in memory the first number under which an object shows it.
    pub(crate) fn shapes(&self) -> HashMap<*const MeshData, MeshId> {
        let mut shapes = HashMap::new();
        for id in self.object_ids() {
            if let Ok(shown) = self.evaluated(id) {
                shapes.entry(Arc::as_ptr(shown.mesh)).or_insert(shown.id);
            }
        }
        shapes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::Command;
    use crate::document::ObjectId;
    use crate::edit::{ElementKind, Elements, SelectHow};
    use crate::modifiers::{Modifier, WallSide};
    use crate::session::Session;
    use crate::shapes::Shape;

    fn run(session: &mut Session, command: Command) {
        session.execute(command).unwrap();
    }

    fn spheres(count: u8) -> (Session, Vec<ObjectId>) {
        let mut session = Session::new(Document::default());
        for place in 0..count {
            let shape = Shape::Sphere {
                radius: 0.4,
                segments: 12,
                rings: 6,
            };
            let position = [f32::from(place), 0.0, 0.0];
            run(&mut session, Command::AddObject { shape, position });
        }
        let ids = session.document().object_ids().collect();
        (session, ids)
    }

    /// How many different meshes there are in memory, and as how many the window sees them.
    fn counts(document: &Document) -> (usize, usize) {
        let mut in_memory: Vec<_> = document.meshes().map(|(_, it)| Arc::as_ptr(it)).collect();
        in_memory.sort_unstable();
        in_memory.dedup();
        let infos = document.object_infos().unwrap();
        for info in &infos {
            let [a, b] = [info.mesh_id, info.shape_id].map(|id| document.evaluated_mesh(id));
            assert_eq!(a.unwrap().mesh, b.unwrap().mesh);
        }
        let mut shapes: Vec<_> = infos.iter().map(|info| info.shape_id).collect();
        shapes.sort_unstable();
        shapes.dedup();
        (in_memory.len(), shapes.len())
    }

    #[test]
    fn equal_objects_are_in_memory_once_and_stay_independent() {
        let (mut session, ids) = spheres(5);
        assert_eq!(counts(session.document()), (1, 1));
        assert_eq!(session.document().meshes().count(), 5);
        let points = |session: &Session, id| session.document().mesh_of(id).unwrap().points()[7];
        let before = points(&session, ids[1]);

        let (object, kind) = (ids[0], ElementKind::Points);
        run(&mut session, Command::StartEditing { object, kind });
        let (elements, how) = (Elements::Points(vec![7]), SelectHow::Replace);
        run(&mut session, Command::SelectElements { elements, how });
        let offset = [0.0, 0.0, 0.5];
        run(&mut session, Command::MoveElements { offset, soft: None });
        assert_eq!(counts(session.document()), (2, 2));
        assert_ne!(points(&session, ids[0]), before);
        assert_eq!(points(&session, ids[1]), before);
        session.undo().unwrap();
        assert_eq!(counts(session.document()), (1, 1));
    }

    #[test]
    fn what_changes_in_the_same_way_stays_equal() {
        let (mut session, objects) = spheres(5);
        let smooth = Command::SetObjectsSmooth {
            objects: objects.clone(),
            smooth: true,
        };
        run(&mut session, smooth);
        assert_eq!(counts(session.document()), (1, 1));
        let modifier = Modifier::Thicken {
            thickness: 0.1,
            side: WallSide::Inside,
        };
        for object in objects {
            let objects = vec![object];
            run(&mut session, Command::AddModifier { objects, modifier });
        }
        assert_eq!(counts(session.document()), (1, 1));
        let file = session.document().to_file(None).unwrap();
        let again = Document::from_file(&file).unwrap();
        assert_eq!(&again, session.document());
        assert_eq!(counts(&again), (1, 1));
    }
}
