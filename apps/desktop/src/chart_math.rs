//! The numbers behind a chart, without any drawing. A port of the Android app's `ChartMath.kt`.

use std::time::{Duration, Instant};

use crate::live::{HISTORY, Sample};

/// The labels of an axis, evenly spaced.
#[derive(Debug, Clone, PartialEq)]
pub struct Ticks {
    pub values: Vec<f64>,
    /// How many decimals it takes to write all of them exactly.
    pub decimals: usize,
}

impl Ticks {
    /// Round numbers that cover `min` to `max`, in about `count` steps.
    pub fn covering(min: f64, max: f64, count: u32) -> Self {
        let (mut low, mut high) = (min, max);
        if high - low < 1e-9 {
            // A flat line gets some room, in whole steps if it isn't a small number.
            let room = if low.abs() >= 10.0 { 2.0 } else { 1.0 };
            low -= room;
            high += room;
        }
        let step = nice_step((high - low) / f64::from(count));
        let first = (low / step + 1e-9).floor() * step;
        let last = (high / step - 1e-9).ceil() * step;
        let steps = ((last - first) / step).round() as u32;
        Self {
            values: (0..=steps).map(|i| first + f64::from(i) * step).collect(),
            decimals: decimals_for(step),
        }
    }

    pub fn min(&self) -> f64 {
        self.values[0]
    }

    pub fn max(&self) -> f64 {
        self.values[self.values.len() - 1]
    }

    /// Where `value` is between the first label (0) and the last (1).
    pub fn position(&self, value: f64) -> f32 {
        ((value - self.min()) / (self.max() - self.min())) as f32
    }

    pub fn label(&self, value: f64) -> String {
        // Adding steps up can end a hair below zero, which would be written "-0".
        let value = if value.abs() < 1e-9 { 0.0 } else { value };
        format!("{value:.*}", self.decimals)
    }
}

fn nice_step(raw: f64) -> f64 {
    let magnitude = 10f64.powf(raw.log10().floor());
    let fraction = raw / magnitude;
    let nice = if fraction <= 1.0 {
        1.0
    } else if fraction <= 2.0 {
        2.0
    } else if fraction <= 2.5 && magnitude >= 10.0 {
        // 25 and 250 read well; 0.25 or 2.5 would add a decimal to every label.
        2.5
    } else if fraction <= 5.0 {
        5.0
    } else {
        10.0
    };
    nice * magnitude
}

fn decimals_for(step: f64) -> usize {
    (0..4)
        .find(|decimals| {
            let scaled = step * 10f64.powi(*decimals);
            (scaled - scaled.round()).abs() < 1e-6
        })
        .unwrap_or(4) as usize
}

/// How much time a chart shows: as little as is needed for `samples`, so that a new one isn't mostly
/// empty.
pub fn window(samples: &[Sample], now: Instant) -> Duration {
    let oldest = samples.first().map(|sample| sample.at);
    let age = oldest.map_or(Duration::ZERO, |at| now.saturating_duration_since(at));
    [30, 60]
        .map(Duration::from_secs)
        .into_iter()
        .find(|window| age <= *window)
        .unwrap_or(HISTORY)
}

/// The samples of the last `window` as lines to draw, none of them across a gap.
pub fn lines(samples: &[Sample], now: Instant, window: Duration) -> Vec<&[Sample]> {
    let start = samples.partition_point(|s| now.saturating_duration_since(s.at) > window);
    let visible = &samples[start..];
    let mut lines = Vec::new();
    let mut from = 0;
    for (i, sample) in visible.iter().enumerate() {
        if sample.after_gap && i > from {
            lines.push(&visible[from..i]);
            from = i;
        }
    }
    if from < visible.len() {
        lines.push(&visible[from..]);
    }
    lines
}

/// The lowest, the average and the highest value of `lines`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Summary {
    pub min: f64,
    pub average: f64,
    pub max: f64,
}

impl Summary {
    pub fn of(lines: &[&[Sample]]) -> Option<Self> {
        let values = || lines.iter().flat_map(|line| line.iter()).map(|s| s.value);
        let count = values().count();
        (count > 0).then(|| Self {
            min: values().fold(f64::INFINITY, f64::min),
            average: values().sum::<f64>() / count as f64,
            max: values().fold(f64::NEG_INFINITY, f64::max),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{Summary, Ticks, lines, window};
    use crate::live::{HISTORY, Sample};

    fn labels(min: f64, max: f64) -> Vec<String> {
        let ticks = Ticks::covering(min, max, 4);
        ticks.values.iter().map(|v| ticks.label(*v)).collect()
    }

    #[test]
    fn labels_are_round_numbers() {
        assert_eq!(labels(812.0, 2950.0), ["0", "1000", "2000", "3000"]);
        assert_eq!(labels(0.1, 0.76), ["0.0", "0.2", "0.4", "0.6", "0.8"]);
        assert_eq!(labels(-3.9, 4.7), ["-5", "0", "5"]);
        assert_eq!(labels(310.0, 400.0), ["300", "325", "350", "375", "400"]);
    }

    #[test]
    fn a_flat_line_is_in_the_middle() {
        let ticks = Ticks::covering(90.0, 90.0, 4);
        assert_eq!((ticks.min(), ticks.max()), (88.0, 92.0));
        assert_eq!(ticks.position(90.0), 0.5);
        assert!(Ticks::covering(0.0, 0.0, 4).min() < 0.0);
    }

    fn sample(start: Instant, second: u64, after_gap: bool) -> Sample {
        Sample {
            at: start + Duration::from_secs(second),
            value: second as f64,
            after_gap,
        }
    }

    #[test]
    fn lines_end_at_gaps_and_start_in_the_window() {
        let start = Instant::now();
        let samples = [
            sample(start, 0, true),
            sample(start, 10, false),
            sample(start, 20, false),
            sample(start, 30, true),
        ];
        let now = start + Duration::from_secs(30);
        let lines = lines(&samples, now, Duration::from_secs(20));
        assert_eq!(lines, [&samples[1..3], &samples[3..]]);

        let summary = Summary::of(&lines).unwrap();
        assert_eq!(
            (summary.min, summary.average, summary.max),
            (10.0, 20.0, 30.0)
        );
    }

    #[test]
    fn a_chart_shows_more_time_as_it_goes_on() {
        let start = Instant::now();
        let samples = [sample(start, 0, true)];
        let after = |seconds| window(&samples, start + Duration::from_secs(seconds)).as_secs();
        assert_eq!(
            [after(0), after(30), after(31), after(61)],
            [30, 30, 60, 120]
        );
        assert_eq!(window(&samples, start + HISTORY), HISTORY);
    }

    #[test]
    fn nothing_was_read_yet() {
        assert!(lines(&[], Instant::now(), Duration::from_secs(1)).is_empty());
        assert_eq!(Summary::of(&[]), None);
    }
}
