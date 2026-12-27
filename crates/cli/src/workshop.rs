//! One open scene and everything that can be done with it. Both the command line and the MCP
//! server work with this and add nothing to it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use polyfinch_core::io::{self, ExportOptions, FormatInfo, ImportOptions, Unit, UpAxis};
use polyfinch_core::{
    Command, Document, HistoryLimits, ObjectId, Packing, PrintOptions, Session, repack,
};
use polyfinch_files::disk::PROJECT_EXTENSION;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::catalog::Catalog;
use crate::check::CheckView;
use crate::folder::{Folder, extension};
use crate::names::Names;
use crate::picture::{Picture, Studio, View};
use crate::problem::Problem;
use crate::summary::{Changes, EditingView, Reader, Totals, tidy};
use crate::texts::{Language, Texts};

const MOST_STEPS: usize = 1000;
/// Together with `HistoryLimits::bytes`; a run is many steps.
const HISTORY: usize = 20_000;
/// Bytes. An AI assistant reads about 25,000 tokens of one answer; this is about 20,000.
const MOST_OF_CATALOG: usize = 60_000;
const PICTURE_WIDTH: u32 = 512;
/// Pixels of both sides of the picture inside a saved file, as in `src/viewport/viewport.ts`.
const THUMBNAIL: u32 = 256;

/// What a tool says: a value for reading, and pictures.
pub struct Answer {
    pub value: Value,
    pub pictures: Vec<Picture>,
}

impl Answer {
    fn new(value: &impl Serialize) -> Result<Self, Problem> {
        Ok(Self {
            value: serde_json::to_value(value)?,
            pictures: vec![],
        })
    }
}

/// Carries out commands in this order: all of them, or none if one is refused. Answers with what
/// was added, changed and removed, in real measures, and with the state of the whole scene. Read
/// the catalog first. One call is one step for undo.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RunInput {
    /// Up to 1000.
    pub steps: Vec<Step>,
    /// Only tell what would happen.
    #[serde(default)]
    pub dry_run: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Step {
    /// A command from the catalog, such as `object.add`.
    pub name: String,
    /// As the catalog describes them.
    #[serde(default)]
    pub params: Map<String, Value>,
    /// Name for the object, group or material that this step makes. Later steps can use it.
    #[serde(rename = "as")]
    pub result: Option<String>,
}

/// An object or a group.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum Which {
    Name(String),
    /// Id of an object.
    Id(u64),
}

/// Describes the scene: every object with its size, place, group and what it is attached to, the
/// size of the whole model, and objects that float or are below the ground. While an object is
/// being edited it also lists the points, edges or faces that `edit.select` can choose from.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SceneInput {
    /// Names of objects or groups. Without it: everything.
    pub objects: Option<Vec<Which>>,
}

/// Shows the model from several sides. Every object gets its own colour, and the answer says
/// which. Look at the model before you call it finished.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PictureInput {
    /// Without it: perspective, front, right and top.
    pub views: Option<Vec<View>>,
    /// Names of objects or groups to show alone, also hidden ones. Without it: everything visible.
    pub objects: Option<Vec<Which>>,
    /// Of each picture in pixels, from 64 to 1600. Without it: 512. The height is 3/4 of it.
    pub width: Option<u32>,
    /// Everything in one colour instead.
    #[serde(default)]
    pub plain: bool,
}

/// Looks whether everything visible can be printed in 3D as it is: whether it fits on the printer,
/// is closed, inside out somewhere, passes through itself, is too thin or hangs in the air. Says
/// where, and gives steps for run that put it right. Use it before you export for a printer, and
/// again after every repair.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CheckInput {
    /// Width, depth and height of what the printer has room for, in metres. Without it: 0.22, 0.22
    /// and 0.25.
    pub plate: Option<[f32; 3]>,
    /// Thinner walls than this are reported, in metres. Without it: 0.001.
    pub thinnest: Option<f32>,
}

/// Takes back whole runs or imports.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UndoInput {
    /// How many. Without it: 1.
    pub runs: Option<usize>,
}

/// Does again what undo took back.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RedoInput {
    /// How many. Without it: 1.
    pub runs: Option<usize>,
}

/// Begins an empty scene.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NewInput {
    /// Give up changes that are not saved.
    #[serde(default)]
    pub discard_changes: bool,
}

/// Lists the files in the folder that can be opened or imported.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FilesInput {}

/// Opens a `.polyfinch` file from the folder instead of the current scene.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OpenInput {
    /// Only the name, without a folder.
    pub file: String,
    /// Give up changes that are not saved.
    #[serde(default)]
    pub discard_changes: bool,
}

/// Adds what is in a file of the folder to the scene: a model from glTF, OBJ, STL or PLY, or an
/// SVG drawing, of which each colour becomes a flat solid body. Materials of an OBJ are taken from
/// the `.mtl` file beside it.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ImportInput {
    /// Only the name, without a folder. Its ending decides the format.
    pub file: String,
    /// What 1 means in the file. Without it: millimetres for STL, metres for the others.
    pub unit: Option<Unit>,
    /// What points up in the file. Without it: the usual axis of the format.
    pub up: Option<UpAxis>,
}

/// Saves the scene as a `.polyfinch` file, which the Polyfinch window can open.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SaveInput {
    /// Only the name, without a folder. Without it: the file that is open.
    pub file: Option<String>,
    /// Replace a file that was not made or opened here.
    #[serde(default)]
    pub replace: bool,
}

/// Writes the model for other programs: `.glb` or `.gltf` (Blender, games, the web), `.obj` (its
/// materials go into a `.mtl` file beside it), `.3mf` (3D printing; use check first), `.stl`
/// (printing with older programs, no colours) or `.ply` (scanning and measuring).
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportInput {
    /// Only the name, without a folder. Its ending decides the format.
    pub file: String,
    /// Names of objects or groups. Without it: everything visible.
    pub objects: Option<Vec<Which>>,
    /// What 1 means in the file. Without it: millimetres for STL, metres for the others. glTF and
    /// 3MF have a fixed unit.
    pub unit: Option<Unit>,
    /// What points up in the file. Without it: the usual axis of the format.
    pub up: Option<UpAxis>,
    /// For 3MF: every object stays a part of its own, for printing in several colours. Otherwise
    /// all of them become one body.
    #[serde(default)]
    pub separate: bool,
    /// For 3MF: width, depth and height of what the printer has room for, in metres. The model is
    /// put in the middle. Without it: 0.22, 0.22, 0.25.
    pub plate: Option<[f32; 3]>,
    /// Replace a file that was not made here.
    #[serde(default)]
    pub replace: bool,
}

/// Says how to write commands. Call it first without parameters: that gives the rules, the
/// subjects, and what every command is for. Then call it once more about everything the work
/// needs, to get the parameters and working examples.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CatalogInput {
    /// Subjects and single commands, for example ["objects", "mesh.bevel"]. Without it: the
    /// overview.
    pub about: Option<Vec<String>>,
}

/// What happened, and how the scene is now.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Report {
    #[serde(skip_serializing_if = "Option::is_none")]
    dry_run: Option<&'static str>,
    #[serde(flatten)]
    changes: Changes,
    /// What an import left out.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    left_out: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    editing: Option<EditingView>,
    scene: Totals,
}

pub struct Workshop {
    session: Session,
    /// The history has single steps; these are its lengths before each run.
    runs: Vec<usize>,
    /// Lengths after each run that was taken back, the next one last.
    undone: Vec<usize>,
    folder: Folder,
    /// Name of the open file.
    file: Option<String>,
    texts: Texts,
    catalog: Catalog,
}

impl Workshop {
    /// Starts with an empty scene. Files are only read and written directly inside `folder`.
    pub fn new(folder: &Path, language: Language) -> Result<Self, Problem> {
        let texts = Texts::new(language)?;
        let limits = HistoryLimits {
            steps: HISTORY,
            ..HistoryLimits::default()
        };
        Ok(Self {
            session: Session::with_limits(Document::default(), limits),
            runs: vec![],
            undone: vec![],
            folder: Folder::new(folder)?,
            file: None,
            catalog: Catalog::new(&texts)?,
            texts,
        })
    }

    pub fn document(&self) -> &Document {
        self.session.document()
    }

    /// For people.
    pub fn folder(&self) -> String {
        self.folder.shown()
    }

    pub fn catalog(&mut self, input: CatalogInput) -> Result<Answer, Problem> {
        let about = input.about.unwrap_or_default();
        if about.is_empty() {
            return Answer::new(&self.catalog.overview());
        }
        let answer = Answer::new(&self.catalog.details(&about)?)?;
        if answer.value.to_string().len() > MOST_OF_CATALOG {
            let text = "That is too much for one answer. Ask about fewer subjects, or about \
                        single commands.";
            return Err(Problem::new("catalog.tooMuch", text));
        }
        Ok(answer)
    }

    pub fn run(&mut self, input: RunInput) -> Result<Answer, Problem> {
        if input.steps.is_empty() || input.steps.len() > MOST_STEPS {
            let text = format!("A run needs 1 to {MOST_STEPS} steps.");
            return Err(Problem::new("run.badLength", text));
        }
        let mut trial = self.session.clone();
        for (index, step) in input.steps.into_iter().enumerate() {
            let name = step.name.clone();
            self.step(&mut trial, step).map_err(|problem| {
                let entry = self.catalog.entry(&name);
                let example = entry.map_or(Value::Null, |entry| entry.example.clone());
                problem.at(index + 1, &name, example)
            })?;
        }
        self.finish(trial, input.dry_run, vec![])
    }

    /// Carries out one step in `trial`, which is thrown away if anything fails.
    fn step(&self, trial: &mut Session, step: Step) -> Result<(), Problem> {
        let entry = self.catalog.entry(&step.name)?;
        let before = trial.document().clone();
        let names = || Names::of(&before, &self.texts);
        let command = entry.command(Value::Object(step.params), names)?;
        if let Some(result) = &step.result
            && Names::of(&before, &self.texts).is_taken(result)
        {
            return Err(taken(result));
        }
        trial.execute(command)?;
        if let Some(result) = &step.result {
            let commands = naming(&before, trial.document(), result);
            if commands.is_empty() {
                return Err(nothing_to_name(&step.name));
            }
            let is_material = matches!(commands[..], [Command::RenameMaterial { .. }, ..]);
            if is_material && Names::of(&before, &self.texts).is_material(result) {
                return Err(taken(result));
            }
            for command in commands {
                trial.execute(command)?;
            }
        }
        Ok(())
    }

    /// Tells the difference between the scene and `trial`, and makes it real unless it is a trial.
    fn finish(
        &mut self,
        mut trial: Session,
        dry_run: bool,
        left_out: Vec<String>,
    ) -> Result<Answer, Problem> {
        let report = Report {
            dry_run: dry_run.then_some("Nothing was changed. This is what would happen."),
            left_out,
            ..self.report(self.document(), trial.document())?
        };
        if !dry_run {
            // The journal is for the window. Nobody reads it here.
            drop(trial.take_journal());
            self.runs.push(self.session.depth());
            self.undone.clear();
            self.session = trial;
        }
        Answer::new(&report)
    }

    fn report(&self, before: &Document, after: &Document) -> Result<Report, Problem> {
        let (before, after) = [before, after]
            .map(|it| Reader::new(it, &self.texts))
            .into();
        Ok(Report {
            dry_run: None,
            changes: after.changes_since(&before)?,
            left_out: vec![],
            editing: after.editing(false)?,
            scene: after.totals()?,
        })
    }

    pub fn undo(&mut self, input: UndoInput) -> Result<Answer, Problem> {
        let before = self.document().clone();
        for index in 0..input.runs.unwrap_or(1) {
            let Some(depth) = self.runs.pop() else {
                if index > 0 {
                    break;
                }
                return Err(Problem::new("undo.nothing", "There is nothing to undo."));
            };
            self.undone.push(self.session.depth());
            self.walk_to(depth)?;
        }
        Answer::new(&self.report(&before, self.document())?)
    }

    pub fn redo(&mut self, input: RedoInput) -> Result<Answer, Problem> {
        let before = self.document().clone();
        for index in 0..input.runs.unwrap_or(1) {
            let Some(depth) = self.undone.pop() else {
                if index > 0 {
                    break;
                }
                return Err(Problem::new("redo.nothing", "There is nothing to redo."));
            };
            self.runs.push(self.session.depth());
            self.walk_to(depth)?;
        }
        Answer::new(&self.report(&before, self.document())?)
    }

    fn walk_to(&mut self, depth: usize) -> Result<(), Problem> {
        let is_there = |session: &Session| session.depth() == depth;
        while !is_there(&self.session) {
            let change = if self.session.depth() > depth {
                self.session.undo()?
            } else {
                self.session.redo()?
            };
            if change.is_none() {
                // Older steps were dropped to save memory. Runs before this one are gone too.
                self.runs.clear();
                break;
            }
        }
        drop(self.session.take_journal());
        Ok(())
    }

    pub fn scene(&mut self, input: SceneInput) -> Result<Answer, Problem> {
        let wanted = match input.objects {
            Some(objects) => self.find(&objects)?,
            None => self.document().object_ids().collect(),
        };
        let reader = Reader::new(self.document(), &self.texts);
        let (objects, not_listed) = reader.views(&wanted)?;
        let mut value = json!({
            "file": self.file,
            "isSaved": !self.session.is_modified(),
            "scene": reader.totals()?,
            "objects": objects,
            "groups": reader.groups(),
        });
        let materials = reader.materials(None);
        if !materials.is_empty() {
            value["materials"] = serde_json::to_value(materials)?;
        }
        if not_listed > 0 {
            value["notListed"] = not_listed.into();
        }
        if let Some(editing) = reader.editing(true)? {
            value["editing"] = serde_json::to_value(editing)?;
        }
        Answer::new(&value)
    }

    pub fn picture(&mut self, input: PictureInput) -> Result<Answer, Problem> {
        let wanted = input
            .objects
            .map(|objects| self.find(&objects))
            .transpose()?;
        let width = input.width.unwrap_or(PICTURE_WIDTH);
        if !(64..=1600).contains(&width) {
            let text = "The width of a picture must be 64 to 1600 pixels.";
            return Err(Problem::new("picture.badWidth", text));
        }
        let usual = [View::Perspective, View::Front, View::Right, View::Top];
        let mut views = input.views.unwrap_or_else(|| usual.to_vec());
        // Each of them once is enough.
        let mut seen = vec![];
        views.retain(|view| {
            !seen.contains(view) && {
                seen.push(*view);
                true
            }
        });

        let studio = Studio::new(self.document(), wanted.as_ref(), !input.plain)?;
        let studio = studio.ok_or_else(|| {
            Problem::new(
                "picture.nothing",
                "There is nothing visible to take a picture of.",
            )
        })?;
        let reader = Reader::new(self.document(), &self.texts);
        let colors = studio.colors.iter().take(60);
        let colors: Map<_, _> = colors
            .map(|(id, color)| (reader.name(*id), Value::from(*color)))
            .collect();
        let pictures = views.into_iter();
        let pictures = pictures.map(|view| studio.picture(view, width, width * 3 / 4));
        Ok(Answer {
            value: if input.plain {
                json!({})
            } else {
                json!({ "colors": colors })
            },
            pictures: pictures.collect(),
        })
    }

    pub fn check(&mut self, input: CheckInput) -> Result<Answer, Problem> {
        let usual = PrintOptions::default();
        let options = PrintOptions {
            plate: input.plate.unwrap_or(usual.plate),
            thinnest: input.thinnest.unwrap_or(usual.thinnest),
        };
        let check = self.document().check_print(&options, &|_| {})?;
        let reader = Reader::new(self.document(), &self.texts);
        let names = Names::of(self.document(), &self.texts);
        let step = |command: &Command| self.catalog.step(command, &names);
        Answer::new(&CheckView::of(&check, &reader, step)?)
    }

    pub fn begin_new(&mut self, input: NewInput) -> Result<Answer, Problem> {
        self.keep_changes(input.discard_changes)?;
        self.session.reset(Document::default());
        self.forget(None);
        Answer::new(&json!({ "scene": "empty" }))
    }

    pub fn files(&mut self, _: FilesInput) -> Result<Answer, Problem> {
        let formats = io::formats();
        let extensions = formats.iter().filter(|format| format.can_import);
        let mut extensions: Vec<_> = extensions
            .flat_map(|format| format.extensions.iter().copied())
            .collect();
        extensions.push(PROJECT_EXTENSION);
        let files = self.folder.list(&extensions)?.into_iter();
        let files = files.map(|(name, bytes)| json!({ "file": name, "bytes": bytes }));
        Answer::new(&json!({ "folder": self.folder(), "files": files.collect::<Vec<_>>() }))
    }

    pub fn open(&mut self, input: OpenInput) -> Result<Answer, Problem> {
        self.keep_changes(input.discard_changes)?;
        if extension(&input.file) != PROJECT_EXTENSION {
            let text = "Only .polyfinch files can be opened. Use import for other formats.";
            return Err(Problem::new("file.wrongFormat", text));
        }
        let bytes = self.folder.read(&input.file)?;
        self.session.open(&bytes)?;
        self.folder.adopt(&input.file);
        self.forget(Some(input.file));
        self.scene(SceneInput::default())
    }

    /// Changes that are in no file are only given up on purpose.
    fn keep_changes(&self, may_discard: bool) -> Result<(), Problem> {
        if may_discard || !self.session.is_modified() {
            return Ok(());
        }
        let text = "The scene has changes that are not saved. Save first, or give \
                    \"discardChanges\": true to lose them.";
        Err(Problem::new("scene.notSaved", text))
    }

    fn forget(&mut self, file: Option<String>) {
        drop(self.session.take_journal());
        self.runs.clear();
        self.undone.clear();
        self.file = file;
    }

    pub fn import(&mut self, input: ImportInput) -> Result<Answer, Problem> {
        let format = format_of(&input.file, |format| format.can_import)?;
        let bytes = self.folder.read(&input.file)?;
        // One that is missing or cannot be read leaves parts plain, and the answer says so.
        let beside = io::companions(&bytes, format.id)?.into_iter();
        let beside = beside.filter_map(|name| self.folder.read(&name).ok());
        let companions = beside.map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
        let options = ImportOptions {
            companions: companions.collect(),
            format: format.id.to_owned(),
            name: stem(&input.file),
            unit: input.unit,
            up: input.up,
        };
        let imported = io::import(&bytes, &options)?;
        let left_out = imported.warnings.iter().map(|warning| {
            let text = self.texts.get(&warning.message_key);
            let text = text.unwrap_or(&warning.message_key);
            text.replace("{{count}}", &warning.count.to_string())
        });
        let left_out = left_out.collect();
        let mut trial = self.session.clone();
        trial.execute(imported.command_for(self.document()))?;
        self.finish(trial, false, left_out)
    }

    pub fn save(&mut self, input: SaveInput) -> Result<Answer, Problem> {
        let file = input.file.or_else(|| self.file.clone()).ok_or_else(|| {
            Problem::new(
                "file.noName",
                "The scene has no file yet. Give a name in \"file\".",
            )
        })?;
        let file = match extension(&file).as_str() {
            PROJECT_EXTENSION => file,
            _ => format!("{file}.{PROJECT_EXTENSION}"),
        };
        let studio = Studio::new(self.document(), None, false)?;
        let picture = studio.map(|it| it.picture(View::Perspective, THUMBNAIL, THUMBNAIL).png);
        let bytes = repack(&self.session.save(picture.as_deref())?, Packing::Tight)?;
        self.folder.write(&file, &bytes, input.replace)?;
        self.session.mark_saved();
        self.file = Some(file.clone());
        Answer::new(&json!({ "saved": file, "folder": self.folder(), "bytes": bytes.len() }))
    }

    pub fn export(&mut self, input: ExportInput) -> Result<Answer, Problem> {
        let format = format_of(&input.file, |format| format.can_export)?;
        let objects = input
            .objects
            .map(|objects| self.find(&objects))
            .transpose()?;
        let objects: Option<Vec<_>> = objects.map(|ids| ids.into_iter().collect());
        let measures = self.document().export_measures(objects.as_deref())?;
        let reader = Reader::new(self.document(), &self.texts);
        let names: BTreeMap<_, _> = self
            .document()
            .object_ids()
            .map(|id| (id, reader.name(id)))
            .collect();
        let options = ExportOptions {
            format: format.id.to_owned(),
            objects,
            names,
            unit: input.unit,
            up: input.up,
            plate: input.plate,
            separate: input.separate,
            file_name: Some(stem(&input.file)),
        };
        let bytes = self.document().export(&options)?;
        let beside = self.document().export_companion(&options)?;
        // First: if it would replace something, the model must not refer to that.
        if let Some(beside) = &beside {
            let bytes = beside.text.as_bytes();
            self.folder.write(&beside.name, bytes, input.replace)?;
        }
        self.folder.write(&input.file, &bytes, input.replace)?;
        let size = [measures.width, measures.depth, measures.height].map(tidy);
        let mut answer = json!({
            "exported": input.file,
            "folder": self.folder(),
            "bytes": bytes.len(),
            "objects": measures.object_count,
            "triangles": measures.triangle_count,
            "sizeInMetres": size,
        });
        if let Some(beside) = beside {
            answer["materialsIn"] = beside.name.into();
        }
        Answer::new(&answer)
    }

    /// For the command line, which cannot show pictures.
    pub fn write_picture(
        &mut self,
        file: &str,
        picture: &Picture,
        may_replace: bool,
    ) -> Result<(), Problem> {
        self.folder.write(file, &picture.png, may_replace)
    }

    fn find(&self, wanted: &[Which]) -> Result<BTreeSet<ObjectId>, Problem> {
        let names = Names::of(self.document(), &self.texts);
        let mut found = BTreeSet::new();
        for which in wanted {
            match which {
                Which::Name(name) => found.extend(names.objects(name)?),
                Which::Id(id) => {
                    self.document().object(ObjectId(*id))?;
                    found.insert(ObjectId(*id));
                }
            }
        }
        Ok(found)
    }
}

fn stem(file: &str) -> String {
    let stem = Path::new(file).file_stem().unwrap_or_default();
    stem.to_string_lossy().into_owned()
}

/// Gives a name to what is new: to the outermost group if there is one, otherwise to every
/// object, and to a material only if there is nothing else. Several of them are numbered by the
/// core.
fn naming(before: &Document, after: &Document, text: &str) -> Vec<Command> {
    let is_new = |id| before.group(id).is_err();
    let groups = after.group_infos().into_iter();
    let groups: Vec<_> = groups
        .filter(|group| is_new(group.id) && !group.parent.is_some_and(is_new))
        .map(|group| group.id)
        .collect();
    if !groups.is_empty() {
        let rename = |group| Command::RenameGroup {
            group,
            text: text.to_owned(),
        };
        return groups.into_iter().map(rename).collect();
    }
    let objects = after.object_ids().filter(|id| before.object(*id).is_err());
    let rename = |object| Command::RenameObject {
        object,
        text: text.to_owned(),
    };
    let objects: Vec<_> = objects.map(rename).collect();
    if !objects.is_empty() {
        return objects;
    }
    let materials = after.materials().map(|(id, _)| id);
    let materials = materials.filter(|id| before.material(*id).is_err());
    let rename = |material| Command::RenameMaterial {
        material,
        text: text.to_owned(),
    };
    materials.map(rename).collect()
}

fn taken(name: &str) -> Problem {
    let text = format!("\"{name}\" exists already. Choose another name in \"as\".");
    Problem::new("name.taken", text)
}

fn nothing_to_name(command: &str) -> Problem {
    let text = format!("{command} makes nothing new, so \"as\" has nothing to name. Leave it out.");
    Problem::new("name.nothingNew", text)
}

fn format_of(file: &str, is_fit: impl Fn(&FormatInfo) -> bool) -> Result<FormatInfo, Problem> {
    let ending = extension(file);
    let formats = io::formats().into_iter().filter(is_fit);
    let mut known = Vec::new();
    for format in formats {
        if format.extensions.contains(&ending.as_str()) {
            return Ok(format);
        }
        known.extend(format.extensions.iter().map(|ending| format!(".{ending}")));
    }
    let text = format!("The name must end in one of: {}.", known.join(", "));
    Err(Problem::new("file.wrongFormat", text))
}
