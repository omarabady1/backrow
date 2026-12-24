//! The person's own movies and subtitle files. On Android they're reached another way, so the
//! phone has its own of these in `android/engine/src/own_files.rs`.

use std::fs::{File, Metadata};
use std::io::Result;
use std::path::Path;

pub fn open(path: &Path) -> Result<File> {
    File::open(path)
}

pub fn about(path: &Path) -> Result<Metadata> {
    std::fs::metadata(path)
}

/// The file's own name, with its ending.
pub fn name(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

/// What mpv opens to play it.
pub fn address(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}
