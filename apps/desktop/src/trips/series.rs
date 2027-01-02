//! What a chart can show of a whole trip, however long it is.

use std::time::Duration;

use crate::chart_math::Summary;

/// The value at a time since the start of the trip.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TripSample {
    pub at: Duration,
    pub value: f64,
}

/// More than a chart has pixels for.
const MOST_PARTS: usize = 1024;

/// The precision of the times in a file.
const SHORTEST_PART: Duration = Duration::from_millis(100);

/// Keeps of one value what can be seen. The time is cut into at most [`MOST_PARTS`] parts, and each
/// keeps its first, last, lowest and highest reading, so that peaks stay. How long the trip is only
/// shows at its end: when it outgrows the parts, they are joined in pairs.
pub struct SeriesBuilder {
    parts: Vec<Option<Part>>,
    /// How long a part is.
    length: Duration,
    last: Duration,
    sum: f64,
    count: usize,
}

#[derive(Debug, Clone, Copy)]
struct Part {
    first: TripSample,
    last: TripSample,
    min: TripSample,
    max: TripSample,
    /// The time between its first reading and the one before.
    since_last: Duration,
    /// The car didn't give the value right before its first reading.
    after_missing: bool,
}

impl Part {
    fn join(&mut self, later: &Self) {
        self.last = later.last;
        if later.min.value < self.min.value {
            self.min = later.min;
        }
        if later.max.value > self.max.value {
            self.max = later.max;
        }
    }
}

impl SeriesBuilder {
    pub fn new() -> Self {
        Self {
            parts: vec![None; MOST_PARTS],
            length: SHORTEST_PART,
            last: Duration::ZERO,
            sum: 0.,
            count: 0,
        }
    }

    pub fn count(&self) -> usize {
        self.count
    }

    /// Times never go back. `after_missing`: the car didn't give this value in the row before.
    pub fn add(&mut self, at: Duration, value: f64, after_missing: bool) {
        while self.index(at) >= MOST_PARTS {
            self.join_pairs();
        }
        let sample = TripSample { at, value };
        let since_last = if self.count == 0 {
            Duration::ZERO
        } else {
            at.saturating_sub(self.last)
        };
        let part = Part {
            first: sample,
            last: sample,
            min: sample,
            max: sample,
            since_last,
            after_missing,
        };
        let index = self.index(at);
        match &mut self.parts[index] {
            Some(same) => same.join(&part),
            empty => *empty = Some(part),
        }
        self.last = at;
        self.sum += value;
        self.count += 1;
    }

    fn index(&self, at: Duration) -> usize {
        (at.as_millis() / self.length.as_millis()) as usize
    }

    fn join_pairs(&mut self) {
        for i in 0..MOST_PARTS {
            let Some(part) = self.parts[i].take() else {
                continue;
            };
            match &mut self.parts[i / 2] {
                Some(earlier) => earlier.join(&part),
                empty => *empty = Some(part),
            }
        }
        self.length *= 2;
    }

    /// `None` without any reading. The average is that of the readings.
    pub fn summary(&self) -> Option<Summary> {
        let parts = || self.parts.iter().flatten();
        (self.count > 0).then(|| Summary {
            min: parts()
                .map(|part| part.min.value)
                .fold(f64::INFINITY, f64::min),
            average: self.sum / self.count as f64,
            max: parts()
                .map(|part| part.max.value)
                .fold(f64::NEG_INFINITY, f64::max),
        })
    }

    /// The readings to draw, as lines that end where the value is missing or no row was written for
    /// longer than `longest_pause`. A gap too short to be seen doesn't end one.
    pub fn lines(&self, longest_pause: Duration) -> Vec<Vec<TripSample>> {
        let mut lines: Vec<Vec<TripSample>> = Vec::new();
        for part in self.parts.iter().flatten() {
            let can_be_seen = part.since_last > self.length;
            let is_gap = can_be_seen && (part.after_missing || part.since_last > longest_pause);
            let mut samples = vec![part.first, part.min, part.max, part.last];
            samples.sort_by_key(|sample| sample.at);
            samples.dedup();
            match lines.last_mut() {
                Some(line) if !is_gap => line.append(&mut samples),
                _ => lines.push(samples),
            }
        }
        lines
    }
}
