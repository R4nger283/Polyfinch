//! Where new things go so that they do not end up inside others.

use crate::clip::Clip;
use crate::command::Command;
use crate::document::{Document, ObjectId};
use crate::error::CoreError;
use crate::io::Imported;
use crate::mesh::{Bounds, MeshData};
use crate::outline::Outline;
use crate::shapes::Shape;
use crate::text::Text;

/// How many steps to look in every direction before giving up.
const REACH: i32 = 20;

impl Document {
    /// A free place on the ground for the middle of a new shape, as close to `near` as possible.
    pub fn place_for(&self, shape: &Shape, near: [f32; 2]) -> Result<[f32; 3], CoreError> {
        Ok(self.place_for_mesh(&shape.mesh()?, near))
    }

    /// The same for the middle of a new text.
    pub fn place_for_text(&self, text: &Text, near: [f32; 2]) -> Result<[f32; 3], CoreError> {
        Ok(self.place_for_mesh(&text.mesh()?, near))
    }

    /// Where to put the sheet of an outline so that what is made of it does not end up inside
    /// something else: where it is, if there is room.
    pub fn place_for_outline(
        &self,
        outline: &Outline,
        position: [f32; 3],
        degrees: [f32; 3],
    ) -> Result<[f32; 3], CoreError> {
        let (mesh, transform) = outline.build(position, degrees)?;
        let bounds = transform.apply_to_bounds(mesh.bounds().unwrap_or_default());
        let [x, y] = self.free_shift(bounds, true);
        Ok([position[0] + x, position[1] + y, position[2]])
    }

    fn place_for_mesh(&self, mesh: &MeshData, near: [f32; 2]) -> [f32; 3] {
        let bounds = mesh.bounds().unwrap_or_default();
        let start = round_place(bounds, near);
        let [x, y] = self.free_shift(shifted(bounds, start), true);
        [start[0] + x, start[1] + y, 0.0]
    }

    /// How far to move copies of these objects so that they stand beside everything else.
    pub fn offset_for_copies(&self, objects: &[ObjectId]) -> Result<[f32; 3], CoreError> {
        let all = self.box_around(objects.iter().copied())?;
        let [x, y] = self.free_shift(all.ok_or(CoreError::NothingSelected)?, false);
        Ok([x, y, 0.0])
    }

    /// How far to move what was copied: not at all if its place is free.
    pub fn offset_for_clip(&self, clip: &Clip) -> Result<[f32; 3], CoreError> {
        self.offset_near(clip, [0.0; 3])
    }

    /// How far to move a shape that was kept, so that it stands on the ground with its middle as
    /// close to `near` as possible.
    pub(crate) fn offset_for_saved(
        &self,
        clip: &Clip,
        near: [f32; 2],
    ) -> Result<[f32; 3], CoreError> {
        let all = clip.bounds()?;
        let [x, y] = round_place(all, near);
        let middle = |axis: usize| (all.min[axis] + all.max[axis]) / 2.0;
        self.offset_near(clip, [x - middle(0), y - middle(1), -all.min[2]])
    }

    /// The offset with room for the clip that is nearest to the wanted one.
    pub(crate) fn offset_near(&self, clip: &Clip, wanted: [f32; 3]) -> Result<[f32; 3], CoreError> {
        let [x, y, z] = wanted;
        let shift = self.free_shift(shifted(clip.bounds()?, [x, y]), true);
        Ok([x + shift[0], y + shift[1], z])
    }

    /// `None` without any objects.
    pub(crate) fn box_around(
        &self,
        objects: impl IntoIterator<Item = ObjectId>,
    ) -> Result<Option<Bounds>, CoreError> {
        let mut all: Option<Bounds> = None;
        for id in objects {
            let bounds = self.bounds_of(id)?;
            all = Some(all.map_or(bounds, |all| all.joined(bounds)));
        }
        Ok(all)
    }

    fn bounds_of(&self, id: ObjectId) -> Result<Bounds, CoreError> {
        let local = self.mesh_of(id)?.bounds().unwrap_or_default();
        Ok(self.object(id)?.transform.apply_to_bounds(local))
    }

    /// The smallest move after which nothing is above, below or inside `footprint`.
    fn free_shift(&self, footprint: Bounds, may_stay: bool) -> [f32; 2] {
        let taken: Vec<Bounds> = self
            .object_ids()
            // Things may stand in front of a picture or on it: that is what it is for.
            .filter(|&id| !self.is_card(id))
            .filter_map(|id| self.bounds_of(id).ok())
            .collect();
        let size = footprint.size();
        let width = size[0].max(size[1]).max(1e-3);
        let step = |own: f32| own.max(width / 4.0) * 1.5;
        let (step_x, step_y) = (step(size[0]), step(size[1]));

        let mut cells: Vec<(i32, i32)> = (-REACH..=REACH)
            .flat_map(|x| (-REACH..=REACH).map(move |y| (x, y)))
            .filter(|&cell| may_stay || cell != (0, 0))
            .collect();
        // Nearest first; of equally near ones to the right, then left, then in front.
        let distance = |(x, y): (i32, i32)| (x as f32 * step_x).hypot(y as f32 * step_y);
        cells.sort_by(|&a, &b| {
            let order = |(x, y): (i32, i32)| (y.abs(), x < 0, y > 0);
            distance(a)
                .total_cmp(&distance(b))
                .then_with(|| order(a).cmp(&order(b)))
        });
        let free = cells
            .into_iter()
            .map(|(x, y)| [x as f32 * step_x, y as f32 * step_y])
            .find(|&shift| {
                let place = shifted(footprint, shift);
                !taken.iter().any(|other| overlap_from_above(&place, other))
            });
        free.unwrap_or(if may_stay { [0.0; 2] } else { [step_x, 0.0] })
    }
}

impl Clip {
    fn bounds(&self) -> Result<Bounds, CoreError> {
        let all = self.document().box_around(self.document().object_ids())?;
        all.ok_or(CoreError::NothingSelected)
    }
}

impl Imported {
    /// Adds what was found to this document. What has no place of its own stands beside
    /// everything else.
    pub fn command_for(self, document: &Document) -> Command {
        let mut command = self.command;
        if let Command::ImportObjects {
            meshes, objects, ..
        } = &mut command
            && !self.is_placed
        {
            let boxes = objects.iter().filter_map(|object| {
                let local = meshes.get(object.mesh as usize)?.bounds()?;
                Some(object.transform.apply_to_bounds(local))
            });
            if let Some(all) = boxes.reduce(Bounds::joined) {
                let [x, y] = document.free_shift(all, true);
                for object in objects {
                    object.transform.position[0] += x;
                    object.transform.position[1] += y;
                }
            }
        }
        command
    }
}

/// Round numbers that suit the size: half metres for something of one metre.
fn round_place(bounds: Bounds, near: [f32; 2]) -> [f32; 2] {
    let size = bounds.size();
    let unit = 10_f32.powf(size[0].max(size[1]).max(1e-6).log10().floor()) / 2.0;
    near.map(|value| {
        let value = (value / unit).round() * unit;
        if value.is_finite() { value } else { 0.0 }
    })
}

fn shifted(bounds: Bounds, [x, y]: [f32; 2]) -> Bounds {
    let shift = [x, y, 0.0];
    Bounds {
        min: std::array::from_fn(|axis| bounds.min[axis] + shift[axis]),
        max: std::array::from_fn(|axis| bounds.max[axis] + shift[axis]),
    }
}

fn overlap_from_above(a: &Bounds, b: &Bounds) -> bool {
    [0, 1]
        .into_iter()
        .all(|axis| a.min[axis] < b.max[axis] && b.min[axis] < a.max[axis])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::examples::import_command;

    const CUBE: Shape = Shape::Cube { size: 1.0 };

    fn add_near(document: &mut Document, near: [f32; 2]) -> [f32; 3] {
        let position = document.place_for(&CUBE, near).unwrap();
        let command = Command::AddObject {
            shape: CUBE,
            position,
        };
        command.apply(document).unwrap();
        position
    }

    #[test]
    fn new_shapes_stand_side_by_side() {
        let mut document = Document::default();
        let places: Vec<_> = (0..5).map(|_| add_near(&mut document, [0.0; 2])).collect();
        assert_eq!(
            places,
            [
                [0.0, 0.0, 0.0],
                [1.5, 0.0, 0.0],
                [-1.5, 0.0, 0.0],
                [0.0, -1.5, 0.0],
                [0.0, 1.5, 0.0],
            ]
        );
    }

    #[test]
    fn places_are_round_numbers_near_the_wanted_one() {
        let document = Document::default();
        let place = |near| document.place_for(&CUBE, near).unwrap();
        assert_eq!(place([3.3, -7.9]), [3.5, -8.0, 0.0]);
        assert_eq!(place([f32::NAN, f32::INFINITY]), [0.0; 3]);
        let small = Shape::Cube { size: 0.02 };
        let [x, _, _] = document.place_for(&small, [0.0132, 0.0]).unwrap();
        assert!((x - 0.015).abs() < 1e-6, "{x}");
    }

    #[test]
    fn many_shapes_never_overlap() {
        let mut document = Document::default();
        for _ in 0..60 {
            add_near(&mut document, [0.0; 2]);
        }
        let all: Vec<Bounds> = document
            .object_ids()
            .map(|id| document.bounds_of(id).unwrap())
            .collect();
        for (index, a) in all.iter().enumerate() {
            assert!(!all[index + 1..].iter().any(|b| overlap_from_above(a, b)));
        }
    }

    #[test]
    fn a_crowded_scene_still_gives_a_place() {
        let mut document = Document::default();
        let shape = Shape::Plane {
            size: 1000.0,
            segments: 1,
        };
        let position = [0.0; 3];
        Command::AddObject { shape, position }
            .apply(&mut document)
            .unwrap();
        assert_eq!(document.place_for(&CUBE, [2.0, 0.0]), Ok([2.0, 0.0, 0.0]));
        let ids: Vec<_> = document.object_ids().collect();
        let [x, y, z] = document.offset_for_copies(&ids).unwrap();
        assert_eq!((x > 1000.0, y, z), (true, 0.0, 0.0));
    }

    #[test]
    fn a_drawing_finds_room_and_a_model_stays_where_its_file_says() {
        let x_in = |document: &Document, is_placed| {
            let imported = Imported {
                command: import_command(1).unwrap(),
                is_placed,
                warnings: vec![],
            };
            match imported.command_for(document) {
                Command::ImportObjects { objects, .. } => objects[0].transform.position[0],
                other => panic!("{}", other.name()),
            }
        };
        let mut document = Document::default();
        assert_eq!(x_in(&document, false), 0.0);
        add_near(&mut document, [0.0; 2]);
        assert_eq!(x_in(&document, false), 1.5);
        assert_eq!(x_in(&document, true), 0.0);
    }

    #[test]
    fn copies_stand_beside_the_whole_group() {
        let mut document = Document::default();
        add_near(&mut document, [0.0; 2]);
        add_near(&mut document, [0.0; 2]);
        let ids: Vec<_> = document.object_ids().collect();
        let offset = document.offset_for_copies(&ids).unwrap();
        // The group is 2.5 m wide and 1 m deep, so there is room in front of it.
        assert_eq!(offset, [0.0, -1.5, 0.0]);
        assert_eq!(
            document.offset_for_copies(&[]),
            Err(CoreError::NothingSelected)
        );
        let missing = ObjectId(99);
        assert_eq!(
            document.offset_for_copies(&[missing]),
            Err(CoreError::ObjectNotFound(missing))
        );
    }
}
