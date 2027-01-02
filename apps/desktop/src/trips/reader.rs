//! Reads a recorded trip for its viewer.

use std::fs::File;
use std::io::{self, BufRead, BufReader};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use super::csv::{self, Reader, Row, RowClock};
use super::series::{SeriesBuilder, TripSample};
use crate::chart_math::{Summary, decimals_of};
use crate::live::LiveValue;

/// A recorded trip, reduced to what a window can show.
#[derive(Debug, Default)]
pub struct TripDetails {
    /// Up to the last row.
    pub duration: Duration,
    pub rows: usize,
    /// Estimated from the vehicle speed, `None` if that wasn't recorded.
    pub km: Option<f64>,
    pub values: Vec<TripValue>,
}

/// One column of the file.
#[derive(Debug)]
pub struct TripValue {
    /// As the rest of the app writes them.
    pub name: String,
    pub unit: String,
    /// The readings, as one line for each part of the trip without a gap.
    pub lines: Arc<[Vec<TripSample>]>,
    /// `None` if there is no number in the column.
    pub summary: Option<Summary>,
    /// How many its numbers are written with.
    pub decimals: usize,
    /// What the column has besides numbers, such as "Closed loop": the first different ones. In a
    /// column of codes ("12", "1A", "P0420") that is everything: those without a letter aren't
    /// numbers either.
    pub texts: Vec<String>,
    pub has_more_texts: bool,
}

const MOST_TEXTS: usize = 6;

/// A time between two rows is no gap if it isn't longer.
const SHORTEST_GAP: Duration = Duration::from_secs(3);

/// For each number in a column, how many codes make it one of codes.
const CODES_PER_NUMBER: f64 = 0.05;

/// Reads the whole file, without keeping its rows. It takes any columns and skips rows without a
/// usable time, so that files from other versions of the app, or damaged ones, show what they have.
///
/// # Errors
///
/// If the file can't be read, and `InvalidData` if it isn't a trip.
pub fn read(path: &Path) -> io::Result<TripDetails> {
    read_from(BufReader::new(File::open(path)?))
}

fn read_from(input: impl BufRead) -> io::Result<TripDetails> {
    let (mut reader, mut row) = (Reader(input), Row::default());
    if !reader.read(&mut row)? {
        // Not even a whole header: the recording ended right at its start.
        return Ok(TripDetails::default());
    }
    let mut clock = RowClock::of(&row).ok_or(io::ErrorKind::InvalidData)?;
    let headers: Vec<String> = (0..row.len()).map(|i| csv::column_name(&row, i)).collect();
    let speed = csv::header(LiveValue::VEHICLE_SPEED);
    let speed = headers
        .iter()
        .position(|header| header.eq_ignore_ascii_case(&speed));
    let mut columns: Vec<Column> = headers
        .into_iter()
        .enumerate()
        .filter(|(_, header)| !csv::is_time(header))
        .map(|(index, header)| Column::new(index, header))
        .collect();

    let mut times = Vec::new();
    while reader.read(&mut row)? {
        let Some(at) = clock.read(&row) else { continue };
        times.push((at, speed.and_then(|index| row.number(index))));
        for column in &mut columns {
            column.add(at, &row);
        }
    }
    let longest_pause = longest_pause(&times);
    Ok(TripDetails {
        duration: times.last().map_or(Duration::ZERO, |(at, _)| *at),
        rows: times.len(),
        km: distance(&times, longest_pause),
        values: columns
            .into_iter()
            .map(|column| column.finish(longest_pause))
            .collect(),
    })
}

/// When each row was written, and the speed in it.
type Times = [(Duration, Option<f64>)];

/// The longest time between two rows that isn't a gap. A round takes from a few tenths of a second to
/// several seconds, depending on the car and the adapter, so it goes by this trip's usual one.
fn longest_pause(times: &Times) -> Duration {
    let mut pauses: Vec<Duration> = times.windows(2).map(|two| two[1].0 - two[0].0).collect();
    if pauses.is_empty() {
        return SHORTEST_GAP;
    }
    let middle = pauses.len() / 2;
    let (_, usual, _) = pauses.select_nth_unstable(middle);
    SHORTEST_GAP.max(*usual * 3)
}

/// Only counts the time between two readings of the speed: what the car did in a gap isn't known.
fn distance(times: &Times, longest_pause: Duration) -> Option<f64> {
    let parts = times.windows(2).filter_map(|two| {
        let [(from, before), (to, after)] = two else {
            return None;
        };
        let time = *to - *from;
        let speed = f64::midpoint((*before)?, (*after)?);
        (time <= longest_pause).then_some(speed * time.as_secs_f64() / 3600.)
    });
    parts.fold(None, |km, part| Some(km.unwrap_or(0.) + part))
}

struct Column {
    index: usize,
    header: String,
    series: SeriesBuilder,
    texts: FirstTexts,
    /// With the numbers, as they are in the file, in case the column turns out to hold codes.
    everything: FirstTexts,
    codes: usize,
    is_missing: bool,
}

impl Column {
    fn new(index: usize, header: String) -> Self {
        Self {
            index,
            header,
            series: SeriesBuilder::new(),
            texts: FirstTexts::default(),
            everything: FirstTexts::default(),
            codes: 0,
            is_missing: false,
        }
    }

    fn add(&mut self, at: Duration, row: &Row) {
        let number = row.number(self.index);
        if let Some(number) = number {
            self.series.add(at, number, self.is_missing);
        }
        self.is_missing = number.is_none();
        let text = row.text(self.index);
        if text.is_empty() {
            return;
        }
        self.everything.add(&text);
        if number.is_none() {
            self.texts.add(&text);
            self.codes += usize::from(is_code(&text));
        }
    }

    fn finish(self, longest_pause: Duration) -> TripValue {
        // One such text among many numbers is a damaged row.
        let holds_codes =
            self.codes > 0 && self.codes as f64 >= self.series.count() as f64 * CODES_PER_NUMBER;
        let (name, unit) = csv::name_and_unit(&self.header);
        let texts = if holds_codes {
            self.everything
        } else {
            self.texts
        };
        let series = (!holds_codes).then_some(self.series);
        let lines = series.as_ref().map(|series| series.lines(longest_pause));
        let lines = lines.unwrap_or_default();
        TripValue {
            name,
            unit,
            decimals: decimals_of(lines.iter().flatten().map(|sample| sample.value)),
            lines: lines.into(),
            summary: series.and_then(|series| series.summary()),
            texts: texts.first,
            has_more_texts: texts.has_more,
        }
    }
}

/// Letters and digits in one word: "1A", "P0420", "2D". Not a state such as "Closed loop" or "N".
fn is_code(text: &str) -> bool {
    text.chars().all(char::is_alphanumeric)
        && text.contains(|c: char| c.is_ascii_digit())
        && text.contains(char::is_alphabetic)
}

/// The first [`MOST_TEXTS`] different texts of a column.
#[derive(Default)]
struct FirstTexts {
    first: Vec<String>,
    has_more: bool,
}

impl FirstTexts {
    fn add(&mut self, text: &str) {
        if self.has_more || self.first.iter().any(|known| known == text) {
            return;
        }
        if self.first.len() < MOST_TEXTS {
            self.first.push(text.to_owned());
        } else {
            self.has_more = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;
    use std::io::ErrorKind;
    use std::time::Duration;

    use super::{MOST_TEXTS, TripDetails, TripValue, read, read_from};
    use crate::chart_math::Summary;

    const AT: &str = "2026-12-17T14:03:22.512+01:00";

    /// `rows`: the elapsed time, then the values.
    fn trip<T: AsRef<str>>(header: &str, rows: impl IntoIterator<Item = T>) -> TripDetails {
        let mut text = format!("timestamp,elapsed_s,{header}\r\n");
        for row in rows {
            write!(text, "{AT},{}\r\n", row.as_ref()).unwrap();
        }
        read_from(text.as_bytes()).unwrap()
    }

    /// The times of a value's lines, in milliseconds.
    fn times(value: &TripValue) -> Vec<Vec<u128>> {
        let times = |line: &Vec<super::TripSample>| line.iter().map(|s| s.at.as_millis()).collect();
        value.lines.iter().map(times).collect()
    }

    #[test]
    fn reads_the_values_with_their_names() {
        let trip = trip(
            "Engine speed (rpm),Coolant temp (degC)",
            ["0.0,780,-20", "1.0,1220,20"],
        );
        assert_eq!((trip.rows, trip.duration), (2, Duration::from_secs(1)));
        assert_eq!(trip.km, None, "no speed, no distance");
        let [engine, coolant] = &trip.values[..] else {
            panic!("{:?}", trip.values);
        };
        assert_eq!((&*engine.name, &*engine.unit), ("Engine speed", "rpm"));
        assert_eq!((&*coolant.name, &*coolant.unit), ("Coolant temp", "°C"));
        let expected = Summary {
            min: 780.,
            average: 1000.,
            max: 1220.,
        };
        assert_eq!(engine.summary, Some(expected));
        let drawn: Vec<f64> = coolant.lines[0].iter().map(|s| s.value).collect();
        assert_eq!(drawn, [-20., 20.]);
    }

    #[test]
    fn an_empty_field_is_a_gap_in_its_value_only() {
        let trip = trip("A,B", ["0.0,1,1", "1.0,,2", "2.0,3,3", "3.0,4,4"]);
        assert_eq!(times(&trip.values[0]), [vec![0], vec![2000, 3000]]);
        assert_eq!(times(&trip.values[1]), [[0, 1000, 2000, 3000]]);
    }

    #[test]
    fn missing_rows_are_a_gap() {
        let rows = ["0.0,1", "1.0,1", "2.0,1", "3.5,1", "20.0,1", "21.0,1"];
        assert_eq!(
            times(&trip("A", rows).values[0]),
            [vec![0, 1000, 2000, 3500], vec![20_000, 21_000]]
        );
        // A slow car has none between its rounds.
        let slow = trip("A", (0..=20).map(|i| format!("{}.0,1", i * 5)));
        assert_eq!(slow.values[0].lines.len(), 1);
    }

    #[test]
    fn a_gap_still_shows_in_a_long_trip() {
        // Two hours with a row per second, two minutes missing, and a value that fails now and then.
        let rows = (0..7200).filter(|i| !(3000..3120).contains(i));
        let rows = rows.map(|i| format!("{i}.0,{}", if i % 10 == 5 { "" } else { "1" }));
        let lines = times(&trip("A", rows).values[0]);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].last(), Some(&2_999_000));
        assert_eq!(lines[1].first(), Some(&3_120_000));
    }

    #[test]
    fn text_is_listed_and_not_drawn() {
        let rows = [
            "0.0,Closed loop",
            "1.0,Open loop",
            "2.0,Closed loop",
            "3.0,",
        ];
        let value = &trip("Fuel system", rows).values[0];
        assert_eq!(value.texts, ["Closed loop", "Open loop"]);
        assert!(!value.has_more_texts && value.summary.is_none() && value.lines.is_empty());

        let rows = (0..20).map(|i| format!("{i}.0,00:00:{}", 10 + i));
        let value = &trip("Time since start", rows).values[0];
        assert_eq!(value.texts.len(), MOST_TEXTS);
        assert!(value.has_more_texts);
    }

    /// Those that happen to have no letter would make a curve that means nothing.
    #[test]
    fn a_column_of_codes_has_no_numbers() {
        for codes in [&["12", "1A", "0F", "33"][..], &["0", "P0420"], &["3", "2D"]] {
            let rows = codes.iter().enumerate();
            let value = &trip("Code", rows.map(|(i, code)| format!("{i}.0,{code}"))).values[0];
            assert!(value.summary.is_none() && value.lines.is_empty());
            assert_eq!(value.texts, codes);
        }
        // A state among numbers is one, and one damaged row doesn't hide a curve.
        let gear = &trip("Gear", ["0.0,1", "1.0,N", "2.0,2"]).values[0];
        assert_eq!(
            (gear.summary.unwrap().max, &gear.texts[..]),
            (2., &["N".to_owned()][..])
        );
        let rows = (0..100).map(|i| format!("{i}.0,{}", if i == 50 { "8x1" } else { "800" }));
        let speed = &trip("Engine speed (rpm)", rows).values[0];
        assert_eq!(speed.summary.unwrap().average, 800.);
    }

    fn meters(rows: Vec<String>) -> Option<f64> {
        let km = trip("Vehicle speed (km/h)", rows).km;
        km.map(|km| (km * 1e6).round() / 1e3)
    }

    #[test]
    fn the_distance_counts_only_the_time_with_a_speed() {
        let steady = (0..=60).map(|i| format!("{}.0,90", i * 2)).collect();
        assert_eq!(meters(steady), Some(3000.));
        let speeding_up = ["0.0,0", "1.0,36", "2.0,72"].map(str::to_owned).into();
        assert_eq!(meters(speeding_up), Some(20.));
        // 10 s at 36 km/h (100 m), an hour without the adapter, 10 s more; then a value missing for
        // 2 s of 4.
        let mut with_gaps: Vec<String> = (0..=10)
            .chain(3600..=3610)
            .map(|i| format!("{i}.0,36"))
            .collect();
        with_gaps.extend(["3611.0,", "3612.0,36", "3613.0,36"].map(str::to_owned));
        assert_eq!(meters(with_gaps), Some(210.));
        assert_eq!(meters(vec!["0.0,".into(), "1.0,".into()]), None);
    }

    #[test]
    fn damaged_rows_are_skipped() {
        let rows = [
            "0.0,1,2",
            ",1,2",
            "x,1,2",
            "5.0",
            "4.0,1,2",
            "99999999999,1,2",
            "6.0,1,2,3,4",
        ];
        let trip = trip("A,B", rows);
        assert_eq!((trip.rows, trip.duration.as_secs()), (3, 6));
        assert_eq!(times(&trip.values[1]), [[0], [6000]]);
    }

    #[test]
    fn a_file_without_rows_is_an_empty_trip_and_another_one_is_none() {
        let header = "timestamp,elapsed_s,A\r\n";
        for text in ["", "timestamp,elap", header, &format!("{header}{AT},0.0,1")] {
            let trip = read_from(text.as_bytes()).unwrap();
            assert_eq!((trip.rows, trip.duration), (0, Duration::ZERO), "{text}");
        }
        let kind = |text: &str| read_from(text.as_bytes()).unwrap_err().kind();
        assert_eq!(kind("name,price\r\nbolt,2\r\n"), ErrorKind::InvalidData);
        let folder = tempfile::tempdir().unwrap();
        let gone = read(&folder.path().join("gone.csv")).unwrap_err();
        assert_eq!(gone.kind(), ErrorKind::NotFound);
    }

    #[test]
    fn a_long_trip_keeps_its_peaks_in_little_memory() {
        const ROWS: usize = 20_000;
        // One reading stands out.
        let value = |i: usize| match i {
            12_345 => 9999,
            i => 1000 + i % 977,
        };
        let rows = (0..ROWS).map(|i| format!("{}.{},{}", i / 2, i % 2 * 5, value(i)));
        let trip = trip("Engine speed (rpm)", rows);
        let engine = &trip.values[0];
        let summary = engine.summary.unwrap();
        assert_eq!((trip.rows, summary.min, summary.max), (ROWS, 1000., 9999.));
        let [line] = &engine.lines[..] else {
            panic!("{} lines", engine.lines.len());
        };
        assert!((1000..=4096).contains(&line.len()), "{}", line.len());
        assert!(line.is_sorted_by_key(|sample| sample.at));
        let peak = line.iter().find(|sample| sample.value == 9999.).unwrap();
        assert_eq!(peak.at, Duration::from_millis(12_345 * 500));
    }
}
