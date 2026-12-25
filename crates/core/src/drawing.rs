//! What a window has to send to the graphics card. While somebody drags a face of a large mesh,
//! that is a few numbers instead of megabytes: only the faces around the points that moved.

use std::sync::Arc;

use crate::document::{Document, MeshId};
use crate::edit::{Edit, EditBuffers, triangles_of};
use crate::error::CoreError;
use crate::mesh::MeshData;
use crate::render::{RenderBuffers, curve_normals, face_normal};
use crate::triangulate::triangulate;

/// Either everything, or what is different from the last time.
#[derive(Debug, Clone, PartialEq)]
pub enum Drawing<Whole, Part> {
    Whole(Whole),
    Part(Part),
}

/// What to overwrite in the [`RenderBuffers`] of a mesh in which only points have moved.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RenderPart {
    /// Four numbers for each run of faces: its first vertex, how many vertices it has, its first
    /// place among the indices, and how many indices it has.
    pub runs: Vec<u32>,
    /// Of all runs, one after the other. So are the others.
    pub positions: Vec<f32>,
    pub normals: Vec<f32>,
    pub indices: Vec<u32>,
}

/// The same for [`EditBuffers`].
#[derive(Debug, Clone, Default)]
pub struct EditUpdate {
    mesh: Option<Arc<MeshData>>,
    /// Two numbers for each run of points that have moved: the first one, and how many.
    pub runs: Vec<u32>,
    /// All of them: a bent face may be split differently now.
    pub marked_triangles: Vec<u32>,
}

impl EditUpdate {
    /// Three numbers for each point, also for those that have not moved.
    pub fn points(&self) -> &[f32] {
        let mesh = self.mesh.as_ref();
        mesh.map_or(&[], |mesh| mesh.points().as_flattened())
    }
}

/// How many meshes are remembered: the one that is edited, and what is made of it.
const REMEMBERED: usize = 4;
/// Each run is a call of its own to the graphics card. Two that are close to each other become
/// one, and with more of them than this, those that are farther apart.
const MOST_RUNS: usize = 64;
const CLOSE: usize = 16;

/// What a window has got from here. The window says each time whether it still has it.
#[derive(Debug, Default)]
pub struct Drawn {
    /// The one drawn last comes last.
    meshes: Vec<(MeshId, Arc<MeshData>)>,
    edited: Option<Edited>,
}

#[derive(Debug)]
struct Edited {
    edit: Edit,
    mesh: Arc<MeshData>,
    marked_faces: Vec<u32>,
}

impl Drawn {
    /// `is_known`: the window still has what it got for this mesh the last time.
    pub fn mesh(
        &mut self,
        document: &Document,
        id: MeshId,
        is_known: bool,
    ) -> Result<Drawing<RenderBuffers, RenderPart>, CoreError> {
        let mesh = document.evaluated_mesh(id)?.mesh;
        if document.edit().is_none() {
            self.edited = None;
        }
        let place = self.meshes.iter().position(|(known, _)| *known == id);
        let before = place.map(|place| self.meshes.remove(place).1);
        self.meshes
            .retain(|(id, _)| document.evaluated_mesh(*id).is_ok());
        let before = before.filter(|_| is_known);
        let drawing = match before.and_then(|before| RenderPart::between(&before, mesh)) {
            Some(part) => Drawing::Part(part),
            None => Drawing::Whole(RenderBuffers::from_mesh(mesh)?),
        };
        // Only now: after an error the window has nothing.
        if self.meshes.len() == REMEMBERED {
            self.meshes.remove(0);
        }
        self.meshes.push((id, Arc::clone(mesh)));
        Ok(drawing)
    }

    /// The same for what is drawn on the object that is being edited.
    pub fn edit(
        &mut self,
        document: &Document,
        is_known: bool,
    ) -> Result<Drawing<EditBuffers, EditUpdate>, CoreError> {
        let before = self.edited.take().filter(|_| is_known);
        let edit = document.editing()?;
        let mesh = document.mesh(document.object(edit.object)?.mesh)?;
        let same = before.filter(|before| {
            before.edit == *edit && before.mesh.has_same_parts(mesh) && before.mesh.looks_like(mesh)
        });
        let (drawing, marked_faces) = match same {
            Some(before) => {
                let is_moved = moved(&before.mesh, mesh);
                let marked = before.marked_faces.iter();
                let marked = marked.filter_map(|&face| mesh.face(face as usize));
                let update = EditUpdate {
                    runs: runs(&is_moved)
                        .flat_map(|(at, end)| [at, end - at])
                        .collect(),
                    marked_triangles: triangles_of(mesh, marked),
                    mesh: Some(Arc::clone(mesh)),
                };
                (Drawing::Part(update), before.marked_faces)
            }
            None => {
                let (buffers, marked_faces) = document.edit_buffers_and_faces()?;
                (Drawing::Whole(buffers), marked_faces)
            }
        };
        self.edited = Some(Edited {
            edit: edit.clone(),
            mesh: Arc::clone(mesh),
            marked_faces,
        });
        Ok(drawing)
    }
}

fn moved(before: &MeshData, now: &MeshData) -> Vec<bool> {
    let pairs = before.points().iter().zip(now.points());
    pairs.map(|(before, now)| before != now).collect()
}

/// First and end of the runs that together have everything that is marked, and little else.
fn runs(marks: &[bool]) -> impl Iterator<Item = (u32, u32)> {
    let mut runs: Vec<(usize, usize)> = vec![];
    for (place, _) in marks.iter().enumerate().filter(|(_, mark)| **mark) {
        match runs.last_mut() {
            Some((_, end)) if place - *end < CLOSE => *end = place + 1,
            _ => runs.push((place, place + 1)),
        }
    }
    let mut close = CLOSE;
    while runs.len() > MOST_RUNS {
        close *= 4;
        runs.dedup_by(|next, run| {
            let is_close = next.0 - run.1 < close;
            if is_close {
                run.1 = next.1;
            }
            is_close
        });
    }
    runs.into_iter()
        .map(|(start, end)| (start as u32, end as u32))
}

impl RenderPart {
    /// `None` if more is different than where points are, or so much that everything is as good.
    fn between(before: &MeshData, now: &MeshData) -> Option<Self> {
        if !before.has_same_parts(now) || !before.looks_like(now) {
            return None;
        }
        let is_moved = moved(before, now);
        let has_one =
            |marks: &[bool], face: &[u32]| face.iter().any(|&point| marks[point as usize]);
        let mut faces: Vec<_> = now.faces().map(|face| has_one(&is_moved, face)).collect();
        // Corners of a curved surface look as all the faces around them say.
        if now.has_smooth_faces() {
            let mut is_near = vec![false; now.point_count()];
            for (number, face) in now.faces().enumerate() {
                if faces[number] && now.is_smooth(number) {
                    face.iter()
                        .for_each(|&point| is_near[point as usize] = true);
                }
            }
            for (number, face) in now.faces().enumerate() {
                faces[number] |= now.is_smooth(number) && has_one(&is_near, face);
            }
        }
        let runs: Vec<_> = runs(&faces).collect();
        let count: u32 = runs.iter().map(|(start, end)| end - start).sum();
        if count as usize > now.face_count() / 2 {
            return None;
        }
        Some(Self::of(now, &runs))
    }

    fn of(mesh: &MeshData, runs: &[(u32, u32)]) -> Self {
        let mut part = Self::default();
        let mut positions = Vec::new();
        let starts = mesh.face_starts();
        for &(first, end) in runs {
            let vertices = starts[first as usize]..starts[end as usize];
            // A face with n corners is drawn as n - 2 triangles.
            let index = |face: u32| 3 * (starts[face as usize] - 2 * face);
            part.runs.extend([
                vertices.start,
                vertices.end - vertices.start,
                index(first),
                index(end) - index(first),
            ]);
            for face in first..end {
                let first_vertex = starts[face as usize];
                positions.clear();
                let corners =
                    &mesh.corners()[first_vertex as usize..starts[face as usize + 1] as usize];
                positions.extend(corners.iter().map(|&point| mesh.points()[point as usize]));
                part.positions.extend(positions.as_flattened());
                let normal = face_normal(&positions);
                part.normals.extend(corners.iter().flat_map(|_| normal));
                triangulate(&positions, normal.map(f64::from), |triangle| {
                    part.indices
                        .extend(triangle.map(|corner| first_vertex + corner));
                });
            }
        }
        if mesh.has_smooth_faces() {
            let corners = |&(first, end): &(u32, u32)| starts[first as usize]..starts[end as usize];
            let corners: Vec<_> = runs.iter().map(corners).collect();
            curve_normals(mesh, &corners, part.normals.as_chunks_mut::<3>().0);
        }
        part
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::command::Command;
    use crate::document::{ObjectId, ObjectInfo};
    use crate::edit::{ElementKind, Elements, SelectHow};
    use crate::listing::Listed;
    use crate::session::Session;
    use crate::shapes::Shape;

    /// What a window has on the graphics card, brought up to date like there.
    #[derive(Default)]
    pub(crate) struct Window {
        drawn: Drawn,
        meshes: BTreeMap<MeshId, RenderBuffers>,
        edit: Option<EditBuffers>,
        /// How many numbers the last look has cost.
        sent: usize,
        listed: Listed,
        infos: BTreeMap<ObjectId, ObjectInfo>,
    }

    impl Window {
        /// Compares it with what would be drawn if there had been nothing before.
        pub fn look(&mut self, document: &Document) {
            self.sent = 0;
            let update = self.listed.update(document).unwrap();
            self.infos.retain(|id, _| !update.gone.contains(id));
            let changed = update.changed.into_iter();
            self.infos.extend(changed.map(|info| (info.id, info)));
            let infos = document.object_infos().unwrap();
            assert!(self.infos.values().eq(&infos));
            let ids = document.object_ids();
            let mut ids: Vec<_> = ids
                .map(|id| document.evaluated(id).unwrap().id)
                .chain(document.meshes().map(|(id, _)| id))
                .collect();
            ids.sort_unstable();
            ids.dedup();
            self.meshes.retain(|id, _| ids.contains(id));
            for id in ids {
                self.look_at(document, id);
                assert_eq!(self.meshes[&id], document.render_buffers(id).unwrap());
            }
            if document.edit().is_none() {
                self.edit = None;
                return;
            }
            match self.drawn.edit(document, self.edit.is_some()).unwrap() {
                Drawing::Whole(whole) => {
                    self.sent += whole.points.len();
                    self.edit = Some(whole);
                }
                Drawing::Part(part) => {
                    let known = self.edit.as_mut().unwrap();
                    for run in part.runs.as_chunks::<2>().0 {
                        let [at, count] = run.map(|it| 3 * it as usize);
                        self.sent += count;
                        let new = &part.points()[at..at + count];
                        known.points[at..at + count].copy_from_slice(new);
                    }
                    let triangles = &mut known.marked_triangles;
                    assert_eq!(triangles.len(), part.marked_triangles.len());
                    triangles.clone_from(&part.marked_triangles);
                }
            }
            assert_eq!(self.edit, Some(document.edit_buffers().unwrap()));
        }

        fn look_at(&mut self, document: &Document, id: MeshId) {
            let is_known = self.meshes.contains_key(&id);
            let part = match self.drawn.mesh(document, id, is_known).unwrap() {
                Drawing::Whole(whole) => {
                    self.sent += 2 * whole.positions.len() + whole.indices.len();
                    self.meshes.insert(id, whole);
                    return;
                }
                Drawing::Part(part) => part,
            };
            self.sent += 2 * part.positions.len() + part.indices.len();
            let known = self.meshes.get_mut(&id).unwrap();
            let (mut vertices, mut indices) = (0, 0);
            for run in part.runs.as_chunks::<4>().0 {
                let [vertex, vertex_count, index, index_count] = run.map(|it| it as usize);
                let new = 3 * vertices..3 * (vertices + vertex_count);
                let old = 3 * vertex..3 * (vertex + vertex_count);
                known.positions[old.clone()].copy_from_slice(&part.positions[new.clone()]);
                known.normals[old].copy_from_slice(&part.normals[new]);
                known.indices[index..index + index_count]
                    .copy_from_slice(&part.indices[indices..indices + index_count]);
                vertices += vertex_count;
                indices += index_count;
            }
            assert_eq!(3 * vertices, part.positions.len());
            assert_eq!(indices, part.indices.len());
        }
    }

    fn ball(is_smooth: bool) -> (Session, ObjectId) {
        let mut session = Session::new(Document::default());
        let shape = Shape::Sphere {
            radius: 1.0,
            segments: 64,
            rings: 32,
        };
        let position = [0.0; 3];
        run(&mut session, Command::AddObject { shape, position });
        let object = session.document().object_ids().next().unwrap();
        if is_smooth {
            let (objects, smooth) = (vec![object], true);
            run(&mut session, Command::SetObjectsSmooth { objects, smooth });
        }
        let kind = ElementKind::Faces;
        run(&mut session, Command::StartEditing { object, kind });
        (session, object)
    }

    fn run(session: &mut Session, command: Command) {
        session.execute(command).unwrap();
    }

    fn select(session: &mut Session, faces: Vec<u32>) {
        let (elements, how) = (Elements::Faces(faces), SelectHow::Replace);
        run(session, Command::SelectElements { elements, how });
    }

    #[test]
    fn dragging_a_face_costs_little_and_looks_the_same() {
        for is_smooth in [false, true] {
            let (mut session, _) = ball(is_smooth);
            select(&mut session, vec![700]);
            let mut window = Window::default();
            window.look(session.document());
            let everything = window.sent;
            for step in 1..5 {
                let offset = [0.02 * step as f32, 0.0, 0.3 * step as f32];
                let shift = Command::MoveElements { offset, soft: None };
                session.preview(shift).unwrap();
                window.look(session.document());
                assert!(
                    window.sent * 10 < everything,
                    "{} {everything}",
                    window.sent
                );
            }
            session.cancel();
            window.look(session.document());
            assert!(window.sent * 10 < everything);
            // Nothing has happened since.
            window.look(session.document());
            assert_eq!(window.sent, 0);
        }
    }

    #[test]
    fn many_faces_here_and_there_are_no_thousand_runs() {
        for step in [40, 90, 200] {
            let (mut session, _) = ball(true);
            select(&mut session, (0..2048).step_by(step).collect());
            let mut window = Window::default();
            window.look(session.document());
            let offset = [0.0, 0.1, 0.05];
            run(&mut session, Command::MoveElements { offset, soft: None });
            window.look(session.document());
        }
        let marks: Vec<_> = (0..100_000).map(|place| place % 20 == 0).collect();
        let found: Vec<_> = runs(&marks).collect();
        assert!(found.len() <= MOST_RUNS);
        let inside = |place: u32| found.iter().any(|run| (run.0..run.1).contains(&place));
        assert!((0..100_000).step_by(20).all(inside));
        assert!(!inside(99_999));
    }

    #[test]
    fn other_faces_looks_and_selections_are_sent_as_a_whole() {
        let (mut session, object) = ball(false);
        select(&mut session, vec![700]);
        let mut window = Window::default();
        window.look(session.document());
        let (objects, smooth) = (vec![object], true);
        let steps = [
            Command::InsetFaces {
                thickness: 0.01,
                depth: 0.0,
                each: false,
            },
            Command::SetObjectsSmooth { objects, smooth },
            Command::DeleteElements {},
        ];
        for command in steps {
            let name = command.name();
            assert!(session.execute(command).is_ok(), "{name}");
            window.look(session.document());
        }
        select(&mut session, vec![3, 4]);
        window.look(session.document());
        while session.undo().unwrap().is_some() {
            window.look(session.document());
        }
    }

    /// The window has lost it, or never had it.
    #[test]
    fn what_is_not_known_is_sent_as_a_whole() {
        let (session, object) = ball(false);
        let document = session.document();
        let mesh = document.object(object).unwrap().mesh;
        let mut drawn = Drawn::default();
        for is_known in [true, false] {
            let first = drawn.mesh(document, mesh, is_known).unwrap();
            assert!(matches!(first, Drawing::Whole(_)));
            let first = drawn.edit(document, is_known).unwrap();
            assert!(matches!(first, Drawing::Whole(_)));
        }
        let again = drawn.mesh(document, mesh, true).unwrap();
        assert_eq!(again, Drawing::Part(RenderPart::default()));
        assert!(drawn.mesh(document, MeshId(999), true).is_err());
    }
}
