//! What a window has to send to the graphics card. While somebody drags a face of a large mesh,
//! that is a few numbers instead of megabytes: only the faces around the points that moved.

mod shared;

use std::ops::Range;
use std::sync::Arc;

use serde::Serialize;

use crate::document::{Document, MeshId};
use crate::edit::{Edit, EditBuffers, triangles_of};
use crate::error::CoreError;
use crate::mesh::MeshData;
use crate::render::{Curves, append_faces};
use shared::Shared;

/// Either everything, or what is different from the last time.
#[derive(Debug, Clone, PartialEq)]
pub enum Drawing<Whole, Part> {
    Whole(Whole),
    Part(Part),
}

/// How much the buffers for a mesh have to hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Room {
    pub vertices: u32,
    pub indices: u32,
    /// Two for each line around a face; none if nobody wants lines.
    pub line_ends: u32,
    /// As many as vertices, or none if all faces have the first slot.
    pub slots: u32,
    /// Two for each vertex, or none if the window wants none or there are none.
    pub uvs: u32,
    /// Four bytes for each vertex, or none if nothing is painted. Paint may come later: a part
    /// that brings the first of it is no reason for new buffers, and where nobody has written yet
    /// there is none.
    pub coats: u32,
}

/// What a window needs of a mesh besides its surface. It costs memory, so nobody gets it unasked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Wanted {
    /// Those around the faces.
    pub lines: bool,
    /// Where each corner is in a picture ([`MeshData::uvs`]).
    pub uvs: bool,
}

/// About how many bytes these buffers take, for somebody who has not looked at the points yet. Sharp
/// edges on a curved surface and lines come on top.
pub(crate) fn bytes_of_buffers(mesh: &MeshData) -> u64 {
    let vertices = if mesh.has_smooth_faces() {
        mesh.point_count()
    } else {
        mesh.corner_count()
    };
    let numbers = if mesh.uvs().is_empty() { 6 } else { 8 };
    let numbers = numbers + u64::from(!mesh.coats().is_empty());
    // So many numbers for a vertex and three for a triangle.
    4 * (numbers * vertices as u64 + 3 * mesh.triangle_count() as u64)
}

/// What to write into the buffers of a mesh. Which vertices it has is only known in here: neighbours
/// share theirs where that looks right.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RenderPart {
    /// Six numbers for each run: its first vertex and how many vertices it has, then the same of
    /// its indices and of its line ends.
    pub runs: Vec<u32>,
    /// Three numbers for each vertex of all runs, one after the other. So are the others.
    pub positions: Vec<f32>,
    pub normals: Vec<f32>,
    /// Three vertices for each triangle.
    pub indices: Vec<u32>,
    /// Two vertices for each line around a face.
    pub lines: Vec<u32>,
    /// One for each vertex: that of its face (`crate::mesh::FaceLook`). None if all faces have the
    /// first one.
    pub slots: Vec<f32>,
    /// Two for each vertex, like in [`MeshData::uvs`]. None if the window wanted none.
    pub uvs: Vec<f32>,
    /// Four for each vertex, like in [`MeshData::coats`]. None if there is no paint, and the
    /// window has not got any either.
    pub coats: Vec<u8>,
}

/// What comes next for a mesh that needs new buffers.
#[derive(Debug, Clone, PartialEq)]
pub enum More {
    /// Nothing yet, but there is more to do.
    Later,
    /// Once, before the first part.
    Room(Room),
    Part(RenderPart),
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
/// A new mesh comes in parts of so many corners: a few milliseconds of work each, so that the
/// window can go on in between, and never needs the memory for all of it.
const AT_ONCE: u32 = if cfg!(test) { 50 } else { 16 * 1024 };

/// What a window has got from here. The window says each time whether it still has it.
#[derive(Debug, Default)]
pub struct Drawn {
    /// The one drawn last comes last.
    meshes: Vec<DrawnMesh>,
    making: Option<Making>,
    edited: Option<Edited>,
}

#[derive(Debug)]
struct DrawnMesh {
    id: MeshId,
    mesh: Arc<MeshData>,
    vertices: Vertices,
    with_uvs: bool,
    /// The window has paint for it, or had some.
    with_coats: bool,
}

/// Which vertices a mesh has.
#[derive(Debug, Clone)]
enum Vertices {
    /// One for each corner, for flat faces: at their edges the surface looks different.
    Own,
    Shared(Shared),
}

/// A mesh that the window has got up to somewhere.
#[derive(Debug)]
struct Making {
    id: MeshId,
    /// It goes on like this, whatever becomes of the document meanwhile.
    mesh: Arc<MeshData>,
    curves: Option<Curves>,
    vertices: Vertices,
    with_lines: bool,
    /// They are wanted and there.
    with_uvs: bool,
    stage: Stage,
}

/// What comes next, from which number on.
#[derive(Debug, Clone, Copy)]
enum Stage {
    /// The points have to be looked at before anybody knows how many vertices there will be.
    LookAtPoints(u32),
    Room,
    Points(u32),
    SplitPoints(u32),
    Faces(u32),
}

#[derive(Debug)]
struct Edited {
    edit: Edit,
    mesh: Arc<MeshData>,
    marked_faces: Vec<u32>,
}

impl Drawn {
    /// `is_known`: the window still has what it got for this mesh the last time. If it needs new
    /// buffers, what belongs in there comes from [`more`]: also what else is `wanted`. That stays
    /// the same as long as only points move.
    ///
    /// [`more`]: Drawn::more
    pub fn mesh(
        &mut self,
        document: &Document,
        id: MeshId,
        is_known: bool,
        wanted: Wanted,
    ) -> Result<Drawing<(), RenderPart>, CoreError> {
        let mesh = document.evaluated_mesh(id)?.mesh;
        if document.edit().is_none() {
            self.edited = None;
        }
        let place = self.meshes.iter().position(|known| known.id == id);
        let before = place.map(|place| self.meshes.remove(place));
        self.meshes
            .retain(|known| document.evaluated_mesh(known.id).is_ok());
        if let Some(mut known) = before.filter(|_| is_known)
            && let Some(part) = known.update(mesh)
        {
            self.remember(known);
            return Ok(Drawing::Part(part));
        }
        self.making = Some(Making::new(id, mesh, wanted));
        Ok(Drawing::Whole(()))
    }

    /// What comes next of a mesh that needs new buffers; `None` when the window has it all.
    pub fn more(&mut self) -> Option<More> {
        if let Some(more) = self.making.as_mut()?.more() {
            return Some(more);
        }
        // Only now: before that the window has nothing of use.
        let making = self.making.take()?;
        let mesh = making.mesh;
        self.remember(DrawnMesh {
            id: making.id,
            vertices: making.vertices,
            with_uvs: making.with_uvs,
            with_coats: !mesh.coats().is_empty(),
            mesh,
        });
        None
    }

    /// Nobody needs the rest of the mesh any more.
    pub fn give_up(&mut self) {
        self.making = None;
    }

    fn remember(&mut self, drawn: DrawnMesh) {
        if self.meshes.len() == REMEMBERED {
            self.meshes.remove(0);
        }
        self.meshes.push(drawn);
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

/// Which points have other paint than before; none if all have the same.
fn painted(before: &MeshData, now: &MeshData) -> Vec<bool> {
    if before.coats() == now.coats() {
        return vec![];
    }
    let points = 0..now.point_count();
    points
        .map(|point| before.coat(point) != now.coat(point))
        .collect()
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

/// Where a face begins.
struct FacePlaces {
    corner: u32,
    index: u32,
    line_end: u32,
}

impl DrawnMesh {
    /// `None` if it needs new buffers.
    fn update(&mut self, now: &Arc<MeshData>) -> Option<RenderPart> {
        let is_elsewhere = self.with_uvs && self.mesh.uvs() != now.uvs();
        if is_elsewhere || !self.mesh.has_same_parts(now) || !self.mesh.looks_like_below_paint(now)
        {
            return None;
        }
        let with = With {
            lines: false,
            uvs: self.with_uvs,
            coats: self.with_coats || !now.coats().is_empty(),
        };
        let part = RenderPart::between(&self.mesh, now, &mut self.vertices, with)?;
        self.with_coats = with.coats;
        self.mesh = Arc::clone(now);
        Some(part)
    }
}

/// What belongs to the vertices and faces of a mesh besides the surface.
#[derive(Debug, Clone, Copy)]
struct With {
    lines: bool,
    uvs: bool,
    coats: bool,
}

impl RenderPart {
    /// For two that only differ in where their points are and in their paint. `None` if so many
    /// points have moved that everything is as good. `vertices` are those of `before`, and
    /// afterwards those of `now`.
    fn between(
        before: &MeshData,
        now: &MeshData,
        vertices: &mut Vertices,
        with: With,
    ) -> Option<Self> {
        let is_moved = moved(before, now);
        let is_painted = painted(before, now);
        let only_paint = !is_moved.contains(&true);
        let has_one =
            |marks: &[bool], face: &[u32]| face.iter().any(|&point| marks[point as usize]);
        let mut faces: Vec<_> = now.faces().map(|face| has_one(&is_moved, face)).collect();
        // Corners of a curved surface look as all the faces around them say.
        let mut is_near = vec![false; now.point_count()];
        for (_, face) in faces.iter().zip(now.faces()).filter(|(moved, _)| **moved) {
            face.iter()
                .for_each(|&point| is_near[point as usize] = true);
        }
        let mut curves = Curves::of(now);
        let mut part = Self::default();
        let count = |runs: &[(u32, u32)]| runs.iter().map(|(start, end)| end - start).sum::<u32>();
        let Vertices::Shared(shared) = vertices else {
            for (number, face) in now.faces().enumerate() {
                faces[number] |= now.is_smooth(number) && has_one(&is_near, face);
                faces[number] |= !is_painted.is_empty() && has_one(&is_painted, face);
            }
            let runs: Vec<_> = runs(&faces).collect();
            if !only_paint && count(&runs) as usize > now.face_count() / 2 {
                return None;
            }
            for (first, end) in runs {
                part.add_corners(now, curves.as_mut(), first..end, with);
            }
            return Some(part);
        };
        let curves = curves.as_mut()?;
        let near = (0..).zip(&is_near).filter(|(_, is_near)| **is_near);
        // The faces there have to know their new vertices.
        for point in shared.look_again(now, curves, near.map(|(point, _)| point))? {
            for &corner in curves.corners().at(point) {
                faces[curves.corners().face(now, corner) as usize] = true;
            }
        }
        // Paint changes nothing about the vertices.
        for (is_near, is_painted) in is_near.iter_mut().zip(is_painted) {
            *is_near |= is_painted;
        }
        let points: Vec<_> = runs(&is_near).collect();
        if !only_paint && count(&points) as usize > now.point_count() / 2 {
            return None;
        }
        for (first, end) in points {
            part.add_points(now, curves, shared, first..end, with);
        }
        for (first, end) in runs(&shared.split_marks(&is_near)) {
            part.add_split(now, curves, shared, first..end, with);
        }
        for (first, end) in runs(&faces) {
            part.add_faces(now, curves, shared, first..end, with);
        }
        Some(part)
    }

    /// Notes that what `append` writes belongs to these places on: a vertex, an index, and a line
    /// end.
    fn add(&mut self, places: [u32; 3], append: impl FnOnce(&mut Self)) {
        let lengths = |part: &Self| {
            let vertices = part.positions.len() / 3;
            [vertices, part.indices.len(), part.lines.len()]
        };
        let before = lengths(self);
        append(self);
        for ((place, before), after) in places.into_iter().zip(before).zip(lengths(self)) {
            self.runs.extend([place, (after - before) as u32]);
        }
    }

    fn places_of(mesh: &MeshData, face: u32) -> FacePlaces {
        let corner = mesh.face_starts()[face as usize];
        FacePlaces {
            corner,
            // A face with n corners is drawn as n - 2 triangles.
            index: 3 * (corner - 2 * face),
            line_end: 2 * corner,
        }
    }

    /// Faces with a vertex for each corner.
    fn add_corners(
        &mut self,
        mesh: &MeshData,
        curves: Option<&mut Curves>,
        faces: Range<u32>,
        with: With,
    ) {
        let first = Self::places_of(mesh, faces.start);
        self.add([first.corner, first.index, first.line_end], |part| {
            let to = [&mut part.positions, &mut part.normals];
            append_faces(mesh, faces.clone(), curves, to, &mut part.indices);
            let starts = &mesh.face_starts()[faces.start as usize..=faces.end as usize];
            let ends = starts.windows(2).map(|ends| ends[0]..ends[1]);
            if mesh.slot_count() > 1 {
                for (face, around) in faces.zip(ends.clone()) {
                    let slot = f32::from(mesh.slot(face as usize));
                    part.slots.extend(around.map(|_| slot));
                }
            }
            let corners = starts[0] as usize..starts[starts.len() - 1] as usize;
            if with.coats {
                let points = mesh.corners()[corners.clone()].iter();
                let coats = points.flat_map(|&point| mesh.coat(point as usize));
                part.coats.extend(coats);
            }
            if with.uvs {
                part.uvs
                    .extend_from_slice(mesh.uvs()[corners].as_flattened());
            }
            if !with.lines {
                return;
            }
            for around in ends {
                let next = around.clone().cycle().skip(1);
                let lines = around.zip(next);
                part.lines.extend(lines.flat_map(|(from, to)| [from, to]));
            }
        });
    }
}

/// The end of the run from `first` on that has no more corners than come at once, but is not empty.
/// `starts` says how many corners are before each one.
fn end_of_run(starts: &[u32], first: u32) -> u32 {
    let starts = &starts[first as usize..];
    let count = starts[1..].partition_point(|end| end - starts[0] <= AT_ONCE);
    first + count.max(1) as u32
}

impl Making {
    fn new(id: MeshId, mesh: &Arc<MeshData>, wanted: Wanted) -> Self {
        let curves = Curves::of(mesh);
        let with_uvs = wanted.uvs && !mesh.uvs().is_empty();
        let (vertices, stage) = match curves {
            Some(_) => (
                Vertices::Shared(Shared::new(mesh, with_uvs)),
                Stage::LookAtPoints(0),
            ),
            None => (Vertices::Own, Stage::Room),
        };
        let mesh = Arc::clone(mesh);
        Self {
            id,
            mesh,
            curves,
            vertices,
            with_lines: wanted.lines,
            with_uvs,
            stage,
        }
    }

    /// `None` when all has been there.
    fn more(&mut self) -> Option<More> {
        let mesh = &*self.mesh;
        let with = With {
            lines: self.with_lines,
            uvs: self.with_uvs,
            coats: !mesh.coats().is_empty(),
        };
        let (point_count, face_count) = (mesh.point_count() as u32, mesh.face_count() as u32);
        loop {
            // Flat faces have only two of the stages.
            let shared = match (&mut self.vertices, &mut self.curves) {
                (Vertices::Shared(shared), Some(curves)) => Some((shared, curves)),
                _ => None,
            };
            let mut part = RenderPart::default();
            self.stage = match (self.stage, shared) {
                (Stage::LookAtPoints(first), Some((shared, curves))) if first < point_count => {
                    let end = end_of_run(curves.corners().starts(), first);
                    shared.look_at(mesh, curves, first..end);
                    self.stage = Stage::LookAtPoints(end);
                    return Some(More::Later);
                }
                (Stage::LookAtPoints(_), shared) => {
                    // With as many vertices, it is easier to draw them one after the other.
                    let few = mesh.corner_count() / 4 * 3;
                    if shared.is_none_or(|(shared, _)| shared.count() as usize > few) {
                        self.vertices = Vertices::Own;
                    }
                    Stage::Room
                }
                (Stage::Room, shared) => {
                    let corner_count = mesh.corner_count() as u32;
                    let shared = shared.map(|(shared, _)| shared.make_room());
                    self.stage = shared.map_or(Stage::Faces(0), |_| Stage::Points(0));
                    let vertices = shared.unwrap_or(corner_count);
                    return Some(More::Room(Room {
                        vertices,
                        indices: 3 * mesh.triangle_count() as u32,
                        line_ends: if self.with_lines { 2 * corner_count } else { 0 },
                        slots: if mesh.slot_count() > 1 { vertices } else { 0 },
                        uvs: if self.with_uvs { 2 * vertices } else { 0 },
                        coats: if with.coats { 4 * vertices } else { 0 },
                    }));
                }
                (Stage::Points(first), Some((shared, curves))) if first < point_count => {
                    let end = (first + AT_ONCE).min(point_count);
                    part.add_points(mesh, curves, shared, first..end, with);
                    self.stage = Stage::Points(end);
                    return Some(More::Part(part));
                }
                (Stage::Points(_), _) => Stage::SplitPoints(0),
                (Stage::SplitPoints(first), Some((shared, curves)))
                    if first < shared.split_count() =>
                {
                    let end = shared.end_of_run(first, AT_ONCE);
                    part.add_split(mesh, curves, shared, first..end, with);
                    self.stage = Stage::SplitPoints(end);
                    return Some(More::Part(part));
                }
                (Stage::SplitPoints(_), _) => Stage::Faces(0),
                (Stage::Faces(first), shared) if first < face_count => {
                    let end = end_of_run(mesh.face_starts(), first);
                    match shared {
                        Some((shared, curves)) => {
                            part.add_faces(mesh, curves, shared, first..end, with);
                        }
                        None => part.add_corners(mesh, self.curves.as_mut(), first..end, with),
                    }
                    self.stage = Stage::Faces(end);
                    return Some(More::Part(part));
                }
                (Stage::Faces(_), _) => return None,
            };
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::coat::{BARE, Coat};
    use crate::command::Command;
    use crate::document::{ObjectId, ObjectInfo};
    use crate::edit::{ElementKind, Elements, SelectHow};
    use crate::listing::Listed;
    use crate::material::{Color, MaterialLook, Paint};
    use crate::render::RenderBuffers;
    use crate::render::tests::normals_by_topology;
    use crate::screen::tests::flat_view;
    use crate::session::Session;
    use crate::shapes::Shape;

    const NOTHING: Wanted = Wanted {
        lines: false,
        uvs: false,
    };
    const LINES: Wanted = Wanted {
        lines: true,
        ..NOTHING
    };

    /// What a window has on the graphics card, brought up to date like there.
    #[derive(Default)]
    pub(crate) struct Window {
        drawn: Drawn,
        meshes: BTreeMap<MeshId, Buffers>,
        edit: Option<EditBuffers>,
        /// How many numbers the last look has cost.
        sent: usize,
        listed: Listed,
        infos: BTreeMap<ObjectId, ObjectInfo>,
    }

    /// Of one mesh. What nobody has written is not a number, or no vertex.
    #[derive(Debug, Clone)]
    struct Buffers {
        positions: Vec<f32>,
        normals: Vec<f32>,
        indices: Vec<u32>,
        lines: Vec<u32>,
        slots: Vec<f32>,
        uvs: Vec<f32>,
        coats: Vec<u8>,
    }

    impl Buffers {
        fn new(room: Room) -> Self {
            let numbers = || vec![f32::NAN; 3 * room.vertices as usize];
            Self {
                positions: numbers(),
                normals: numbers(),
                indices: vec![u32::MAX; room.indices as usize],
                lines: vec![u32::MAX; room.line_ends as usize],
                slots: vec![f32::NAN; room.slots as usize],
                uvs: vec![f32::NAN; room.uvs as usize],
                coats: vec![7; room.coats as usize],
            }
        }

        /// Answers how many numbers there were.
        fn write(&mut self, part: &RenderPart) -> usize {
            fn put<T: Copy>(to: &mut [T], at: usize, from: &[T]) {
                // Without lines there is no such place.
                if !from.is_empty() {
                    to[at..at + from.len()].copy_from_slice(from);
                }
            }
            if self.coats.is_empty() && !part.coats.is_empty() {
                self.coats = vec![0; self.positions.len() / 3 * 4];
            }
            let mut read = [0; 3];
            for run in part.runs.as_chunks::<6>().0 {
                let [vertex, vertices, index, indices, line_end, line_ends] =
                    run.map(|it| it as usize);
                let new = 3 * read[0]..3 * (read[0] + vertices);
                put(
                    &mut self.positions,
                    3 * vertex,
                    &part.positions[new.clone()],
                );
                put(&mut self.normals, 3 * vertex, &part.normals[new]);
                if !self.slots.is_empty() {
                    let new = &part.slots[read[0]..read[0] + vertices];
                    put(&mut self.slots, vertex, new);
                }
                if !self.uvs.is_empty() {
                    let new = &part.uvs[2 * read[0]..2 * (read[0] + vertices)];
                    put(&mut self.uvs, 2 * vertex, new);
                }
                if !self.coats.is_empty() {
                    let new = &part.coats[4 * read[0]..4 * (read[0] + vertices)];
                    put(&mut self.coats, 4 * vertex, new);
                }
                let new = &part.indices[read[1]..read[1] + indices];
                put(&mut self.indices, index, new);
                let new = &part.lines[read[2]..read[2] + line_ends];
                put(&mut self.lines, line_end, new);
                for (read, count) in read.iter_mut().zip([vertices, indices, line_ends]) {
                    *read += count;
                }
            }
            assert_eq!([part.positions.len(), part.normals.len()], [3 * read[0]; 2]);
            let slot_count = if self.slots.is_empty() { 0 } else { read[0] };
            assert_eq!(part.slots.len(), slot_count);
            let uv_count = if self.uvs.is_empty() { 0 } else { 2 * read[0] };
            assert_eq!(part.uvs.len(), uv_count);
            let coat_count = if self.coats.is_empty() {
                0
            } else {
                4 * read[0]
            };
            assert_eq!(part.coats.len(), coat_count);
            assert_eq!([part.indices.len(), part.lines.len()], read[1..]);
            let few = part.indices.len() + part.lines.len() + part.slots.len();
            2 * part.positions.len() + few + part.uvs.len() + part.coats.len() / 4
        }

        /// The place and the normal at every corner of every triangle.
        fn triangles(&self) -> Vec<[f32; 6]> {
            corners_of(&self.positions, &self.normals, &self.indices)
        }

        /// The slot at every corner of every triangle.
        fn slots(&self) -> Vec<f32> {
            let slot = |&index: &u32| self.slots.get(index as usize).copied();
            let slots = self.indices.iter().map(slot);
            slots.map(|slot| slot.unwrap_or(0.0)).collect()
        }

        /// The place in the picture at every corner of every triangle.
        fn uvs(&self) -> Vec<[f32; 2]> {
            let uvs = self.uvs.as_chunks::<2>().0;
            self.indices.iter().map(|&it| uvs[it as usize]).collect()
        }

        /// The paint at every corner of every triangle.
        fn coats(&self) -> Vec<Coat> {
            let coats = self.coats.as_chunks::<4>().0;
            let coat = |&index: &u32| coats.get(index as usize).copied();
            let coats = self.indices.iter().map(coat);
            coats.map(|coat| coat.unwrap_or(BARE)).collect()
        }
    }

    fn corners_of(positions: &[f32], normals: &[f32], indices: &[u32]) -> Vec<[f32; 6]> {
        let [positions, normals] = [positions, normals].map(|them| them.as_chunks::<3>().0);
        let corner = |&index: &u32| {
            let [[x, y, z], [a, b, c]] = [positions, normals].map(|them| them[index as usize]);
            [x, y, z, a, b, c]
        };
        indices.iter().map(corner).collect()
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
                let wanted = document.render_buffers(id).unwrap();
                let RenderBuffers {
                    positions,
                    normals,
                    indices,
                    ..
                } = &wanted;
                let seen = &self.meshes[&id];
                assert!(seen.triangles() == corners_of(positions, normals, indices));
                let mesh = document.evaluated_mesh(id).unwrap().mesh;
                assert_eq!(wanted.normals, normals_by_topology(mesh).as_flattened());
                let faces = wanted.triangle_faces.iter();
                let slots = faces.map(|&face| f32::from(mesh.slot(face as usize)));
                let slots: Vec<_> = slots.flat_map(|slot| [slot; 3]).collect();
                assert!(seen.slots() == slots);
                assert_eq!(seen.uvs.is_empty(), mesh.uvs().is_empty());
                if !mesh.uvs().is_empty() {
                    let corners = wanted.indices.iter().map(|&it| mesh.uvs()[it as usize]);
                    assert!(seen.uvs().into_iter().eq(corners));
                }
                let points = wanted.indices.iter().map(|&it| mesh.corners()[it as usize]);
                let coats = points.map(|point| mesh.coat(point as usize));
                assert!(seen.coats().into_iter().eq(coats));
                let places = seen.positions.as_chunks::<3>().0;
                let ends = seen.lines.iter().map(|&end| places[end as usize]);
                assert!(ends.eq(lines_of(mesh)));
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
            // Whether it has places has to be asked anew, like the real one does.
            let mesh = document.evaluated_mesh(id).unwrap().mesh;
            let has_uvs = |known: &Buffers| known.uvs.is_empty() == mesh.uvs().is_empty();
            let is_known = is_known && has_uvs(&self.meshes[&id]);
            let wanted = Wanted {
                lines: true,
                uvs: true,
            };
            match self.drawn.mesh(document, id, is_known, wanted).unwrap() {
                Drawing::Whole(()) => {
                    let mut whole = None;
                    while let Some(more) = self.drawn.more() {
                        match (more, &mut whole) {
                            (More::Later, None) => {}
                            (More::Room(room), None) => whole = Some(Buffers::new(room)),
                            (More::Part(part), Some(whole)) => self.sent += whole.write(&part),
                            more => panic!("{more:?}"),
                        }
                    }
                    self.meshes.insert(id, whole.unwrap());
                }
                Drawing::Part(part) => {
                    self.sent += self.meshes.get_mut(&id).unwrap().write(&part);
                }
            }
        }
    }

    /// Both ends of each line around each face, from its first point to its last, and back.
    fn lines_of(mesh: &MeshData) -> impl Iterator<Item = [f32; 3]> {
        let ends = mesh.faces().flat_map(|around| {
            let next = around.iter().cycle().skip(1);
            around.iter().zip(next).flat_map(|(&from, &to)| [from, to])
        });
        ends.map(|point| mesh.points()[point as usize])
    }

    fn ball(is_smooth: bool) -> (Session, ObjectId) {
        let mut session = Session::new(Document::default());
        let shape = Shape::Sphere {
            radius: 1.0,
            segments: 64,
            rings: 32,
        };
        let position = [0.0; 3];
        run(&mut session, Command::add(shape, position));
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
        for is_smooth in [false, true] {
            let (session, object) = ball(is_smooth);
            let document = session.document();
            let mesh = document.object(object).unwrap().mesh;
            let mut drawn = Drawn::default();
            let is_whole = |drawn: &mut Drawn, is_known| {
                let drawing = drawn.mesh(document, mesh, is_known, NOTHING).unwrap();
                matches!(drawing, Drawing::Whole(()))
            };
            for is_known in [true, false] {
                assert!(is_whole(&mut drawn, is_known));
                let first = drawn.edit(document, is_known).unwrap();
                assert!(matches!(first, Drawing::Whole(_)));
            }
            // With only the first part of it, a window has nothing.
            assert!(drawn.more().is_some());
            assert!(is_whole(&mut drawn, true));
            drawn.more();
            drawn.give_up();
            assert_eq!(drawn.more(), None);
            assert!(is_whole(&mut drawn, true));
            while let Some(more) = drawn.more() {
                if let More::Part(part) = more {
                    assert!(part.positions.len() <= 3 * AT_ONCE as usize);
                    assert!(part.indices.len() <= 6 * AT_ONCE as usize && part.lines.is_empty());
                }
            }
            let again = drawn.mesh(document, mesh, true, NOTHING).unwrap();
            assert_eq!(again, Drawing::Part(RenderPart::default()));
            assert!(drawn.mesh(document, MeshId(999), true, NOTHING).is_err());
        }
    }

    /// Changing it meanwhile does not mix the old shape with the new one.
    #[test]
    fn what_has_been_begun_stays_as_it_was() {
        let (mut session, object) = ball(true);
        let mesh = session.document().object(object).unwrap().mesh;
        let before = session.document().render_buffers(mesh).unwrap();
        let mut drawn = Drawn::default();
        let first = drawn
            .mesh(session.document(), mesh, false, NOTHING)
            .unwrap();
        assert_eq!(first, Drawing::Whole(()));
        assert!(drawn.more().is_some());
        select(&mut session, (0..900).collect());
        run(&mut session, Command::DeleteElements {});
        let mut seen = None;
        while let Some(more) = drawn.more() {
            match (more, &mut seen) {
                (More::Room(room), _) => seen = Some(Buffers::new(room)),
                (More::Part(part), Some(seen)) => _ = seen.write(&part),
                _ => {}
            }
        }
        let wanted = corners_of(&before.positions, &before.normals, &before.indices);
        assert_eq!(seen.unwrap().triangles(), wanted);
        let next = drawn.mesh(session.document(), mesh, true, NOTHING).unwrap();
        assert_eq!(next, Drawing::Whole(()));
    }

    /// The room for the only mesh.
    fn room(document: &Document) -> Room {
        let mesh = document.meshes().next().unwrap().0;
        let mut drawn = Drawn::default();
        drawn.mesh(document, mesh, false, LINES).unwrap();
        let mut all = std::iter::from_fn(|| drawn.more());
        let room = all.find_map(|more| match more {
            More::Room(room) => Some(room),
            _ => None,
        });
        room.unwrap()
    }

    #[test]
    fn faces_of_a_curved_surface_share_their_vertices() {
        let sizes = |session: &Session| {
            let mesh = session.document().meshes().next().unwrap().1;
            [mesh.point_count(), mesh.corner_count()].map(|count| count as u32)
        };
        let (session, _) = ball(false);
        let [_, corners] = sizes(&session);
        let Room {
            vertices,
            indices,
            line_ends,
            slots,
            uvs,
            coats,
        } = room(session.document());
        assert_eq!([slots, uvs, coats], [0; 3]);
        assert_eq!([vertices, line_ends], [corners, 2 * corners]);
        let expected = |session: &Session| {
            bytes_of_buffers(session.document().meshes().next().unwrap().1) as u32
        };
        assert_eq!(expected(&session), 24 * vertices + 4 * indices);
        let (mut session, _) = ball(true);
        let [points, corners] = sizes(&session);
        assert!(points * 3 < corners);
        let shared = room(session.document());
        assert_eq!([shared.indices, shared.line_ends], [indices, line_ends]);
        assert!((points..points + points / 16 + 65).contains(&shared.vertices));
        assert_eq!(expected(&session), 24 * points + 4 * indices);

        // Flat faces and sharp edges here and there cost what they need.
        select(&mut session, vec![700, 701, 900]);
        run(&mut session, Command::SetFacesSmooth { smooth: false });
        run(&mut session, Command::MarkSharp { sharp: true });
        let split = room(session.document());
        assert!(split.vertices > shared.vertices && split.vertices < shared.vertices + 40);
        let mut window = Window::default();
        window.look(session.document());
        // With many of them, each corner has its own again.
        select(&mut session, (0..1984).step_by(2).collect());
        run(&mut session, Command::SetFacesSmooth { smooth: false });
        assert_eq!(room(session.document()).vertices, corners);
        window.look(session.document());
    }

    /// Neither the first dab nor a stroke needs new buffers, and only what is under the brush is
    /// sent.
    #[test]
    fn painting_sends_what_is_under_the_brush() {
        for is_smooth in [false, true] {
            let (mut session, object) = ball(is_smooth);
            run(&mut session, Command::StopEditing {});
            let mut window = Window::default();
            window.look(session.document());
            let all = window.sent;
            let paint = |color, path: &[[f64; 2]]| Command::PaintPoints {
                object,
                view: flat_view(false),
                path: path.to_vec(),
                radius: 4.0,
                strength: 0.7,
                color,
            };
            let color = Some(Color([200, 30, 60]));
            let path = [[100.0, 50.0], [103.0, 50.0], [103.0, 53.0], [95.0, 53.0]];
            for length in 1..=path.len() {
                session.preview(paint(color, &path[..length])).unwrap();
                window.look(session.document());
                assert!(window.sent > 0 && window.sent < all / 3, "{}", window.sent);
            }
            session.commit();
            window.look(session.document());
            assert_eq!(window.sent, 0);
            // Also when nothing is left of it.
            for _ in 0..4 {
                let wiped = session.execute(paint(None, &path));
                window.look(session.document());
                assert!(wiped.is_ok() || window.sent == 0);
            }
            while session.undo().unwrap().is_some() {
                window.look(session.document());
            }
        }
    }

    /// One vertex has one slot, so two colours that meet on a curved surface need more of them.
    #[test]
    fn faces_of_another_slot_have_vertices_of_their_own() {
        for is_smooth in [false, true] {
            let (mut session, _) = ball(is_smooth);
            let mut window = Window::default();
            window.look(session.document());
            let before = room(session.document());
            select(&mut session, vec![700, 701, 900]);
            let red = MaterialLook {
                color: Color([200, 30, 30]),
                ..MaterialLook::default()
            };
            let paint = Paint::Look(red);
            let faces = None;
            run(&mut session, Command::PaintFaces { paint, faces });
            let painted = room(session.document());
            assert_eq!(painted.slots, painted.vertices);
            assert_eq!(painted.vertices > before.vertices, is_smooth);
            window.look(session.document());
            let everything = window.sent;

            // Another colour in the same slot changes nothing about the shape.
            let material = session.document().material_infos()[0].id;
            let look = MaterialLook::default();
            run(&mut session, Command::SetMaterial { material, look });
            window.look(session.document());
            assert_eq!(window.sent, 0);
            let offset = [0.0, 0.0, 0.1];
            let shift = Command::MoveElements { offset, soft: None };
            session.preview(shift).unwrap();
            window.look(session.document());
            assert!(window.sent > 0 && window.sent * 10 < everything);
        }
    }

    /// An edge that becomes sharp while somebody bends the surface.
    #[test]
    fn a_new_sharp_edge_is_no_reason_to_send_everything() {
        let (mut session, _) = ball(true);
        select(&mut session, vec![700]);
        let mut window = Window::default();
        window.look(session.document());
        let everything = window.sent;
        for height in [0.01, 0.1, 1.0, 5.0, 0.1, 0.01, 5.0] {
            let offset = [0.0, 0.0, height];
            let shift = Command::MoveElements { offset, soft: None };
            session.preview(shift).unwrap();
            window.look(session.document());
            assert!(window.sent * 10 < everything, "{height}: {}", window.sent);
        }
        // Until there is no room for more of them.
        session.cancel();
        select(&mut session, (0..960).step_by(7).collect());
        let offset = [0.0, 0.0, 0.5];
        session
            .preview(Command::MoveElements { offset, soft: None })
            .unwrap();
        window.look(session.document());
        assert!(window.sent > everything);
        session.cancel();
        window.look(session.document());
    }
}
