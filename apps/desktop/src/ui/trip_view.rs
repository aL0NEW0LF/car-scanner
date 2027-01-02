//! A recorded trip: a chart of each value over the whole drive.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{ActiveTheme, Sizable as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, Pixels, Task, Window, div, px};

use super::chart::{Pointed, TripChart, chart_header, trip_chart};
use super::live;
use super::parts::{Section, card, column, fact, icon, nothing_here};
use crate::codes::Notice;
use crate::settings::Settings;
use crate::t;
use crate::trips::{self, TripDetails, TripSummary, TripValue};
use crate::units::Units;
use crate::words::Text;

fn hint() -> Text {
    t!(
        "Point at a chart to see what every value was at that moment. Where a line stops, there was no \
         reading."
    )
}

type Handler = Box<dyn Fn(&mut Window, &mut App)>;

pub struct TripView {
    title: Text,
    content: Content,
    /// The moment under the mouse, which all charts show.
    pointed: Option<Pointed>,
    was_hovered: bool,
    /// The room that the page has.
    width: Pixels,
    close: Handler,
    _reading: Task<()>,
}

enum Content {
    Reading,
    Trip(TripDetails),
    Unreadable(Notice),
}

impl TripView {
    pub fn new(
        trip: &TripSummary,
        close: impl Fn(&mut Window, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) -> Self {
        let path = trip.path.clone();
        let read = cx.background_spawn(async move { trips::read(&path) });
        Self {
            title: trip.title(),
            content: Content::Reading,
            pointed: None,
            was_hovered: false,
            width: live::MAX_WIDTH,
            close: Box::new(close),
            _reading: cx.spawn(async move |this, cx| {
                let content = match read.await {
                    Ok(trip) => Content::Trip(trip),
                    Err(error) => Content::Unreadable(trips::not_readable(&error)),
                };
                let _ = this.update(cx, |this, cx| {
                    this.content = content;
                    cx.notify();
                });
            }),
        }
    }

    /// Before the page is drawn.
    pub fn set_width(&mut self, width: Pixels) {
        self.width = width;
    }

    /// `chart`: the one that says so. Once the mouse is on another one, it has no say any more.
    fn point_at(&mut self, chart: usize, pointed: Option<Pointed>, cx: &mut Context<Self>) {
        let was_here = self.pointed.is_some_and(|pointed| pointed.chart == chart);
        if (pointed.is_some() || was_here) && self.pointed != pointed {
            self.pointed = pointed;
            cx.notify();
        }
    }

    fn header(&self, cx: &Context<Self>) -> impl IntoElement {
        let about = match &self.content {
            Content::Trip(trip) if trip.rows > 0 => Some(about(trip, Settings::of(cx).units)),
            _ => None,
        };
        h_flex()
            .items_start()
            .gap_3()
            .child(
                Button::new("close-trip")
                    .small()
                    .ghost()
                    .icon(IconName::ArrowLeft)
                    .accessibility_label(t!("Back to the trips"))
                    .tooltip(t!("Back to the trips"))
                    .on_click(cx.listener(|this, _, window, cx| (this.close)(window, cx))),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(div().text_base().font_semibold().child(self.title.clone()))
                    .children(about.map(|about| {
                        v_flex()
                            .gap_1()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(about)
                            .child(hint())
                    })),
            )
    }

    fn values(&self, trip: &TripDetails, cx: &Context<Self>) -> Vec<AnyElement> {
        // What is beside a chart: the edges of the page and those of its card.
        let chart_width = self.width.min(live::MAX_WIDTH) - px(48. + 34.);
        let units = Settings::of(cx).units;
        let values = trip.values.iter().enumerate();
        let charts = values.filter_map(|(index, value)| {
            let summary = value.summary?;
            let this = cx.weak_entity();
            let point_at = move |pointed, cx: &mut App| {
                let _ = this.update(cx, |this, cx| this.point_at(index, pointed, cx));
            };
            let chart = TripChart {
                index,
                value,
                summary,
                units,
                duration: trip.duration,
                pointed: self.pointed,
                width: chart_width,
            };
            let chart = trip_chart(chart, point_at, cx);
            let texts = (!value.texts.is_empty()).then(|| {
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(t!("Also recorded, as text: {texts}", texts = texts(value)))
            });
            let conversion = units.conversion(&value.unit);
            let header = chart_header(
                &Text::known(&value.name),
                units.symbol(&value.unit),
                Some(summary.converted(conversion)),
                conversion.decimals(value.decimals),
                cx,
            );
            let card = card(cx).p_4().gap_4().child(header).child(chart);
            Some(card.children(texts).into_any_element())
        });
        let mut all: Vec<AnyElement> = charts.collect();

        let others = trip.values.iter().filter(|value| value.summary.is_none());
        let others: Vec<Div> = others
            .map(|value| fact(Text::known(&value.name), texts(value), cx))
            .collect();
        if !others.is_empty() {
            let section = Section::new(t!("Without a chart")).rows(others).render(cx);
            all.push(div().pt_4().child(section).into_any_element());
        }
        all
    }
}

/// "12:34 · 2510 rows · about 8.4 km, estimated from the vehicle speed".
fn about(trip: &TripDetails, units: Units) -> Text {
    let (conversion, unit) = (units.conversion("km"), units.symbol("km"));
    let distance = trip.km.map(|km| conversion.value(km));
    // Not "0.0 km" for a car that stood.
    let distance = distance.filter(|distance| *distance >= 0.05);
    let distance = distance.map(|distance| {
        let decimals = if distance < 99.95 { 1 } else { 0 };
        t!(
            "about {distance}, estimated from the vehicle speed",
            distance = format!("{distance:.decimals$} {unit}")
        )
    });
    let facts = [
        Text::raw(trips::clock(trip.duration)),
        trips::count(trip.rows),
    ];
    Text::joined(facts.into_iter().chain(distance), " · ")
}

fn texts(value: &TripValue) -> Text {
    if value.texts.is_empty() {
        return t!("No readings");
    }
    let more = if value.has_more_texts { " · …" } else { "" };
    Text::raw(format!("{}{more}", value.texts.join(" · ")))
}

impl Render for TripView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Windows only tells it this way when the mouse leaves the window.
        let is_hovered = window.is_window_hovered();
        if self.was_hovered && !is_hovered {
            self.pointed = None;
        }
        self.was_hovered = is_hovered;
        let cx = &*cx;
        let nothing = |title: &Text, text: &Text| {
            let message = nothing_here(icon(IconName::Route), title, text, div(), cx);
            div().flex_1().min_h_0().child(message).into_any_element()
        };
        let content = match &self.content {
            Content::Reading => h_flex()
                .gap_2()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(Spinner::new().small())
                .child(t!("Reading the trip…"))
                .into_any_element(),
            Content::Unreadable(why) => nothing(&why.title, &why.text),
            Content::Trip(trip) if trip.rows == 0 => nothing(
                &t!("This trip has no readings"),
                &t!("The recording ended before the car gave a value."),
            ),
            Content::Trip(trip) => {
                let page = column(live::MAX_WIDTH).gap_4().child(self.header(cx));
                return div()
                    .size_full()
                    .overflow_y_scrollbar()
                    .child(page.children(self.values(trip, cx)))
                    .into_any_element();
            }
        };
        column(live::MAX_WIDTH)
            .h_full()
            .gap_4()
            .child(self.header(cx))
            .child(content)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::about;
    use crate::trips::TripDetails;
    use crate::units::{DistanceUnit, Units};

    #[test]
    fn sums_up_a_trip() {
        let about_in = |units, km| {
            let trip = TripDetails {
                duration: Duration::from_secs(754),
                rows: 2510,
                km,
                values: Vec::new(),
            };
            about(&trip, units)
        };
        let about = |km| about_in(Units::DEFAULT, km);
        let estimated = "estimated from the vehicle speed";
        assert_eq!(about(None), "12:34 · 2510 rows");
        assert_eq!(about(Some(0.04)), "12:34 · 2510 rows");
        assert_eq!(
            about(Some(8.449)),
            format!("12:34 · 2510 rows · about 8.4 km, {estimated}")
        );
        assert_eq!(
            about(Some(99.96)),
            format!("12:34 · 2510 rows · about 100 km, {estimated}")
        );
        let miles = Units {
            distance: DistanceUnit::Miles,
            ..Units::DEFAULT
        };
        assert_eq!(
            about_in(miles, Some(99.96)),
            format!("12:34 · 2510 rows · about 62.1 mi, {estimated}")
        );
    }
}
