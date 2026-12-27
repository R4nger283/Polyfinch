//! A project that was opened from outside, for instance with a double click in the Explorer.
//! Windows and Linux start the program with its path. When the program is running already, the new
//! process hands its arguments over and ends, so that there is only one window.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use tauri::{AppHandle, Manager};

use crate::closing::{Watchers, WindowMessage};
use crate::disk;
use crate::files::Files;

/// The project that the page has not been told of yet.
#[derive(Default)]
pub struct Launch(Mutex<Option<PathBuf>>);

impl Launch {
    /// `arguments` without the name of the program. Anything but a project is ignored.
    pub fn remember(&self, arguments: impl IntoIterator<Item = OsString>, directory: &Path) {
        if let Some(path) = project_in(arguments, directory) {
            *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(path);
        }
    }

    fn take(&self) -> Option<PathBuf> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).take()
    }
}

/// The page may still be loading; then it is told as soon as it listens.
pub fn tell_page(app: &AppHandle, window: &str) {
    let watchers = app.state::<Watchers>();
    if !watchers.has(window) {
        return;
    }
    if let Some(path) = app.state::<Launch>().take() {
        let file = app.state::<Files>().grant(&path);
        watchers.tell(window, WindowMessage::FileOpened { file });
    }
}

fn project_in(arguments: impl IntoIterator<Item = OsString>, directory: &Path) -> Option<PathBuf> {
    let paths = arguments.into_iter().map(|name| directory.join(name));
    // Without a look at the disk: a missing file gets a message in the window.
    paths.into_iter().find(|path| disk::is_project(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_project_among_the_arguments() {
        let (directory, elsewhere) = if cfg!(windows) {
            (r"C:\Modeller", r"D:\ğş\a.polyfinch")
        } else {
            ("/home/a/Modeller", "/media/ğş/a.polyfinch")
        };
        let find = |arguments: &[&str]| {
            let arguments = arguments.iter().map(OsString::from);
            project_in(arguments, Path::new(directory))
        };
        assert_eq!(find(&[elsewhere]), Some(PathBuf::from(elsewhere)));
        assert_eq!(
            find(&["--flag", "Masa.POLYFINCH", "b.polyfinch"]),
            Some(Path::new(directory).join("Masa.POLYFINCH"))
        );
        assert_eq!(find(&["a.obj", "a.polyfinch.bak"]), None);
        assert_eq!(find(&[]), None);
    }

    #[test]
    fn a_project_is_told_only_once() {
        let launch = Launch::default();
        launch.remember([OsString::from("a.polyfinch")], Path::new("C:\\"));
        // A second start without a file must not make it forget the first one.
        launch.remember([], Path::new("C:\\"));
        assert!(launch.take().is_some());
        assert_eq!(launch.take(), None);
    }
}
