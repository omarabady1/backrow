//! Puts the icon, the version and the manifest into the Windows program.

use rune_update::win_install::resources::{Resources, embed};
use std::path::Path;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var_os("CARGO_CFG_WINDOWS").is_none() {
        return;
    }
    let resources = Resources::new(
        Path::new("installer/icon.ico"),
        Path::new("installer/BackRow.manifest"),
        "BackRow.exe",
        env!("CARGO_PKG_VERSION"),
    )
    .names("BackRow", "BackRow", "Omar");
    embed(&resources).expect("the icon and the version fit in the program");
}
