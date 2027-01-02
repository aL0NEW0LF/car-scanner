//! Which live values are shown.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::dialog::DialogFooter;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{
    ActiveTheme, Disableable as _, Sizable as _, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::{App, Entity, Pixels, Window, div, px};

use super::chart::tabular;
use crate::live::LiveValue;
use crate::scanner::{Car, Scanner};
use crate::settings::Settings;

const HINT: &str = "The adapter reads values one after another, so fewer values refresh faster.";
const WHILE_RECORDING: &str =
    "The trip that is being recorded keeps its columns until you stop it.";

/// What is around the list: the rest of the dialog, and some room above and below it.
const AROUND_LIST: Pixels = px(260.);
const LOWEST_LIST: Pixels = px(120.);

/// How many of the car's values are shown, and the button to choose others.
pub fn values_bar(scanner: &Entity<Scanner>, car: &Car, cx: &App) -> impl IntoElement + use<> {
    let (all, shown) = (car.values.len(), Settings::of(cx).shown(&car.values).len());
    let text = match shown {
        0 => "All values are hidden.".into(),
        shown if shown < all => format!("{shown} of {all} values"),
        1 => "1 value".into(),
        _ => format!("{all} values"),
    };
    let (scanner, values) = (scanner.clone(), car.values.clone());
    h_flex()
        .justify_between()
        .gap_4()
        .child(
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(text),
        )
        .child(
            Button::new("choose-values")
                .small()
                .label("Choose values")
                .on_click(move |_, window, cx| choose(&scanner, &values, window, cx)),
        )
}

fn choose(scanner: &Entity<Scanner>, values: &[LiveValue], window: &mut Window, cx: &mut App) {
    let (scanner, values) = (scanner.clone(), values.to_vec());
    window.open_dialog(cx, move |dialog, window, cx| {
        let settings = Settings::of(cx);
        let has_hidden = settings.shown(&values).len() < values.len();
        let rows = values.iter().map(|value| row(*value, &scanner, cx));
        let recording = scanner.read(cx).trips().recording.is_some();
        let height = window.viewport_size().height - AROUND_LIST;
        let buttons = DialogFooter::new()
            .child(
                Button::new("show-all")
                    .label("Show all")
                    .disabled(!has_hidden)
                    .on_click(|_, _, cx| Settings::change(cx, Settings::show_all)),
            )
            .child(
                Button::new("done")
                    .primary()
                    .label("Done")
                    .on_click(|_, window, cx| window.close_dialog(cx)),
            );
        let hint = v_flex()
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child(HINT)
            .children(recording.then_some(WHILE_RECORDING));
        let list = v_flex().pr_4().gap_3().text_sm().children(rows);
        dialog
            .w(px(420.))
            .title("Choose values")
            .child(
                v_flex().gap_4().child(hint).child(
                    div()
                        .max_h(height.max(LOWEST_LIST))
                        .overflow_y_scrollbar()
                        .child(list),
                ),
            )
            .footer(buttons)
    });
}

/// With what it is now, which helps to choose.
fn row(value: LiveValue, scanner: &Entity<Scanner>, cx: &App) -> impl IntoElement + use<> {
    let settings = Settings::of(cx);
    let car = scanner.read(cx).shown_car();
    let reading = car.and_then(|car| car.live.reading(value)).map(|reading| {
        let (text, unit) = settings.units.show(&reading.text, value.unit());
        format!("{text} {unit}").trim_end().to_owned()
    });
    h_flex()
        .justify_between()
        .gap_4()
        .child(
            Checkbox::new(value.name())
                .label(value.name())
                .checked(settings.is_shown(value))
                .on_click(move |shown, _, cx| {
                    Settings::change(cx, |settings| settings.show(value, *shown));
                }),
        )
        .children(reading.map(|reading| {
            div()
                .flex_shrink_0()
                .text_xs()
                .font_features(tabular())
                .text_color(cx.theme().muted_foreground)
                .child(reading)
        }))
}
