//! What the user chose, and the file that keeps it. All that isn't chosen is as in the Android app
//! (`SettingsPrefs.kt`, `DashboardPrefs.kt`).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use gpui_kit::{App, Global};
use serde_json::{Value, json};

use crate::live::LiveValue;
use crate::units::{Choice, Units};
use crate::words::{self, Language};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeChoice {
    /// As the system is, also when that changes.
    #[default]
    System,
    Light,
    Dark,
}

impl Choice for ThemeChoice {
    const ALL: &'static [Self] = &[Self::System, Self::Light, Self::Dark];

    fn key(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Light => "Light",
            Self::Dark => "Dark",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LanguageChoice {
    /// That of the computer, or English if the app doesn't speak it.
    #[default]
    System,
    Only(Language),
}

impl LanguageChoice {
    fn language(self) -> Language {
        match self {
            Self::System => Language::of_system(),
            Self::Only(language) => language,
        }
    }
}

impl Choice for LanguageChoice {
    const ALL: &'static [Self] = &[
        Self::System,
        Self::Only(Language::English),
        Self::Only(Language::French),
    ];

    fn key(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Only(Language::English) => "en",
            Self::Only(Language::French) => "fr",
        }
    }

    /// Each language in its own words, for whoever can't read the one on screen.
    fn label(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Only(Language::English) => "English",
            Self::Only(Language::French) => "Français",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Settings {
    pub language: LanguageChoice,
    pub theme: ThemeChoice,
    pub units: Units,
    /// The live values that the user doesn't want to see. Those and not the others, so that a value
    /// that another car has, or a later version of the app, is shown.
    hidden: Vec<LiveValue>,
}

static DEFAULT: Settings = Settings {
    language: LanguageChoice::System,
    theme: ThemeChoice::System,
    units: Units::DEFAULT,
    hidden: Vec::new(),
};

/// The settings of the running app.
struct Current {
    settings: Settings,
    /// `None`: they are forgotten when the app closes, as in tests, which must not touch the user's.
    file: Option<PathBuf>,
    /// The last change couldn't be written.
    is_unsaved: bool,
}

impl Global for Current {}

impl Settings {
    /// Reads those of the last time. Before the window opens, so that it has the right colours at once.
    pub fn load(file: PathBuf, cx: &mut App) {
        let settings =
            fs::read_to_string(&file).map_or_else(|_| DEFAULT.clone(), |text| Self::parse(&text));
        words::speak(settings.language.language());
        cx.set_global(Current {
            settings,
            file: Some(file),
            is_unsaved: false,
        });
    }

    pub fn of(cx: &App) -> &Self {
        cx.try_global::<Current>()
            .map_or(&DEFAULT, |current| &current.settings)
    }

    /// Changes them everywhere, and for the next time. It writes the file right away and not in the
    /// background: it is tiny, and the user may close the app next.
    pub fn change(cx: &mut App, edit: impl FnOnce(&mut Self)) {
        let before = Self::of(cx);
        let mut settings = before.clone();
        edit(&mut settings);
        if settings == *before {
            return;
        }
        if settings.language != before.language {
            words::speak(settings.language.language());
        }
        let file = cx
            .try_global::<Current>()
            .and_then(|current| current.file.clone());
        let written = file.as_deref().map_or(Ok(()), |file| settings.write(file));
        cx.set_global(Current {
            settings,
            file,
            is_unsaved: written.is_err(),
        });
        cx.refresh_windows();
    }

    /// Whether the last change will be lost when the app closes.
    pub fn is_unsaved(cx: &App) -> bool {
        cx.try_global::<Current>()
            .is_some_and(|current| current.is_unsaved)
    }

    pub fn is_shown(&self, value: LiveValue) -> bool {
        !self.hidden.contains(&value)
    }

    /// Those of `values` that the user wants to see.
    pub fn shown(&self, values: &[LiveValue]) -> Vec<LiveValue> {
        let shown = values.iter().copied();
        shown.filter(|value| self.is_shown(*value)).collect()
    }

    pub fn show(&mut self, value: LiveValue, shown: bool) {
        self.hidden.retain(|hidden| *hidden != value);
        if !shown {
            self.hidden.push(value);
        }
    }

    pub fn show_all(&mut self) {
        self.hidden.clear();
    }

    /// Takes whatever it can read. What it doesn't know, of another version or after somebody edited the
    /// file, is as if it was never chosen.
    fn parse(text: &str) -> Self {
        let file: Value = serde_json::from_str(text).unwrap_or_default();
        let units = &file["units"];
        let hidden = file["hidden_values"].as_array().into_iter().flatten();
        Self {
            language: chosen(&file["language"]),
            theme: chosen(&file["theme"]),
            units: Units {
                distance: chosen(&units["distance"]),
                temperature: chosen(&units["temperature"]),
                pressure: chosen(&units["pressure"]),
            },
            hidden: hidden
                .filter_map(|key| LiveValue::of_key(key.as_str()?))
                .collect(),
        }
    }

    fn text(&self) -> String {
        let Self {
            language,
            theme,
            units,
            hidden,
        } = self;
        let hidden: Vec<String> = hidden.iter().map(|value| value.key()).collect();
        let file = json!({
            "language": language.key(),
            "theme": theme.key(),
            "units": {
                "distance": units.distance.key(),
                "temperature": units.temperature.key(),
                "pressure": units.pressure.key(),
            },
            "hidden_values": hidden,
        });
        format!("{file:#}\n")
    }

    /// The old file stays until the new one is complete.
    fn write(&self, file: &Path) -> io::Result<()> {
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder)?;
        }
        let new = file.with_extension("json.new");
        fs::write(&new, self.text())?;
        fs::rename(&new, file)
    }
}

fn chosen<C: Choice + Default>(key: &Value) -> C {
    let known = C::ALL.iter().find(|choice| key == choice.key());
    known.copied().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use std::fs;

    use gpui_kit::prelude::*;
    use gpui_kit::{Context, Empty, TestAppContext, Window};
    use serde_json::{Value, json};

    use super::{DEFAULT, LanguageChoice, Settings, ThemeChoice};
    use crate::live::LiveValue;
    use crate::units::{DistanceUnit, PressureUnit, TemperatureUnit, Units};
    use crate::words::Language;

    /// Counts how often it is drawn.
    struct Page(usize);

    impl Render for Page {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            self.0 += 1;
            Empty
        }
    }

    #[gpui_kit::test]
    fn a_change_shows_at_once(cx: &mut TestAppContext) {
        let window = cx.add_window(|_, _| Page(0));
        cx.run_until_parked();
        let before = window.read_with(cx, |page, _| page.0).unwrap();
        cx.update(|cx| Settings::change(cx, |settings| settings.show(SPEED, false)));
        cx.run_until_parked();
        assert!(window.read_with(cx, |page, _| page.0).unwrap() > before);
    }

    const SPEED: LiveValue = LiveValue::VEHICLE_SPEED;

    fn others() -> Settings {
        let mut settings = Settings {
            language: LanguageChoice::Only(Language::French),
            theme: ThemeChoice::Dark,
            units: Units {
                distance: DistanceUnit::Miles,
                temperature: TemperatureUnit::Fahrenheit,
                pressure: PressureUnit::Bar,
            },
            hidden: Vec::new(),
        };
        settings.show(SPEED, false);
        settings.show(LiveValue::Battery, false);
        settings
    }

    #[test]
    fn nothing_is_chosen_at_first() {
        assert_eq!(Settings::default(), DEFAULT);
        assert_eq!(Settings::parse(""), DEFAULT);
    }

    #[test]
    fn the_file_keeps_everything() {
        for settings in [DEFAULT.clone(), others()] {
            assert_eq!(Settings::parse(&settings.text()), settings);
        }
        // Another name would make the app forget what users chose.
        let expected = json!({
            "language": "fr",
            "theme": "dark",
            "units": {"distance": "mi", "temperature": "°F", "pressure": "bar"},
            "hidden_values": ["0D", "battery"],
        });
        let written: Value = serde_json::from_str(&others().text()).unwrap();
        assert_eq!(written, expected);
    }

    #[test]
    fn what_it_does_not_know_is_as_never_chosen() {
        let odd = r#"{"language": "la", "theme": "sepia", "units": {"distance": "mi", "temperature": 7, "pressure": null},
                      "hidden_values": ["0D", "FF", "é", 12, "battery"], "later": true}"#;
        let settings = Settings::parse(odd);
        assert_eq!(settings.language, LanguageChoice::System);
        assert_eq!(settings.theme, ThemeChoice::System);
        assert_eq!(settings.units.distance, DistanceUnit::Miles);
        assert_eq!(settings.units.temperature, TemperatureUnit::Celsius);
        assert_eq!(settings.hidden, [SPEED, LiveValue::Battery]);
        for odd in ["{", "[]", "3", r#"{"units": 1, "hidden_values": {}}"#] {
            assert_eq!(Settings::parse(odd), DEFAULT, "{odd}");
        }
    }

    #[test]
    fn a_value_is_hidden_once_and_shown_at_once() {
        let mut settings = DEFAULT.clone();
        settings.show(SPEED, false);
        settings.show(SPEED, false);
        assert!(!settings.is_shown(SPEED) && settings.is_shown(LiveValue::Battery));
        settings.show(SPEED, true);
        assert_eq!(settings, DEFAULT);
        let mut settings = others();
        settings.show_all();
        assert!(settings.is_shown(SPEED) && settings.is_shown(LiveValue::Battery));
    }

    #[gpui_kit::test]
    fn they_are_there_the_next_time(cx: &mut TestAppContext) {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("Car Scanner").join("settings.json");
        cx.update(|cx| {
            assert_eq!(Settings::of(cx), &DEFAULT);
            Settings::load(file.clone(), cx);
            assert_eq!(Settings::of(cx), &DEFAULT);
            Settings::change(cx, |_| ());
            assert!(!file.exists(), "nothing was chosen");
            for theme in [ThemeChoice::Light, ThemeChoice::Dark] {
                Settings::change(cx, |settings| settings.theme = theme);
            }
            assert!(!Settings::is_unsaved(cx));
            Settings::load(file.clone(), cx);
            assert_eq!(Settings::of(cx).theme, ThemeChoice::Dark);
            assert_eq!(fs::read_dir(file.parent().unwrap()).unwrap().count(), 1);
        });
    }

    #[gpui_kit::test]
    fn they_apply_even_if_they_cannot_be_written(cx: &mut TestAppContext) {
        let folder = tempfile::tempdir().unwrap();
        let in_the_way = folder.path().join("Car Scanner");
        fs::write(&in_the_way, "").unwrap();
        cx.update(|cx| {
            Settings::load(in_the_way.join("settings.json"), cx);
            Settings::change(cx, |settings| settings.show(SPEED, false));
            assert!(!Settings::of(cx).is_shown(SPEED));
            assert!(Settings::is_unsaved(cx));
        });
    }
}
