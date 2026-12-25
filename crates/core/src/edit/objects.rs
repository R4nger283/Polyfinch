//! Tools that change whole objects: joining, separating and moving the origin.

use std::collections::BTreeSet;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::draft::Draft;
use super::mirror::moves_mirror;
use super::space::Space;
use super::{Outcome, Work, check_range};
use crate::document::{Document, ObjectId};
use crate::error::CoreError;
use crate::mesh::{EdgeLook, MeshData, MeshError};

/// Where the origin of an object goes. It is the point around which the object is placed and
/// turned.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "catalog", derive(schemars::JsonSchema))]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum OriginAt {
    /// The middle of the base, as in a new shape.
    Base,
    /// The middle of the box around the object.
    Center,
}

/// Makes one object out of several. `into` keeps its name and its place; the others disappear.
pub(crate) fn join(
    document: &mut Document,
    ids: &BTreeSet<ObjectId>,
    into: ObjectId,
) -> Result<(), CoreError> {
    if ids.len() < 2 {
        return Err(CoreError::TooFewSelected { needed: 2 });
    }
    if !ids.contains(&into) {
        return Err(CoreError::NothingSelected);
    }
    let target = Space::of(document.object(into)?.transform);
    let mut all = Parts::default();
    all.add(document.mesh_of(into)?, |point| point)?;
    let others: BTreeSet<_> = ids.iter().copied().filter(|&id| id != into).collect();
    for &id in &others {
        let space = Space::of(document.object(id)?.transform);
        let to_target = |point| target.to_local(space.to_world(point));
        all.add(document.mesh_of(id)?, to_target)?;
    }
    let mesh = all.into_mesh()?;
    check_range(&mesh)?;

    // The whole hangs on what the outermost of them hung on. If something in between stayed on
    // its way there, it would hang on the whole and the whole on it.
    let leaders: Vec<_> = document.leaders_from(into).collect();
    let outermost = leaders.iter().rev().find(|id| ids.contains(id));
    let leader = document.object(*outermost.unwrap_or(&into))?.follows;
    // Whatever hung on one of them hangs on the whole now.
    let followers: Vec<_> = document
        .objects()
        .filter(|(_, object)| object.follows.is_some_and(|id| ids.contains(&id)))
        .map(|(id, _)| id)
        .collect();
    for id in followers {
        document.object_mut(id)?.follows = (!ids.contains(&id)).then_some(into);
    }
    document.object_mut(into)?.follows = leader;
    // Its own geometry from now on, so that linked copies of it stay as they are.
    let mesh = document.add_mesh(Arc::new(mesh));
    document.object_mut(into)?.mesh = mesh;
    document.remove_objects(&others);
    document.select([into].into());
    Ok(())
}

/// Several meshes in one, before they are checked.
#[derive(Default)]
struct Parts {
    points: Vec<[f32; 3]>,
    starts: Vec<u32>,
    corners: Vec<u32>,
    edges: Vec<[u32; 2]>,
    smooth: Vec<bool>,
    looks: Vec<EdgeLook>,
}

impl Parts {
    fn add(
        &mut self,
        mesh: &MeshData,
        place: impl Fn([f32; 3]) -> [f32; 3],
    ) -> Result<(), MeshError> {
        let small = |count: usize| u32::try_from(count).map_err(|_| MeshError::TooLarge);
        small(self.points.len() + mesh.point_count())?;
        small(self.corners.len() + mesh.corner_count())?;
        let (first_point, first_corner) = (small(self.points.len())?, small(self.corners.len())?);
        self.points
            .extend(mesh.points().iter().map(|&point| place(point)));
        if self.starts.is_empty() {
            self.starts.push(0);
        }
        let ends = mesh.face_starts().iter().skip(1);
        self.starts.extend(ends.map(|end| end + first_corner));
        let corners = mesh.corners().iter();
        self.corners
            .extend(corners.map(|corner| corner + first_point));
        let edges = mesh.loose_edges().iter();
        self.edges
            .extend(edges.map(|edge| edge.map(|end| end + first_point)));
        self.smooth
            .extend((0..mesh.face_count()).map(|face| mesh.is_smooth(face)));
        let looks = mesh.edge_looks().iter();
        self.looks
            .extend(looks.map(|(edge, look)| (edge.map(|end| end + first_point), *look)));
        Ok(())
    }

    fn into_mesh(self) -> Result<MeshData, MeshError> {
        MeshData::new(self.points, self.starts, self.corners)?
            .with_loose_edges(self.edges)?
            .with_smooth(self.smooth)?
            .with_edge_looks(self.looks)
    }
}

/// Moves the selected faces into a new object at the same place. The rest stays in editing mode.
pub(crate) fn separate(document: &mut Document) -> Result<(), CoreError> {
    let object = document.editing()?.object;
    let mut part = None;
    document.edit_mesh(|work| {
        let (rest, separated) = split(work)?;
        part = Some(separated);
        Ok(rest)
    })?;
    if let Some(mesh) = part {
        let mesh = document.add_mesh(Arc::new(mesh));
        let object = Arc::clone(document.object(object)?);
        let mut object = Arc::unwrap_or_clone(object);
        object.mesh = mesh;
        document.add_object(object);
    }
    Ok(())
}

/// Without the selected faces, and only them.
fn split(work: &Work) -> Result<(Outcome, MeshData), CoreError> {
    let topology = work.topology;
    let faces = work.marks.face_list();
    if faces.is_empty() {
        return Err(CoreError::NeedsFaces);
    }
    let mut part = Draft::new(topology);
    for point in 0..topology.mesh.point_count() as u32 {
        part.forget_point(point);
    }
    let mut rest = Draft::with_edges(topology);
    for face in 0..topology.mesh.face_count() as u32 {
        match work.marks.has_face(face) {
            true => part.keep_face(face),
            false => rest.keep_face(face),
        }
    }
    let rest = Outcome::with_nothing(rest.finish()?.mesh, work.kind);
    Ok((rest, part.finish()?.mesh))
}

/// Moves the origin of each object; nothing that can be seen changes its place. Mirror editing
/// ends if its mirror would move.
pub(crate) fn set_origin(
    document: &mut Document,
    ids: &BTreeSet<ObjectId>,
    at: OriginAt,
) -> Result<(), CoreError> {
    let meshes: Result<BTreeSet<_>, _> = ids
        .iter()
        .map(|&id| document.object(id).map(|object| object.mesh))
        .collect();
    for id in meshes? {
        let mesh = Arc::clone(document.mesh(id)?);
        let Some(bounds) = mesh.bounds() else {
            continue;
        };
        let mut origin =
            std::array::from_fn(|axis| f32::midpoint(bounds.min[axis], bounds.max[axis]));
        if at == OriginAt::Base {
            origin[2] = bounds.min[2];
        }
        if origin == [0.0; 3] {
            continue;
        }
        // The mirror of editing mode stands in the origin. If it would go to another place, what
        // is selected as a mirror image stays selected, but the mirror is gone.
        let edited = document.edit().filter(|edit| edit.mirror);
        let edited = edited
            .map(|edit| document.object(edit.object))
            .transpose()?;
        if edited.is_some_and(|object| object.mesh == id) && moves_mirror(&mesh, origin[0]) {
            document.set_mirror(false)?;
        }
        let shift = |point: &[f32; 3]| std::array::from_fn(|axis| point[axis] - origin[axis]);
        let points = mesh.points().iter().map(shift).collect();
        document.replace_mesh(id, Arc::new(mesh.with_points(points)?));
        // Linked copies share the geometry, so their places make up for it too.
        let sharing: Vec<_> = document
            .objects()
            .filter(|(_, object)| object.mesh == id)
            .map(|(object, _)| object)
            .collect();
        for object in sharing {
            let object = document.object_mut(object)?;
            object.transform.position = object.transform.apply(origin);
            object.transform = object.transform.checked()?;
        }
    }
    Ok(())
}
