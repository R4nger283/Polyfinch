//! The command line. Answers go to standard output as JSON, everything else to standard error.

#![forbid(unsafe_code)]

use std::fs;
use std::io::{self, IsTerminal, Read};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use polyfinch_cli::mcp::Server;
use polyfinch_cli::{
    Answer, CheckInput, ExportInput, Language, OpenInput, PictureInput, Problem, RunInput,
    SaveInput, Step, View, Workshop,
};
use serde_json::{Value, json};

const HELP: &str = "\
Polyfinch without a window, for scripts and AI programs.

  polyfinch-cli catalog [SUBJECT or COMMAND ...]
      How to write commands, as JSON. Without a name: the rules, the subjects and what every
      command is for. With names: the parameters and examples of these.

  polyfinch-cli catalog --all FILE --folder DIR [--replace]
      Writes everything about all commands into FILE.

  polyfinch-cli run STEPS.json --folder DIR [options]
      Carries out the steps, all of them or none. STEPS.json has the form
      [{\"name\": \"object.add\", \"params\": {...}, \"as\": \"Seat\"}, ...]; \"-\" reads it from
      standard input. Then, in this order:
        --open FILE       begin with this .polyfinch file instead of an empty scene
        --dry-run         only tell what would happen; none of the following is done
        --check           look whether it can be printed in 3D
        --save FILE       save as .polyfinch
        --export FILE     write .glb, .gltf, .obj, .3mf, .stl or .ply; can be given several times
        --picture VIEW    write VIEW.png; several times or \"all\". Views: perspective,
                          perspectiveBack, front, back, left, right, top, bottom
        --replace         files that exist already may be replaced

  polyfinch-cli mcp --folder DIR
      MCP server on standard input and output, for AI assistants.

Files are only read and written directly inside DIR, except for STEPS.json itself.
--language en|tr chooses the default names of objects (en).
";

enum Failure {
    Usage(String),
    Problem(Problem),
}

impl From<Problem> for Failure {
    fn from(problem: Problem) -> Self {
        Self::Problem(problem)
    }
}

#[derive(Default)]
struct Options {
    words: Vec<String>,
    folder: Option<PathBuf>,
    language: Language,
    /// Where the whole catalogue goes.
    all: Option<String>,
    open: Option<String>,
    save: Option<String>,
    exports: Vec<String>,
    views: Vec<View>,
    is_dry_run: bool,
    is_checked: bool,
    may_replace: bool,
}

impl Options {
    fn read(arguments: impl IntoIterator<Item = String>) -> Result<Self, String> {
        let mut options = Self::default();
        let mut arguments = arguments.into_iter();
        while let Some(argument) = arguments.next() {
            let mut value = || {
                let value = arguments.next();
                value.ok_or_else(|| format!("{argument} needs a value."))
            };
            match argument.as_str() {
                "--folder" => options.folder = Some(value()?.into()),
                "--all" => options.all = Some(value()?),
                "--open" => options.open = Some(value()?),
                "--save" => options.save = Some(value()?),
                "--export" => options.exports.push(value()?),
                "--dry-run" => options.is_dry_run = true,
                "--check" => options.is_checked = true,
                "--replace" => options.may_replace = true,
                "--language" => {
                    let code = value()?;
                    let language = Language::named(&code);
                    options.language = language.ok_or("The language must be en or tr.")?;
                }
                "--picture" => match value()?.as_str() {
                    "all" => options.views.extend(View::ALL),
                    name => {
                        let view = View::named(name);
                        options
                            .views
                            .push(view.ok_or(format!("There is no view {name}."))?);
                    }
                },
                _ if argument.starts_with("--") => return Err(format!("Unknown: {argument}")),
                _ => options.words.push(argument),
            }
        }
        Ok(options)
    }

    fn folder(&self) -> Result<&Path, Failure> {
        let folder = self.folder.as_deref();
        folder.ok_or_else(|| Failure::Usage("--folder is missing.".into()))
    }

    /// What a dry run leaves out although it was asked for.
    fn left_out(&self) -> Vec<&'static str> {
        [
            ("--check", self.is_checked),
            ("--save", self.save.is_some()),
            ("--export", !self.exports.is_empty()),
            ("--picture", !self.views.is_empty()),
        ]
        .into_iter()
        .filter_map(|(name, is_asked)| is_asked.then_some(name))
        .collect()
    }

    fn workshop(&self) -> Result<Workshop, Failure> {
        Ok(Workshop::new(self.folder()?, self.language)?)
    }
}

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if arguments.is_empty() || arguments.iter().any(|it| it == "--help" || it == "-h") {
        print!("{HELP}");
        return ExitCode::SUCCESS;
    }
    match Options::read(arguments)
        .map_err(Failure::Usage)
        .and_then(|it| carry_out(&it))
    {
        Ok(()) => ExitCode::SUCCESS,
        Err(Failure::Problem(problem)) => {
            let text = serde_json::to_string_pretty(&problem);
            eprintln!("{}", text.unwrap_or(problem.problem));
            ExitCode::from(1)
        }
        Err(Failure::Usage(text)) => {
            eprintln!("{text}\n\n{HELP}");
            ExitCode::from(2)
        }
    }
}

fn carry_out(options: &Options) -> Result<(), Failure> {
    let words: Vec<&str> = options.words.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["catalog"] if options.all.is_some() => write_catalog(options)?,
        ["catalog", ..] if options.all.is_some() => {
            let text = "--all writes everything. Leave the names out.";
            return Err(Failure::Usage(text.into()));
        }
        ["catalog", ..] => {
            let about = options.words.get(1..).unwrap_or_default();
            print(&polyfinch_cli::describe(options.language, about)?);
        }
        ["run", steps] => run(options, steps)?,
        ["mcp"] => serve(options)?,
        _ => return Err(Failure::Usage("Use catalog, run or mcp.".into())),
    }
    Ok(())
}

fn write_catalog(options: &Options) -> Result<(), Failure> {
    let (folder, replace) = (options.folder()?, options.may_replace);
    let file = options.all.as_deref().unwrap_or_default();
    let written = polyfinch_cli::write_catalog(options.language, folder, file, replace)?;
    print(&written);
    Ok(())
}

fn print(value: &Value) {
    println!("{value:#}");
}

fn read_steps(path: &str) -> Result<Vec<Step>, Failure> {
    let failed = |error: io::Error| Problem::new("steps.unreadable", format!("{path}: {error}"));
    let mut text = String::new();
    if path == "-" {
        io::stdin().read_to_string(&mut text).map_err(failed)?;
    } else {
        text = fs::read_to_string(Path::new(path)).map_err(failed)?;
    }
    // Windows PowerShell puts a mark in front of UTF-8 text.
    let text = text.trim_start_matches('\u{feff}');
    Ok(serde_json::from_str(text).map_err(Problem::from)?)
}

fn run(options: &Options, steps: &str) -> Result<(), Failure> {
    let steps = read_steps(steps)?;
    let mut workshop = options.workshop()?;
    if let Some(file) = options.open.clone() {
        workshop.open(OpenInput {
            file,
            discard_changes: false,
        })?;
    }
    let dry_run = options.is_dry_run;
    let mut answers = vec![workshop.run(RunInput { steps, dry_run })?.value];
    if dry_run {
        let left_out = options.left_out();
        // Silence would look like a check that has found nothing.
        if !left_out.is_empty() {
            answers.push(json!({
                "notDone": left_out,
                "why": "With --dry-run nothing is checked, saved, exported or drawn.",
            }));
        }
    } else {
        let mut note = |answer: Answer| answers.push(answer.value);
        let replace = options.may_replace;
        if options.is_checked {
            note(workshop.check(CheckInput::default())?);
        }
        if let Some(file) = options.save.clone() {
            let file = Some(file);
            note(workshop.save(SaveInput { file, replace })?);
        }
        for file in &options.exports {
            note(workshop.export(ExportInput {
                file: file.clone(),
                replace,
                ..ExportInput::default()
            })?);
        }
        if !options.views.is_empty() {
            let views = Some(options.views.clone());
            let input = PictureInput {
                views,
                ..PictureInput::default()
            };
            note(json_of_pictures(&mut workshop, input, replace)?);
        }
    }
    print(&Value::Array(answers));
    Ok(())
}

/// Writes the pictures into files, because a terminal cannot show them.
fn json_of_pictures(
    workshop: &mut Workshop,
    input: PictureInput,
    may_replace: bool,
) -> Result<Answer, Problem> {
    let mut answer = workshop.picture(input)?;
    let mut files = serde_json::Map::new();
    for picture in answer.pictures.drain(..) {
        let name = format!("{}.png", picture.view.name());
        workshop.write_picture(&name, &picture, may_replace)?;
        files.insert(name, picture.caption.into());
    }
    answer.value["pictures"] = json!(files);
    Ok(answer)
}

fn serve(options: &Options) -> Result<(), Failure> {
    let workshop = options.workshop()?;
    if io::stdin().is_terminal() {
        eprintln!(
            "This is an MCP server. An AI assistant starts it and talks to it here; \
             it only uses files in {}. End it with Ctrl+C.",
            workshop.folder()
        );
    }
    let served = Server::new(workshop).serve(io::stdin().lock(), io::stdout().lock());
    match served {
        // The client is gone.
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        Err(error) => Err(Problem::new("mcp.stream", error.to_string()).into()),
        Ok(()) => Ok(()),
    }
}
