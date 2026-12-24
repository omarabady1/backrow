//! The person's own movies and subtitle files. Android names a file they picked with an address
//! that only it can open, such as `content://media/external/video/17`. A path here can be one.

use std::fs::{File, Metadata};
use std::io::Result;
use std::path::Path;
use std::sync::OnceLock;

/// What Android does for such an address.
pub trait Picked: Send + Sync {
    fn open(&self, address: &str) -> Result<File>;
    fn name(&self, address: &str) -> String;
}

static PICKED: OnceLock<Box<dyn Picked>> = OnceLock::new();

pub fn set(picked: Box<dyn Picked>) {
    PICKED.set(picked).ok();
}

fn picked(path: &Path) -> Option<(&'static dyn Picked, &str)> {
    let address = path.to_str().filter(|path| path.starts_with("content:"))?;
    Some((PICKED.get()?.as_ref(), address))
}

pub fn open(path: &Path) -> Result<File> {
    match picked(path) {
        Some((picked, address)) => picked.open(address),
        None => File::open(path),
    }
}

pub fn about(path: &Path) -> Result<Metadata> {
    match picked(path) {
        Some((picked, address)) => picked.open(address)?.metadata(),
        None => std::fs::metadata(path),
    }
}

/// The file's own name, with its ending.
pub fn name(path: &Path) -> String {
    match picked(path) {
        Some((picked, address)) => picked.name(address),
        None => {
            let name = path.file_name().unwrap_or_default();
            name.to_string_lossy().into_owned()
        }
    }
}

/// What mpv opens to play it. For a picked file, it reads the open file, and closes it.
pub fn address(path: &Path) -> String {
    #[cfg(unix)]
    if let Some((picked, address)) = picked(path)
        && let Ok(file) = picked.open(address)
    {
        use std::os::fd::IntoRawFd;
        return format!("fdclose://{}", file.into_raw_fd());
    }
    path.to_string_lossy().into_owned()
}
