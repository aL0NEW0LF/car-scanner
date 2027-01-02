//! The app's look: its colours, light and dark, and its font. The style is that of
//! [T3 Code](https://github.com/pingdotgg/t3code): a black or nearly white page, thin borders, and
//! one blue for what can be acted on.

use std::borrow::Cow;

use gpui_kit::component::{Theme, ThemeMode, ThemeRegistry};
use gpui_kit::{App, Window, WindowAppearance};

use crate::settings::{Settings, ThemeChoice};

const THEMES: &str = include_str!("../assets/themes/car-scanner.json");
const LIGHT: &str = "Car Scanner Light";
const DARK: &str = "Car Scanner Dark";

const FONTS: [&[u8]; 3] = [
    include_bytes!("../assets/fonts/inter/Inter-Regular.ttf"),
    include_bytes!("../assets/fonts/inter/Inter-Medium.ttf"),
    include_bytes!("../assets/fonts/inter/Inter-SemiBold.ttf"),
];

/// Call it once, after `gpui_kit::init` and once the settings are there.
pub fn init(cx: &mut App) {
    let fonts = FONTS.iter().map(|font| Cow::Borrowed(*font)).collect();
    cx.text_system()
        .add_fonts(fonts)
        .expect("the built-in font can be read");

    let registry = ThemeRegistry::global_mut(cx);
    registry
        .load_themes_from_str(THEMES)
        .expect("the built-in themes can be read");
    let light = registry.themes()[LIGHT].clone();
    let dark = registry.themes()[DARK].clone();
    Theme::update(cx, |theme| {
        theme.light_theme = light;
        theme.dark_theme = dark;
    });
    apply(None, cx);
}

/// Shows the colours that the user chose: after they chose, and at the start.
pub fn apply(window: Option<&mut Window>, cx: &mut App) {
    let (mode, frame) = match Settings::of(cx).theme {
        ThemeChoice::System => {
            cx.set_window_appearance(None);
            return Theme::sync_system_appearance(window, cx);
        }
        ThemeChoice::Light => (ThemeMode::Light, WindowAppearance::Light),
        ThemeChoice::Dark => (ThemeMode::Dark, WindowAppearance::Dark),
    };
    // What macOS draws around the window.
    cx.set_window_appearance(Some(frame));
    Theme::change(mode, window, cx);
}

/// The system changed between light and dark.
pub fn system_changed(window: &mut Window, cx: &mut App) {
    if Settings::of(cx).theme == ThemeChoice::System {
        Theme::sync_system_appearance(Some(window), cx);
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::component::{ActiveTheme, Theme, ThemeMode};
    use gpui_kit::{AppContext as _, Empty, TestAppContext};

    use super::{DARK, LIGHT};
    use crate::settings::{Settings, ThemeChoice};

    #[gpui_kit::test]
    fn both_themes_are_used(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            super::init(cx);

            Theme::change(ThemeMode::Dark, None, cx);
            assert_eq!(cx.theme().theme_name().as_ref(), DARK);
            assert_eq!(cx.theme().background, gpui_kit::black());
            assert_eq!(cx.theme().font_family.as_ref(), "Inter");

            Theme::change(ThemeMode::Light, None, cx);
            assert_eq!(cx.theme().theme_name().as_ref(), LIGHT);
            assert!(cx.theme().background.l > 0.98);
        });
    }

    #[gpui_kit::test]
    fn the_user_decides_or_the_system(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            super::init(cx);
            let of_system = cx.theme().is_dark();
            for (choice, is_dark) in [
                (ThemeChoice::Dark, true),
                (ThemeChoice::Light, false),
                (ThemeChoice::System, of_system),
            ] {
                Settings::change(cx, |settings| settings.theme = choice);
                super::apply(None, cx);
                assert_eq!(cx.theme().is_dark(), is_dark, "{choice:?}");
            }
        });
    }

    #[gpui_kit::test]
    fn a_change_of_the_system_counts_only_if_it_decides(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            super::init(cx);
        });
        let window = cx.add_window(|_, _| Empty);
        cx.update_window(window.into(), |_, window, cx| {
            // The system of the tests is light.
            for (choice, is_dark) in [(ThemeChoice::Dark, true), (ThemeChoice::System, false)] {
                Settings::change(cx, |settings| settings.theme = choice);
                Theme::change(ThemeMode::Dark, None, cx);
                super::system_changed(window, cx);
                assert_eq!(cx.theme().is_dark(), is_dark, "{choice:?}");
            }
        })
        .unwrap();
    }
}
