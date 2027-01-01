//! The app's look: its colours, light and dark, and its font. The style is that of
//! [T3 Code](https://github.com/pingdotgg/t3code): a black or nearly white page, thin borders, and
//! one blue for what can be acted on.

use std::borrow::Cow;

use gpui_kit::App;
use gpui_kit::component::{Theme, ThemeRegistry};

const THEMES: &str = include_str!("../assets/themes/car-scanner.json");
const LIGHT: &str = "Car Scanner Light";
const DARK: &str = "Car Scanner Dark";

const FONTS: [&[u8]; 3] = [
    include_bytes!("../assets/fonts/inter/Inter-Regular.ttf"),
    include_bytes!("../assets/fonts/inter/Inter-Medium.ttf"),
    include_bytes!("../assets/fonts/inter/Inter-SemiBold.ttf"),
];

/// Call it once, after `gpui_kit::init`. The system decides between light and dark.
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
    Theme::sync_system_appearance(None, cx);
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;
    use gpui_kit::component::{ActiveTheme, Theme, ThemeMode};

    use super::{DARK, LIGHT};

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
}
