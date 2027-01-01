//! Charts of a live value over the last seconds or minutes. The numbers come from `chart_math.rs`.

use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::component::{ActiveTheme, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Background, Bounds, FontFeatures, Hsla, PathBuilder, Pixels, Point, Window, canvas, div,
    linear_color_stop, linear_gradient, point, px, relative,
};

use crate::chart_math::{Summary, Ticks, lines, window};
use crate::live::Sample;

/// The time that a small chart shows.
const SPARKLINE: Duration = Duration::from_secs(30);

const LABEL_WIDTH: Pixels = px(44.);
const LABEL_HEIGHT: Pixels = px(16.);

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

/// The course of a value with its axes.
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

    let from_top = |value: f64| relative(1.0 - ticks.position(value));
    let labels = summary.iter().flat_map(|_| {
        ticks.values.iter().map(|value| {
            div()
                .absolute()
                .right_0()
                .top(from_top(*value))
                .mt(-LABEL_HEIGHT / 2.)
                .h(LABEL_HEIGHT)
                .line_height(LABEL_HEIGHT)
                .child(ticks.label(*value))
        })
    });
    let grid = ticks.values.iter().map(|value| {
        div()
            .absolute()
            .left_0()
            .right_0()
            .top(from_top(*value))
            .h(px(1.))
            .bg(theme.border)
    });
    let (labels, grid): (Vec<_>, Vec<_>) = (labels.collect(), grid.collect());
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
                .gap_3()
                .child(div().relative().h_full().w(LABEL_WIDTH).children(labels))
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .h_full()
                        .children(grid)
                        .child(plot.absolute().size_full()),
                ),
        )
        .child(
            h_flex()
                .pl(LABEL_WIDTH + px(12.))
                .justify_between()
                .child(ago(shown))
                .child(ago(shown / 2))
                .child("now"),
        )
}

fn ago(time: Duration) -> String {
    match time.as_secs() {
        seconds if seconds >= 60 => format!("{} min ago", seconds / 60),
        seconds => format!("{seconds} s ago"),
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
            let fill = linear_gradient(
                180.,
                linear_color_stop(color.opacity(0.18), 0.),
                linear_color_stop(color.opacity(0.), 1.),
            );
            for line in lines(&samples, now, shown) {
                let points: Vec<_> = line.iter().map(place).collect();
                draw_line(&points, bounds, color, width, fill, window);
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
