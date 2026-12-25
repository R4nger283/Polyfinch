//! Shared by the tests of this crate and of those that use it.

#![expect(clippy::unwrap_used, reason = "only tests use this")]

use std::fs;
use std::path::PathBuf;

/// A folder of its own for each test, removed again when the test ends.
pub struct TempDir(pub PathBuf);

impl TempDir {
    /// The folder does not exist yet.
    pub fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("polyfinch-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        Self(dir)
    }

    pub fn created(name: &str) -> Self {
        let dir = Self::new(name);
        fs::create_dir_all(&dir.0).unwrap();
        dir
    }

    /// The names of everything in the folder, sorted.
    pub fn files(&self) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(&self.0)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
