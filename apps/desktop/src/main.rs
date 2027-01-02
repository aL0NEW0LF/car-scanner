// No console window behind the app in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod actions;
mod adapter;
mod assets;
mod chart_math;
mod codes;
mod console;
mod failure;
#[cfg(test)]
mod fake_link;
mod folders;
mod known_car;
mod live;
mod monitor_tests;
mod reconnect;
mod scanner;
mod settings;
mod silence;
mod theme;
mod trips;
mod ui;
mod units;
mod window;
mod words;

use gpui_kit::{AppContext, application, open_window};

use settings::Settings;
use ui::Workspace;

fn main() {
    // Must run before any window is created, see window.rs.
    window::enable_per_monitor_dpi();

    application().with_assets(assets::AppAssets).run(|cx| {
        gpui_kit::init(cx);
        if let Some(file) = folders::settings_file() {
            Settings::load(file, cx);
        }
        theme::init(cx);
        actions::init(cx);

        open_window(window::options(cx), cx, |window, cx| {
            cx.new(|cx| Workspace::new(window, cx))
        })
        .expect("failed to open the main window");
    });
}
