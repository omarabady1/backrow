//! Which app Windows takes this for: its place on the taskbar, its icon, and which copies share
//! one window.

use crate::folders;

/// The installed app's name for Windows, and its shortcut's. BackRow 0.2.0 has the same one, so a
/// button pinned to the taskbar stays the app's.
const APP_ID: &str = "com.omarabady.backrow";

/// The number the icon has in the program, see build.rs.
#[cfg(windows)]
const ICON: u16 = 1;

/// What the window is called.
pub fn title() -> &'static str {
    if folders::installed() {
        "BackRow"
    } else {
        "BackRow (Rust test)"
    }
}

/// Only one copy runs for each folder of data, so copies for testing run beside each other.
pub fn one_copy() -> String {
    let folder = folders::only_folder().map_or_else(String::new, |folder| {
        let name = crate::disk_cache::name_of(&folder.to_string_lossy());
        format!(".{}", &name[..12])
    });
    format!("{}{folder}", app_id())
}

fn app_id() -> String {
    let copy = if folders::installed() { "" } else { ".trial" };
    format!("{APP_ID}{copy}")
}

/// Called before there's a window.
#[cfg(windows)]
pub fn tell_windows() {
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SetCurrentProcessExplicitAppUserModelID(id: *const u16) -> i32;
    }
    let id: Vec<u16> = app_id().encode_utf16().chain([0]).collect();
    // SAFETY: the text ends with a zero and outlives the call.
    unsafe { SetCurrentProcessExplicitAppUserModelID(id.as_ptr()) };
    rune::set_app_icon_resource(ICON);
}

#[cfg(not(windows))]
pub fn tell_windows() {}
