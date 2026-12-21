//! newo's desktop app: one keyboard-first window over the newo runtime.

// Amounts in source are grouped the Indian way (4_12_350 is 4,12,350), on purpose.
#![allow(clippy::inconsistent_digit_grouping)]

mod brand;
mod sample;
mod ui;

use newo_core::Newo;
use rune::{App, AppSpec, MenuItem, MessageButton, MessageDialog, Shortcut, Titlebar};

use ui::State;

fn init() -> State {
    State::new(Newo::open(Newo::default_path()).unwrap_or_else(|e| {
        // Opened from Spotlight, there is no terminal to read this in.
        eprintln!("newo: {e}");
        MessageDialog::error("newo couldn't open your data").detail(e.to_string()).button(MessageButton::default_action("Quit")).show();
        std::process::exit(1)
    }))
}

/// The made-up household (`--scene sample`).
fn sample(s: &mut State) {
    *s = State::new(sample::household());
}

fn shortcut(keys: &str) -> Shortcut {
    keys.parse().expect("a key newo names itself")
}

fn main() {
    // The Mac app has its icon in the bundle, which macOS draws to match the others in the Dock.
    let bundled = std::env::current_exe().is_ok_and(|exe| exe.parent().is_some_and(|dir| dir.ends_with("Contents/MacOS")));
    if !bundled && let Err(e) = rune::set_app_icon(brand::ICON) {
        eprintln!("newo: app icon: {e}");
    }
    App::new(AppSpec {
        on_key: Some(ui::on_key),
        setup: Some(ui::watch_for_changes),
        poll: Some(ui::poll),
        scenes: &[("sample", sample)],
        fonts: brand::FONTS,
        families: (brand::FAMILY, "ui-monospace"),
        ..AppSpec::new("newo", (760.0, 760.0), init, ui::view)
    })
    .titlebar(Titlebar::new(brand::TITLEBAR))
    // The same keys as in `ui/keys.rs`, which get them first.
    .menu_item(MenuItem::new("Settings…", ui::go_to_settings).key_equivalent(shortcut("cmd+,")).keys_first())
    .menu_item(MenuItem::new("Search…", State::toggle_search).menu("View").key_equivalent(shortcut("cmd+k")).keys_first())
    .run();
}
