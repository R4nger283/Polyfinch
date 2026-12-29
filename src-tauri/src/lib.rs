//! The desktop shell: window, dialogs, files on the disk and log. No geometry, no document
//! logic.

mod beside;
mod closing;
mod commands;
mod dialogs;
mod files;
mod launch;
mod logging;
#[cfg(target_os = "linux")]
mod pinch;
mod recent;
mod recovery;
mod settings;
mod shapes;
mod transfers;
mod updates;

use std::ffi::OsString;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::thread;

use polyfinch_files::{disk, error};
use tauri::webview::PageLoadEvent;
use tauri::{
    AppHandle, Context, DragDropEvent, Manager, PhysicalPosition, RunEvent, Window, WindowEvent,
};

use closing::{Decision, Watchers, WindowMessage};
use files::Files;
use launch::Launch;
use recovery::Recovery;
use transfers::Transfers;
use updates::Updates;

/// Lets the smoke test work on a folder of its own instead of the user's.
const DATA_DIR_VARIABLE: &str = "POLYFINCH_DATA_DIR";

/// Every file the app writes for itself lives here.
fn data_dir(app: &AppHandle) -> Result<PathBuf, String> {
    match test_data_dir() {
        Some(dir) => Ok(dir.into()),
        None => app.path().app_data_dir().map_err(|error| error.to_string()),
    }
}

fn test_data_dir() -> Option<OsString> {
    std::env::var_os(DATA_DIR_VARIABLE).filter(|dir| !dir.is_empty())
}

pub fn run() -> tauri::Result<()> {
    logging::install_panic_hook();
    let mut context: Context = tauri::generate_context!();
    let mut builder = tauri::Builder::default();
    let test_data = test_data_dir();
    if let Some(dir) = &test_data {
        // Another program as far as Windows knows, so that it finds only its own second start and
        // never the window in which the user is working.
        let mut hasher = DefaultHasher::new();
        dir.hash(&mut hasher);
        let identifier = &mut context.config_mut().identifier;
        // The letter is for Linux, where no part of such a name may begin with a digit.
        *identifier = format!("{identifier}.t{:x}", hasher.finish());
    }
    // `tauri dev` must open its own window although the installed program is running.
    if test_data.is_some() || !cfg!(debug_assertions) {
        // Has to be the first plugin: it ends the second process before that touches any file.
        builder = builder.plugin(tauri_plugin_single_instance::init(on_second_start));
    }
    let launch = Launch::default();
    launch.remember(
        std::env::args_os().skip(1),
        &std::env::current_dir().unwrap_or_default(),
    );
    let app = builder
        .plugin(tauri_plugin_updater::Builder::new().build())
        // Here and not in `setup`: a second start can arrive while the window is being created.
        .manage(Files::default())
        .manage(Transfers::default())
        .manage(Watchers::default())
        .manage(Updates::default())
        .manage(launch)
        .setup(|app| {
            // These two need the folder, which is only known once the app exists.
            let data = data_dir(app.handle())?;
            app.handle().plugin(logging::plugin(data.join("logs")))?;
            app.manage(Recovery::new(data.join("recovery")));
            log::info!("Polyfinch {} started", app.package_info().version);
            #[cfg(target_os = "linux")]
            for window in app.webview_windows().values() {
                pinch::tell_page(window)?;
            }
            Ok(())
        })
        .on_page_load(|webview, page| {
            // A new page knows nothing of the old one. The first page finds nothing to forget.
            if page.event() == PageLoadEvent::Started {
                forget_page(webview.app_handle(), webview.label());
            }
        })
        .on_window_event(on_window_event)
        .invoke_handler(tauri::generate_handler![
            commands::read_settings,
            commands::write_settings,
            commands::read_progress,
            commands::write_progress,
            commands::write_log,
            commands::read_log,
            commands::choose_file_to_open,
            commands::choose_save_place,
            commands::read_file,
            commands::receive_bytes,
            commands::send_bytes,
            commands::save_file,
            commands::read_beside,
            commands::name_beside,
            commands::save_beside,
            commands::list_recent_files,
            commands::add_recent_file,
            commands::remove_recent_file,
            commands::list_shapes,
            commands::add_shape,
            commands::rename_shape,
            commands::remove_shape,
            commands::start_recovery,
            commands::write_autosave,
            commands::append_journal,
            commands::list_recovery,
            commands::read_autosave,
            commands::read_journal,
            commands::remove_recovery,
            commands::watch_window,
            commands::answer_close,
            commands::set_window_title,
            commands::read_update_state,
            commands::search_update,
            commands::plan_update
        ])
        .build(context)?;
    app.run(|app, event| {
        if let RunEvent::Exit = event {
            updates::install_if_ready(app);
        }
    });
    Ok(())
}

/// Runs in the program that was there first.
fn on_second_start(app: &AppHandle, arguments: Vec<String>, directory: String) {
    let arguments = arguments.into_iter().skip(1).map(OsString::from);
    app.state::<Launch>()
        .remember(arguments, Path::new(&directory));
    for (label, window) in app.webview_windows() {
        // Whoever starts the program wants to see it.
        let shown = window.unminimize().and_then(|()| window.set_focus());
        if let Err(error) = shown {
            log::warn!("The window could not be brought to the front: {error}");
        }
        launch::tell_page(app, &label);
    }
}

fn on_window_event(window: &Window, event: &WindowEvent) {
    let label = window.label();
    match event {
        WindowEvent::CloseRequested { api, .. } => {
            match window.state::<Watchers>().close_pressed(label) {
                Decision::Close => {}
                Decision::Wait => api.prevent_close(),
                Decision::Ask(number) => {
                    api.prevent_close();
                    close_if_silent(window.clone(), number);
                }
            }
        }
        WindowEvent::DragDrop(event) => {
            let message = match event {
                DragDropEvent::Enter { .. } => WindowMessage::DragEntered,
                DragDropEvent::Leave => WindowMessage::DragLeft,
                DragDropEvent::Drop { paths, position } => {
                    let files = window.state::<Files>();
                    WindowMessage::FilesDropped {
                        files: paths.iter().map(|path| files.grant(path)).collect(),
                        place: in_page(window, *position),
                    }
                }
                _ => return,
            };
            window.state::<Watchers>().tell(label, message);
        }
        WindowEvent::Destroyed => forget_page(window.app_handle(), label),
        _ => {}
    }
}

/// GTK counts in the pixels of the page already, whatever the name of the type says.
#[cfg(target_os = "linux")]
fn in_page(_window: &Window, position: PhysicalPosition<f64>) -> [f64; 2] {
    [position.x, position.y]
}

#[cfg(not(target_os = "linux"))]
fn in_page(window: &Window, position: PhysicalPosition<f64>) -> [f64; 2] {
    let scale = window.scale_factor().unwrap_or(1.0);
    [position.x / scale, position.y / scale]
}

fn close_if_silent(window: Window, number: u64) {
    thread::spawn(move || {
        thread::sleep(closing::SILENCE_LIMIT);
        if !window.state::<Watchers>().is_silent(window.label(), number) {
            return;
        }
        log::warn!("The page does not answer; the window closes and the recovery data stays");
        if let Err(error) = window.destroy() {
            log::error!("The window could not be closed: {error}");
        }
    });
}

fn forget_page(app: &AppHandle, window: &str) {
    if let Some(watchers) = app.try_state::<Watchers>() {
        watchers.forget(window);
    }
    if let Some(recovery) = app.try_state::<Recovery>() {
        recovery.release(window);
    }
    if let Some(transfers) = app.try_state::<Transfers>() {
        transfers.forget(window);
    }
}
