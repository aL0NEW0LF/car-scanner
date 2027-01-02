//! Charts: of a live value over the last seconds or minutes, and of a value over a whole trip. The numbers
//! come from `chart_math.rs`.

use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::component::{ActiveTheme, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Background, Bounds, DispatchPhase, Div, FontFeatures, HitboxBehavior, Hsla,
    MouseExitEvent, MouseMoveEvent, PathBuilder, Pixels, Point, SharedString, TestSupportExt as _,
    Window, canvas, div, fill, linear_color_stop, linear_gradient, point, px, relative, size,
};

use crate::chart_math::{Summary, Ticks, lines, sample_at, time_step, window};
use crate::live::Sample;
use crate::t;
use crate::trips::{TripValue, clock};
use crate::units::Units;
use crate::words::Text;

/// The time that a small chart shows.
const SPARKLINE: Duration = Duration::from_secs(30);

const LABEL_WIDTH: Pixels = px(44.);
const LABEL_HEIGHT: Pixels = px(16.);
/// Between the labels and the plot.
const LABEL_GAP: Pixels = px(12.);

const TRIP_CHART_HEIGHT: Pixels = px(140.);
/// Keeps the last time in the card.
const TRIP_CHART_MARGIN: Pixels = px(8.);
const TIME_WIDTH: Pixels = px(64.);
/// How close to the end of a line the mouse must be to get its last reading.
const REACH: Pixels = px(12.);

/// Digits of one width, so that a number doesn't jump about while it changes.
pub fn tabular() -> FontFeatures {
    FontFeatures(Arc::new(vec![("tnum".into(), 1)]))
}

/// The course of a value, without numbers.
pub fn sparkline(samples: Vec<Sample>, now: Instant, color: Hsla) -> impl IntoElement {
    let range = {
        let lines = lines(&samples, now, SPARKLINE);
        Summary::of(&lines).map(|summary| {
            // A value that hardly moves must not look like it jumps: the line gets some room.
            let middle = f64::midpoint(summary.min, summary.max);
            let half = ((summary.max - summary.min) / 2.0).max(middle.abs() * 0.1);
            let half = if half == 0.0 { 1.0 } else { half };
            (middle - half, middle + half)
        })
    };
    plot(samples, now, SPARKLINE, color, px(1.5), move |value| {
        let (min, max) = range.unwrap_or((0.0, 1.0));
        ((value - min) / (max - min)) as f32
    })
    .size_full()
}

/// The course of a value with its axes. The numbers are in the unit that they are shown in.
pub fn history_chart(
    samples: Vec<Sample>,
    now: Instant,
    height: Pixels,
    cx: &App,
) -> impl IntoElement {
    let theme = cx.theme();
    let shown = window(&samples, now);
    let summary = Summary::of(&lines(&samples, now, shown));
    let (min, max) = summary.map_or((0.0, 1.0), |summary| (summary.min, summary.max));
    let ticks = Ticks::covering(min, max, 4);

    let axis = labels(summary.is_some().then_some(&ticks));
    let plot_area = grid(&ticks, cx);
    let plot = plot(samples, now, shown, theme.primary, px(2.), move |value| {
        ticks.position(value)
    });
    v_flex()
        .w_full()
        .gap_2()
        .text_xs()
        .font_features(tabular())
        .text_color(theme.muted_foreground)
        .child(
            h_flex()
                .h(height)
                .gap(LABEL_GAP)
                .child(axis)
                .child(plot_area.child(plot.absolute().size_full())),
        )
        .child(
            h_flex()
                .pl(LABEL_WIDTH + LABEL_GAP)
                .justify_between()
                .child(ago(shown))
                .child(ago(shown / 2))
                .child(t!("now")),
        )
}

fn from_top(ticks: &Ticks, value: f64) -> f32 {
    1.0 - ticks.position(value)
}

/// The numbers at the left of a plot, if there are any.
fn labels(ticks: Option<&Ticks>) -> Div {
    let labels = ticks.into_iter().flat_map(|ticks| {
        ticks.values.iter().map(|value| {
            div()
                .absolute()
                .right_0()
                .top(relative(from_top(ticks, *value)))
                .mt(-LABEL_HEIGHT / 2.)
                .h(LABEL_HEIGHT)
                .line_height(LABEL_HEIGHT)
                .child(ticks.label(*value))
        })
    });
    div()
        .relative()
        .flex_shrink_0()
        .h_full()
        .w(LABEL_WIDTH)
        .children(labels)
}

/// The room for a plot, with a line for each label.
fn grid(ticks: &Ticks, cx: &App) -> Div {
    let lines = ticks.values.iter().map(|value| {
        div()
            .absolute()
            .left_0()
            .right_0()
            .top(relative(from_top(ticks, *value)))
            .h(px(1.))
            .bg(cx.theme().border)
    });
    div().relative().flex_1().h_full().children(lines)
}

/// What a chart is about, with the numbers of what it shows.
pub fn chart_header(
    name: &Text,
    unit: &str,
    summary: Option<Summary>,
    decimals: usize,
    cx: &App,
) -> impl IntoElement + use<> {
    let muted = cx.theme().muted_foreground;
    let fact = |name: Text, number: f64| {
        h_flex()
            .gap_1p5()
            .child(div().text_color(muted).child(name))
            .child(
                div()
                    .font_features(tabular())
                    .child(format!("{number:.decimals$}")),
            )
    };
    let spoken = summary.map(|summary| {
        let Summary { min, average, max } = summary;
        let number = |number: f64| format!("{number:.decimals$}");
        t!(
            "{unit}: min {min}, average {average}, max {max}",
            unit,
            min = number(min),
            average = number(average),
            max = number(max)
        )
    });
    let facts = summary.map(|summary| {
        [
            fact(t!("Min"), summary.min),
            fact(t!("Avg"), summary.average),
            fact(t!("Max"), summary.max),
        ]
    });
    let title = if unit.is_empty() {
        name.to_string()
    } else {
        format!("{name} ({unit})")
    };
    h_flex()
        .flex_wrap()
        .justify_between()
        .gap_x_4()
        .gap_y_1()
        .child(div().text_sm().font_medium().child(title))
        .child(
            h_flex()
                .id(SharedString::from(format!("numbers of {name}")))
                .test_support()
                .when_some(spoken, |numbers, spoken| numbers.aria_label(spoken))
                .gap_4()
                .text_xs()
                .children(facts.into_iter().flatten()),
        )
}

/// The moment of a trip that the mouse points at.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pointed {
    /// The chart that it is on.
    pub chart: usize,
    at: Duration,
    /// How far from there a reading beside a gap still counts.
    reach: Duration,
}

/// The course of a value over a whole trip, with the reading at the moment that the mouse points at, on
/// whichever chart.
pub struct TripChart<'a> {
    pub index: usize,
    pub value: &'a TripValue,
    pub summary: Summary,
    /// Those that the numbers are shown in; `value` and `summary` are as in the file.
    pub units: Units,
    /// That of the trip.
    pub duration: Duration,
    pub pointed: Option<Pointed>,
    pub width: Pixels,
}

/// `point_at` is told when the mouse moves on the chart and when it leaves.
pub fn trip_chart<F: Fn(Option<Pointed>, &mut App) + Clone + 'static>(
    chart: TripChart<'_>,
    point_at: F,
    cx: &App,
) -> impl IntoElement + use<F> {
    let TripChart {
        index,
        value,
        summary,
        units,
        duration,
        pointed,
        width,
    } = chart;
    let theme = cx.theme();
    let conversion = units.conversion(&value.unit);
    let summary = summary.converted(conversion);
    let ticks = Ticks::covering(summary.min, summary.max, 4);
    // A single reading has no duration.
    let duration = duration.max(Duration::from_secs(1));
    let position = move |at: Duration| at.div_duration_f32(duration);

    let plot_width = width - LABEL_WIDTH - LABEL_GAP - TRIP_CHART_MARGIN;
    let step = time_step(duration, (plot_width / (TIME_WIDTH + px(16.))) as u32);
    let times = (0..)
        .map(|i| step * i)
        .take_while(|at| *at <= duration)
        .map(|at| {
            div()
                .absolute()
                .left(relative(position(at)))
                .ml(-TIME_WIDTH / 2.)
                .w(TIME_WIDTH)
                .text_center()
                .child(clock(at))
        });
    let times = div()
        .relative()
        .h(LABEL_HEIGHT)
        .ml(LABEL_WIDTH + LABEL_GAP)
        .mr(TRIP_CHART_MARGIN)
        .children(times.collect::<Vec<_>>());

    let found = pointed.map(|pointed| {
        let sample = sample_at(&value.lines, pointed.at, pointed.reach);
        (sample, sample.map_or(pointed.at, |sample| sample.at))
    });
    let reading = found.map(|(sample, at)| {
        let text = sample.map_or(t!("No reading"), |sample| {
            let decimals = conversion.decimals(value.decimals);
            let number = format!("{:.decimals$}", conversion.value(sample.value));
            let unit = units.symbol(&value.unit);
            Text::raw(format!("{number} {unit}").trim_end())
        });
        let position = position(at);
        let label = h_flex()
            .id(("reading", index))
            .test_support()
            .aria_label(t!("{reading} at {time}", reading = &text, time = clock(at)))
            .absolute()
            .top_1()
            .gap_2()
            .px_2()
            .py_1()
            .rounded(theme.radius)
            .border_1()
            .border_color(theme.border)
            .bg(theme.popover)
            .whitespace_nowrap()
            .child(
                div()
                    .text_color(theme.popover_foreground)
                    .font_medium()
                    .child(text),
            )
            .child(clock(at));
        // Where there is more room.
        if position < 0.5 {
            label.left(relative(position)).ml_2()
        } else {
            label.right(relative(1.0 - position)).mr_2()
        }
    });

    let (axis, plot_area) = (labels(Some(&ticks)), grid(&ticks, cx));
    let (color, marker, lines) = (theme.primary, theme.muted_foreground, value.lines.clone());
    let plot = canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds, hitbox, window, _| {
            let leaves = point_at.clone();
            window.on_mouse_event(move |_: &MouseExitEvent, _, _, cx| leaves(None, cx));
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble {
                    return;
                }
                let pointed = hitbox.is_hovered(window).then(|| {
                    let part = (event.position.x - bounds.left()) / bounds.size.width;
                    Pointed {
                        chart: index,
                        at: duration.mul_f32(part.clamp(0., 1.)),
                        reach: duration.mul_f32(REACH / bounds.size.width),
                    }
                });
                point_at(pointed, cx);
            });
            // Most charts of a trip are scrolled out of the window.
            if !window.content_mask().bounds.intersects(&bounds) {
                return;
            }
            let place = |at: Duration, value: f64| {
                point(
                    bounds.left() + bounds.size.width * position(at),
                    bounds.bottom() - bounds.size.height * ticks.position(conversion.value(value)),
                )
            };
            let dot = |center: Point<Pixels>, radius: Pixels| {
                let corner = center - point(radius, radius);
                let bounds = Bounds::new(corner, size(radius * 2., radius * 2.));
                fill(bounds, color).corner_radii(radius)
            };
            for line in lines.iter() {
                let points: Vec<_> = line.iter().map(|s| place(s.at, s.value)).collect();
                match points[..] {
                    // Between two gaps, with nothing to join it to.
                    [only] => window.paint_quad(dot(only, px(1.5))),
                    _ => draw_line(&points, bounds, color, px(1.5), shade(color), window),
                }
            }
            if let Some((sample, at)) = found {
                let x = bounds.left() + bounds.size.width * position(at);
                let top = point(x, bounds.top());
                let line = Bounds::new(top, size(px(1.), bounds.size.height));
                window.paint_quad(fill(line, marker));
                if let Some(sample) = sample {
                    window.paint_quad(dot(place(sample.at, sample.value), px(4.)));
                }
            }
        },
    );
    v_flex()
        .w_full()
        .gap_2()
        .text_xs()
        .font_features(tabular())
        .text_color(theme.muted_foreground)
        .child(
            h_flex()
                .h(TRIP_CHART_HEIGHT)
                .pr(TRIP_CHART_MARGIN)
                .gap(LABEL_GAP)
                .child(axis)
                .child(
                    plot_area
                        .id(("trip-chart", index))
                        .test_support()
                        .child(plot.absolute().size_full())
                        .children(reading),
                ),
        )
        .child(times)
}

/// Under a line.
fn shade(color: Hsla) -> Background {
    linear_gradient(
        180.,
        linear_color_stop(color.opacity(0.18), 0.),
        linear_color_stop(color.opacity(0.), 1.),
    )
}

fn ago(time: Duration) -> Text {
    match time.as_secs() {
        seconds if seconds >= 60 => t!("{minutes} min ago", minutes = seconds / 60),
        seconds => t!("{seconds} s ago", seconds),
    }
}

/// Draws the `samples` of the time `shown`, from the left to the right, which is now. `height` says how high
/// a value is, from 0 at the bottom to 1.
fn plot(
    samples: Vec<Sample>,
    now: Instant,
    shown: Duration,
    color: Hsla,
    width: Pixels,
    height: impl Fn(f64) -> f32 + 'static,
) -> impl IntoElement + Styled {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let place = |sample: &Sample| {
                let age = now.saturating_duration_since(sample.at).as_secs_f32();
                point(
                    bounds.right() - bounds.size.width * (age / shown.as_secs_f32()),
                    bounds.bottom() - bounds.size.height * height(sample.value),
                )
            };
            for line in lines(&samples, now, shown) {
                let points: Vec<_> = line.iter().map(place).collect();
                draw_line(&points, bounds, color, width, shade(color), window);
            }
        },
    )
}

fn draw_line(
    points: &[Point<Pixels>],
    bounds: Bounds<Pixels>,
    color: Hsla,
    width: Pixels,
    fill: Background,
    window: &mut Window,
) {
    let [first, .., last] = points else { return };
    let mut area = PathBuilder::fill();
    area.move_to(point(first.x, bounds.bottom()));
    let mut line = PathBuilder::stroke(width);
    line.move_to(*first);
    for point in points {
        area.line_to(*point);
        line.line_to(*point);
    }
    area.line_to(point(last.x, bounds.bottom()));
    area.close();
    // A path that can't be made, such as one without any length, is nothing to draw.
    if let Ok(area) = area.build() {
        window.paint_path(area, fill);
    }
    if let Ok(line) = line.build() {
        window.paint_path(line, color);
    }
}
