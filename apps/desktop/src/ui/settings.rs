//! The page with the settings. Which live values are shown is chosen on their own page, see
//! `choose_values.rs`.

use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Toggle, ToggleGroup, ToggleVariants as _};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, TestSupportExt as _, div};

use super::parts::{PAGE_WIDTH, Section, Tone, column, notice, row};
use crate::settings::{Settings, ThemeChoice};
use crate::units::Choice;
use crate::words::Text;
use crate::{t, theme};

fn units_note() -> Text {
    t!(
        "Trip files stay in metric units, so their columns are the same for every tool that reads \
         them. The Console shows what the car sends, as it is."
    )
}

pub fn settings_page(cx: &App) -> AnyElement {
    let Settings {
        language,
        theme,
        units,
        ..
    } = Settings::of(cx);
    let language_row = row(
        t!("App language"),
        Some(t!("Descriptions of fault codes are in English only.").into()),
        choices("language", *language, |settings, language| {
            settings.language = language;
        }),
        cx,
    );
    let theme_row = row(
        t!("Theme"),
        Some(t!("System follows the light or dark mode of your computer.").into()),
        choices("theme", *theme, |settings, theme| settings.theme = theme),
        cx,
    );
    let distance = choices("distance", units.distance, |settings, unit| {
        settings.units.distance = unit;
    });
    let temperature = choices("temperature", units.temperature, |settings, unit| {
        settings.units.temperature = unit;
    });
    let pressure = choices("pressure", units.pressure, |settings, unit| {
        settings.units.pressure = unit;
    });
    let unsaved = Settings::is_unsaved(cx).then(|| {
        let notice = notice(
            Tone::Warning,
            t!("The settings couldn't be saved"),
            t!("They apply until you close the app. Is the disk full, or write-protected?"),
            None,
            cx,
        );
        notice.id("unsaved").test_support()
    });
    let page = column(PAGE_WIDTH)
        .children(unsaved)
        .child(Section::new(t!("Language")).row(language_row).render(cx))
        .child(Section::new(t!("Appearance")).row(theme_row).render(cx))
        .child(
            Section::new(t!("Units"))
                .description(units_note())
                .row(row(t!("Distance and speed"), None, distance, cx))
                .row(row(t!("Temperature"), None, temperature, cx))
                .row(row(t!("Pressure"), None, pressure, cx))
                .render(cx),
        );
    div()
        .size_full()
        .overflow_y_scrollbar()
        .child(page)
        .into_any_element()
}

/// One of a few. Clicking the one that is chosen changes nothing.
fn choices<C: Choice>(
    id: &'static str,
    chosen: C,
    choose: fn(&mut Settings, C),
) -> impl IntoElement {
    let options = C::ALL.iter().map(|choice| {
        Toggle::new(choice.key())
            .label(Text::known(choice.label()))
            .checked(*choice == chosen)
            .px_2p5()
    });
    ToggleGroup::new(id)
        .outline()
        .segmented()
        .single()
        .small()
        .children(options)
        .on_click(move |checked, window, cx| {
            let Some(index) = checked.iter().position(|checked| *checked) else {
                return;
            };
            let before: ThemeChoice = Settings::of(cx).theme;
            Settings::change(cx, |settings| choose(settings, C::ALL[index]));
            if Settings::of(cx).theme != before {
                theme::apply(Some(window), cx);
            }
        })
}
