//! Everything the page may ask for. Thin on purpose: the work is done in the other modules.
//!
//! Commands that touch the disk are marked `(async)`, which runs them beside the main thread:
//! a slow disk must not freeze the window. The settings and the log stay on the main thread,
//! where they run one after another, so two quick saves cannot overtake each other; the other
//! commands are put in order by `src/platform`.

use std::borrow::Cow;
use std::path::PathBuf;
use std::str::FromStr;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};
use tauri::ipc::{Channel, InvokeBody, Request, Response};
use tauri::{AppHandle, Manager, State, WebviewWindow};

use crate::closing::{CloseAnswer, Watchers, WindowMessage};
use crate::dialogs::{self, Filter};
use crate::error::{Code, FileError};
use crate::files::{FileRef, Files};
use crate::kept::Kind;
use crate::launch;
use crate::logging::{self, InterfaceLevel};
use crate::recovery::{self, About, Recovery};
use crate::transfers::{Parcel, Transfers};
use crate::updates::{self, Plan, Search, Standing, Updates};
use crate::{data_dir, kept, recent, settings};

/// The body of a request is taken up by the bytes, so the rest goes into its headers.
const UPLOAD_HEADER: &str = "polyfinch-upload";
const OFFSET_HEADER: &str = "polyfinch-offset";

#[tauri::command]
pub fn read_settings(app: AppHandle) -> Result<Option<String>, String> {
    settings::read(&data_dir(&app)?, settings::SETTINGS).map_err(|error| error.to_string())
}

#[tauri::command]
pub fn write_settings(app: AppHandle, contents: String) -> Result<(), String> {
    settings::write(&data_dir(&app)?, settings::SETTINGS, &contents)
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub fn read_progress(app: AppHandle) -> Result<Option<String>, String> {
    settings::read(&data_dir(&app)?, settings::PROGRESS).map_err(|error| error.to_string())
}

#[tauri::command]
pub fn write_progress(app: AppHandle, contents: String) -> Result<(), String> {
    settings::write(&data_dir(&app)?, settings::PROGRESS, &contents)
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub fn write_log(level: InterfaceLevel, message: String) {
    logging::write_from_interface(level, &message);
}

/// The end of the log, for a report that the user looks at and saves. It is never sent.
#[tauri::command(async)]
pub fn read_log(app: AppHandle) -> Result<Vec<String>, FileError> {
    Ok(logging::last_lines(&own_folder(&app)?.join("logs"))?)
}

#[tauri::command]
pub async fn choose_file_to_open(
    window: WebviewWindow,
    files: State<'_, Files>,
    title: String,
    filters: Vec<Filter>,
) -> Result<Option<FileRef>, FileError> {
    let path = dialogs::open(&window, &title, &filters).await?;
    Ok(path.map(|path| files.grant(&path)))
}

/// `near`: the ticket of a file in whose folder the dialog should start.
#[tauri::command]
pub async fn choose_save_place(
    window: WebviewWindow,
    files: State<'_, Files>,
    title: String,
    filters: Vec<Filter>,
    suggested_name: String,
    near: Option<String>,
) -> Result<Option<FileRef>, FileError> {
    let folder = match near {
        Some(id) => files.path(&id)?.parent().map(PathBuf::from),
        None => None,
    };
    let path = dialogs::save(&window, &title, &filters, &suggested_name, folder).await?;
    Ok(path.map(|path| files.grant_writing(&path)))
}

/// Reads the whole file at once, so it cannot change halfway; the page then fetches the pieces.
/// A file with more than `limit` bytes is refused without being read.
#[tauri::command(async)]
pub fn read_file(
    window: WebviewWindow,
    files: State<'_, Files>,
    transfers: State<'_, Transfers>,
    id: String,
    limit: Option<u64>,
) -> Result<Parcel, FileError> {
    let bytes = files.read(&id, limit)?;
    Ok(transfers.offer(window.label(), bytes))
}

/// One piece of what `read_file`, `read_beside` or `read_autosave` has read.
#[tauri::command(async)]
pub fn receive_bytes(
    window: WebviewWindow,
    transfers: State<'_, Transfers>,
    number: u32,
    offset: usize,
) -> Result<Response, FileError> {
    transfers
        .piece(window.label(), number, offset)
        .map(Response::new)
}

/// Takes over one piece of the bytes for `save_file`, `save_beside` or `write_autosave`.
#[tauri::command(async)]
pub fn send_bytes(
    window: WebviewWindow,
    transfers: State<'_, Transfers>,
    request: Request<'_>,
) -> Result<(), FileError> {
    transfers.add(
        window.label(),
        header(&request, UPLOAD_HEADER)?,
        header(&request, OFFSET_HEADER)?,
        &body(&request)?,
    )
}

#[tauri::command(async)]
pub fn save_file(
    window: WebviewWindow,
    files: State<'_, Files>,
    transfers: State<'_, Transfers>,
    id: String,
    upload: u32,
) -> Result<(), FileError> {
    // Taken first: also when saving is refused, nobody will ask for these bytes again.
    let bytes = transfers.take(window.label(), upload)?;
    files.save(&id, &bytes)
}

/// The materials that a model names, out of its own folder; nothing if they are not there.
#[tauri::command(async)]
pub fn read_beside(
    window: WebviewWindow,
    files: State<'_, Files>,
    transfers: State<'_, Transfers>,
    id: String,
    name: String,
) -> Result<Option<Parcel>, FileError> {
    let bytes = files.read_beside(&id, &name)?;
    Ok(bytes.map(|bytes| transfers.offer(window.label(), bytes)))
}

/// What the materials next to a model can be called without replacing the file of somebody else.
#[tauri::command(async)]
pub fn name_beside(files: State<'_, Files>, id: String, name: String) -> Result<String, FileError> {
    files.name_beside(&id, &name)
}

#[tauri::command(async)]
pub fn save_beside(
    window: WebviewWindow,
    files: State<'_, Files>,
    transfers: State<'_, Transfers>,
    id: String,
    name: String,
    upload: u32,
) -> Result<(), FileError> {
    let bytes = transfers.take(window.label(), upload)?;
    files.save_beside(&id, &name, &bytes)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentFile {
    file: FileRef,
    opened_at: u64,
    state: recent::State,
}

#[tauri::command(async)]
pub fn list_recent_files(
    app: AppHandle,
    files: State<'_, Files>,
) -> Result<Vec<RecentFile>, FileError> {
    let entries = recent::list(&own_folder(&app)?);
    let states = recent::states(&entries);
    Ok(entries
        .iter()
        .zip(states)
        .map(|(entry, state)| RecentFile {
            file: files.grant(&entry.path),
            opened_at: entry.opened_at,
            state,
        })
        .collect())
}

#[tauri::command(async)]
pub fn add_recent_file(
    app: AppHandle,
    files: State<'_, Files>,
    id: String,
) -> Result<(), FileError> {
    let now = recovery::milliseconds(SystemTime::now());
    recent::add(&own_folder(&app)?, &files.path(&id)?, now)
}

#[tauri::command(async)]
pub fn remove_recent_file(
    app: AppHandle,
    files: State<'_, Files>,
    id: String,
) -> Result<(), FileError> {
    recent::remove(&own_folder(&app)?, &files.path(&id)?)
}

/// The shapes or the materials that the user keeps for all projects.
#[tauri::command(async)]
pub fn list_kept(
    app: AppHandle,
    files: State<'_, Files>,
    kind: Kind,
) -> Result<Vec<FileRef>, FileError> {
    let paths = kept::list(&folder_of(&app, kind)?)?;
    Ok(paths.iter().map(|path| files.grant(path)).collect())
}

#[tauri::command(async)]
pub fn add_kept(
    app: AppHandle,
    window: WebviewWindow,
    files: State<'_, Files>,
    transfers: State<'_, Transfers>,
    kind: Kind,
    name: String,
    upload: u32,
) -> Result<FileRef, FileError> {
    let bytes = transfers.take(window.label(), upload)?;
    let path = kept::add(&folder_of(&app, kind)?, &name, &bytes)?;
    Ok(files.grant(&path))
}

#[tauri::command(async)]
pub fn rename_kept(
    app: AppHandle,
    files: State<'_, Files>,
    kind: Kind,
    id: String,
    name: String,
) -> Result<FileRef, FileError> {
    let path = kept::rename(&folder_of(&app, kind)?, &files.path(&id)?, &name)?;
    Ok(files.grant(&path))
}

#[tauri::command(async)]
pub fn remove_kept(
    app: AppHandle,
    files: State<'_, Files>,
    kind: Kind,
    id: String,
) -> Result<(), FileError> {
    kept::remove(&folder_of(&app, kind)?, &files.path(&id)?)
}

#[derive(Deserialize)]
pub struct WorkedOn {
    name: String,
    /// The ticket of the user's file, if there is one.
    file: Option<String>,
}

/// Without a document there is nothing to keep any more.
#[tauri::command(async)]
pub fn start_recovery(
    window: WebviewWindow,
    files: State<'_, Files>,
    recovery: State<'_, Recovery>,
    document: Option<WorkedOn>,
) -> Result<(), FileError> {
    match document {
        Some(WorkedOn { name, file }) => {
            let path = file.map(|id| files.path(&id)).transpose()?;
            recovery.start(window.label(), About { name, path });
        }
        None => recovery.clear(window.label()),
    }
    Ok(())
}

#[tauri::command(async)]
pub fn write_autosave(
    window: WebviewWindow,
    recovery: State<'_, Recovery>,
    transfers: State<'_, Transfers>,
    generation: u64,
    upload: u32,
) -> Result<(), FileError> {
    let bytes = transfers.take(window.label(), upload)?;
    recovery.write_autosave(window.label(), generation, &bytes)
}

#[tauri::command(async)]
pub fn append_journal(
    window: WebviewWindow,
    recovery: State<'_, Recovery>,
    generation: u64,
    first: u64,
    lines: Vec<String>,
) -> Result<(), FileError> {
    recovery.append(window.label(), generation, first, &lines)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoverableWork {
    id: String,
    name: String,
    file: Option<FileRef>,
    saved_at: u64,
    has_autosave: bool,
}

#[tauri::command(async)]
pub fn list_recovery(
    files: State<'_, Files>,
    recovery: State<'_, Recovery>,
) -> Result<Vec<RecoverableWork>, FileError> {
    let entries = recovery.list()?;
    Ok(entries
        .into_iter()
        .map(|entry| RecoverableWork {
            id: entry.id,
            name: entry.about.name,
            file: entry.about.path.map(|path| files.grant(&path)),
            saved_at: entry.saved_at,
            has_autosave: entry.has_autosave,
        })
        .collect())
}

#[tauri::command(async)]
pub fn read_autosave(
    window: WebviewWindow,
    recovery: State<'_, Recovery>,
    transfers: State<'_, Transfers>,
    id: String,
) -> Result<Option<Parcel>, FileError> {
    let bytes = recovery.autosave(&id)?;
    Ok(bytes.map(|bytes| transfers.offer(window.label(), bytes)))
}

#[tauri::command(async)]
pub fn read_journal(recovery: State<'_, Recovery>, id: String) -> Result<Vec<String>, FileError> {
    recovery.journal(&id)
}

#[tauri::command(async)]
pub fn remove_recovery(recovery: State<'_, Recovery>, id: String) -> Result<(), FileError> {
    recovery.remove(&id)
}

/// From now on the page hears about dropped and opened files and is asked before the window
/// closes.
#[tauri::command]
pub fn watch_window(
    window: WebviewWindow,
    watchers: State<'_, Watchers>,
    channel: Channel<WindowMessage>,
) {
    watchers.listen(window.label(), channel);
    launch::tell_page(window.app_handle(), window.label());
}

#[tauri::command]
pub fn answer_close(
    window: WebviewWindow,
    watchers: State<'_, Watchers>,
    answer: CloseAnswer,
) -> Result<(), String> {
    if watchers.answered(window.label(), answer) {
        window.destroy().map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[tauri::command]
pub fn set_window_title(window: WebviewWindow, title: String) -> Result<(), String> {
    window.set_title(&title).map_err(|error| error.to_string())
}

/// Looks for a newer version on the server and downloads it. Takes as long as the line needs.
#[tauri::command]
pub async fn search_update(app: AppHandle) -> Search {
    updates::search(&app).await
}

/// How newer versions are installed here, and whether the last one was.
#[tauri::command]
pub fn read_update_state(app: AppHandle) -> Standing {
    updates::standing(&app)
}

#[tauri::command]
pub fn plan_update(updates: State<'_, Updates>, plan: Plan) {
    updates.plan(plan);
}

fn folder_of(app: &AppHandle, kind: Kind) -> Result<PathBuf, FileError> {
    Ok(own_folder(app)?.join(kind.folder()))
}

fn own_folder(app: &AppHandle) -> Result<PathBuf, FileError> {
    data_dir(app).map_err(|error| FileError::new(Code::Failed, error))
}

fn header<T: FromStr>(request: &Request<'_>, name: &str) -> Result<T, FileError> {
    let value = request.headers().get(name);
    value
        .and_then(|value| value.to_str().ok()?.parse().ok())
        .ok_or_else(|| FileError::new(Code::Failed, format!("bad {name} header")))
}

fn body<'a>(request: &'a Request<'_>) -> Result<Cow<'a, [u8]>, FileError> {
    match request.body() {
        InvokeBody::Raw(bytes) => Ok(Cow::Borrowed(bytes)),
        // Tauri falls back to a list of numbers when the web view refuses its own address for
        // commands. Slow, but the user's work gets saved.
        InvokeBody::Json(numbers) => Vec::deserialize(numbers)
            .map(Cow::Owned)
            .map_err(|_| FileError::new(Code::Failed, "the body is not bytes")),
    }
}
