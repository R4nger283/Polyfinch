//! Editing mode: the selected points, edges and faces of one object, and the tools that change
//! them. Every tool reads the old mesh and writes a new one.

mod area;
mod beam;
mod bevel;
mod bisect;
mod body;
mod bridge;
mod brush;
mod cleanup;
mod coats;
mod combine;
mod cut_loop;
mod delete;
mod dissolve;
mod divide;
mod draft;
mod elements;
mod extrude;
mod facing;
mod fill;
mod find;
mod flat_view;
mod form;
mod grid_fill;
mod inset;
mod inside;
mod knife;
mod lathe;
mod loops;
mod merge;
mod mirror;
mod objects;
mod overlap;
mod own_shape;
mod pairs;
mod path;
mod places;
mod prism;
mod rearrange;
mod refine;
mod region;
mod repair;
mod ring;
mod rip;
mod seams;
mod sharp;
mod shift;
mod sight;
mod slice;
mod slide;
mod slide_points;
mod soft;
mod space;
mod spin;
mod split;
mod stencil;
mod strips;
mod subdivide;
mod symmetrize;
#[cfg(test)]
mod tests;
mod topology;
mod triangles;
mod unsubdivide;
mod uvs;
mod view;
mod weld;

use std::sync::Arc;

pub(crate) use area::AreaSearch;
pub use bisect::BisectKeep;
pub(crate) use body::Body;
pub use combine::Combining;
pub(crate) use combine::{Flaw, Other, combine as combine_bodies};
pub use cut_loop::CutHit;
pub use elements::{Edit, ElementKind, Elements, SelectBy, SelectHow};
pub use extrude::ExtrudeWay;
pub use find::{ElementTrait, SimilarBy};
pub use knife::{KnifeHit, KnifePlace};
pub use merge::MergeAt;
pub use objects::OriginAt;
pub use refine::Fineness;
pub use repair::Repair;
pub(crate) use sight::nearest_to_line;
pub use sight::{ElementHit, Sight};
pub use slide::SlideRail;
pub use slide_points::PointRails;
pub use soft::{Falloff, Soft, SoftArea};
pub(crate) use space::{Space, area_normal, clear_normal, exact};
pub(crate) use stencil::{Spot, Stencil};
pub use symmetrize::AxisSide;
pub(crate) use topology::{Corners, Links, Sets, Topology};
pub use triangles::TriangleWay;
pub(crate) use uvs::{Faces, lay_rest, plain};
pub(crate) use view::triangles_of;
pub use view::{EditBuffers, EditInfo, EditPart, PartName};

pub(crate) use bevel::{MAX_SEGMENTS, bevel, round_edges};
pub(crate) use bisect::bisect;
pub(crate) use bridge::bridge;
pub(crate) use brush::{Canvas, Stroke, paint};
pub(crate) use cleanup::{close_holes, delete_loose, dissolve_flat, merge_all_near, merge_near};
pub(crate) use coats::coat_at;
pub(crate) use cut_loop::cut_loop;
pub(crate) use delete::delete;
pub(crate) use dissolve::dissolve;
pub(crate) use extrude::extrude;
pub(crate) use facing::{fix_facing, flip, set_smooth, wrong_faces_of};
pub(crate) use fill::fill;
pub(crate) use find::{usual_angle, usual_difference, usual_sharpness};
pub use flat_view::{FlatBox, FlatInfo, FlatView};
pub(crate) use form::{inflate, once, relax, scatter, shear, to_sphere};
pub(crate) use inset::inset;
pub(crate) use knife::knife;
pub(crate) use lathe::turned;
pub(crate) use merge::{merge, merge_linked};
pub(crate) use objects::{combine, join, separate, set_origin};
pub(crate) use own_shape::{Fixed, apply_transform, make_unique};
pub(crate) use prism::{Outlines, prism};
pub(crate) use rearrange::{Rearrangement, as_large, rearrange_places};
pub(crate) use refine::{Finer, refine, to_refine};
pub(crate) use repair::repair;
pub(crate) use rip::rip;
pub(crate) use seams::mark_seams;
pub(crate) use sharp::{mark_sharp, set_smooth_all, smooth_by_angle};
pub(crate) use shift::{move_points, resize_points, rotate_points};
pub(crate) use slide::slide;
pub(crate) use slide_points::slide_points;
pub(crate) use spin::{full_turn, spin, upwards, usual_steps};
pub(crate) use split::split;
pub(crate) use strips::{cut_into_strips, is_rough};
pub(crate) use subdivide::subdivide;
pub(crate) use symmetrize::{mirrored, symmetrize};
pub(crate) use triangles::{all_to_triangles, join_triangles, split_to_triangles, usual_flaw};
pub(crate) use unsubdivide::unsubdivide;
pub(crate) use weld::weld;

use crate::document::{Document, ObjectId};
use crate::error::CoreError;
use crate::image::ImageError;
use crate::mesh::{Bounds, MeshData, sides};
use crate::shapes::SIZE_RANGE;
use crate::transform::Transform;
use draft::Finished;
use elements::Marks;
use mirror::Mirror;

/// What a tool works with.
pub(crate) struct Work<'a> {
    topology: &'a Topology<'a>,
    /// Including the mirror images.
    marks: Marks,
    mirror: Option<Mirror<'a>>,
    kind: ElementKind,
    space: Space,
}

impl<'a> Work<'a> {
    /// For an effect, which works on a whole object, stretched by `scale`.
    fn on_all(topology: &'a Topology<'a>, scale: [f32; 3], elements: &Elements) -> Self {
        let transform = Transform {
            scale,
            ..Transform::default()
        };
        Self {
            marks: Marks::new(elements, topology),
            topology,
            mirror: None,
            kind: ElementKind::Faces,
            space: Space::of(transform),
        }
    }
}

/// What a tool leaves behind.
pub(crate) struct Outcome {
    mesh: MeshData,
    /// Selected from now on.
    elements: Elements,
}

impl Outcome {
    /// With faces selected, or their edges or points if those are what is being selected.
    fn with_faces(mesh: MeshData, faces: Vec<u32>, kind: ElementKind) -> Self {
        // Without a new table of neighbours, which would take longer than most tools do.
        let elements = {
            let outlines = faces.iter().filter_map(|&face| mesh.face(face as usize));
            match kind {
                ElementKind::Faces => Elements::Faces(faces),
                ElementKind::Edges => Elements::Edges(outlines.flat_map(sides).collect()).tidied(),
                ElementKind::Points => {
                    Elements::Points(outlines.flatten().copied().collect()).tidied()
                }
            }
        };
        Self { mesh, elements }
    }

    /// With edges of the draft selected, or their ends.
    fn with_edges(finished: Finished, edges: &[[u32; 2]], kind: ElementKind) -> Self {
        let number = |point| finished.point(point);
        let elements = match kind {
            ElementKind::Points => {
                let points = edges.as_flattened().iter();
                Elements::Points(points.filter_map(|&point| number(point)).collect())
            }
            ElementKind::Edges => {
                let edges = edges.iter();
                let both = |&[a, b]: &[u32; 2]| Some([number(a)?, number(b)?]);
                Elements::Edges(edges.filter_map(both).collect())
            }
            ElementKind::Faces => Elements::none(kind),
        };
        Self {
            elements: elements.tidied(),
            mesh: finished.mesh,
        }
    }

    /// With edges of the new mesh selected, or their ends.
    fn with_line(mesh: MeshData, line: Vec<[u32; 2]>, kind: ElementKind) -> Self {
        let elements = Elements::Edges(line).tidied();
        let elements = elements.turned_into(kind, &Topology::of(&mesh));
        Self { mesh, elements }
    }

    fn with_nothing(mesh: MeshData, kind: ElementKind) -> Self {
        Self {
            mesh,
            elements: Elements::none(kind),
        }
    }
}

impl Document {
    /// Begins to edit an object, which becomes the only selected one. Nothing of it is selected
    /// yet.
    pub(crate) fn start_editing(
        &mut self,
        object: ObjectId,
        kind: ElementKind,
    ) -> Result<(), CoreError> {
        if !self.object(object)?.visible {
            return Err(CoreError::HiddenObject);
        }
        if self.is_card(object) {
            return Err(ImageError::NoGeometry.into());
        }
        self.select([object].into());
        self.set_edit(Some(Edit {
            object,
            elements: Arc::new(Elements::none(kind)),
            mirror: false,
        }));
        Ok(())
    }

    /// Nothing of it is selected any more, if it is being edited: the numbers of its parts mean
    /// something else now.
    pub(crate) fn forget_elements(&mut self, object: ObjectId) {
        if let Some(edit) = self.edit().filter(|edit| edit.object == object).cloned() {
            let elements = Arc::new(Elements::none(edit.elements.kind()));
            self.set_edit(Some(Edit { elements, ..edit }));
        }
    }

    /// `None` while nothing is being edited.
    pub(crate) fn edited_links(&self) -> Option<Arc<Links>> {
        let object = self.object(self.edit()?.object).ok()?;
        let mesh = self.mesh(object.mesh).ok()?;
        Some(Topology::of(mesh).links())
    }

    pub(crate) fn editing(&self) -> Result<&Edit, CoreError> {
        self.edit().ok_or(CoreError::NotEditing)
    }

    /// Runs a tool on what is selected. Linked copies share the geometry and change as well.
    pub(crate) fn edit_mesh(
        &mut self,
        tool: impl FnOnce(&Work) -> Result<Outcome, CoreError>,
    ) -> Result<(), CoreError> {
        let edit = self.editing()?.clone();
        let id = self.object(edit.object)?.mesh;
        let before = Arc::clone(self.mesh(id)?);
        let topology = Topology::of(&before);
        let work = self.work(&edit, &topology)?;
        let Outcome { mesh, elements } = tool(&work)?;
        if mesh.point_count() == 0 {
            return Err(CoreError::NothingLeft);
        }
        check_range(&mesh)?;
        debug_assert!(elements.fit(&mesh), "{elements:?}");
        let side = work.mirror.map(|mirror| mirror.side());
        let elements = match side.filter(|_| !elements.is_empty()) {
            Some(side) => {
                let topology = Topology::of(&mesh);
                let mirror = Mirror::of(&topology).with_side(side);
                mirror.leading(mirror.both(&elements))
            }
            None => elements,
        };
        if mesh == *before && elements == *edit.elements {
            return Err(CoreError::NothingChanges);
        }
        self.replace_mesh(id, Arc::new(mesh));
        self.set_edit(Some(Edit {
            elements: Arc::new(elements),
            ..edit
        }));
        Ok(())
    }

    /// The box around what is selected while editing, in the world; `None` if nothing is.
    pub fn box_around_marked(&self) -> Result<Option<Bounds>, CoreError> {
        let Edit {
            object, elements, ..
        } = self.editing()?;
        let object = self.object(*object)?;
        let mesh = self.mesh(object.mesh)?;
        let place = |&point: &u32| {
            let point = mesh.points().get(point as usize)?;
            Some(object.transform.apply(*point))
        };
        let around = |points: &mut dyn Iterator<Item = &u32>| {
            points
                .filter_map(place)
                .fold(None, |all: Option<Bounds>, point| {
                    Some(all.map_or(Bounds::around(point), |all| all.including(point)))
                })
        };
        Ok(match &**elements {
            Elements::Points(list) => around(&mut list.iter()),
            Elements::Edges(list) => around(&mut list.as_flattened().iter()),
            Elements::Faces(list) => {
                let faces = list.iter().filter_map(|&face| mesh.face(face as usize));
                around(&mut faces.flatten())
            }
        })
    }
}

/// Points may be as far from the origin of the object as in an imported file.
pub(crate) fn check_range(mesh: &MeshData) -> Result<(), CoreError> {
    let Some(bounds) = mesh.bounds() else {
        return Ok(());
    };
    let is_near = |value: &f32| value.abs() <= *SIZE_RANGE.end();
    match bounds.min.iter().chain(&bounds.max).all(is_near) {
        true => Ok(()),
        false => Err(CoreError::ObjectOutOfRange),
    }
}
