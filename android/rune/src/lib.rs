//! The Android test app with its screens in Rust, drawn by Rune. The colours, letters and buttons are
//! the Windows app's own file.

#[allow(dead_code)]
#[path = "../../../rust/src/widgets.rs"]
mod widgets;

mod player;
mod start;
mod ui;

use rune::{App, AppSpec, WindowOptions};

pub fn app() {
    let spec = AppSpec {
        setup: Some(ui::setup),
        poll: Some(ui::poll),
        on_key: Some(ui::on_key),
        fonts: widgets::FONTS,
        families: ("Schibsted Grotesk", "ui-monospace"),
        ..AppSpec::new("BackRow Rune", (400.0, 860.0), ui::Ui::default, ui::view)
    };
    // The movie is on a surface of its own, under this one.
    let mut see_through = WindowOptions::default();
    see_through.transparent = true;
    App::new(spec).window_options(see_through).run();
}

rune::android_main!(app);
