//! Where this player keeps things. All of it is apart from the BackRow app's own folders.

use std::path::PathBuf;

const OWN: &str = "BackRow player test";

/// Everything goes in this one folder instead, for testing.
fn only_folder() -> Option<PathBuf> {
    std::env::var_os("BACKROW_FOLDER").map(PathBuf::from)
}

/// Settings, and what can be downloaded again.
pub fn data() -> PathBuf {
    only_folder().map_or_else(
        || {
            dirs::data_local_dir()
                .unwrap_or_else(std::env::temp_dir)
                .join(OWN)
        },
        |folder| folder.join(".data"),
    )
}

/// Where torrents download to.
pub fn movies() -> PathBuf {
    only_folder().unwrap_or_else(|| {
        dirs::video_dir()
            .or_else(dirs::download_dir)
            .map_or_else(data, |folder| folder.join(OWN))
    })
}
