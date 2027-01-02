//! The page with the live values: a tile for each, and a large chart of one of them.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{ActiveTheme, Sizable as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Entity, Pixels, Subscription, TestSupportExt as _, Window, div, px,
};

use super::chart::{chart_header, history_chart, sparkline, tabular};
use super::choose_values::values_bar;
use super::parts::{Tone, card, column, icon, nothing_here, notice};
use super::recording::recording_bar;
use crate::chart_math::{Summary, lines, window};
use crate::live::{LiveValue, Sample};
use crate::scanner::{Car, Connection, Scanner};
use crate::settings::Settings;
use crate::t;
use crate::words::Text;

pub const MAX_WIDTH: Pixels = px(1152.);
/// Tiles get narrower than this only if there is no room for two.
const TILE_WIDTH: Pixels = px(190.);
const CHART_HEIGHT: Pixels = px(180.);

type Handler = Box<dyn Fn(&mut Window, &mut App)>;

pub struct LivePage {
    scanner: Entity<Scanner>,
    open_connection: Handler,
    /// The value with the large chart, as the user picked it.
    selected: Option<LiveValue>,
    /// The room that the page has.
    width: Pixels,
    _subscription: Subscription,
}

impl LivePage {
    pub fn new(
        scanner: Entity<Scanner>,
        open_connection: impl Fn(&mut Window, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            open_connection: Box::new(open_connection),
            selected: None,
            width: MAX_WIDTH,
            _subscription: cx.observe(&scanner, |_, _, cx| cx.notify()),
            scanner,
        }
    }

    /// Before the page is drawn.
    pub fn set_width(&mut self, width: Pixels) {
        self.width = width;
    }

    fn not_connected(&self, cx: &Context<Self>) -> AnyElement {
        let (title, text) = match self.scanner.read(cx).connection() {
            // The user may have been here when the app gave up.
            Connection::Failed { message, .. } => (t!("Not connected"), message.clone()),
            _ => (
                t!("No car to read from"),
                t!(
                    "Connect to an adapter first, or to a simulated car to see what this page looks like."
                ),
            ),
        };
        nothing_here(
            icon(IconName::Gauge),
            title,
            text,
            Button::new("choose-adapter")
                .primary()
                .small()
                .label(t!("Choose an adapter"))
                .on_click(cx.listener(|this, _, window, cx| (this.open_connection)(window, cx))),
            cx,
        )
    }

    fn tile(&self, car: &Car, value: LiveValue, selected: bool, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let (muted, hover, ring) = (theme.muted_foreground, theme.accent, theme.ring);
        let reading = car.live.reading(value);
        let units = Settings::of(cx).units;
        let (text, unit) = reading.map_or((Text::raw("—").into(), ""), |reading| {
            units.show(&reading.text, value.unit())
        });
        let color = if selected { theme.primary } else { muted };
        card(cx)
            .id(value.name())
            .test_support()
            .role(gpui_kit::Role::Button)
            .aria_label(t!(
                "{name}: {value}",
                name = value.label(),
                value = format!("{text} {unit}")
            ))
            .tab_index(0)
            .h(px(124.))
            .overflow_hidden()
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
            .focus_visible(move |style| style.border_color(ring))
            .when(selected, |this| this.border_color(theme.primary))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.selected = Some(value);
                cx.notify();
            }))
            .child(
                v_flex()
                    .px_3()
                    .pt_2p5()
                    .gap_0p5()
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .truncate()
                            .child(value.label()),
                    )
                    .child(
                        h_flex()
                            .items_end()
                            .gap_1()
                            .child(
                                div()
                                    .text_xl()
                                    .font_semibold()
                                    .font_features(tabular())
                                    .when(car.live.is_missing(value), |this| this.text_color(muted))
                                    .child(text),
                            )
                            // On the line of the number, whose letters are larger.
                            .child(div().pb(px(3.)).text_xs().text_color(muted).child(unit)),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .px_3()
                    .pt_1p5()
                    .pb_3()
                    .child(sparkline(
                        car.live.history(value),
                        cx.background_executor().now(),
                        color,
                    )),
            )
            .into_any_element()
    }
}

/// The large chart, with the numbers of what it shows.
fn chart(car: &Car, value: LiveValue, cx: &App) -> impl IntoElement {
    let now = cx.background_executor().now();
    let units = Settings::of(cx).units;
    let conversion = units.conversion(value.unit());
    let mut samples: Vec<Sample> = car.live.history(value);
    for sample in &mut samples {
        sample.value = conversion.value(sample.value);
    }
    let summary = Summary::of(&lines(&samples, now, window(&samples, now)));
    let decimals = conversion.decimals(decimals(car, value));
    card(cx)
        .p_4()
        .gap_4()
        .child(chart_header(
            &value.label(),
            units.symbol(value.unit()),
            summary,
            decimals,
            cx,
        ))
        .child(history_chart(samples, now, CHART_HEIGHT, cx))
}

/// As many decimals as the car's value has.
fn decimals(car: &Car, value: LiveValue) -> usize {
    let text = car.live.reading(value).map_or("", |reading| &reading.text);
    text.split_once('.')
        .map_or(0, |(_, decimals)| decimals.len())
}

/// How many tiles fit beside each other.
fn columns(page_width: Pixels) -> u16 {
    let width = page_width.min(MAX_WIDTH) - px(48.);
    let gap = px(12.);
    (((width + gap) / (TILE_WIDTH + gap)) as u16).max(1)
}

impl Render for LivePage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let cx = &*cx;
        let Some(car) = self.scanner.read(cx).shown_car() else {
            return self.not_connected(cx);
        };
        if car.values.is_empty() {
            return nothing_here(
                icon(IconName::Gauge),
                t!("No live values"),
                t!("The car is connected, but it has none of the values that this page can show."),
                div(),
                cx,
            );
        }
        let shown = Settings::of(cx).shown(&car.values);
        // The one that was picked can be hidden now, or missing in another car.
        let selected = self.selected.filter(|value| shown.contains(value));
        let selected = selected.or(shown.first().copied());
        let silent = car.is_silent.then(|| {
            notice(
                Tone::Warning,
                t!("The car doesn't answer"),
                t!("The ignition is probably off: turn it ON, or start the engine. The values come back by themselves."),
                None,
                cx,
            )
        });
        let tiles = shown
            .iter()
            .map(|value| self.tile(car, *value, Some(*value) == selected, cx));
        div()
            .size_full()
            .overflow_y_scrollbar()
            .child(
                column(MAX_WIDTH)
                    .gap_4()
                    .children(silent)
                    .children(recording_bar(&self.scanner, cx))
                    .children(selected.map(|value| chart(car, value, cx)))
                    .child(values_bar(&self.scanner, car, cx))
                    .child(
                        div()
                            .grid()
                            .grid_cols(columns(self.width))
                            .gap_3()
                            .children(tiles),
                    ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::px;

    use super::columns;

    #[test]
    fn as_many_tiles_as_fit() {
        assert_eq!(columns(px(200.)), 1);
        assert_eq!(columns(px(560. - 240.)), 1);
        assert_eq!(columns(px(1024. - 240.)), 3);
        assert_eq!(columns(px(4000.)), 5);
    }
}
