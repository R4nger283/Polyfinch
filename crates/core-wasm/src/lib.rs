//! Thin bridge between `polyfinch-core` and TypeScript. No logic lives here.
//!
//! Results cross as JSON text. Errors are thrown as `{ code, messageKey, params }`.

#![forbid(unsafe_code)]

use polyfinch_core::io::{self, ExportOptions, ImportWarning, Imported};
use polyfinch_core::{
    Change, Clip, Command, CoreError, Counter, Document, Drawing, Drawn, EditBuffers, EditUpdate,
    FaceDirections, FlatInfo, FlatView, HistoryInfo, Image, ImageBytes, ImageId, KnifePlace,
    Listed, MaterialId, MeshId, More, NewImage, ObjectId, Packing, Parcel, PrintCheck,
    PrintOptions, RenderBuffers, RenderPart, Room, SoftArea, Source, Wanted, fits_plate,
    make_ahead, repack, thumbnail,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    // Binding the browser's own parser avoids a dependency only for building one object.
    #[wasm_bindgen(js_namespace = JSON, js_name = parse, catch)]
    fn parse_json(text: &str) -> Result<JsValue, JsValue>;

    #[wasm_bindgen(typescript_type = "(part: number) => void")]
    pub type OnProgress;
    #[wasm_bindgen(method, js_name = call)]
    fn tell(this: &OnProgress, this_argument: &JsValue, part: f32);

    /// Bytes that stay outside of the memory of this module, which only ever grows: as a `Vec`
    /// or a slice all of them would be in here once more on their way.
    #[wasm_bindgen(js_name = Uint8Array, typescript_type = "Uint8Array")]
    pub type Bytes;
    #[wasm_bindgen(constructor, js_class = "Uint8Array", catch)]
    fn of_length(length: usize) -> Result<Bytes, JsValue>;
    #[wasm_bindgen(method, getter)]
    fn length(this: &Bytes) -> usize;
    #[wasm_bindgen(method)]
    fn set(this: &Bytes, piece: &[u8], at: usize);
    #[wasm_bindgen(method)]
    fn subarray(this: &Bytes, from: usize, to: usize) -> Vec<u8>;
}

/// A material that was kept for all projects, to paint with. Its pictures stay on this side: a
/// `Command` would carry them across as text, for each thing that it is held over.
#[wasm_bindgen]
pub struct SavedMaterial(Clip);

/// Whole objects, or faces of the edited one: without a list the selected ones.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum Surfaces {
    Objects(Vec<ObjectId>),
    Faces(Option<Vec<u32>>),
}

impl SavedMaterial {
    /// `on` is JSON of `Surfaces`.
    fn on(&self, name: &str, on: &str) -> Result<Command, JsValue> {
        let (clip, name) = (self.0.clone(), name.to_owned());
        Ok(match from_json(on)? {
            Surfaces::Objects(objects) => Command::PaintObjectsSaved {
                objects,
                clip,
                name,
            },
            Surfaces::Faces(faces) => Command::PaintFacesSaved { clip, name, faces },
        })
    }
}

struct Unread<'a> {
    bytes: &'a Bytes,
    at: usize,
}

impl Unread<'_> {
    fn of(bytes: &Bytes) -> Unread<'_> {
        Unread { bytes, at: 0 }
    }
}

impl Source for Unread<'_> {
    fn left(&self) -> usize {
        self.bytes.length() - self.at
    }

    fn read(&mut self, into: &mut [u8]) {
        let end = self.at + into.len();
        into.copy_from_slice(&self.bytes.subarray(self.at, end));
        self.at = end;
    }
}

fn to_bytes(parcel: &Parcel) -> Result<Bytes, JsValue> {
    let bytes = Bytes::of_length(parcel.length())?;
    let mut at = 0;
    parcel.write(&mut |piece| {
        bytes.set(piece, at);
        at += piece.len();
    });
    Ok(bytes)
}

fn throw(error: CoreError) -> JsValue {
    match serde_json::to_string(&error.report()) {
        Ok(json) => parse_json(&json).unwrap_or_else(|failure| failure),
        Err(failure) => JsValue::from_str(&failure.to_string()),
    }
}

fn to_json(value: &impl Serialize) -> Result<String, JsValue> {
    serde_json::to_string(value).map_err(|failure| JsValue::from_str(&failure.to_string()))
}

fn from_json<T: DeserializeOwned>(json: &str) -> Result<T, JsValue> {
    serde_json::from_str(json)
        .map_err(|failure| throw(CoreError::InvalidCommand(failure.to_string())))
}

/// Imported geometry stays on this side: a command that carries it would cross with every change
/// and every look at the history, as megabytes of text.
fn change_to_json(change: Change) -> Result<String, JsValue> {
    to_json(&without_geometry(change))
}

fn without_geometry(change: Change) -> Change {
    Change {
        command: change.command.as_ref().map(Command::without_geometry),
        ..change
    }
}

fn change_or_throw(result: Result<Change, CoreError>) -> Result<String, JsValue> {
    change_to_json(result.map_err(throw)?)
}

/// JSON array of `FormatInfo`: what can be imported and exported, and with which choices.
#[wasm_bindgen(js_name = fileFormats)]
pub fn file_formats() -> Result<String, JsValue> {
    to_json(&io::formats())
}

/// The files that one of another program mentions and that belong next to it, such as the materials
/// of an OBJ, as a JSON array of names. Their texts go into the `companions` of `ImportOptions`.
#[wasm_bindgen(js_name = fileCompanions)]
pub fn file_companions(bytes: &[u8], format: &str) -> Result<String, JsValue> {
    to_json(&io::companions(bytes, format).map_err(throw)?)
}

/// Calculates for `Session.nextErrand`, most often in a worker.
#[wasm_bindgen]
#[derive(Default)]
pub struct Calculator {
    calculator: polyfinch_core::Calculator,
}

#[wasm_bindgen]
impl Calculator {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    /// For `Session.finishErrand`. `undefined` when the question builds on an earlier one that
    /// somebody else got.
    pub fn answer(&mut self, question: &Bytes) -> Result<Option<Bytes>, JsValue> {
        let answer = self.calculator.answer(Unread::of(question));
        answer.map_err(throw)?.as_ref().map(to_bytes).transpose()
    }

    /// How many bytes the window needs for the last answer, from getting it until it is on the
    /// screen.
    #[wasm_bindgen(js_name = bytesToShow)]
    pub fn bytes_to_show(&self) -> f64 {
        self.calculator.bytes_to_show() as f64
    }
}

// The next six need no session: bytes in, bytes out. A worker can do them with a core of its own
// while the window stays responsive.

/// Reads a file of another program. `options` is JSON of `ImportOptions`; the answer is for
/// `Session.addParcel`. `on_progress` hears now and then how much is done, from 0 to 1.
#[wasm_bindgen(js_name = readFile)]
pub fn read_file(bytes: &[u8], options: &str, on_progress: &OnProgress) -> Result<Bytes, JsValue> {
    let tell = |part: f32| on_progress.tell(&JsValue::NULL, part);
    let imported = io::import_with_progress(bytes, &from_json(options)?, &tell);
    let parcel = imported.and_then(|imported| imported.to_parcel());
    to_bytes(&parcel.map_err(throw)?)
}

/// Answers a question of `Session.prepare`, for `Session.takePrepared`. `on_progress` hears now and
/// then how much is done, from 0 to 1.
#[wasm_bindgen(js_name = makeAhead)]
pub fn make_beforehand(question: &Bytes, on_progress: &OnProgress) -> Result<Bytes, JsValue> {
    let tell = |part: f32| on_progress.tell(&JsValue::NULL, part);
    to_bytes(&make_ahead(Unread::of(question), &tell).map_err(throw)?)
}

/// Writes a file for other programs. `file` is a `.polyfinch` file such as `Session.snapshot`
/// makes, `options` JSON of `ExportOptions`.
#[wasm_bindgen(js_name = convertFile)]
pub fn convert_file(file: &[u8], options: &str) -> Result<Vec<u8>, JsValue> {
    let options: ExportOptions = from_json(options)?;
    let document = Document::from_file(file).map_err(throw)?;
    document.export(&options).map_err(throw)
}

/// Looks whether everything in a `.polyfinch` file can be printed in 3D. `options` is JSON of
/// `PrintOptions`; `on_progress` hears now and then how much is done, from 0 to 1.
///
/// The answer begins with three `u32`: the length of the report in bytes, how many lines there are
/// and how many triangles. Then come the report, JSON of `PrintReport` with spaces up to a multiple
/// of four, and as `f32` the ends of the lines and the corners of the triangles, in the world. All
/// numbers are little-endian.
#[wasm_bindgen(js_name = checkPrint)]
pub fn check_print(
    file: &[u8],
    options: &str,
    on_progress: &OnProgress,
) -> Result<Vec<u8>, JsValue> {
    let options: PrintOptions = from_json(options)?;
    let document = Document::from_file(file).map_err(throw)?;
    let tell = |part: f32| on_progress.tell(&JsValue::NULL, part);
    let check = document.check_print(&options, &tell).map_err(throw)?;
    let PrintCheck {
        report,
        lines,
        triangles,
    } = &check;
    let mut report = to_json(report)?.into_bytes();
    report.resize(report.len().next_multiple_of(4), b' ');
    let numbers = lines.iter().flatten().chain(triangles.iter().flatten());
    let counts = [report.len(), lines.len(), triangles.len()];
    let mut bytes = Vec::with_capacity(12 + report.len() + 24 * lines.len() + 36 * triangles.len());
    bytes.extend(
        counts
            .into_iter()
            .flat_map(|count| (count as u32).to_le_bytes()),
    );
    bytes.extend(report);
    bytes.extend(numbers.flatten().flat_map(|number| number.to_le_bytes()));
    Ok(bytes)
}

/// A `.polyfinch` file with the same content, small for the disk.
#[wasm_bindgen]
pub fn tighten(file: &[u8]) -> Result<Vec<u8>, JsValue> {
    repack(file, Packing::Tight).map_err(throw)
}

/// A `.polyfinch` file with the same content, quick to open.
#[wasm_bindgen]
pub fn loosen(file: &[u8]) -> Result<Vec<u8>, JsValue> {
    repack(file, Packing::Loose).map_err(throw)
}

/// What `Session.addParcel` answers.
#[derive(Serialize)]
struct ImportResult {
    change: Change,
    warnings: Vec<ImportWarning>,
}

/// One open document with its history. Commands arrive as JSON (`Command` in the generated types)
/// and answer with a `Change`, also as JSON.
///
/// Buffers are handed over without copying: call `prepareRender`, then read the pointers and
/// lengths (in elements, not bytes) and build typed arrays on `memory.buffer`. Those arrays die
/// with the next call into this module, because memory may grow and the old buffer is then
/// detached. The pointer and length getters are the only calls that never allocate.
#[wasm_bindgen]
pub struct Session {
    session: polyfinch_core::Session,
    /// Kept so that the pointers handed out stay valid until the next `prepareRender`.
    buffers: RenderBuffers,
    /// The same for `prepareEdit`.
    edit_buffers: EditBuffers,
    /// The same for `prepareMeshDrawing` and `prepareEditDrawing`.
    drawn: Drawn,
    render_part: RenderPart,
    edit_update: EditUpdate,
    soft_area: SoftArea,
    directions: FaceDirections,
    flat_view: FlatView,
    counter: Counter,
    /// What `objectUpdate` has said.
    listed: Listed,
    /// What was copied.
    clip: Option<Clip>,
}

/// Where the arrays of `EditBuffers` are: pointer and length each.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct EditPlaces {
    points: (usize, usize),
    marked_points: (usize, usize),
    edges: (usize, usize),
    marked_edges: (usize, usize),
    open_edges: (usize, usize),
    sharp_edges: (usize, usize),
    seam_edges: (usize, usize),
    marked_triangles: (usize, usize),
}

impl EditPlaces {
    fn of(buffers: &EditBuffers) -> Self {
        Self {
            points: place(&buffers.points),
            marked_points: place(&buffers.marked_points),
            edges: place(&buffers.edges),
            marked_edges: place(&buffers.marked_edges),
            open_edges: place(&buffers.open_edges),
            sharp_edges: place(&buffers.sharp_edges),
            seam_edges: place(&buffers.seam_edges),
            marked_triangles: place(&buffers.marked_triangles),
        }
    }
}

/// The same of `RenderPart`.
#[derive(Serialize)]
struct RenderPartPlaces {
    runs: (usize, usize),
    positions: (usize, usize),
    normals: (usize, usize),
    indices: (usize, usize),
    lines: (usize, usize),
    slots: (usize, usize),
    uvs: (usize, usize),
    coats: (usize, usize),
}

impl RenderPartPlaces {
    fn of(part: &RenderPart) -> Self {
        Self {
            runs: place(&part.runs),
            positions: place(&part.positions),
            normals: place(&part.normals),
            indices: place(&part.indices),
            lines: place(&part.lines),
            slots: place(&part.slots),
            uvs: place(&part.uvs),
            coats: place(&part.coats),
        }
    }
}

/// The same of `More`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
enum MorePlaces {
    Later,
    Room(Room),
    Part(RenderPartPlaces),
}

/// The same of `EditUpdate`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct EditUpdatePlaces {
    runs: (usize, usize),
    points: (usize, usize),
    marked_triangles: (usize, usize),
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
enum EditDrawing {
    Whole(EditPlaces),
    Part(EditUpdatePlaces),
}

/// The same of `SoftArea`.
#[derive(Serialize)]
struct SoftPlaces {
    weights: (usize, usize),
    triangles: (usize, usize),
}

/// The same of `FaceDirections`.
#[derive(Serialize)]
struct DirectionPlaces {
    middles: (usize, usize),
    areas: (usize, usize),
}

/// The same of `FlatView`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FlatPlaces {
    outlines: (usize, usize),
    lines: (usize, usize),
    marked_corners: (usize, usize),
    marked_counts: (usize, usize),
}

/// What `Session.prepareFlatView` answers.
#[derive(Serialize)]
struct FlatDrawing<'a> {
    info: &'a FlatInfo,
    places: FlatPlaces,
}

/// An id is an f64 here because a u64 would be a BigInt in JavaScript. A value that is no whole
/// number becomes 0, an id that is never given out.
fn mesh_id(id: f64) -> MeshId {
    MeshId(if id.fract() == 0.0 { id as u64 } else { 0 })
}

fn place<T>(list: &[T]) -> (usize, usize) {
    (list.as_ptr() as usize, list.len())
}

#[wasm_bindgen]
impl Session {
    /// Starts with one cube on the ground.
    #[wasm_bindgen(constructor)]
    pub fn new() -> Result<Session, JsValue> {
        console_error_panic_hook::set_once();
        Ok(Self {
            session: polyfinch_core::Session::new(Document::with_starting_cube().map_err(throw)?),
            buffers: RenderBuffers::default(),
            edit_buffers: EditBuffers::default(),
            drawn: Drawn::default(),
            render_part: RenderPart::default(),
            edit_update: EditUpdate::default(),
            soft_area: SoftArea::default(),
            directions: FaceDirections::default(),
            flat_view: FlatView::default(),
            counter: Counter::default(),
            listed: Listed::default(),
            clip: None,
        })
    }

    /// JSON of `ObjectUpdate`: what is different since the last call. The first one gets all.
    #[wasm_bindgen(js_name = objectUpdate)]
    pub fn object_update(&mut self) -> Result<String, JsValue> {
        to_json(&self.listed.update(self.session.document()).map_err(throw)?)
    }

    /// JSON of `HistoryInfo`.
    pub fn history(&self) -> Result<String, JsValue> {
        let history = self.session.history();
        let light = |command: Option<Command>| command.as_ref().map(Command::without_geometry);
        to_json(&HistoryInfo {
            undo: light(history.undo),
            redo: light(history.redo),
            // It could not be carried out again without its geometry.
            adjustable: history.adjustable.filter(|last| !last.carries_geometry()),
        })
    }

    /// `ray` is JSON of `Ray`; answers with a `RayHit` or `null`.
    #[wasm_bindgen(js_name = rayQuery)]
    pub fn ray_query(&self, ray: &str) -> Result<String, JsValue> {
        let document = self.session.document();
        to_json(&document.ray_query(from_json(ray)?).map_err(throw)?)
    }

    /// JSON array of points in world space. The id is an f64 like in `prepareRender`.
    #[wasm_bindgen(js_name = faceCorners)]
    pub fn face_corners(&self, object: f64, face: u32) -> Result<String, JsValue> {
        let id = ObjectId(if object.fract() == 0.0 {
            object as u64
        } else {
            0
        });
        let document = self.session.document();
        to_json(&document.face_corners(id, face).map_err(throw)?)
    }

    /// JSON array of `GroupInfo`.
    pub fn groups(&self) -> Result<String, JsValue> {
        to_json(&self.session.document().group_infos())
    }

    /// Both are JSON arrays of ids: these objects and what shares their outermost groups.
    #[wasm_bindgen(js_name = withGroups)]
    pub fn with_groups(&self, objects: &str) -> Result<String, JsValue> {
        let objects: Vec<ObjectId> = from_json(objects)?;
        let document = self.session.document();
        to_json(&document.with_groups(&objects).map_err(throw)?)
    }

    /// `corners` is JSON of four `Ray`s around the box; answers with the object ids.
    #[wasm_bindgen(js_name = boxQuery)]
    pub fn box_query(&self, corners: &str) -> Result<String, JsValue> {
        let document = self.session.document();
        to_json(&document.box_query(from_json(corners)?).map_err(throw)?)
    }

    /// JSON of `SceneCounts`.
    pub fn counts(&mut self) -> Result<String, JsValue> {
        to_json(&self.counter.count(self.session.document()).map_err(throw)?)
    }

    /// JSON of `EditInfo`, or `null` while no object is being edited.
    #[wasm_bindgen(js_name = editInfo)]
    pub fn edit_info(&self) -> Result<String, JsValue> {
        to_json(&self.session.document().edit_info().map_err(throw)?)
    }

    /// `ray`, `kind` and `sight` are JSON of their types; answers with `ElementHit` or `null`.
    #[wasm_bindgen(js_name = elementQuery)]
    pub fn element_query(
        &self,
        ray: &str,
        kind: &str,
        reach: f64,
        sight: &str,
    ) -> Result<String, JsValue> {
        let (ray, kind, sight) = (from_json(ray)?, from_json(kind)?, from_json(sight)?);
        let document = self.session.document();
        let found = document.element_query(ray, kind, reach, sight);
        to_json(&found.map_err(throw)?)
    }

    /// Like `elementQuery`, for the whole line or row that a double click selects.
    #[wasm_bindgen(js_name = loopQuery)]
    pub fn loop_query(
        &self,
        ray: &str,
        kind: &str,
        reach: f64,
        sight: &str,
    ) -> Result<String, JsValue> {
        let (ray, kind, sight) = (from_json(ray)?, from_json(kind)?, from_json(sight)?);
        let document = self.session.document();
        to_json(
            &document
                .loop_query(ray, kind, reach, sight)
                .map_err(throw)?,
        )
    }

    /// Where a cut around the object would run; answers with `CutHit` or `null`.
    #[wasm_bindgen(js_name = cutQuery)]
    pub fn cut_query(&self, ray: &str, reach: f64, sight: &str) -> Result<String, JsValue> {
        let (ray, sight) = (from_json(ray)?, from_json(sight)?);
        let document = self.session.document();
        to_json(&document.cut_query(ray, reach, sight).map_err(throw)?)
    }

    /// Where the knife would go through; answers with `KnifeHit` or `null`.
    #[wasm_bindgen(js_name = knifeQuery)]
    pub fn knife_query(&self, ray: &str, reach: f64, sight: &str) -> Result<String, JsValue> {
        let (ray, sight) = (from_json(ray)?, from_json(sight)?);
        let document = self.session.document();
        to_json(&document.knife_query(ray, reach, sight).map_err(throw)?)
    }

    /// `path` is a JSON array of `KnifePlace`; answers with two places in the world for each
    /// piece of the line. Throws if the command would refuse the way from place to place.
    #[wasm_bindgen(js_name = knifeLine)]
    pub fn knife_line(&self, path: &str, sight: &str) -> Result<String, JsValue> {
        let (path, sight): (Vec<KnifePlace>, _) = (from_json(path)?, from_json(sight)?);
        let document = self.session.document();
        to_json(&document.knife_line(&path, sight).map_err(throw)?)
    }

    /// `near` is JSON of a place in the world; answers with `SlideRail` or `null`.
    #[wasm_bindgen(js_name = slideRail)]
    pub fn slide_rail(&self, near: &str) -> Result<String, JsValue> {
        let near = from_json(near)?;
        to_json(&self.session.document().slide_rail(near).map_err(throw)?)
    }

    /// Whether the edited object, a closed body, shows its inner side.
    #[wasm_bindgen(js_name = isInsideOut)]
    pub fn is_inside_out(&self) -> Result<bool, JsValue> {
        self.session.document().is_inside_out().map_err(throw)
    }

    /// The largest width that `mesh.bevel` can reach, or `null`.
    #[wasm_bindgen(js_name = bevelRoom)]
    pub fn bevel_room(&self) -> Result<String, JsValue> {
        to_json(&self.session.document().bevel_room().map_err(throw)?)
    }

    /// `near` is JSON of a place in the world; answers with `PointRails` or `null`.
    #[wasm_bindgen(js_name = pointRails)]
    pub fn point_rails(&self, near: &str) -> Result<String, JsValue> {
        let near = from_json(near)?;
        to_json(&self.session.document().point_rails(near).map_err(throw)?)
    }

    /// `ray`, `to`, `sight` and `rest` are JSON; answers with the place where the selection can
    /// dock, or `null`. In the middle of a drag it is about the document from before.
    #[wasm_bindgen(js_name = snapQuery)]
    pub fn snap_query(
        &self,
        ray: &str,
        to: &str,
        reach: f64,
        sight: &str,
        rest: &str,
    ) -> Result<String, JsValue> {
        let (ray, to, sight) = (from_json(ray)?, from_json(to)?, from_json(sight)?);
        let document = self.session.settled();
        let found = document.snap_query(ray, to, reach, sight, from_json(rest)?);
        to_json(&found.map_err(throw)?)
    }

    /// `ray` is JSON of a `Ray`; answers with the `Surface` it meets on which these objects can be
    /// put, or `null`. In the middle of a drag it is about the document from before.
    #[wasm_bindgen(js_name = surfaceQuery)]
    pub fn surface_query(&self, ray: &str, objects: &str) -> Result<String, JsValue> {
        let (ray, objects) = (from_json(ray)?, from_json::<Vec<ObjectId>>(objects)?);
        let found = self.session.settled().surface_query(ray, &objects);
        to_json(&found.map_err(throw)?)
    }

    /// The `Rest` of these objects: how they stand; as before a drag.
    #[wasm_bindgen(js_name = restOf)]
    pub fn rest_of(&self, objects: &str) -> Result<String, JsValue> {
        let objects: Vec<ObjectId> = from_json(objects)?;
        let rest = self.session.settled().rest_of(&objects);
        to_json(&rest.map_err(throw)?)
    }

    /// How much room these objects take together along X, Y and Z, in metres.
    #[wasm_bindgen(js_name = roomOf)]
    pub fn room_of(&self, objects: &str) -> Result<String, JsValue> {
        let objects: Vec<ObjectId> = from_json(objects)?;
        let room = self.session.document().room_of(&objects);
        to_json(&room.map_err(throw)?)
    }

    /// The box that `object.align` lines these objects up with, or `null`; as before a drag.
    /// `anchor` is JSON of an object id or `null`.
    #[wasm_bindgen(js_name = boxToAlign)]
    pub fn box_to_align(&self, objects: &str, anchor: &str) -> Result<String, JsValue> {
        let (objects, anchor) = (from_json::<Vec<ObjectId>>(objects)?, from_json(anchor)?);
        let found = self.session.settled().box_to_align(&objects, anchor);
        to_json(&found.map_err(throw)?)
    }

    /// `near` is JSON of a place in the world; answers with the nearest point of the selection.
    #[wasm_bindgen(js_name = snapSource)]
    pub fn snap_source(&self, near: &str) -> Result<String, JsValue> {
        let near = from_json(near)?;
        to_json(&self.session.document().snap_source(near).map_err(throw)?)
    }

    /// `corners` is JSON of four `Ray`s around the box; answers with `Elements`.
    #[wasm_bindgen(js_name = elementsInBox)]
    pub fn elements_in_box(
        &self,
        corners: &str,
        kind: &str,
        sight: &str,
    ) -> Result<String, JsValue> {
        let (corners, kind, sight) = (from_json(corners)?, from_json(kind)?, from_json(sight)?);
        let document = self.session.document();
        let found = document.elements_in_box(corners, kind, sight);
        to_json(&found.map_err(throw)?)
    }

    /// `view` and `area` are JSON of `ScreenView` and `ScreenArea`; answers with the object ids.
    #[wasm_bindgen(js_name = objectsInArea)]
    pub fn objects_in_area(&self, view: &str, area: &str) -> Result<String, JsValue> {
        let (view, area) = (from_json(view)?, from_json(area)?);
        let document = self.session.document();
        to_json(&document.objects_in_area(view, &area).map_err(throw)?)
    }

    /// `view`, `area` and `kind` are JSON of their types; answers with `Elements`. Quick when it
    /// is asked again with another area only.
    #[wasm_bindgen(js_name = elementsInArea)]
    pub fn elements_in_area(
        &mut self,
        view: &str,
        area: &str,
        kind: &str,
    ) -> Result<String, JsValue> {
        let (view, area, kind) = (from_json(view)?, from_json(area)?, from_json(kind)?);
        let found = self.session.elements_in_area(view, &area, kind);
        to_json(&found.map_err(throw)?)
    }

    /// `shape` is JSON of `Shape`; answers with a position.
    #[wasm_bindgen(js_name = placeFor)]
    pub fn place_for(&self, shape: &str, near_x: f32, near_y: f32) -> Result<String, JsValue> {
        let document = self.session.document();
        let shape = from_json(shape)?;
        to_json(
            &document
                .place_for(&shape, [near_x, near_y])
                .map_err(throw)?,
        )
    }

    /// `text` is JSON of `Text`; answers with a position.
    #[wasm_bindgen(js_name = placeForText)]
    pub fn place_for_text(&self, text: &str, near_x: f32, near_y: f32) -> Result<String, JsValue> {
        let document = self.session.document();
        let text = from_json(text)?;
        to_json(
            &document
                .place_for_text(&text, [near_x, near_y])
                .map_err(throw)?,
        )
    }

    /// `outline` is JSON of `Outline`, `position` and `degrees` of three numbers each; answers
    /// with a position.
    #[wasm_bindgen(js_name = placeForOutline)]
    pub fn place_for_outline(
        &self,
        outline: &str,
        position: &str,
        degrees: &str,
    ) -> Result<String, JsValue> {
        let document = self.session.document();
        let (outline, position, degrees) = (
            from_json(outline)?,
            from_json(position)?,
            from_json(degrees)?,
        );
        let place = document.place_for_outline(&outline, position, degrees);
        to_json(&place.map_err(throw)?)
    }

    /// `objects` is a JSON array of ids; answers with an offset.
    #[wasm_bindgen(js_name = offsetForCopies)]
    pub fn offset_for_copies(&self, objects: &str) -> Result<String, JsValue> {
        let objects: Vec<ObjectId> = from_json(objects)?;
        to_json(
            &self
                .session
                .document()
                .offset_for_copies(&objects)
                .map_err(throw)?,
        )
    }

    pub fn execute(&mut self, command: &str) -> Result<String, JsValue> {
        change_or_throw(self.session.execute(from_json::<Command>(command)?))
    }

    pub fn preview(&mut self, command: &str) -> Result<String, JsValue> {
        change_or_throw(self.session.preview(from_json::<Command>(command)?))
    }

    pub fn commit(&mut self) -> Result<String, JsValue> {
        change_to_json(self.session.commit())
    }

    pub fn cancel(&mut self) -> Result<String, JsValue> {
        change_to_json(self.session.cancel())
    }

    #[wasm_bindgen(js_name = adjustLast)]
    pub fn adjust_last(&mut self, command: &str) -> Result<String, JsValue> {
        change_or_throw(self.session.adjust_last(from_json::<Command>(command)?))
    }

    /// JSON `null` when there is nothing to undo.
    pub fn undo(&mut self) -> Result<String, JsValue> {
        to_json(&self.session.undo().map_err(throw)?.map(without_geometry))
    }

    /// JSON `null` when there is nothing to redo.
    pub fn redo(&mut self) -> Result<String, JsValue> {
        to_json(&self.session.redo().map_err(throw)?.map(without_geometry))
    }

    /// Undoes `-steps` steps at once, or redoes `steps` if it is positive. JSON `null` when there
    /// is nothing to undo or redo.
    pub fn walk(&mut self, steps: i32) -> Result<String, JsValue> {
        to_json(
            &self
                .session
                .walk(steps)
                .map_err(throw)?
                .map(without_geometry),
        )
    }

    /// JSON of `HistorySteps`.
    pub fn steps(&self) -> Result<String, JsValue> {
        to_json(&self.session.steps())
    }

    #[wasm_bindgen(js_name = repeatLast)]
    pub fn repeat_last(&mut self) -> Result<String, JsValue> {
        change_or_throw(self.session.repeat_last())
    }

    /// Remembers objects for `paste`, also after another document was opened. `objects` is a JSON
    /// array of ids.
    pub fn copy(&mut self, objects: &str) -> Result<(), JsValue> {
        let objects: Vec<ObjectId> = from_json(objects)?;
        self.clip = Some(self.session.copy(&objects).map_err(throw)?);
        Ok(())
    }

    /// JSON `null` when nothing was copied yet.
    pub fn paste(&mut self) -> Result<String, JsValue> {
        let Some(clip) = self.clip.clone() else {
            return Ok("null".to_owned());
        };
        let document = self.session.document();
        let offset = document.offset_for_clip(&clip).map_err(throw)?;
        change_or_throw(self.session.execute(Command::PasteObjects { clip, offset }))
    }

    /// The bytes of a `.polyfinch` file with only these objects, a JSON array of ids, to be kept as
    /// a shape for all projects. Not compressed yet, like those of `save`.
    #[wasm_bindgen(js_name = savedShape)]
    pub fn saved_shape(
        &self,
        objects: &str,
        thumbnail: Option<Vec<u8>>,
    ) -> Result<Vec<u8>, JsValue> {
        let objects: Vec<ObjectId> = from_json(objects)?;
        let file = self.session.saved_shape(&objects, thumbnail.as_deref());
        file.map_err(throw)
    }

    /// Adds what is in such a file under this name, on the ground and near this place.
    #[wasm_bindgen(js_name = addSaved)]
    pub fn add_saved(
        &mut self,
        file: &[u8],
        name: &str,
        near_x: f32,
        near_y: f32,
    ) -> Result<String, JsValue> {
        change_or_throw(self.session.add_saved(file, name, [near_x, near_y]))
    }

    /// The bytes of a `.polyfinch` file with only this material, to be kept for all projects. Not
    /// compressed yet, like those of `save`.
    #[wasm_bindgen(js_name = savedMaterial)]
    pub fn saved_material(
        &self,
        material: f64,
        thumbnail: Option<Vec<u8>>,
    ) -> Result<Vec<u8>, JsValue> {
        let id = MaterialId(material as u64);
        let file = self.session.saved_material(id, thumbnail.as_deref());
        file.map_err(throw)
    }

    /// The material in such a file, to paint with it.
    #[wasm_bindgen(js_name = materialIn)]
    pub fn material_in(&self, file: &[u8]) -> Result<SavedMaterial, JsValue> {
        self.session
            .material_in(file)
            .map(SavedMaterial)
            .map_err(throw)
    }

    /// Carries out what `SavedMaterial::on` says, as one step.
    #[wasm_bindgen(js_name = executePaint)]
    pub fn execute_paint(
        &mut self,
        saved: &SavedMaterial,
        name: &str,
        on: &str,
    ) -> Result<String, JsValue> {
        change_or_throw(self.session.execute(saved.on(name, on)?))
    }

    /// Shows it, like `preview`.
    #[wasm_bindgen(js_name = previewPaint)]
    pub fn preview_paint(
        &mut self,
        saved: &SavedMaterial,
        name: &str,
        on: &str,
    ) -> Result<String, JsValue> {
        change_or_throw(self.session.preview(saved.on(name, on)?))
    }

    /// What to calculate elsewhere before, like `prepare`.
    #[wasm_bindgen(js_name = preparePaint)]
    pub fn prepare_paint(
        &mut self,
        saved: &SavedMaterial,
        name: &str,
        on: &str,
    ) -> Result<Option<Bytes>, JsValue> {
        let question = self.session.prepare(&saved.on(name, on)?).map_err(throw)?;
        question.as_ref().map(to_bytes).transpose()
    }

    /// The bytes of the user's `.polyfinch` file, not compressed yet: see `tighten`. `thumbnail`
    /// is a PNG. First add `takeJournal` to the journal, then write the file, and call
    /// `markSaved` when that has worked.
    pub fn save(&mut self, thumbnail: Option<Vec<u8>>) -> Result<Vec<u8>, JsValue> {
        self.session.save(thumbnail.as_deref()).map_err(throw)
    }

    /// Like `save`, for automatic copies: the document does not count as saved.
    #[wasm_bindgen(js_name = saveCopy)]
    pub fn save_copy(&mut self, thumbnail: Option<Vec<u8>>) -> Result<Vec<u8>, JsValue> {
        self.session.save_copy(thumbnail.as_deref()).map_err(throw)
    }

    /// The document as a file for `convertFile`. Leaves no trace in the journal.
    pub fn snapshot(&self) -> Result<Vec<u8>, JsValue> {
        self.session.snapshot().map_err(throw)
    }

    /// What the last `save` returned is on the disk now.
    #[wasm_bindgen(js_name = markSaved)]
    pub fn mark_saved(&mut self) {
        self.session.mark_saved();
    }

    /// The document is in no file of the user, for example because it came from a copy.
    #[wasm_bindgen(js_name = markUnsaved)]
    pub fn mark_unsaved(&mut self) {
        self.session.mark_unsaved();
    }

    /// Whether the user's file lacks something.
    #[wasm_bindgen(js_name = isModified)]
    pub fn is_modified(&self) -> bool {
        self.session.is_modified()
    }

    /// The file of a new document for `open`: one cube with edges of so many metres.
    #[wasm_bindgen(js_name = startingFile)]
    pub fn starting_file(size: f32) -> Result<Vec<u8>, JsValue> {
        let document = Document::with_cube(size).map_err(throw)?;
        polyfinch_core::Session::new(document)
            .snapshot()
            .map_err(throw)
    }

    /// Replaces the document by the one that a new user sees, and forgets the history.
    #[wasm_bindgen(js_name = beginNew)]
    pub fn begin_new(&mut self) -> Result<String, JsValue> {
        let document = Document::with_starting_cube().map_err(throw)?;
        to_json(&self.session.reset(document))
    }

    /// Replaces the document by the one in a file and forgets the history.
    pub fn open(&mut self, file: &[u8]) -> Result<String, JsValue> {
        change_or_throw(self.session.open(file))
    }

    /// Text to add to the end of the journal; empty when nothing happened since the last call.
    #[wasm_bindgen(js_name = takeJournal)]
    pub fn take_journal(&mut self) -> String {
        self.session.take_journal()
    }

    /// Effects that would take longer than about this many microseconds are not calculated at
    /// once: see `nextErrand`.
    #[wasm_bindgen(js_name = letEffectsWait)]
    pub fn let_effects_wait(&mut self, microseconds: u32) {
        self.session.let_effects_wait(microseconds.into());
    }

    /// A question for a `Calculator`, whose answer goes to `finishErrand`. `undefined` when
    /// nothing waits, or while the last one is not answered.
    #[wasm_bindgen(js_name = nextErrand)]
    pub fn next_errand(&mut self) -> Result<Option<Bytes>, JsValue> {
        let question = self.session.next_errand().map_err(throw)?;
        question.as_ref().map(to_bytes).transpose()
    }

    /// Whether the document has changed so much that nobody needs the answer any more.
    #[wasm_bindgen(js_name = isErrandOvertaken)]
    pub fn is_errand_overtaken(&self) -> bool {
        self.session.is_errand_overtaken()
    }

    /// JSON of `Change`, or `null` when it changes nothing about what is shown. Throws when there
    /// is not enough memory for it: then `failErrand` is next.
    #[wasm_bindgen(js_name = finishErrand)]
    pub fn finish_errand(&mut self, answer: &Bytes) -> Result<String, JsValue> {
        let change = self.session.finish_errand(Unread::of(answer));
        to_json(&change.map_err(throw)?)
    }

    /// There will be no answer, and the next question must not build on this one.
    #[wasm_bindgen(js_name = abandonErrand)]
    pub fn abandon_errand(&mut self) {
        self.session.abandon_errand();
    }

    /// It cannot be calculated. JSON of `Change`, or `null` like `finishErrand`, also when
    /// `nextErrand` asks for the same once more, with less room for the result.
    #[wasm_bindgen(js_name = failErrand)]
    pub fn fail_errand(&mut self) -> Result<String, JsValue> {
        to_json(&self.session.fail_errand())
    }

    /// What to calculate elsewhere before this command is executed: a question for `makeAhead`, whose
    /// answer goes to `takePrepared`. `undefined` when the command does not take long.
    pub fn prepare(&mut self, command: &str) -> Result<Option<Bytes>, JsValue> {
        let question = self.session.prepare(&from_json(command)?).map_err(throw)?;
        question.as_ref().map(to_bytes).transpose()
    }

    /// Changes nothing yet, but then the command is quick.
    #[wasm_bindgen(js_name = takePrepared)]
    pub fn take_prepared(&mut self, answer: &Bytes) -> Result<(), JsValue> {
        self.session
            .take_prepared(Unread::of(answer))
            .map_err(throw)
    }

    /// The graphics card has no memory for what is shown: the largest results of effects are made
    /// anew, with room for less. JSON of `Change`, or `null` if that would not help.
    #[wasm_bindgen(js_name = showLess)]
    pub fn show_less(&mut self) -> Result<String, JsValue> {
        to_json(&self.session.show_less())
    }

    /// Whether the journal leaves something out because it is too large for a line; `saveCopy`
    /// makes up for it.
    #[wasm_bindgen(js_name = needsCopy)]
    pub fn needs_copy(&self) -> bool {
        self.session.needs_copy()
    }

    /// JSON of `Recovery`. `file` is the last saved file, or `undefined` when there is none.
    pub fn recover(&mut self, file: Option<Vec<u8>>, journal: &str) -> Result<String, JsValue> {
        let recovery = self.session.recover(file.as_deref(), journal);
        to_json(&recovery.map_err(throw)?)
    }

    /// The PNG inside a file, `undefined` when there is none. Does not open the file.
    #[wasm_bindgen(js_name = thumbnailOf)]
    pub fn thumbnail_of(file: &[u8]) -> Result<Option<Vec<u8>>, JsValue> {
        thumbnail(file).map_err(throw)
    }

    /// Adds what `readFile` has found as one step. Answers with
    /// `{ change: Change, warnings: ImportWarning[] }`.
    #[wasm_bindgen(js_name = addParcel)]
    pub fn add_parcel(&mut self, parcel: &Bytes) -> Result<String, JsValue> {
        let imported = Imported::from_parcel(Unread::of(parcel)).map_err(throw)?;
        let warnings = imported.warnings.clone();
        let command = imported.command_for(self.session.document());
        let change = self.session.execute(command).map_err(throw)?;
        to_json(&ImportResult {
            change: without_geometry(change),
            warnings,
        })
    }

    /// Adds a reference picture as one step: `image.add` without sending the picture as text.
    /// `bytes` is the unchanged PNG or JPEG file, `image` JSON of `NewImage`; answers with a
    /// `Change`.
    #[wasm_bindgen(js_name = addImage)]
    pub fn add_image(&mut self, bytes: &[u8], image: &str) -> Result<String, JsValue> {
        let command = from_json::<NewImage>(image)?.into_command(bytes);
        change_or_throw(self.session.execute(command))
    }

    /// Puts a picture on surfaces as one step: `object.setTexture` on these `objects`, or without
    /// them `mesh.setTexture` on these `faces` or the selected ones, without sending the picture as
    /// text. `bytes` is the unchanged PNG or JPEG file, `map` JSON of a `MapKind` unless the
    /// picture is for the colours; answers with a `Change`.
    #[wasm_bindgen(js_name = setTexture)]
    pub fn set_texture(
        &mut self,
        bytes: &[u8],
        objects: Option<String>,
        faces: Option<Vec<u32>>,
        map: Option<String>,
    ) -> Result<String, JsValue> {
        let data = ImageBytes::from(bytes);
        let map = map.as_deref().map(from_json).transpose()?;
        let command = match objects {
            Some(objects) => Command::TextureObjects {
                objects: from_json(&objects)?,
                data,
                map,
            },
            None => Command::TextureFaces { data, map, faces },
        };
        change_or_throw(self.session.execute(command))
    }

    /// Width and height in pixels, from the header of a PNG or JPEG file; throws what `addImage`
    /// would throw.
    #[wasm_bindgen(js_name = imageSize)]
    pub fn image_size(bytes: &[u8]) -> Result<Vec<u32>, JsValue> {
        let (_, pixels) = Image::read_header(bytes).map_err(|error| throw(error.into()))?;
        Ok(pixels.to_vec())
    }

    /// Throws when a picture is not all there. `addImage` takes it nevertheless.
    #[wasm_bindgen(js_name = checkImage)]
    pub fn check_image(bytes: &[u8]) -> Result<(), JsValue> {
        Image::check_whole(bytes).map_err(|error| throw(error.into()))
    }

    /// The largest picture file that `addImage` takes, in bytes.
    #[wasm_bindgen(js_name = largestImage)]
    pub fn largest_image() -> usize {
        Image::MAX_BYTES
    }

    /// Throws what `addImage` would throw about a file of so many bytes, before it is read.
    #[wasm_bindgen(js_name = checkImageBytes)]
    pub fn check_image_bytes(count: f64) -> Result<(), JsValue> {
        Image::check_byte_count(count as usize).map_err(|error| throw(error.into()))
    }

    /// JSON array of `ImageInfo`: every picture that an object shows, once each.
    pub fn images(&self) -> Result<String, JsValue> {
        to_json(&self.session.document().image_infos())
    }

    /// JSON array of `MaterialInfo`.
    pub fn materials(&self) -> Result<String, JsValue> {
        to_json(&self.session.document().material_infos())
    }

    /// `ray` is JSON of `Ray`; answers with a `PaintHit` or `null`.
    #[wasm_bindgen(js_name = paintQuery)]
    pub fn paint_query(&self, ray: &str) -> Result<String, JsValue> {
        let document = self.session.document();
        to_json(&document.paint_query(from_json(ray)?).map_err(throw)?)
    }

    /// Answers with a `Fineness`. The id is an f64 like in `prepareRender`.
    pub fn fineness(&self, object: f64) -> Result<String, JsValue> {
        let id = ObjectId(if object.fract() == 0.0 {
            object as u64
        } else {
            0
        });
        to_json(&self.session.document().fineness(id).map_err(throw)?)
    }

    /// A copy of the PNG or JPEG file of a picture. The id is an f64 like in `prepareRender`.
    #[wasm_bindgen(js_name = imageBytes)]
    pub fn image_bytes(&self, id: f64) -> Result<Vec<u8>, JsValue> {
        let id = ImageId(if id.fract() == 0.0 { id as u64 } else { 0 });
        let image = self.session.document().image(id).map_err(throw)?;
        Ok(image.bytes().to_vec())
    }

    /// `objects` is a JSON array of ids or `null` for everything visible; answers with JSON of
    /// `ExportMeasures`.
    #[wasm_bindgen(js_name = exportMeasures)]
    pub fn export_measures(&self, objects: &str) -> Result<String, JsValue> {
        let objects: Option<Vec<ObjectId>> = from_json(objects)?;
        let measures = self.session.document().export_measures(objects.as_deref());
        to_json(&measures.map_err(throw)?)
    }

    /// What has to lie next to the file that `convertFile` makes with these options: JSON of a
    /// `Companion`, or `null`. The document has to be the one of the `snapshot`.
    #[wasm_bindgen(js_name = exportCompanion)]
    pub fn export_companion(&self, options: &str) -> Result<String, JsValue> {
        let options: ExportOptions = from_json(options)?;
        let companion = self.session.document().export_companion(&options);
        to_json(&companion.map_err(throw)?)
    }

    /// Whether something that is so large has room in a printer, turned on its plate if need be.
    /// Both are JSON of three lengths in metres, along X, Y and Z.
    #[wasm_bindgen(js_name = fitsPlate)]
    pub fn fits_plate(size: &str, plate: &str) -> Result<bool, JsValue> {
        Ok(fits_plate(from_json(size)?, from_json(plate)?))
    }

    /// Computes the buffers of one mesh and keeps them for the getters below.
    /// Everything read from earlier buffers becomes invalid.
    #[wasm_bindgen(js_name = prepareRender)]
    pub fn prepare_render(&mut self, id: f64) -> Result<(), JsValue> {
        // Freed first, so that old and new buffers never need memory at the same time.
        self.buffers = RenderBuffers::default();
        let document = self.session.document();
        self.buffers = document.render_buffers(mesh_id(id)).map_err(throw)?;
        Ok(())
    }

    /// Like `prepareRender`, for the object that is being edited. Answers with JSON of pointer
    /// and length (in elements) of each array, because there are many of them.
    #[wasm_bindgen(js_name = prepareEdit)]
    pub fn prepare_edit(&mut self) -> Result<String, JsValue> {
        self.edit_buffers = EditBuffers::default();
        self.edit_buffers = self.session.document().edit_buffers().map_err(throw)?;
        to_json(&EditPlaces::of(&self.edit_buffers))
    }

    /// How the surface of the object that is being edited lies in its picture: JSON of the
    /// `FlatInfo` as `info` and of pointer and length of each array of the `FlatView` as `places`.
    #[wasm_bindgen(js_name = prepareFlatView)]
    pub fn prepare_flat_view(&mut self) -> Result<String, JsValue> {
        self.flat_view = FlatView::default();
        self.flat_view = self.session.document().flat_view().map_err(throw)?;
        let view = &self.flat_view;
        to_json(&FlatDrawing {
            info: &view.info,
            places: FlatPlaces {
                outlines: place(&view.outlines),
                lines: place(&view.lines),
                marked_corners: place(&view.marked_corners),
                marked_counts: place(&view.marked_counts),
            },
        })
    }

    /// The faces of the flat piece at a place in the picture, none if there is nothing. Where
    /// pieces lie on each other it is the selected one, or the one after it with `next`.
    #[wasm_bindgen(js_name = pieceAt)]
    pub fn piece_at(&self, x: f64, y: f64, next: bool) -> Result<Vec<u32>, JsValue> {
        let document = self.session.document();
        document.piece_at([x, y], next).map_err(throw)
    }

    /// For the one window that draws the scene. `is_known`: it still has what it got for this
    /// mesh the last time. If only points have moved since, this answers with JSON of the places
    /// of `RenderPart`. Otherwise with `null`: it needs new buffers, and what belongs in there
    /// comes from `prepareMoreOfMesh`, also the lines around the faces and where the corners are in
    /// a picture, if they are wanted.
    #[wasm_bindgen(js_name = prepareMeshDrawing)]
    pub fn prepare_mesh_drawing(
        &mut self,
        id: f64,
        is_known: bool,
        with_lines: bool,
        with_uvs: bool,
    ) -> Result<String, JsValue> {
        let wanted = Wanted {
            lines: with_lines,
            uvs: with_uvs,
        };
        self.buffers = RenderBuffers::default();
        self.render_part = RenderPart::default();
        let document = self.session.document();
        let drawing = self.drawn.mesh(document, mesh_id(id), is_known, wanted);
        to_json(&match drawing.map_err(throw)? {
            Drawing::Whole(()) => None,
            Drawing::Part(part) => {
                self.render_part = part;
                Some(RenderPartPlaces::of(&self.render_part))
            }
        })
    }

    /// JSON of the next step for the mesh that needs new buffers, or `null` when there is no more:
    /// `later` if there is nothing to read yet, once the `Room` as `room`, and then the places of
    /// each `RenderPart` as `part`. It stays the mesh that it was, even if the document changes.
    #[wasm_bindgen(js_name = prepareMoreOfMesh)]
    pub fn prepare_more_of_mesh(&mut self) -> Result<String, JsValue> {
        self.render_part = RenderPart::default();
        to_json(&self.drawn.more().map(|more| match more {
            More::Later => MorePlaces::Later,
            More::Room(room) => MorePlaces::Room(room),
            More::Part(part) => {
                self.render_part = part;
                MorePlaces::Part(RenderPartPlaces::of(&self.render_part))
            }
        }))
    }

    /// Nobody needs the rest of that mesh any more.
    #[wasm_bindgen(js_name = leaveMesh)]
    pub fn leave_mesh(&mut self) {
        self.render_part = RenderPart::default();
        self.drawn.give_up();
    }

    /// The same for what is drawn on the object that is being edited: JSON of the places either
    /// of `EditUpdate`, as `part`, or of everything, as `whole`.
    #[wasm_bindgen(js_name = prepareEditDrawing)]
    pub fn prepare_edit_drawing(&mut self, is_known: bool) -> Result<String, JsValue> {
        self.edit_buffers = EditBuffers::default();
        self.edit_update = EditUpdate::default();
        match self.drawn.edit(self.session.document(), is_known) {
            Ok(Drawing::Whole(whole)) => {
                self.edit_buffers = whole;
                to_json(&EditDrawing::Whole(EditPlaces::of(&self.edit_buffers)))
            }
            Ok(Drawing::Part(part)) => {
                self.edit_update = part;
                let part = &self.edit_update;
                to_json(&EditDrawing::Part(EditUpdatePlaces {
                    runs: place(&part.runs),
                    points: place(part.points()),
                    marked_triangles: place(&part.marked_triangles),
                }))
            }
            Err(error) => Err(throw(error)),
        }
    }

    /// The same for how far a soft selection reaches; `soft` is JSON of `Soft`.
    #[wasm_bindgen(js_name = prepareSoft)]
    pub fn prepare_soft(&mut self, soft: &str) -> Result<String, JsValue> {
        let soft = from_json(soft)?;
        self.soft_area = self.session.document().soft_area(soft).map_err(throw)?;
        to_json(&SoftPlaces {
            weights: place(&self.soft_area.weights),
            triangles: place(&self.soft_area.triangles),
        })
    }

    /// The same for where the faces of a mesh look; the id is an f64 like in `prepareRender`.
    #[wasm_bindgen(js_name = prepareDirections)]
    pub fn prepare_directions(&mut self, id: f64) -> Result<String, JsValue> {
        self.directions = FaceDirections::default();
        let document = self.session.document();
        self.directions = document.face_directions(mesh_id(id)).map_err(throw)?;
        to_json(&DirectionPlaces {
            middles: place(&self.directions.middles),
            areas: place(&self.directions.areas),
        })
    }

    #[wasm_bindgen(getter, js_name = positionsPtr)]
    pub fn positions_ptr(&self) -> *const f32 {
        self.buffers.positions.as_ptr()
    }

    #[wasm_bindgen(getter, js_name = positionsLen)]
    pub fn positions_len(&self) -> usize {
        self.buffers.positions.len()
    }

    #[wasm_bindgen(getter, js_name = normalsPtr)]
    pub fn normals_ptr(&self) -> *const f32 {
        self.buffers.normals.as_ptr()
    }

    #[wasm_bindgen(getter, js_name = normalsLen)]
    pub fn normals_len(&self) -> usize {
        self.buffers.normals.len()
    }

    #[wasm_bindgen(getter, js_name = indicesPtr)]
    pub fn indices_ptr(&self) -> *const u32 {
        self.buffers.indices.as_ptr()
    }

    #[wasm_bindgen(getter, js_name = indicesLen)]
    pub fn indices_len(&self) -> usize {
        self.buffers.indices.len()
    }

    #[wasm_bindgen(getter, js_name = triangleFacesPtr)]
    pub fn triangle_faces_ptr(&self) -> *const u32 {
        self.buffers.triangle_faces.as_ptr()
    }

    #[wasm_bindgen(getter, js_name = triangleFacesLen)]
    pub fn triangle_faces_len(&self) -> usize {
        self.buffers.triangle_faces.len()
    }
}

#[cfg(feature = "devtools")]
#[wasm_bindgen]
impl Session {
    /// Replaces the document by a flat grid of `segments` x `segments` quads.
    /// 708 segments are one million triangles.
    #[wasm_bindgen(js_name = loadTestGrid)]
    pub fn load_test_grid(&mut self, segments: u32) -> Result<String, JsValue> {
        let mut document = self.session.document().clone();
        document.replace_with_test_grid(segments).map_err(throw)?;
        self.buffers = RenderBuffers::default();
        to_json(&self.session.reset(document))
    }
}
