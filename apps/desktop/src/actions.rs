//! Keyboard actions that work everywhere in the app.

use gpui_kit::{App, KeyBinding};

gpui_kit::actions!(car_scanner, [Quit, ToggleSidebar, OpenSettings]);

const IS_MAC: bool = cfg!(target_os = "macos");

pub fn init(cx: &mut App) {
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.bind_keys([
        KeyBinding::new(if IS_MAC { "cmd-q" } else { "ctrl-q" }, Quit, None),
        KeyBinding::new(if IS_MAC { "cmd-b" } else { "ctrl-b" }, ToggleSidebar, None),
        KeyBinding::new(if IS_MAC { "cmd-," } else { "ctrl-," }, OpenSettings, None),
    ]);
}
