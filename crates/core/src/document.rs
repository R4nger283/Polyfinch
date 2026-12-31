use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::ahead::Prepared;
use crate::cutting::Role;
use crate::edit::{Canvas, Edit};
use crate::error::CoreError;
use crate::evaluate::{Evaluated, Results};
use crate::file::FileError;
use crate::image::{Card, Image, ImageError};
use crate::material::{Material, MaterialId, Palette};
use crate::mesh::{Bounds, MeshData};
use crate::modifiers::{MAX_MODIFIERS, Modifier, ModifierProblem, StackedModifier};
use crate::relations::Group;
use crate::render::RenderBuffers;
use crate::shapes;
use crate::sharing::{Meshes, share_equal};
use crate::table::Table;
use crate::text::{self, Text};
use crate::transform::Transform;
use crate::unwrap::Layout;

/// In characters, for names given by the user or found in an imported file.
pub(crate) const MAX_NAME_LENGTH: usize = 100;

/// The window handles ids as JavaScript numbers, which are exact up to here.
pub(crate) const MAX_ID: u64 = 1 << 53;

// Exact in JavaScript up to 2^53, which a counter does not reach.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, type = "number"))]
pub struct ObjectId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, type = "number"))]
pub struct MeshId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, type = "number"))]
pub struct GroupId(pub u64);

/// Of a picture that cards show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, type = "number"))]
pub struct ImageId(pub u64);

/// What an object, a group or a material is called. The default name is a key, so that it follows the
/// language of the interface; the number tells equal names apart and is shown from 2 on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct ObjectName {
    /// i18n key of the default name, e.g. `shape.cube`.
    pub key: String,
    /// Given by the user; replaces the default name.
    pub custom: Option<String>,
    /// From 1. No two objects or groups show the same name with the same number, see
    /// [`Document::free_number`]; neither do two materials.
    pub number: u32,
}

impl ObjectName {
    /// Gets its number when it enters a document.
    pub(crate) fn new(key: &str, custom: Option<String>) -> Self {
        Self {
            key: key.to_owned(),
            custom,
            number: 1,
        }
    }

    fn is_possible(&self) -> bool {
        let fits = |text: &String| text.chars().count() <= MAX_NAME_LENGTH;
        self.number > 0 && fits(&self.key) && self.custom.as_ref().is_none_or(fits)
    }

    /// What people read, as far as the core knows it: default names depend on the language.
    fn shown(&self, number: u32) -> Result<String, (&str, u32)> {
        match &self.custom {
            Some(custom) if number > 1 => Ok(format!("{custom} {number}")),
            Some(custom) => Ok(custom.clone()),
            None => Err((&self.key, number)),
        }
    }
}

/// Something in the scene. It refers to its mesh by id, so that several objects can share one.
#[derive(Debug, Clone, PartialEq)]
pub struct Object {
    pub name: ObjectName,
    pub transform: Transform,
    pub visible: bool,
    /// The source: what is edited. For what is shown see [`Document::evaluated`].
    pub mesh: MeshId,
    /// Effects, calculated one after the other on top of the mesh. Never on a reference picture.
    pub modifiers: Vec<StackedModifier>,
    /// What the faces of the mesh are painted with. For what is shown see
    /// [`Document::palette_of`]. Always plain for a reference picture.
    pub palette: Palette,
    /// Makes it a reference picture; the mesh is then the flat card of [`Image::card`], which
    /// only other cards share.
    pub image: Option<Card>,
    /// It is not a part of the model, but cut out of what is solid in its group: see `cutting.rs`.
    /// Never a reference picture.
    pub hole: bool,
    /// The innermost group that it is in.
    pub group: Option<GroupId>,
    /// Moves, turns and stretches along with this object. Its own transform is in world space
    /// all the same.
    pub follows: Option<ObjectId>,
}

/// The whole scene as a value: cloning copies pointers, not geometry. The selection belongs to
/// it, so undo brings it back as well.
///
/// Every step of the history has one, so its tables share what is equal (`table.rs`). Their order
/// is fixed; the same steps always give the same result.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Document {
    objects: Table<ObjectId, Arc<Object>>,
    /// What is equal is in memory once (`sharing.rs`).
    meshes: Meshes,
    /// Never changed once they are here; no two are the same.
    images: Table<ImageId, Arc<Image>>,
    materials: Table<MaterialId, Arc<Material>>,
    groups: Table<GroupId, Arc<Group>>,
    selection: BTreeSet<ObjectId>,
    /// What is being edited; then it is the only selected object.
    edit: Option<Edit>,
    /// Follows from the objects and the meshes; see `evaluate.rs`.
    pub(crate) results: Results,
    /// Only while a command is carried out: what was calculated for it beforehand.
    pub(crate) ahead: Prepared,
    /// The same for painting: what is known of the object from the last movement of the brush.
    pub(crate) canvas: Canvas,
    /// Objects, meshes, pictures, materials and groups draw from one counter. Ids are never used
    /// twice within one history;
    /// undo takes the counter back too, so that repeating a command gives the same ids.
    last_id: u64,
}

/// What the window needs to know to list and draw an object.
// The TypeScript types are generated by `cargo test` (see `.cargo/config.toml`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct ObjectInfo {
    pub id: ObjectId,
    pub name: ObjectName,
    /// What is drawn. Objects with the same mesh id look the same.
    pub mesh_id: MeshId,
    /// Of all meshes that look like this one, whoever shows them, the one to draw for all: what
    /// is equal can be sent to the graphics card once and be drawn in one go.
    pub shape_id: MeshId,
    /// What is edited. Objects with the same source are linked copies: editing one edits all.
    /// The same as `mesh_id` as long as no effect is switched on and no hole cuts the object.
    pub source_id: MeshId,
    /// Bounds of the source, before the transform.
    pub source_min: [f32; 3],
    pub source_max: [f32; 3],
    /// How its surface has been laid out for a picture; not there if it has not. In a square the
    /// measures of a picture are shares of that square, otherwise they are metres.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub layout: Option<Layout>,
    /// What its faces are painted with, by their slots, also the edited ones: those of the source
    /// come first. Empty when everything is plain.
    pub materials: Palette,
    /// The effects, in the order in which they are applied.
    pub modifiers: Vec<ModifierInfo>,
    /// Only for a reference picture: which one, and how it is shown. Such an object is drawn as a
    /// card between `local_min` and `local_max` and counts no points, faces and triangles.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub image: Option<Card>,
    /// Only for a text: what it says, with the lengths that are measured in the scene. Gone as
    /// soon as something else has changed the shape.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub text: Option<Text>,
    /// Whether it is meant to be cut out of what is solid in its group.
    pub hole: bool,
    pub role: Role,
    /// Why not every hole in its group could be cut out of it, or that none of them touches it.
    pub uncut: Option<ModifierProblem>,
    pub transform: Transform,
    /// The rotation as degrees around the X, then the Y, then the Z axis of the world.
    pub degrees: [f32; 3],
    pub visible: bool,
    /// Whether it is drawn: not everything visible is, see [`Role::Tool`].
    pub seen: bool,
    pub selected: bool,
    /// The innermost group that it is in.
    pub group: Option<GroupId>,
    /// The object that it is attached to.
    pub follows: Option<ObjectId>,
    pub point_count: u32,
    pub face_count: u32,
    pub triangle_count: u32,
    /// Real measures in metres along the object's own axes; turning does not change them.
    pub size: [f32; 3],
    /// Bounds of the mesh itself, before the transform.
    pub local_min: [f32; 3],
    pub local_max: [f32; 3],
    /// World-space bounds in metres; somewhat too large for turned objects.
    pub bounds_min: [f32; 3],
    pub bounds_max: [f32; 3],
}

/// An effect of an object, with what is needed to offer sensible values for it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct ModifierInfo {
    pub modifier: Modifier,
    pub enabled: bool,
    /// Bounds of the mesh that it gets, before the transform of the object. It does not depend
    /// on the values of the effect itself.
    pub input_min: [f32; 3],
    pub input_max: [f32; 3],
    /// How many triangles that mesh has.
    pub input_triangles: u32,
    /// Why it does nothing at the moment, although it is switched on.
    pub problem: Option<ModifierProblem>,
}

/// What differs between two documents.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Difference {
    /// Added, removed or changed, including their geometry and their place in the selection.
    pub objects: Vec<ObjectId>,
    /// Added, removed or changed geometry, as it is edited.
    pub meshes: Vec<MeshId>,
    /// The same for what effects made of it.
    pub results: Vec<MeshId>,
    /// Added or removed pictures.
    pub images: Vec<ImageId>,
    /// Added, removed or changed materials. Painting changes the object, not the material.
    pub materials: Vec<MaterialId>,
    /// Added, removed or changed. Entering or leaving a group changes the object, not the group.
    pub groups: Vec<GroupId>,
}

impl Difference {
    pub fn is_empty(&self) -> bool {
        // Results do not change by themselves. In the window they may come later; whoever must
        // not be misled by that asks for `Document::is_as`.
        self.objects.is_empty()
            && self.meshes.is_empty()
            && self.images.is_empty()
            && self.materials.is_empty()
            && self.groups.is_empty()
    }
}

/// What a document is made of, before anything about it has been checked.
#[derive(Default)]
pub(crate) struct Blocks {
    pub objects: Vec<(ObjectId, Arc<Object>)>,
    pub groups: Vec<(GroupId, Arc<Group>)>,
    pub meshes: Vec<(MeshId, Arc<MeshData>)>,
    pub images: Vec<(ImageId, Arc<Image>)>,
    pub materials: Vec<(MaterialId, Arc<Material>)>,
}

impl Document {
    /// The scene a new user sees: one cube of 1 m on the ground.
    pub fn with_starting_cube() -> Result<Self, CoreError> {
        Self::with_cube(1.0)
    }

    /// One cube on the ground and nothing else. `size` is the length of its edges in metres.
    pub fn with_cube(size: f32) -> Result<Self, CoreError> {
        let mut document = Self::default();
        document.add_mesh_object("shape.cube", shapes::cube(size)?, Transform::default());
        Ok(document)
    }

    /// Swaps everything for one 10 m grid; only for measuring large meshes.
    /// Ids continue from the old document, so a viewer cannot mistake the grid for the cube.
    pub fn replace_with_test_grid(&mut self, segments: u32) -> Result<ObjectId, CoreError> {
        let grid = shapes::plane_grid(10.0, segments)?;
        self.objects.clear();
        self.meshes.clear();
        self.images.clear();
        self.materials.clear();
        self.groups.clear();
        self.selection.clear();
        self.edit = None;
        self.results = Results::default();
        Ok(self.add_mesh_object("shape.plane", grid, Transform::default()))
    }

    pub fn add_mesh_object(
        &mut self,
        name_key: &str,
        mesh: MeshData,
        transform: Transform,
    ) -> ObjectId {
        let mesh = self.add_mesh(Arc::new(mesh));
        self.add_object(Object {
            name: ObjectName::new(name_key, None),
            transform,
            visible: true,
            mesh,
            modifiers: vec![],
            palette: Palette::default(),
            image: None,
            hole: false,
            group: None,
            follows: None,
        })
    }

    /// Puts a document together from parts that were stored and may have been damaged since.
    /// The same parts give back the same document, bit for bit. What effects make of it is still
    /// to be calculated: [`Document::refresh_results`].
    pub(crate) fn assemble(
        blocks: Blocks,
        selection: Vec<ObjectId>,
        edit: Option<Edit>,
        last_id: u64,
    ) -> Result<Self, FileError> {
        let mut document = Self {
            last_id,
            ..Self::default()
        };
        if last_id > MAX_ID {
            return Err(FileError::WrongId { id: last_id });
        }
        let mut used = BTreeSet::new();
        let mut take_id = |id: u64| match id {
            0 => Err(FileError::WrongId { id }),
            _ if id > last_id => Err(FileError::WrongId { id }),
            _ if !used.insert(id) => Err(FileError::DuplicateId { id }),
            _ => Ok(()),
        };

        for (id, mesh) in blocks.meshes {
            take_id(id.0)?;
            document.meshes.insert(id, mesh);
        }
        for (id, image) in blocks.images {
            take_id(id.0)?;
            document.images.insert(id, image);
        }
        for (id, material) in blocks.materials {
            take_id(id.0)?;
            if !material.name.is_possible() || material.look.checked().is_err() {
                return Err(FileError::ImpossibleMaterial { id: id.0 });
            }
            let textures = material.look.texture.iter();
            let mut images = textures.flat_map(|texture| texture.images());
            if let Some(image) = images.find(|image| !document.images.contains_key(image)) {
                return Err(FileError::WrongId { id: image.0 });
            }
            document.materials.insert(id, material);
        }
        for (id, group) in blocks.groups {
            take_id(id.0)?;
            if !group.name.is_possible() {
                return Err(FileError::ImpossibleObject { id: id.0 });
            }
            document.groups.insert(id, group);
        }
        for (id, mut object) in blocks.objects {
            take_id(id.0)?;
            let mesh = document.meshes.get(&object.mesh);
            let mesh = mesh.ok_or(FileError::WrongId { id: object.mesh.0 })?;
            let is_missing = |id: &MaterialId| !document.materials.contains_key(id);
            if let Some(id) = object.palette.materials().find(is_missing) {
                return Err(FileError::WrongId { id: id.0 });
            }
            let impossible = FileError::ImpossibleObject { id: id.0 };
            if !object.name.is_possible()
                || !has_possible_modifiers(&object)
                || !object.palette.fits(mesh)
            {
                return Err(impossible);
            }
            let transform = object.transform.restored().map_err(|_| impossible)?;
            if transform != object.transform {
                Arc::make_mut(&mut object).transform = transform;
            }
            document.objects.insert(id, object);
        }
        document.check_cards()?;
        document.untie_circles();
        document.check_relations()?;
        // Geometry that nothing shows would only cost memory from now on.
        document.drop_unused();
        document.share_meshes(&Meshes::default());
        for id in selection {
            if !document.objects.contains_key(&id) {
                return Err(FileError::WrongId { id: id.0 });
            }
            document.selection.insert(id);
        }
        if let Some(edit) = edit {
            let id = edit.object;
            let mesh = document.object(id).and_then(|it| document.mesh(it.mesh));
            let is_only_one = document.selection.iter().eq([&id]);
            if !is_only_one
                || document.is_card(id)
                || !mesh.is_ok_and(|mesh| edit.elements.fit(mesh))
            {
                return Err(FileError::WrongId { id: id.0 });
            }
            document.edit = Some(edit);
        }
        Ok(document)
    }

    /// Every card shows a picture that is there, with possible values and on its own geometry.
    fn check_cards(&self) -> Result<(), FileError> {
        let mut cards = BTreeMap::new();
        for (id, object) in self.objects.iter() {
            let Some(card) = object.image else {
                continue;
            };
            let wrong = FileError::WrongId { id: card.image.0 };
            let image = self.images.get(&card.image).ok_or(wrong)?;
            cards.insert(object.mesh, card.image);
            let mesh = self.meshes.get(&object.mesh);
            let fits = |shape: MeshData| mesh.is_some_and(|mesh| **mesh == shape);
            let is_painted = !object.palette.is_plain();
            if card.look.checked().is_err() || is_painted || !image.card().is_ok_and(fits) {
                return Err(FileError::ImpossibleObject { id: id.0 });
            }
        }
        // Editing an object would bend the cards that share its geometry.
        let mut solid = self.objects.iter().filter(|(_, it)| it.image.is_none());
        match solid.find(|(_, object)| cards.contains_key(&object.mesh)) {
            Some((id, _)) => Err(FileError::ImpossibleObject { id: id.0 }),
            None => Ok(()),
        }
    }

    /// Names, groups and followers of parts that were put together.
    fn check_relations(&self) -> Result<(), FileError> {
        let mut names = BTreeSet::new();
        let objects = self.objects.iter().map(|(id, object)| (id.0, &object.name));
        let groups = self.groups.iter().map(|(id, group)| (id.0, &group.name));
        for (id, name) in objects.chain(groups) {
            if !names.insert(name.shown(name.number)) {
                return Err(FileError::ImpossibleObject { id });
            }
        }
        let mut names = BTreeSet::new();
        for (id, material) in self.materials.iter() {
            let name = &material.name;
            if !names.insert(name.shown(name.number)) {
                return Err(FileError::ImpossibleMaterial { id: id.0 });
            }
        }
        let parents = self.groups.values().map(|group| group.parent);
        let around = self.objects.values().map(|object| object.group);
        let followed = self.objects.values().map(|object| object.follows);
        for id in parents.chain(around).flatten() {
            self.group(id)
                .map_err(|_| FileError::WrongId { id: id.0 })?;
        }
        let steps = self.objects.values().flat_map(|object| &object.modifiers);
        let partners = steps.filter_map(|step| step.modifier.partner());
        for id in partners.clone() {
            if self.is_card(id) {
                return Err(FileError::ImpossibleObject { id: id.0 });
            }
        }
        for id in followed.flatten().chain(partners) {
            self.object(id)
                .map_err(|_| FileError::WrongId { id: id.0 })?;
        }
        match self.has_no_circles() {
            true => Ok(()),
            false => Err(FileError::GoesInCircles),
        }
    }

    pub(crate) fn add_mesh(&mut self, mesh: Arc<MeshData>) -> MeshId {
        let id = MeshId(self.next_id());
        self.meshes.insert(id, mesh);
        id
    }

    /// Answers with the one that is there already if it is the same picture.
    pub(crate) fn add_image(&mut self, image: Arc<Image>) -> ImageId {
        let known = self.images.iter().find(|(_, known)| ***known == *image);
        if let Some((&id, _)) = known {
            return id;
        }
        let id = ImageId(self.next_id());
        self.images.insert(id, image);
        id
    }

    /// Numbers the name if another material has it.
    pub(crate) fn add_material(&mut self, mut material: Material) -> MaterialId {
        material.name.number = self.free_material_number(&material.name, None);
        let id = MaterialId(self.next_id());
        self.materials.insert(id, Arc::new(material));
        id
    }

    /// Whoever has it needs another one first, see [`Document::remove_material`].
    pub(crate) fn forget_material(&mut self, id: MaterialId) {
        self.materials.retain(|other, _| *other != id);
    }

    /// Numbers the name if it is taken. Cuts one that is too long, which comes from an imported
    /// file; commands refuse it before.
    pub(crate) fn add_object(&mut self, mut object: Object) -> ObjectId {
        if let Some(name) = &mut object.name.custom
            && let Some((end, _)) = name.char_indices().nth(MAX_NAME_LENGTH)
        {
            name.truncate(end);
        }
        object.name.number = self.free_number(&object.name, None);
        let id = ObjectId(self.next_id());
        self.objects.insert(id, Arc::new(object));
        id
    }

    /// Adds many at once and numbers their names like [`add_object`](Self::add_object), which
    /// would look at every name in the scene for every single object.
    pub(crate) fn add_objects(&mut self, objects: Vec<Object>) -> BTreeSet<ObjectId> {
        let numbers = self.free_numbers(objects.iter().map(|object| &object.name));
        let mut ids = BTreeSet::new();
        for (mut object, number) in objects.into_iter().zip(numbers) {
            object.name.number = number;
            let id = ObjectId(self.next_id());
            self.objects.insert(id, Arc::new(object));
            ids.insert(id);
        }
        ids
    }

    /// What objects and groups are called, with the id of each.
    fn names(&self) -> impl Iterator<Item = (u64, &ObjectName)> {
        let objects = self.objects.iter().map(|(id, object)| (id.0, &object.name));
        objects.chain(self.groups.iter().map(|(id, group)| (id.0, &group.name)))
    }

    /// For names that are given out in this order.
    fn free_numbers<'a>(&'a self, names: impl Iterator<Item = &'a ObjectName>) -> Vec<u32> {
        let mut taken: BTreeSet<_> = self
            .names()
            .map(|(_, name)| name.shown(name.number))
            .collect();
        // Every number below was taken when the same name came by before.
        let mut next: BTreeMap<_, u32> = BTreeMap::new();
        let mut numbers = Vec::new();
        for name in names {
            let next = next.entry(name.shown(1)).or_insert(1);
            while !taken.insert(name.shown(*next)) {
                *next += 1;
            }
            numbers.push(*next);
        }
        numbers
    }

    /// The lowest number with which the name is unique in the scene. A second "Table" becomes
    /// "Table 2", and "Table 3" if somebody typed "Table 2" as the whole name of another object.
    /// So a shown name always means one thing; nothing is refused because its name is taken.
    /// `except` is the object or group that is being named.
    pub(crate) fn free_number(&self, name: &ObjectName, except: Option<u64>) -> u32 {
        lowest_free_number(name, self.names(), except)
    }

    /// The same among materials: "Red" can be a lamp and its colour.
    pub(crate) fn free_material_number(
        &self,
        name: &ObjectName,
        except: Option<MaterialId>,
    ) -> u32 {
        let names = self.materials.iter().map(|(id, it)| (id.0, &it.name));
        lowest_free_number(name, names, except.map(|id| id.0))
    }

    /// Also removes geometry and groups that nobody needs any more. What was attached to one of
    /// them stays where it is, and an effect that needed one of them waits for another one.
    pub(crate) fn remove_objects(&mut self, ids: &BTreeSet<ObjectId>) {
        let is_gone = |id: &ObjectId| ids.contains(id);
        self.objects.retain(|id, _| !is_gone(id));
        let hangs = |object: &Object| object.follows.as_ref().is_some_and(is_gone);
        let lost = |step: &StackedModifier| step.modifier.partner().as_ref().is_some_and(is_gone);
        let touched = self.objects.iter();
        let touched = touched.filter(|(_, it)| hangs(it) || it.modifiers.iter().any(lost));
        let touched: Vec<_> = touched.map(|(&id, _)| id).collect();
        for id in touched {
            let Some(object) = self.objects.get_mut(&id).map(Arc::make_mut) else {
                continue;
            };
            if hangs(object) {
                object.follows = None;
            }
            for step in object.modifiers.iter_mut().filter(|step| lost(step)) {
                step.modifier.set_partner(None);
            }
        }
        self.selection.retain(|id| !is_gone(id));
        self.end_edit_unless_selected();
        self.drop_unused();
    }

    pub(crate) fn keep_only(&mut self, ids: &BTreeSet<ObjectId>) {
        let others = self.object_ids().filter(|id| !ids.contains(id)).collect();
        self.remove_objects(&others);
    }

    /// For whoever takes the geometry, the picture or the group away from an object.
    pub(crate) fn drop_unused(&mut self) {
        let in_use: BTreeSet<_> = self.objects.values().map(|object| object.mesh).collect();
        self.meshes.retain(|id, _| in_use.contains(id));
        self.drop_unused_images();
        self.drop_empty_groups();
    }

    pub(crate) fn drop_unused_images(&mut self) {
        if !self.images.is_empty() {
            let in_use = self.images_in_use();
            self.images.retain(|id, _| in_use.contains(id));
        }
    }

    pub(crate) fn drop_empty_groups(&mut self) {
        let in_use = self.members();
        self.groups.retain(|id, _| in_use.contains_key(id));
    }

    /// Numbers the name if it is taken.
    pub(crate) fn add_group(&mut self, mut group: Group) -> GroupId {
        group.name.number = self.free_number(&group.name, None);
        let id = GroupId(self.next_id());
        self.groups.insert(id, Arc::new(group));
        id
    }

    pub fn group(&self, id: GroupId) -> Result<&Arc<Group>, CoreError> {
        self.groups.get(&id).ok_or(CoreError::GroupNotFound(id))
    }

    pub(crate) fn group_mut(&mut self, id: GroupId) -> Result<&mut Group, CoreError> {
        let group = self.groups.get_mut(&id);
        Ok(Arc::make_mut(group.ok_or(CoreError::GroupNotFound(id))?))
    }

    pub fn material(&self, id: MaterialId) -> Result<&Arc<Material>, CoreError> {
        let material = self.materials.get(&id);
        material.ok_or(CoreError::MaterialNotFound(id))
    }

    pub(crate) fn material_mut(&mut self, id: MaterialId) -> Result<&mut Material, CoreError> {
        let material = self.materials.get_mut(&id);
        Ok(Arc::make_mut(
            material.ok_or(CoreError::MaterialNotFound(id))?,
        ))
    }

    /// Oldest first.
    pub fn materials(&self) -> impl Iterator<Item = (MaterialId, &Arc<Material>)> {
        self.materials.iter().map(|(&id, material)| (id, material))
    }

    pub(crate) fn groups(&self) -> impl Iterator<Item = (GroupId, &Arc<Group>)> {
        self.groups.iter().map(|(&id, group)| (id, group))
    }

    fn next_id(&mut self) -> u64 {
        self.last_id += 1;
        self.last_id
    }

    pub fn object(&self, id: ObjectId) -> Result<&Arc<Object>, CoreError> {
        self.objects.get(&id).ok_or(CoreError::ObjectNotFound(id))
    }

    pub(crate) fn object_mut(&mut self, id: ObjectId) -> Result<&mut Object, CoreError> {
        let object = self.objects.get_mut(&id);
        Ok(Arc::make_mut(object.ok_or(CoreError::ObjectNotFound(id))?))
    }

    /// What an object looks like.
    pub fn mesh_of(&self, id: ObjectId) -> Result<&Arc<MeshData>, CoreError> {
        Ok(self.evaluated(id)?.mesh)
    }

    /// The picture of a card, with its bytes.
    pub fn image(&self, id: ImageId) -> Result<&Arc<Image>, CoreError> {
        let missing = CoreError::Image(ImageError::NotFound { id });
        self.images.get(&id).ok_or(missing)
    }

    pub(crate) fn images(&self) -> impl Iterator<Item = (ImageId, &Arc<Image>)> {
        self.images.iter().map(|(&id, image)| (id, image))
    }

    /// The geometry that is edited; for what is shown see [`Document::evaluated`].
    pub fn mesh(&self, id: MeshId) -> Result<&Arc<MeshData>, CoreError> {
        self.meshes.get(&id).ok_or(CoreError::MeshNotFound(id))
    }

    /// The real extent in the world, also of a turned object; `None` without any points.
    pub fn exact_bounds(&self, id: ObjectId) -> Result<Option<Bounds>, CoreError> {
        let transform = self.object(id)?.transform;
        let mesh = self.mesh_of(id)?;
        let points = mesh.points().iter().map(|&point| transform.apply(point));
        Ok(points.fold(None, |all: Option<Bounds>, point| {
            Some(all.map_or(Bounds::around(point), |all| all.including(point)))
        }))
    }

    /// In the object's own space; the viewer applies the transform.
    pub fn render_buffers(&self, id: MeshId) -> Result<RenderBuffers, CoreError> {
        Ok(RenderBuffers::from_mesh(self.evaluated_mesh(id)?.mesh))
    }

    /// Oldest first.
    pub fn object_ids(&self) -> impl Iterator<Item = ObjectId> + '_ {
        self.objects.keys().copied()
    }

    pub(crate) fn objects(&self) -> impl Iterator<Item = (ObjectId, &Arc<Object>)> {
        self.objects.iter().map(|(&id, object)| (id, object))
    }

    pub(crate) fn all_meshes(&self) -> &Meshes {
        &self.meshes
    }

    /// `before`: as it was when all that is equal shared its memory.
    pub(crate) fn share_meshes(&mut self, before: &Meshes) {
        share_equal(&mut self.meshes, before);
    }

    pub(crate) fn meshes(&self) -> impl Iterator<Item = (MeshId, &Arc<MeshData>)> {
        self.meshes.iter().map(|(&id, mesh)| (id, mesh))
    }

    /// The highest id given out so far.
    pub(crate) fn last_id(&self) -> u64 {
        self.last_id
    }

    pub(crate) fn visible_objects(&self) -> impl Iterator<Item = (ObjectId, &Object)> {
        let all = self.objects.iter().map(|(&id, object)| (id, &**object));
        all.filter(|(_, object)| object.visible)
    }

    pub fn selection(&self) -> &BTreeSet<ObjectId> {
        &self.selection
    }

    pub(crate) fn select(&mut self, ids: BTreeSet<ObjectId>) {
        self.selection = ids;
        self.end_edit_unless_selected();
    }

    pub(crate) fn deselect(&mut self, id: ObjectId) {
        self.selection.remove(&id);
        self.end_edit_unless_selected();
    }

    fn end_edit_unless_selected(&mut self) {
        let object = self.edit.as_ref().map(|edit| edit.object);
        if object.is_some_and(|object| !self.selection.iter().eq([&object])) {
            self.edit = None;
        }
    }

    /// The object that is being edited, with its selected parts.
    pub fn edit(&self) -> Option<&Edit> {
        self.edit.as_ref()
    }

    /// The object must be the only selected one.
    pub(crate) fn set_edit(&mut self, edit: Option<Edit>) {
        self.edit = edit;
        self.end_edit_unless_selected();
    }

    pub(crate) fn replace_mesh(&mut self, id: MeshId, mesh: Arc<MeshData>) {
        self.meshes.insert(id, mesh);
    }

    /// Every object, oldest first.
    pub fn object_infos(&self) -> Result<Vec<ObjectInfo>, CoreError> {
        let roles = self.roles();
        let seen: BTreeSet<_> = self.seen_objects().map(|(id, _)| id).collect();
        let shapes = self.shapes();
        let info = |(&id, object): (&ObjectId, &Arc<Object>)| {
            let Evaluated { id: mesh_id, mesh } = self.evaluated(id)?;
            let local = mesh.bounds().unwrap_or_default();
            let edited = self.mesh(object.mesh)?;
            let source = edited.bounds().unwrap_or_default();
            let bounds = object.transform.apply_to_bounds(local);
            let size = local.size();
            let count = |count: usize| match object.image {
                Some(_) => 0,
                None => count as u32,
            };
            let reports = self.modifier_reports(id)?;
            let modifiers = object.modifiers.iter().zip(reports);
            let modifiers = modifiers.map(|(step, report)| ModifierInfo {
                modifier: step.modifier,
                enabled: step.enabled,
                input_min: report.input.min,
                input_max: report.input.max,
                input_triangles: report.triangles,
                problem: report.problem,
            });
            // The casts cannot cut anything off: `MeshData` refuses more than u32::MAX items.
            Ok(ObjectInfo {
                id,
                name: object.name.clone(),
                mesh_id,
                shape_id: shapes.get(&Arc::as_ptr(mesh)).copied().unwrap_or(mesh_id),
                source_id: object.mesh,
                source_min: source.min,
                source_max: source.max,
                layout: edited.laid().map(|laid| laid.layout),
                materials: self.palette_of(id)?.clone(),
                modifiers: modifiers.collect(),
                image: object.image,
                text: text::text_of(self, id),
                hole: object.hole,
                role: roles.get(&id).copied().unwrap_or(Role::Solid),
                uncut: self.hole_problem(id),
                transform: object.transform,
                degrees: object.transform.degrees(),
                visible: object.visible,
                seen: seen.contains(&id),
                selected: self.selection.contains(&id),
                group: object.group,
                follows: object.follows,
                point_count: count(mesh.point_count()),
                face_count: count(mesh.face_count()),
                triangle_count: count(mesh.triangle_count()),
                size: std::array::from_fn(|axis| size[axis] * object.transform.scale[axis]),
                local_min: local.min,
                local_max: local.max,
                bounds_min: bounds.min,
                bounds_max: bounds.max,
            })
        };
        self.objects.iter().map(info).collect()
    }

    /// Compares by pointer first, so unchanged geometry costs nothing however large it is.
    pub fn difference(&self, other: &Self) -> Difference {
        let objects = self.objects.changed_keys(&other.objects, |a, b| a == b);
        let selection = self.selection.symmetric_difference(&other.selection);
        let mut objects: BTreeSet<_> = objects.into_iter().chain(selection.copied()).collect();
        if self.edit != other.edit {
            let edited = [&self.edit, &other.edit].into_iter().flatten();
            objects.extend(edited.map(|edit| edit.object));
        }
        // Its measures changed with its geometry.
        let meshes = self.meshes.changed_keys(&other.meshes, |_, _| false);
        if !meshes.is_empty() {
            let shown = self.objects.iter().chain(other.objects.iter());
            let changed = shown.filter(|(_, it)| meshes.binary_search(&it.mesh).is_ok());
            objects.extend(changed.map(|(id, _)| *id));
        }
        let (results, shown) = self.results.difference(&other.results);
        objects.extend(shown);
        // What an object is there for depends on others.
        objects.extend(self.tools().symmetric_difference(&other.tools()));
        Difference {
            objects: objects.into_iter().collect(),
            meshes,
            results,
            images: self.images.changed_keys(&other.images, |a, b| a == b),
            materials: self.materials.changed_keys(&other.materials, |a, b| a == b),
            groups: self.groups.changed_keys(&other.groups, |a, b| a == b),
        }
    }

    /// Whether nothing differs, except for results that have come in the meantime.
    pub(crate) fn is_as(&self, other: &Self) -> bool {
        // A mesh that was made anew is a difference, also when it is equal.
        self.selection == other.selection
            && self.edit == other.edit
            && self.is_like(other, |_, _| false)
    }

    /// Whether there is nothing new to save compared with `other`: what is selected does not
    /// count. Cheap, because it compares pointers first like [`difference`]. Only meshes that were
    /// made anew are read, up to the first number that differs: whether an equal one is the same in
    /// memory depends on who has calculated it, the window or somebody in the background.
    ///
    /// [`difference`]: Document::difference
    pub(crate) fn same_model(&self, other: &Self) -> bool {
        self.is_like(other, |a, b| a == b)
    }

    fn is_like(&self, other: &Self, is_same: impl Fn(&MeshData, &MeshData) -> bool) -> bool {
        self.objects.is_same(&other.objects, |a, b| a == b)
            && self.meshes.is_same(&other.meshes, is_same)
            && self.images.is_same(&other.images, |a, b| a == b)
            && self.materials.is_same(&other.materials, |a, b| a == b)
            && self.groups.is_same(&other.groups, |a, b| a == b)
    }

    /// Bytes of geometry and pictures that this document keeps alive and `other` does not.
    /// Results of effects do not count: when they are there depends on the computer.
    pub(crate) fn bytes_beyond(&self, other: &Self) -> usize {
        let changed = self.meshes.changed_keys(&other.meshes, |_, _| false);
        let size = |id: &MeshId| {
            let other = other.meshes.get(id).map(Arc::as_ref);
            let own = self.meshes.get(id);
            own.map_or(0, |mesh| mesh.bytes_beyond(other))
        };
        let gone = |(id, _): &(&ImageId, &Arc<Image>)| !other.images.contains_key(id);
        let images = self.images.iter().filter(gone);
        let images: usize = images.map(|(_, image)| image.bytes().len()).sum();
        changed.iter().map(size).sum::<usize>() + images
    }
}

/// The lowest number with which the name is none of these, `except` left aside.
fn lowest_free_number<'a>(
    name: &ObjectName,
    others: impl Iterator<Item = (u64, &'a ObjectName)>,
    except: Option<u64>,
) -> u32 {
    let others = others.filter(|&(id, _)| Some(id) != except);
    let taken: BTreeSet<_> = others.map(|(_, other)| other.shown(other.number)).collect();
    (1..)
        .find(|&number| !taken.contains(&name.shown(number)))
        .unwrap_or(1)
}

fn has_possible_modifiers(object: &Object) -> bool {
    let modifiers = &object.modifiers;
    let has_room = modifiers.len() <= MAX_MODIFIERS;
    let is_card = object.image.is_some();
    let are_possible = modifiers.iter().all(|it| it.modifier.checked().is_ok());
    let is_plain = modifiers.is_empty() && !object.hole;
    has_room && are_possible && (is_plain || !is_card)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_with_one_cube_on_the_ground() {
        let infos = Document::with_starting_cube()
            .unwrap()
            .object_infos()
            .unwrap();
        let [cube] = &infos[..] else {
            panic!("expected one object, got {infos:?}");
        };
        assert_eq!(cube.name.key, "shape.cube");
        assert_eq!(cube.size, [1.0; 3]);
        assert_eq!(
            (cube.point_count, cube.face_count, cube.triangle_count),
            (8, 6, 12)
        );
        assert_eq!(cube.bounds_min, [-0.5, -0.5, 0.0]);
        assert_eq!(cube.bounds_max, [0.5, 0.5, 1.0]);
    }

    #[test]
    fn object_info_survives_json() {
        let infos = Document::with_starting_cube()
            .unwrap()
            .object_infos()
            .unwrap();
        let json = serde_json::to_string(&infos).unwrap();
        assert!(json.contains(r#""key":"shape.cube""#), "{json}");
        let back: Vec<ObjectInfo> = serde_json::from_str(&json).unwrap();
        assert_eq!(back, infos);
    }

    #[test]
    fn unknown_objects_are_reported() {
        let document = Document::with_starting_cube().unwrap();
        let (object, mesh) = (ObjectId(99), MeshId(99));
        assert_eq!(
            document.object(object),
            Err(CoreError::ObjectNotFound(object))
        );
        assert_eq!(
            document.render_buffers(mesh),
            Err(CoreError::MeshNotFound(mesh))
        );
    }

    #[test]
    fn a_clone_shares_blocks_and_is_independent() {
        let original = Document::with_starting_cube().unwrap();
        let id = original.object_infos().unwrap()[0].id;
        let mut copy = original.clone();
        assert!(Arc::ptr_eq(
            original.mesh_of(id).unwrap(),
            copy.mesh_of(id).unwrap()
        ));
        copy.replace_with_test_grid(2).unwrap();
        assert_eq!(original, Document::with_starting_cube().unwrap());
    }

    #[test]
    fn the_test_grid_replaces_everything_under_a_new_id() {
        let mut document = Document::with_starting_cube().unwrap();
        let cube = document.object_infos().unwrap()[0].id;
        let grid = document.replace_with_test_grid(4).unwrap();
        assert_ne!(grid, cube);
        let infos = document.object_infos().unwrap();
        assert_eq!(infos.len(), 1);
        assert_eq!((infos[0].id, infos[0].triangle_count), (grid, 32));
    }

    #[test]
    fn a_refused_test_grid_leaves_the_document_alone() {
        let mut document = Document::with_starting_cube().unwrap();
        let before = document.clone();
        assert!(document.replace_with_test_grid(0).is_err());
        assert_eq!(document, before);
    }
}
