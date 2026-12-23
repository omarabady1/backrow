//! Where BackRow keeps things. A copy that wasn't installed, such as one unzipped to try it, keeps
//! everything apart from the installed app's.

use std::path::PathBuf;
use std::sync::LazyLock;

const NAME: &str = "BackRow";
const TRIAL: &str = "BackRow player test";
/// The installer puts this beside the program.
const UNINSTALLER: &str = "Uninstall BackRow.exe";

/// Everything goes in this one folder instead, for testing.
pub fn only_folder() -> Option<PathBuf> {
    std::env::var_os("BACKROW_FOLDER").map(PathBuf::from)
}

/// Whether this is the installed app, which updates itself and carries on from the released one.
pub fn installed() -> bool {
    static INSTALLED: LazyLock<bool> = LazyLock::new(|| {
        let program = std::env::current_exe().ok();
        let folder = program.as_deref().and_then(std::path::Path::parent);
        folder.is_some_and(|folder| folder.join(UNINSTALLER).is_file())
    });
    *INSTALLED
}

fn own() -> &'static str {
    if installed() { NAME } else { TRIAL }
}

/// Settings, and what can be downloaded again.
pub fn data() -> PathBuf {
    only_folder().map_or_else(
        || {
            dirs::data_local_dir()
                .unwrap_or_else(std::env::temp_dir)
                .join(own())
        },
        |folder| folder.join(".data"),
    )
}

/// Where torrents download to.
pub fn movies() -> PathBuf {
    only_folder().unwrap_or_else(|| {
        dirs::video_dir()
            .or_else(dirs::download_dir)
            .map_or_else(data, |folder| folder.join(own()))
    })
}

/// The data folder of BackRow 0.2.0 and before, if this PC has one. It's only ever read.
pub fn released() -> Option<PathBuf> {
    let folder = std::env::var_os("BACKROW_OLD_FOLDER").map(PathBuf::from);
    folder
        .or_else(|| {
            let apart = only_folder().is_some();
            dirs::config_dir()
                .filter(|_| !apart && cfg!(windows))
                .map(|folder| folder.join(NAME))
        })
        .filter(|folder| folder.is_dir())
}
