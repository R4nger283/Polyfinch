//! Turns whatever a file lists into valid meshes and objects. Every reader builds on this, so
//! limits, cleaning and naming are the same for all formats.

use std::collections::{BTreeMap, HashMap};

use glam::{DMat3, DVec3, Vec3};

use crate::coat::Coat;
use crate::command::{ImportedMaterial, ImportedObject};
use crate::document::{ImageId, MAX_NAME_LENGTH};
use crate::edit::{Faces, Topology, plain};
use crate::image::{Image, ImageBytes};
use crate::io::Progress;
use crate::io::finish::{PLAIN_COLOR, is_only_a_color, within};
use crate::io::paint::Colored;
use crate::io::pictures::incoming;
use crate::io::problem::{ImportError, Loss};
use crate::io::space::{Space, to_f32, to_f64};
use crate::material::{Color, MaterialLook};
use crate::mesh::{Bounds, Look, MeshData, MeshError};
use crate::render::{face_normal, face_normals, looks_sharp};
use crate::shapes::SIZE_RANGE;
use crate::texture::Maps;
use crate::transform::Transform;
use crate::triangulate::triangulate;
use crate::unwrap::{Laid, Layout};

/// Drawing this many triangles takes 400 MB of buffers. More could exhaust WASM memory, and a
/// failed allocation ends the whole session instead of returning an error.
pub(super) const MAX_TRIANGLES: usize = 5_000_000;

/// Each object is drawn on its own; far below this number the window already gets slow.
pub(crate) const MAX_OBJECTS: usize = 10_000;

/// Naming one takes a look at all others.
pub(crate) const MAX_MATERIALS: usize = 1_000;

/// All pictures of a file together, in bytes. They stay in the memory and in every saved project.
const MAX_PICTURE_BYTES: usize = 256 << 20;

/// Cutting an outline into triangles takes the square of its corners: half a second here.
const MAX_FACE_CORNERS: usize = 10_000;

/// A normal of which the file says nothing.
pub(super) const NO_NORMAL: Vec3 = Vec3::NAN;

/// A place in a picture of which the file says nothing.
pub(super) const NO_PLACE: [f32; 2] = [f32::NAN; 2];

/// Files have only a few digits, and some programs write the normal of every corner again. The
/// square of the distance; it stands for 0.06 degrees.
const SAME_NORMAL: f32 = 1e-6;

/// How many lines or faces go by between two messages about the progress.
const PROGRESS_STEP: usize = 1 << 15;

/// What has been read so far.
pub(super) struct Draft<'a> {
    pub space: Space,
    pub meshes: Vec<MeshData>,
    pub objects: Vec<ImportedObject>,
    pub materials: Vec<ImportedMaterial>,
    /// Those on the materials, which mention them by their number here.
    pub images: Vec<ImageBytes>,
    pub losses: BTreeMap<Loss, u32>,
    /// The text of the files that belong to this one.
    pub companions: &'a [String],
    /// Whether the objects are parts of one thing.
    pub is_one: bool,
    /// Whether the file says where things stand.
    pub is_placed: bool,
    default_name: String,
    triangles_left: usize,
    material_numbers: HashMap<MaterialKey, u32>,
    progress: Progress<'a>,
}

/// The name of a material and the bits of its look.
type MaterialKey = (
    String,
    Color,
    [u32; 4],
    Option<Color>,
    Option<(ImageId, Maps, [u32; 5])>,
);

impl<'a> Draft<'a> {
    pub fn new(space: Space, default_name: &str, progress: Progress<'a>) -> Self {
        Self {
            space,
            meshes: Vec::new(),
            objects: Vec::new(),
            materials: Vec::new(),
            images: Vec::new(),
            losses: BTreeMap::new(),
            companions: &[],
            is_one: false,
            is_placed: true,
            default_name: clean_name(default_name),
            triangles_left: MAX_TRIANGLES,
            material_numbers: HashMap::new(),
            progress,
        }
    }

    /// The name of the group that they come in, if any.
    pub fn group(&self) -> Option<String> {
        (self.is_one && self.objects.len() > 1).then(|| self.default_name.clone())
    }

    /// To be called for every line or face with its number. `done` of `all` in any measure;
    /// putting the mesh together afterwards takes about as long as the last fifth.
    pub fn tell(&self, number: usize, done: usize, all: usize) {
        if number.is_multiple_of(PROGRESS_STEP) && all > 0 {
            (self.progress)(0.8 * (done as f32 / all as f32).min(1.0));
        }
    }

    pub fn triangles_taken(&self) -> usize {
        MAX_TRIANGLES - self.triangles_left
    }

    pub fn lose(&mut self, loss: Loss, count: usize) {
        if count > 0 {
            let total = self.losses.entry(loss).or_default();
            *total = total.saturating_add(u32::try_from(count).unwrap_or(u32::MAX));
        }
    }

    /// To be called before reading or copying that many triangles, also when they may turn out to
    /// be unusable: a small file can ask for the same ones again and again.
    pub fn take_triangles(&mut self, count: usize) -> Result<(), ImportError> {
        self.triangles_left = self
            .triangles_left
            .checked_sub(count)
            .ok_or(ImportError::TooDetailed { max: MAX_TRIANGLES })?;
        Ok(())
    }

    /// For text, where points come before anybody knows what they are for. More of them than the
    /// allowed triangles could use would only fill the memory.
    pub fn check_point_count(count: usize) -> Result<(), ImportError> {
        if count > 3 * MAX_TRIANGLES {
            return Err(ImportError::TooDetailed { max: MAX_TRIANGLES });
        }
        Ok(())
    }

    /// Adds a mesh in the axes of the core. `None` when there is nothing to see: no face, or
    /// all points on one spot.
    pub fn add_mesh(&mut self, mesh: MeshData) -> Option<u32> {
        let is_visible = |bounds: Bounds| bounds.size().iter().any(|&side| side > 0.0);
        if mesh.face_count() == 0 || !mesh.bounds().is_some_and(is_visible) {
            return None;
        }
        self.meshes.push(mesh);
        Some(self.meshes.len() as u32 - 1)
    }

    /// The number of a material. It is there once however often the file lists it. `None` if there
    /// are too many: then what has it stays plain.
    pub fn add_material(&mut self, name: &str, look: MaterialLook) -> Option<u32> {
        let name = match clean_name(name) {
            name if is_only_a_color(&name) => String::new(),
            name => name,
        };
        let within = |value: f32, most: f32| within(value.into(), most.into()) as f32;
        let look = MaterialLook {
            metallic: within(look.metallic, 1.0),
            roughness: within(look.roughness, 1.0),
            glow: within(look.glow, 100.0),
            transparency: within(look.transparency, 1.0),
            ..look
        };
        let numbers = [look.metallic, look.roughness, look.glow, look.transparency];
        let picture = look.texture.map(|texture| {
            let ([width, height], [x, y]) = (texture.size, texture.shift);
            let place = [width, height, texture.turn, x, y].map(f32::to_bits);
            (texture.image, texture.maps, place)
        });
        let numbers = numbers.map(f32::to_bits);
        let key = (name, look.color, numbers, look.glow_color, picture);
        if let Some(&known) = self.material_numbers.get(&key) {
            return Some(known);
        }
        if self.materials.len() >= MAX_MATERIALS {
            self.lose(Loss::Materials, 1);
            return None;
        }
        let number = self.materials.len() as u32;
        self.materials.push(ImportedMaterial {
            name: key.0.clone(),
            look,
        });
        self.material_numbers.insert(key, number);
        Some(number)
    }

    /// The same material in another colour. What has none and looks as if it had none stays plain.
    pub fn in_color(&mut self, material: Option<u32>, color: Color) -> Option<u32> {
        let known = material.and_then(|number| self.materials.get(number as usize));
        let (name, look) = match known {
            Some(known) => (known.name.clone(), known.look),
            None if color == PLAIN_COLOR => return None,
            None => (String::new(), MaterialLook::default()),
        };
        self.add_material(&name, MaterialLook { color, ..look })
    }

    /// The number of a picture for the materials that show it, from the bytes of its file. It is
    /// there once however often the file has it. `None` if it is damaged, of a kind that nobody can
    /// show here, or if there are too many.
    pub fn add_picture(&mut self, bytes: &[u8]) -> Option<ImageId> {
        Image::read_header(bytes).ok()?;
        let bytes = incoming(bytes);
        let known = self.images.iter().position(|it| *it.as_slice() == *bytes);
        let number = known.unwrap_or(self.images.len());
        if known.is_none() {
            let so_far: usize = self.images.iter().map(|it| it.as_slice().len()).sum();
            if so_far + bytes.len() > MAX_PICTURE_BYTES {
                return None;
            }
            self.images.push(ImageBytes::from(&*bytes));
        }
        Some(ImageId(number as u64))
    }

    /// An empty name is replaced by the default one, which is usually that of the file. The
    /// palette is that of the builder which the mesh comes from.
    pub fn add_object(
        &mut self,
        name: &str,
        mesh: u32,
        transform: Transform,
        palette: &[Option<u32>],
    ) -> Result<(), ImportError> {
        if self.objects.len() >= MAX_OBJECTS {
            return Err(ImportError::TooManyObjects { max: MAX_OBJECTS });
        }
        let name = match clean_name(name) {
            name if name.is_empty() => self.default_name.clone(),
            name => name,
        };
        self.objects.push(ImportedObject {
            name,
            mesh,
            transform,
            materials: match palette.iter().any(Option::is_some) {
                true => palette.to_vec(),
                false => vec![],
            },
        });
        Ok(())
    }

    /// For formats that know no placement of objects. The origin goes to the middle of the base,
    /// as with ready-made shapes, so that turning and resizing feel the same.
    pub fn add_standing(
        &mut self,
        name: &str,
        mut builder: MeshBuilder,
    ) -> Result<(), ImportError> {
        builder.drop_unused_points();
        let colors = builder.settle_colors();
        for (material, color) in builder.palette.iter_mut().zip(colors) {
            if let Some(color) = color {
                *material = self.in_color(*material, color);
            }
        }
        self.lose(Loss::BrokenFaces, builder.broken);
        self.lose(Loss::SplitFaces, builder.split);
        let points = builder.placed(&self.space)?;
        let bounds = points.iter().fold(None, |all: Option<Bounds>, &point| {
            let point = to_f32(point);
            Some(all.map_or(Bounds::around(point), |all| all.including(point)))
        });
        let origin = bounds.map_or([0.0; 3], |Bounds { min, max }| {
            [(min[0] + max[0]) / 2.0, (min[1] + max[1]) / 2.0, min[2]]
        });
        let points = points.iter().map(|&point| to_f32(point - to_f64(origin)));
        let points: Vec<_> = points.collect();
        let uvs = builder.uvs(&points);
        let mesh = mesh(points, builder.starts, builder.corners, builder.slots, uvs)?;
        let mesh = with_paint(mesh, builder.coats)?;
        let mesh = with_surfaces(mesh, &builder.surfaces, &builder.corner_normals)?;
        let transform = Transform::at(origin)
            .checked()
            .map_err(|_| ImportError::size_out_of_range())?;
        match self.add_mesh(mesh) {
            Some(mesh) => self.add_object(name, mesh, transform, &builder.palette),
            None => {
                self.lose(Loss::EmptyObjects, 1);
                Ok(())
            }
        }
    }

    /// For formats that place their objects: the origin of the mesh stays. The colours are to be
    /// settled and the palette is to be taken out before.
    pub fn finish_mesh(&mut self, mut builder: MeshBuilder) -> Result<MeshData, ImportError> {
        builder.drop_unused_points();
        self.lose(Loss::BrokenFaces, builder.broken);
        self.lose(Loss::SplitFaces, builder.split);
        let points = builder.placed(&self.space)?;
        let points: Vec<_> = points.into_iter().map(to_f32).collect();
        let uvs = builder.uvs(&points);
        let mesh = mesh(points, builder.starts, builder.corners, builder.slots, uvs)?;
        with_paint(mesh, builder.coats)
    }
}

/// `MeshBuilder` hands over only what `MeshData` accepts; a refusal would be our mistake, but
/// nothing in a file may end the session.
fn mesh(
    points: Vec<[f32; 3]>,
    starts: Vec<u32>,
    corners: Vec<u32>,
    slots: Vec<u16>,
    uvs: Vec<[f32; 2]>,
) -> Result<MeshData, ImportError> {
    let mesh = MeshData::new(points, starts, corners);
    // Somebody has laid it out for the picture that comes with it. Files count in pictures, not in
    // metres, wherever the pieces are.
    let laid = Laid {
        layout: Layout::Square,
        by_hand: true,
    };
    let mesh = mesh.and_then(|mesh| mesh.with_slots(slots)?.with_uvs_laid(uvs, Some(laid)));
    mesh.map_err(|error| match error {
        MeshError::PointNotFinite { .. } => ImportError::size_out_of_range(),
        _ => ImportError::WrongFormat,
    })
}

fn with_paint(mesh: MeshData, coats: Vec<Coat>) -> Result<MeshData, ImportError> {
    mesh.with_coats(coats).map_err(|_| ImportError::WrongFormat)
}

/// Shows the faces of each surface as parts of a curved whole; 0 is for flat ones. Many programs
/// put everything into one surface, or let two surfaces go on into each other, and say only with
/// the normals of the corners where the edges are: across an edge at which both faces have the same
/// ones the light goes on. Without normals a surface ends where another one begins, and sharp bends
/// within one stay sharp.
fn with_surfaces(
    mesh: MeshData,
    surfaces: &[u32],
    corner_normals: &[Vec3],
) -> Result<MeshData, ImportError> {
    if surfaces.iter().all(|&surface| surface == 0) {
        return Ok(mesh);
    }
    let normals = face_normals(&mesh);
    let topology = Topology::of(&mesh);
    // `None` if the file does not say.
    let goes_on = |[a, b]: [u32; 2]| {
        let normal = |corner: u32| corner_normals.get(corner as usize);
        let apart = |a, b| Some(normal(a)?.distance_squared(*normal(b)?));
        let ends = [apart(a, topology.next(b))?, apart(topology.next(a), b)?];
        let is_known = ends.iter().all(|apart| apart.is_finite());
        is_known.then(|| ends.iter().all(|&apart| apart < SAME_NORMAL))
    };
    let look = |edge: u32| {
        let sides = topology.joined_sides(edge)?;
        let [a, b] = sides.map(|side| topology.face(side) as usize);
        if [a, b].iter().any(|&face| surfaces.get(face) == Some(&0)) {
            return None;
        }
        let bends = looks_sharp(normals[a], normals[b]);
        let is_curve = match goes_on(sides) {
            Some(goes_on) => goes_on,
            None => surfaces.get(a) == surfaces.get(b) && !bends,
        };
        match (is_curve, bends) {
            (true, true) => Some((topology.ends(edge), Look::Soft)),
            (false, false) => Some((topology.ends(edge), Look::Sharp)),
            _ => None,
        }
    };
    let looks = (0..topology.edge_count() as u32).filter_map(look).collect();
    let smooth = surfaces.iter().map(|&surface| surface != 0).collect();
    let mesh = mesh.with_smooth(smooth);
    let mesh = mesh.and_then(|mesh| mesh.with_edge_looks(looks));
    mesh.map_err(|_| ImportError::WrongFormat)
}

/// Applies the part of a placement that a transform cannot hold.
/// The caller asks [`Draft::take_triangles`] first.
pub(super) fn bake(original: &MeshData, linear: DMat3) -> Result<MeshData, ImportError> {
    let points = original
        .points()
        .iter()
        .map(|&point| in_range(linear * to_f64(point)).map(to_f32))
        .collect::<Result<_, _>>()?;
    let mut starts = vec![0];
    let mut corners = Vec::with_capacity(original.corner_count());
    let mut uvs = Vec::with_capacity(original.uvs().len());
    for (number, face) in original.faces().enumerate() {
        let shown = original.uvs_of(number);
        // Mirroring turns faces inside out; walking around them the other way turns them back.
        if linear.determinant() < 0.0 {
            corners.extend(face.iter().rev());
            uvs.extend(shown.iter().rev());
        } else {
            corners.extend(face);
            uvs.extend(shown);
        }
        starts.push(corners.len() as u32);
    }
    let slots = (0..original.face_count()).map(|face| original.slot(face));
    let baked = mesh(points, starts, corners, slots.collect(), uvs)?;
    with_paint(baked, original.coats().to_vec())
}

fn in_range(point: DVec3) -> Result<DVec3, ImportError> {
    let limit = f64::from(*SIZE_RANGE.end());
    // Also refuses NaN: no comparison with it is true.
    if point.abs().to_array().iter().all(|&value| value <= limit) {
        Ok(point)
    } else {
        Err(ImportError::size_out_of_range())
    }
}

fn clean_name(name: &str) -> String {
    let visible: String = name
        .chars()
        .map(|letter| if letter.is_control() { ' ' } else { letter })
        .collect();
    let short: String = visible.trim().chars().take(MAX_NAME_LENGTH).collect();
    short.trim_end().to_owned()
}

/// Collects the faces of one mesh, in the axes and units of the file, and keeps out what
/// [`MeshData`] refuses.
pub(super) struct MeshBuilder {
    points: Vec<[f32; 3]>,
    /// By the bits of the coordinates; only filled by [`merged_point`](Self::merged_point).
    known: HashMap<[u32; 3], u32>,
    starts: Vec<u32>,
    corners: Vec<u32>,
    /// The number of the curved surface to which the next faces belong; 0 for flat ones.
    pub surface: u32,
    /// The one of every face.
    surfaces: Vec<u32>,
    /// The materials of its slots, see [`paint`](Self::paint). Empty if nothing was painted.
    pub palette: Vec<Option<u32>>,
    slot_of: HashMap<Option<u32>, u16>,
    /// The slot of the next faces.
    slot: u16,
    /// The one of every face.
    slots: Vec<u16>,
    /// The normals at the corners of the next face, as long as 1 or [`NO_NORMAL`]; empty if the
    /// file says nothing. Their directions are only compared with each other.
    pub normals: Vec<Vec3>,
    /// Those of all corners so far. May end earlier.
    corner_normals: Vec<Vec3>,
    /// Where the corners of the next face are in a picture, from the left and from below; empty or
    /// [`NO_PLACE`] if the file says nothing.
    pub places: Vec<[f32; 2]>,
    /// Those of all corners so far. May end earlier.
    corner_places: Vec<[f32; 2]>,
    /// The colours at the corners of the next face; empty if the file says nothing.
    pub colors: Vec<Option<Color>>,
    /// Those of all corners so far. May end earlier.
    corner_colors: Vec<Option<Color>>,
    /// The paint on the points, as soon as the colours are settled.
    coats: Vec<Coat>,
    /// The last face that used each point, counted from 1; finds repeats in one pass.
    last_face: Vec<u32>,
    face_number: u32,
    broken: usize,
    split: usize,
}

impl Default for MeshBuilder {
    fn default() -> Self {
        Self {
            points: Vec::new(),
            known: HashMap::new(),
            starts: vec![0],
            corners: Vec::new(),
            surface: 0,
            surfaces: Vec::new(),
            palette: Vec::new(),
            slot_of: HashMap::new(),
            slot: 0,
            slots: Vec::new(),
            normals: Vec::new(),
            corner_normals: Vec::new(),
            places: Vec::new(),
            corner_places: Vec::new(),
            colors: Vec::new(),
            corner_colors: Vec::new(),
            coats: Vec::new(),
            last_face: Vec::new(),
            face_number: 0,
            broken: 0,
            split: 0,
        }
    }
}

impl MeshBuilder {
    /// A point of its own, even if another one lies on the same spot. Must be finite.
    pub fn point(&mut self, position: [f32; 3]) -> u32 {
        self.points.push(position);
        self.last_face.push(0);
        self.points.len() as u32 - 1
    }

    /// For formats that repeat a point for every face: the same coordinates give the same point.
    /// Only exact matches count, so nothing that was apart in the file grows together.
    pub fn merged_point(&mut self, position: [f32; 3]) -> u32 {
        // Adding 0 turns -0 into 0.
        let position = position.map(|value| value + 0.0);
        let bits = position.map(f32::to_bits);
        if let Some(&point) = self.known.get(&bits) {
            return point;
        }
        let point = self.point(position);
        self.known.insert(bits, point);
        point
    }

    /// The faces that follow have this material of the draft. To be called before the first face,
    /// or never.
    pub fn paint(&mut self, material: Option<u32>) {
        // The draft has too few materials for more slots than there can be.
        let next = self.palette.len() as u16;
        self.slot = *self.slot_of.entry(material).or_insert(next);
        if self.slot == next {
            self.palette.push(material);
        }
    }

    /// Adds a face of points that this builder gave out.
    pub fn face(&mut self, corners: &[u32]) {
        if (3..=MAX_FACE_CORNERS).contains(&corners.len()) && !self.repeats(corners) {
            self.push(corners, 0..corners.len());
            return;
        }
        // The points that are left, and which corners of the file they are.
        let mut outline: Vec<(u32, usize)> = corners.iter().copied().zip(0..).collect();
        outline.dedup_by_key(|(point, _)| *point);
        let point_of = |corner: Option<&(u32, usize)>| corner.map(|(point, _)| *point);
        while outline.len() > 1 && point_of(outline.first()) == point_of(outline.last()) {
            outline.pop();
        }
        if outline.len() < 3 || outline.len() > MAX_FACE_CORNERS {
            self.broken += 1;
            return;
        }
        let (outline, numbers): (Vec<u32>, Vec<usize>) = outline.into_iter().unzip();
        if !self.repeats(&outline) {
            self.push(&outline, numbers.into_iter());
            return;
        }

        // An outline with a hole is often cut open along a line and visits its ends twice.
        let place = |&corner: &u32| self.points.get(corner as usize).copied();
        let positions: Vec<_> = outline.iter().filter_map(place).collect();
        let mut triangles = Vec::new();
        triangulate(&positions, face_normal(&positions).map(f64::from), |t| {
            triangles.push(t.map(|corner| {
                let corner = corner as usize;
                let point = outline.get(corner).copied().unwrap_or(0);
                (point, numbers.get(corner).copied().unwrap_or(0))
            }));
        });
        triangles.retain(|&[(a, _), (b, _), (c, _)]| a != b && b != c && c != a);
        if triangles.is_empty() {
            self.broken += 1;
        } else {
            self.split += 1;
        }
        for triangle in triangles {
            let numbers = triangle.map(|(_, number)| number);
            self.push(&triangle.map(|(point, _)| point), numbers.into_iter());
        }
    }

    /// `numbers`: which corners of the file these are.
    fn push(&mut self, outline: &[u32], numbers: impl Iterator<Item = usize> + Clone) {
        // A face that had to be repaired has fewer corners than the file gives normals for.
        if self.normals.len() == outline.len() {
            self.corner_normals.resize(self.corners.len(), NO_NORMAL);
            self.corner_normals.extend_from_slice(&self.normals);
        }
        if !self.places.is_empty() {
            self.corner_places.resize(self.corners.len(), NO_PLACE);
            let place = |number| self.places.get(number).copied().unwrap_or(NO_PLACE);
            self.corner_places.extend(numbers.clone().map(place));
        }
        if !self.colors.is_empty() {
            self.corner_colors.resize(self.corners.len(), None);
            let color = |number| self.colors.get(number).copied().flatten();
            self.corner_colors.extend(numbers.map(color));
        }
        self.corners.extend_from_slice(outline);
        self.starts.push(self.corners.len() as u32);
        self.surfaces.push(self.surface);
        self.slots.push(self.slot);
    }

    fn repeats(&mut self, outline: &[u32]) -> bool {
        self.face_number += 1;
        let mut repeats = false;
        for &corner in outline {
            if let Some(last) = self.last_face.get_mut(corner as usize) {
                repeats |= *last == self.face_number;
                *last = self.face_number;
            }
        }
        repeats
    }

    /// Points of faces that were dropped.
    fn drop_unused_points(&mut self) {
        if self.broken == 0 {
            return;
        }
        let mut places: Vec<Option<u32>> = vec![None; self.points.len()];
        let mut used = Vec::with_capacity(self.points.len());
        for corner in &mut self.corners {
            let old = *corner as usize;
            if let (Some(place), Some(&point)) = (places.get_mut(old), self.points.get(old)) {
                *corner = *place.get_or_insert_with(|| {
                    used.push(point);
                    used.len() as u32 - 1
                });
            }
        }
        self.points = used;
    }

    /// To be called after the last face. What the corners say about their colours goes into the
    /// slots or onto the points. Answers for every slot, which may be others than before, what
    /// colour its material has; `None` where the file does not say it.
    pub fn settle_colors(&mut self) -> Vec<Option<Color>> {
        let mut colors = std::mem::take(&mut self.corner_colors);
        if !colors.iter().any(Option::is_some) {
            return vec![None; self.palette.len()];
        }
        self.drop_unused_points();
        colors.resize(self.corners.len(), None);
        let colored = Colored {
            starts: &self.starts,
            corners: &self.corners,
            slots: &self.slots,
            colors: &colors,
            point_count: self.points.len(),
        };
        let settled = colored.settled();
        let old = std::mem::take(&mut self.palette);
        let material = |&(slot, _): &(u16, _)| old.get(usize::from(slot)).copied().flatten();
        self.palette = settled.palette.iter().map(material).collect();
        self.slots = settled.slots;
        self.coats = settled.coats;
        settled
            .palette
            .into_iter()
            .map(|(_, color)| color)
            .collect()
    }

    /// Where the corners are in a picture. Faces of which the file does not say it are seen
    /// straight on, unless it says nothing at all: then there is nothing.
    fn uvs(&mut self, points: &[[f32; 3]]) -> Vec<[f32; 2]> {
        let mut places = std::mem::take(&mut self.corner_places);
        let is_known = |place: &[f32; 2]| place.iter().all(|value| value.is_finite());
        if !places.iter().any(is_known) {
            return vec![];
        }
        places.resize(self.corners.len(), NO_PLACE);
        if places.iter().all(is_known) {
            return places;
        }
        let (starts, corners) = (&self.starts, &self.corners);
        let plain = plain(Faces {
            points,
            starts,
            corners,
        });
        for ends in starts.windows(2) {
            let &[start, end] = ends else { continue };
            let face = start as usize..end as usize;
            let (Some(own), Some(plain)) = (places.get_mut(face.clone()), plain.get(face)) else {
                continue;
            };
            if !own.iter().all(is_known) {
                own.copy_from_slice(plain);
            }
        }
        places
    }

    fn placed(&self, space: &Space) -> Result<Vec<DVec3>, ImportError> {
        let place = |&point: &[f32; 3]| in_range(space.point_from_file(to_f64(point)));
        self.points.iter().map(place).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::space::{Unit, UpAxis};

    const SQUARE: [[f32; 3]; 4] = [
        [0.0, 0.0, 0.0],
        [2.0, 0.0, 0.0],
        [2.0, 2.0, 0.0],
        [0.0, 2.0, 0.0],
    ];

    fn draft() -> Draft<'static> {
        Draft::new(Space::new(Unit::Metre, UpAxis::Z), "file", &|_| ())
    }

    fn builder_with(points: &[[f32; 3]]) -> MeshBuilder {
        let mut builder = MeshBuilder::default();
        for &point in points {
            builder.point(point);
        }
        builder
    }

    #[test]
    fn only_faces_without_three_different_corners_are_dropped() {
        let mut builder = builder_with(&SQUARE);
        builder.face(&[0, 1, 2, 3]);
        builder.face(&[0, 1, 1, 2, 0]); // still a triangle
        builder.face(&[0, 1, 0, 1]);
        builder.face(&[2, 2, 2]);
        builder.face(&[]);
        let mut draft = draft();
        let mesh = draft.finish_mesh(builder).unwrap();
        assert_eq!(
            mesh.faces().collect::<Vec<_>>(),
            [&[0, 1, 2, 3][..], &[0, 1, 2]]
        );
        assert_eq!(draft.losses, [(Loss::BrokenFaces, 3)].into());

        let mut lonely = builder_with(&SQUARE);
        lonely.face(&[0, 1, 0]);
        lonely.face(&[1, 3, 2]);
        let mesh = draft.finish_mesh(lonely).unwrap();
        assert_eq!(mesh.points(), [SQUARE[1], SQUARE[3], SQUARE[2]]);
    }

    #[test]
    fn an_outline_with_a_hole_is_split_instead_of_dropped() {
        let hole = SQUARE.map(|[x, y, z]| [0.5 + x / 2.0, 0.5 + y / 2.0, z]);
        let mut builder = builder_with(&[SQUARE, hole].concat());
        builder.face(&[0, 1, 2, 3, 0, 4, 7, 6, 5, 4]);
        let mut draft = draft();
        let mesh = draft.finish_mesh(builder).unwrap();
        assert_eq!(draft.losses, [(Loss::SplitFaces, 1)].into());
        assert_eq!(mesh.face_count(), 8);
        let area = |face: &[u32]| {
            let [a, b, c] = [0, 1, 2].map(|corner| to_f64(mesh.points()[face[corner] as usize]));
            (b - a).cross(c - a).z / 2.0
        };
        let total: f64 = mesh.faces().map(area).sum();
        assert!((total - 3.0).abs() < 1e-9, "{total}");
    }

    #[test]
    fn equal_points_become_one_and_minus_zero_counts_as_zero() {
        let mut builder = MeshBuilder::default();
        let points = [
            [0.0, 1.0, 2.0],
            [-0.0, 1.0, 2.0],
            [f32::MIN_POSITIVE, 1.0, 2.0],
        ];
        assert_eq!(points.map(|point| builder.merged_point(point)), [0, 0, 1]);
    }

    #[test]
    fn objects_stand_on_their_own_base_and_nothing_moves() {
        let mut builder = builder_with(&SQUARE.map(|[x, y, _]| [x + 5.0, 1.0, y + 3.0]));
        builder.face(&[0, 1, 2, 3]);
        let mut draft = draft();
        draft.add_standing("  \tKapı\n ", builder).unwrap();
        let object = &draft.objects[0];
        assert_eq!((&*object.name, object.mesh), ("Kapı", 0));
        assert_eq!(object.transform, Transform::at([6.0, 1.0, 3.0]));
        assert_eq!(draft.meshes[0].points()[0], [-1.0, 0.0, 0.0]);
    }

    #[test]
    fn nothing_to_see_is_no_object() {
        let mut draft = draft();
        draft.add_standing("", MeshBuilder::default()).unwrap();
        let mut spot = builder_with(&[[1.0; 3]; 3]);
        spot.face(&[0, 1, 2]);
        draft.add_standing("", spot).unwrap();
        assert!(draft.objects.is_empty() && draft.meshes.is_empty());
        assert_eq!(draft.losses, [(Loss::EmptyObjects, 2)].into());
    }

    #[test]
    fn mirrored_faces_still_look_outwards() {
        let mut builder = builder_with(&SQUARE);
        builder.face(&[0, 1, 2, 3]);
        let mesh = draft().finish_mesh(builder).unwrap();
        let baked = bake(&mesh, DMat3::from_diagonal([-1.0, 1.0, 1.0].into())).unwrap();
        assert_eq!(baked.points()[1], [-2.0, 0.0, 0.0]);
        let positions: Vec<_> = baked
            .faces()
            .flatten()
            .map(|&point| baked.points()[point as usize])
            .collect();
        assert_eq!(face_normal(&positions), [0.0, 0.0, 1.0]);
    }

    #[test]
    fn a_material_is_listed_once_and_its_numbers_are_possible() {
        let mut draft = draft();
        let red = MaterialLook {
            color: Color([200, 0, 0]),
            ..MaterialLook::default()
        };
        assert_eq!(draft.add_material(" Boya ", red), Some(0));
        assert_eq!(draft.add_material("Boya", red), Some(0));
        assert_eq!(draft.add_material("#c80000", red), Some(1));
        assert_eq!(draft.add_material("", red), Some(1));
        let odd = MaterialLook {
            metallic: f32::NAN,
            roughness: 7.0,
            glow: f32::INFINITY,
            transparency: -1.0,
            ..red
        };
        assert_eq!(draft.add_material("", odd), Some(2));
        for material in &draft.materials {
            material.look.checked().unwrap();
        }
        for number in 3..MAX_MATERIALS {
            let name = format!("Boya {number}");
            assert_eq!(draft.add_material(&name, red), Some(number as u32));
        }
        assert_eq!(draft.add_material("Fazla", red), None);
        assert_eq!(draft.add_material("Boya", red), Some(0));
        assert_eq!(draft.losses, [(Loss::Materials, 1)].into());
    }

    #[test]
    fn faces_keep_the_materials_they_were_painted_with() {
        let mut builder = builder_with(&SQUARE);
        builder.paint(Some(4));
        builder.face(&[0, 1, 2]);
        // A broken one in between has no slot of its own.
        builder.paint(None);
        builder.face(&[0, 1, 0]);
        builder.paint(Some(2));
        builder.face(&[0, 2, 3]);
        builder.paint(Some(4));
        builder.face(&[0, 3, 2]);
        assert_eq!(builder.palette, [Some(4), None, Some(2)]);
        let mesh = draft().finish_mesh(builder).unwrap();
        let slots = |mesh: &MeshData| [0, 1, 2].map(|face| mesh.slot(face));
        assert_eq!(slots(&mesh), [0, 2, 0]);
        let baked = bake(&mesh, DMat3::from_diagonal([-1.0, 2.0, 1.0].into())).unwrap();
        assert_eq!(slots(&baked), [0, 2, 0]);
    }

    #[test]
    fn corners_keep_their_places_in_the_picture_also_in_repaired_faces() {
        let place = |[x, y, _]: [f32; 3]| [x / 2.0, y / 2.0];
        let mut builder = builder_with(&SQUARE);
        builder.places = [0, 1, 1, 2, 3, 0].map(|at: usize| place(SQUARE[at])).into();
        builder.face(&[0, 1, 1, 2, 3, 0]);
        let mesh = draft().finish_mesh(builder).unwrap();
        assert_eq!(mesh.uvs(), SQUARE.map(place));

        let hole = SQUARE.map(|[x, y, z]| [0.5 + x / 2.0, 0.5 + y / 2.0, z]);
        let points = [SQUARE, hole].concat();
        let outline = [0, 1, 2, 3, 0, 4, 7, 6, 5, 4];
        let mut builder = builder_with(&points);
        builder.places = outline.map(|at| place(points[at as usize])).into();
        builder.face(&outline);
        let mesh = draft().finish_mesh(builder).unwrap();
        let expected = mesh
            .corners()
            .iter()
            .map(|&at| place(mesh.points()[at as usize]));
        assert_eq!(mesh.uvs(), expected.collect::<Vec<_>>());

        let baked = bake(&mesh, DMat3::from_diagonal([-1.0, 1.0, 1.0].into())).unwrap();
        for (number, face) in baked.faces().enumerate() {
            let there = face.iter().map(|&at| {
                let [x, y, z] = baked.points()[at as usize];
                place([-x, y, z])
            });
            assert_eq!(baked.uvs_of(number), there.collect::<Vec<_>>());
        }
    }

    #[test]
    fn colours_of_corners_become_materials_or_paint() {
        const RED: Color = Color([200, 0, 0]);
        const BLUE: Color = Color([0, 0, 200]);
        let metal = MaterialLook {
            metallic: 1.0,
            ..MaterialLook::default()
        };
        // Two halves of a square, and one that is broken and leaves a point behind.
        let read = |colors: [[Color; 3]; 2]| {
            let mut draft = draft();
            let mut builder = builder_with(&[[9.0; 3]]);
            let points = SQUARE.map(|point| builder.point(point));
            let material = draft.add_material("Metal", metal);
            builder.paint(material);
            builder.face(&[0, 0, 0]);
            for (corners, colors) in [[0, 1, 2], [0, 2, 3]].into_iter().zip(colors) {
                builder.colors = colors.map(Some).to_vec();
                builder.face(&corners.map(|corner: usize| points[corner]));
            }
            draft.add_standing("", builder).unwrap();
            draft
        };
        let look = |color| MaterialLook { color, ..metal };

        let flat = read([[RED; 3], [BLUE; 3]]);
        assert_eq!(flat.objects[0].materials, [Some(1), Some(2)]);
        assert_eq!(flat.materials[1].look, look(RED));
        assert_eq!(flat.materials[2].look, look(BLUE));
        assert!(flat.materials.iter().all(|it| it.name == "Metal"));
        assert!(flat.meshes[0].coats().is_empty());

        let spot = read([[RED, RED, RED], [RED, RED, BLUE]]);
        assert_eq!(spot.objects[0].materials, [Some(1)]);
        assert_eq!(spot.materials[1].look, look(RED));
        let coats = spot.meshes[0].coats();
        assert_eq!(coats, [[0; 4], [0; 4], [0; 4], [0, 0, 200, 255]]);
    }

    #[test]
    fn what_looks_as_if_it_had_no_material_has_none() {
        let mut draft = draft();
        assert_eq!(draft.in_color(None, PLAIN_COLOR), None);
        assert_eq!(draft.in_color(None, Color([1, 2, 3])), Some(0));
        assert_eq!(draft.in_color(Some(0), PLAIN_COLOR), Some(1));
    }

    #[test]
    fn faces_without_places_are_seen_straight_on_beside_those_that_have_some() {
        let mut builder = builder_with(&SQUARE);
        builder.face(&[0, 1, 2]);
        builder.places = vec![[0.25, 0.5], [f32::NAN, 0.0], [1.0, 1.0]];
        builder.face(&[0, 2, 3]);
        let nothing = draft().finish_mesh(builder).unwrap();
        // One corner that is known makes the others worth a guess.
        assert_eq!(nothing.uvs().len(), 6);

        let mut builder = builder_with(&SQUARE);
        builder.face(&[0, 1, 2]);
        builder.places = vec![[0.25, 0.5], [0.5, 0.5], [1.0, 1.0]];
        builder.face(&[0, 2, 3]);
        let mesh = draft().finish_mesh(builder).unwrap();
        assert_eq!(mesh.uvs_of(0), [[0.0, 0.0], [2.0, 0.0], [2.0, 2.0]]);
        assert_eq!(mesh.uvs_of(1), [[0.25, 0.5], [0.5, 0.5], [1.0, 1.0]]);

        let mut builder = builder_with(&SQUARE);
        builder.places = vec![NO_PLACE; 4];
        builder.face(&[0, 1, 2, 3]);
        assert!(draft().finish_mesh(builder).unwrap().uvs().is_empty());
    }

    #[test]
    fn names_are_cut_to_what_the_scene_list_allows() {
        assert_eq!(
            clean_name(&"ş".repeat(150)).chars().count(),
            MAX_NAME_LENGTH
        );
        assert_eq!(clean_name("a\u{0}\r\nb"), "a   b");
        assert_eq!(clean_name("\u{7}"), "");
    }
}
