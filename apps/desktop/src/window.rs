//! Main window setup.

use gpui_kit::component::TitleBar;
use gpui_kit::{App, Bounds, TitlebarOptions, WindowBounds, WindowOptions, px, size};

const TITLE: &str = "Car Scanner";

pub fn options(cx: &App) -> WindowOptions {
    let bounds = Bounds::centered(None, size(px(1024.), px(720.)), cx);
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        // The app draws the title bar itself: see ui/mod.rs. The title is for the taskbar.
        titlebar: Some(TitlebarOptions {
            title: Some(TITLE.into()),
            ..TitleBar::title_bar_options()
        }),
        window_min_size: Some(size(px(560.), px(420.))),
        ..TitleBar::window_options()
    }
}

/// gpui only embeds its DPI-awareness manifest in its own examples, not in
/// our executable. Without it Windows reports a scale of 1.0 while the window
/// is rendered at e.g. 150%, so the content is drawn at the wrong size.
/// Declare the process "Per-Monitor V2" before any window is created.
#[cfg(windows)]
pub fn enable_per_monitor_dpi() {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn SetProcessDpiAwarenessContext(value: isize) -> i32;
    }
    const DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2: isize = -4;
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

#[cfg(not(windows))]
pub fn enable_per_monitor_dpi() {}
