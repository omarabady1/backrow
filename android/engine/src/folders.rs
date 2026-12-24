//! Where the app keeps things: Android gives each app folders of its own, which go with it.

use std::path::PathBuf;
use std::sync::OnceLock;

static FOLDERS: OnceLock<(PathBuf, PathBuf)> = OnceLock::new();

/// Said once, before anything else.
pub fn set(data: PathBuf, movies: PathBuf) {
    FOLDERS.set((data, movies)).ok();
}

fn folders() -> &'static (PathBuf, PathBuf) {
    FOLDERS.get().expect("the folders are said at the start")
}

/// Settings, and what can be downloaded again.
pub fn data() -> PathBuf {
    folders().0.clone()
}

/// Where torrents download to.
pub fn movies() -> PathBuf {
    folders().1.clone()
}
