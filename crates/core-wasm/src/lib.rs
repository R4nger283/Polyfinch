//! Thin bridge between `polyfinch-core` and TypeScript. No logic lives here.
//!
//! Results cross as JSON text. Errors are thrown as `{ code, messageKey, params }`.

#![forbid(unsafe_code)]

use polyfinch_core::io::{self, ImportWarning};
use polyfinch_core::{
    Change, Clip, Command, CoreError, Counter, Document, EditBuffers, FaceDirections, HistoryInfo,
    Image, ImageId, KnifeMemory, KnifePlace, MeshId, NewImage, ObjectId, RenderBuffers, SoftArea,
    thumbnail,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    // Binding the browser's own parser avoids a dependency only for building one object.
    #[wasm_bindgen(js_namespace = JSON, js_name = parse, catch)]
    fn parse_json(text: &str) -> Result<JsValue, JsValue>;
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

/// Reads a file without a document, so that a worker can do it while the window stays responsive.
/// `options` is JSON of `ImportOptions`; answers with JSON of `Imported`, whose command is then
/// for `Session.execute`.
#[wasm_bindgen(js_name = readFile)]
pub fn read_file(bytes: &[u8], options: &str) -> Result<String, JsValue> {
    to_json(&io::import(bytes, &from_json(options)?).map_err(throw)?)
}

/// What `Session.importFile` answers.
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
    soft_area: SoftArea,
    directions: FaceDirections,
    counter: Counter,
    knife: KnifeMemory,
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
    marked_triangles: (usize, usize),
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
            soft_area: SoftArea::default(),
            directions: FaceDirections::default(),
            counter: Counter::default(),
            knife: KnifeMemory::default(),
            clip: None,
        })
    }

    /// JSON array of `ObjectInfo`.
    pub fn objects(&self) -> Result<String, JsValue> {
        to_json(&self.session.document().object_infos().map_err(throw)?)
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
    pub fn knife_line(&mut self, path: &str, sight: &str) -> Result<String, JsValue> {
        let (path, sight): (Vec<KnifePlace>, _) = (from_json(path)?, from_json(sight)?);
        let document = self.session.document();
        let line = document.knife_line(&path, sight, &mut self.knife);
        to_json(&line.map_err(throw)?)
    }

    /// `near` is JSON of a place in the world; answers with `SlideRail` or `null`.
    #[wasm_bindgen(js_name = slideRail)]
    pub fn slide_rail(&self, near: &str) -> Result<String, JsValue> {
        let near = from_json(near)?;
        to_json(&self.session.document().slide_rail(near).map_err(throw)?)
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

    /// The bytes of the user's `.polyfinch` file; `thumbnail` is a PNG. First add `takeJournal`
    /// to the journal, then write the file, and call `markSaved` when that has worked.
    pub fn save(&mut self, thumbnail: Option<Vec<u8>>) -> Result<Vec<u8>, JsValue> {
        self.session.save(thumbnail.as_deref()).map_err(throw)
    }

    /// Like `save`, for automatic copies: the document does not count as saved.
    #[wasm_bindgen(js_name = saveCopy)]
    pub fn save_copy(&mut self, thumbnail: Option<Vec<u8>>) -> Result<Vec<u8>, JsValue> {
        self.session.save_copy(thumbnail.as_deref()).map_err(throw)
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

    /// Reads a file and adds what is in it as one step. `options` is JSON of `ImportOptions`;
    /// answers with `{ change: Change, warnings: ImportWarning[] }`. The same as `readFile` and
    /// `execute`, without sending the geometry back and forth.
    #[wasm_bindgen(js_name = importFile)]
    pub fn import_file(&mut self, bytes: &[u8], options: &str) -> Result<String, JsValue> {
        let imported = io::import(bytes, &from_json(options)?).map_err(throw)?;
        let change = self.session.execute(imported.command).map_err(throw)?;
        to_json(&ImportResult {
            change: without_geometry(change),
            warnings: imported.warnings,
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

    /// Width and height in pixels, from the header of a PNG or JPEG file; throws what `addImage`
    /// would throw.
    #[wasm_bindgen(js_name = imageSize)]
    pub fn image_size(bytes: &[u8]) -> Result<Vec<u32>, JsValue> {
        let (_, pixels) = Image::read_header(bytes).map_err(|error| throw(error.into()))?;
        Ok(pixels.to_vec())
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

    /// A copy of the PNG or JPEG file of a picture. The id is an f64 like in `prepareRender`.
    #[wasm_bindgen(js_name = imageBytes)]
    pub fn image_bytes(&self, id: f64) -> Result<Vec<u8>, JsValue> {
        let id = ImageId(if id.fract() == 0.0 { id as u64 } else { 0 });
        let image = self.session.document().image(id).map_err(throw)?;
        Ok(image.bytes().to_vec())
    }

    /// The bytes of a new file. `options` is JSON of `ExportOptions`.
    #[wasm_bindgen(js_name = exportFile)]
    pub fn export_file(&self, options: &str) -> Result<Vec<u8>, JsValue> {
        let document = self.session.document();
        document.export(&from_json(options)?).map_err(throw)
    }

    /// `objects` is a JSON array of ids or `null` for everything visible; answers with JSON of
    /// `ExportMeasures`.
    #[wasm_bindgen(js_name = exportMeasures)]
    pub fn export_measures(&self, objects: &str) -> Result<String, JsValue> {
        let objects: Option<Vec<ObjectId>> = from_json(objects)?;
        let measures = self.session.document().export_measures(objects.as_deref());
        to_json(&measures.map_err(throw)?)
    }

    /// Computes the buffers of one mesh and keeps them for the getters below.
    /// Everything read from earlier buffers becomes invalid.
    // The id is an f64 because a u64 would be a BigInt in JavaScript. A value that is no whole
    // number becomes 0, an id that is never given out.
    #[wasm_bindgen(js_name = prepareRender)]
    pub fn prepare_render(&mut self, id: f64) -> Result<(), JsValue> {
        let id = MeshId(if id.fract() == 0.0 { id as u64 } else { 0 });
        // Freed first, so that old and new buffers never need memory at the same time.
        self.buffers = RenderBuffers::default();
        self.buffers = self.session.document().render_buffers(id).map_err(throw)?;
        Ok(())
    }

    /// Like `prepareRender`, for the object that is being edited. Answers with JSON of pointer
    /// and length (in elements) of each array, because there are many of them.
    #[wasm_bindgen(js_name = prepareEdit)]
    pub fn prepare_edit(&mut self) -> Result<String, JsValue> {
        self.edit_buffers = EditBuffers::default();
        self.edit_buffers = self.session.document().edit_buffers().map_err(throw)?;
        let buffers = &self.edit_buffers;
        to_json(&EditPlaces {
            points: place(&buffers.points),
            marked_points: place(&buffers.marked_points),
            edges: place(&buffers.edges),
            marked_edges: place(&buffers.marked_edges),
            open_edges: place(&buffers.open_edges),
            sharp_edges: place(&buffers.sharp_edges),
            marked_triangles: place(&buffers.marked_triangles),
        })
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
        let id = MeshId(if id.fract() == 0.0 { id as u64 } else { 0 });
        self.directions = FaceDirections::default();
        self.directions = self.session.document().face_directions(id).map_err(throw)?;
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
