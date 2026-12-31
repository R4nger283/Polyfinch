//! Tools that change whole objects: joining, separating and moving the origin.

use std::collections::BTreeSet;
use std::sync::Arc;

use glam::DMat3;
use serde::{Deserialize, Serialize};

use super::combine::{self, Combining, Flaw, Other};
use super::draft::Draft;
use super::mirror::moves_mirror;
use super::space::{Space, exact};
use super::uvs::{Faces, plain, uvs_or_plain};
use super::{Outcome, Work, check_range};
use crate::coat::{BARE, Coat};
use crate::document::{Document, ObjectId};
use crate::error::CoreError;
use crate::material::{Mixing, Palette};
use crate::mesh::{FaceLook, MarkedEdge, MeshData, MeshError};
use crate::modifiers::{self, Moved};
use crate::unwrap::Laid;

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
/// Holes among them are cut out of the rest, unless they are among themselves.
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
    let is_solid = document.solids();
    let mut parts: Vec<_> = ids.iter().copied().filter(|&id| is_solid(id)).collect();
    drop(is_solid);
    let has_solid = !parts.is_empty();
    if !has_solid {
        parts = ids.iter().copied().collect();
    }
    parts.sort_by_key(|&id| id != into);
    let transform = document.object(into)?.transform;
    let target = Space::of(transform);
    let mut all = Parts::default();
    let mut mixing: Option<Mixing> = None;
    for &id in &parts {
        let space = Space::of(document.object(id)?.transform);
        let (mesh, palette) = (document.mesh_of(id)?, document.palette_of(id)?);
        let slots = match &mut mixing {
            Some(mixing) => Some(mixing.add(palette, mesh)?),
            None => {
                mixing = Some(Mixing::of(palette, mesh));
                None
            }
        };
        let slot = |own: u16| match &slots {
            Some(slots) => slots.get(usize::from(own)).copied().unwrap_or(0),
            None => own,
        };
        match id == into {
            true => all.add(mesh, |point| point, slot)?,
            false => {
                let to_target = |point| target.to_local(space.to_world(point));
                all.add(mesh, to_target, slot)?;
            }
        }
    }
    let palette = mixing.map(Mixing::into_palette).unwrap_or_default();
    let mut mesh = all.into_mesh()?;
    // Its parts keep their numbers if they come first, and just as they are.
    let source = document.mesh(document.object(into)?.mesh)?;
    let is_itself = Arc::ptr_eq(source, document.mesh_of(into)?);
    let mut keeps_numbers = is_itself && parts.first() == Some(&into);
    if !has_solid {
        replace_by_one(document, ids, into, (mesh, palette))?;
        if !keeps_numbers {
            document.forget_elements(into);
        }
        return Ok(());
    }

    // Those that are in a group with all of the others are cut out of them already.
    let influences = document.influences();
    let is_cut = |hole: &ObjectId| {
        parts
            .iter()
            .all(|&id| influences.holes_in(id).contains(hole))
    };
    let holes = ids
        .iter()
        .filter(|&&id| document.object(id).is_ok_and(|it| it.hole));
    let missing: Vec<_> = holes.copied().filter(|hole| !is_cut(hole)).collect();
    if let Some(cut) = combined(document, (&mesh, into), &missing, Combining::Cut, None)? {
        mesh = cut;
        keeps_numbers = false;
    }
    // What gives others their shape as well is still needed.
    let is_done = |id: &ObjectId| *id == into || !document.is_needed_outside(*id, ids);
    let ids: BTreeSet<_> = ids.iter().copied().filter(is_done).collect();
    document.object_mut(into)?.hole = false;
    replace_by_one(document, &ids, into, (mesh, palette))?;
    if !keeps_numbers {
        document.forget_elements(into);
    }
    Ok(())
}

/// `None` if nothing changes. `first` is a mesh and the object that it belongs to. `mixing` gets
/// what the others are painted with; without it their faces look like the first one.
fn combined(
    document: &Document,
    (mesh, first): (&MeshData, ObjectId),
    others: &[ObjectId],
    how: Combining,
    mut mixing: Option<&mut Mixing>,
) -> Result<Option<MeshData>, CoreError> {
    let bodies = others.iter().map(|&id| {
        let mesh = document.mesh_of(id)?;
        let slots = match &mut mixing {
            Some(mixing) => mixing.add(document.palette_of(id)?, mesh)?,
            None => vec![],
        };
        Ok(Other {
            mesh: Arc::clone(mesh),
            transform: document.object(id)?.transform,
            slots,
        })
    });
    let bodies = bodies.collect::<Result<Vec<_>, CoreError>>()?;
    let transform = document.object(first)?.transform;
    combine::combine(mesh, transform, &bodies, how).map_err(|flaw| match flaw {
        Flaw::Open => CoreError::NotClosed(first),
        Flaw::OtherOpen(number) => CoreError::NotClosed(others[number]),
        Flaw::Apart => CoreError::NotTouching,
        Flaw::NothingLeft => CoreError::NothingLeft,
        Flaw::TooManyFaces => CoreError::TooManyFaces,
        Flaw::Failed => CoreError::CannotCombine,
    })
}

/// Makes one solid body out of several. `into` keeps its name and its place; the others
/// disappear.
pub(crate) fn combine(
    document: &mut Document,
    ids: &BTreeSet<ObjectId>,
    into: ObjectId,
    how: Combining,
) -> Result<(), CoreError> {
    if ids.len() < 2 {
        return Err(CoreError::TooFewSelected { needed: 2 });
    }
    if !ids.contains(&into) {
        return Err(CoreError::NothingSelected);
    }
    let others: Vec<_> = ids.iter().copied().filter(|&id| id != into).collect();
    let first = document.mesh_of(into)?;
    let mut mixing = Mixing::of(document.palette_of(into)?, first);
    let bring = (how != Combining::Cut).then_some(&mut mixing);
    let mesh = combined(document, (first, into), &others, how, bring)?;
    let mesh = mesh.ok_or(CoreError::NotTouching)?;
    replace_by_one(document, ids, into, (mesh, mixing.into_palette()))?;
    // Every part has another number now.
    document.forget_elements(into);
    Ok(())
}

/// `mesh`, in the space of `into` and painted like this, takes the place of all these objects.
fn replace_by_one(
    document: &mut Document,
    ids: &BTreeSet<ObjectId>,
    into: ObjectId,
    (mesh, palette): (MeshData, Palette),
) -> Result<(), CoreError> {
    check_range(&mesh)?;
    let others: BTreeSet<_> = ids.iter().copied().filter(|&id| id != into).collect();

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
    let object = document.object_mut(into)?;
    object.mesh = mesh;
    object.palette = palette;
    // They are part of the geometry now.
    object.modifiers = Vec::new();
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
    face_looks: Vec<FaceLook>,
    marks: Vec<MarkedEdge>,
    /// Empty until one of them has a picture.
    uvs: Vec<[f32; 2]>,
    /// How the first of them that has one was laid out.
    laid: Option<Laid>,
    /// Empty until one of them has paint.
    coats: Vec<Coat>,
}

impl Parts {
    fn add(
        &mut self,
        mesh: &MeshData,
        place: impl Fn([f32; 3]) -> [f32; 3],
        slot: impl Fn(u16) -> u16,
    ) -> Result<(), MeshError> {
        let small = |count: usize| u32::try_from(count).map_err(|_| MeshError::TooLarge);
        small(self.points.len() + mesh.point_count())?;
        small(self.corners.len() + mesh.corner_count())?;
        if !self.uvs.is_empty() || !mesh.uvs().is_empty() {
            if self.uvs.is_empty() && !self.corners.is_empty() {
                let so_far = Faces {
                    points: &self.points,
                    starts: &self.starts,
                    corners: &self.corners,
                };
                self.uvs = plain(so_far);
            }
            self.uvs.extend_from_slice(&uvs_or_plain(mesh));
            self.laid = self.laid.into_iter().chain(mesh.laid()).reduce(Laid::and);
        }
        if !self.coats.is_empty() || !mesh.coats().is_empty() {
            self.coats.resize(self.points.len(), BARE);
            self.coats.extend_from_slice(mesh.coats());
            self.coats
                .resize(self.points.len() + mesh.point_count(), BARE);
        }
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
        let looks = mesh.face_looks().map(|look| FaceLook {
            slot: slot(look.slot),
            ..look
        });
        self.face_looks.extend(looks);
        let marks = mesh.edge_marks().iter();
        self.marks
            .extend(marks.map(|(edge, mark)| (edge.map(|end| end + first_point), *mark)));
        Ok(())
    }

    fn into_mesh(self) -> Result<MeshData, MeshError> {
        MeshData::new(self.points, self.starts, self.corners)?
            .with_loose_edges(self.edges)?
            .with_face_looks(self.face_looks)?
            .with_edge_marks(self.marks)?
            .with_uvs_laid(self.uvs, self.laid)?
            .with_coats(self.coats)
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
            let moved = Moved {
                turn: DMat3::IDENTITY,
                shift: -exact(origin),
            };
            modifiers::follow(document, object, moved)?;
            let object = document.object_mut(object)?;
            object.transform.position = object.transform.apply(origin);
            object.transform = object.transform.checked()?;
        }
    }
    Ok(())
}
