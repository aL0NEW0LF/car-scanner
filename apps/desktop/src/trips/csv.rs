//! The files that trips are kept in: the same as the Android app's, so that what reads the ones can
//! read the others. They are in English and metric, whatever the app shows.
//!
//! ```text
//! timestamp,elapsed_s,Engine speed (rpm),Vehicle speed (km/h),...
//! 2026-12-17T14:03:22.512+01:00,0.0,782,0,...
//! ```
//!
//! RFC 4180: commas, CRLF line ends, `.` decimals, an ASCII header. One row per round of reading. An
//! empty field is a value that the car didn't give. There are no rows for the time in which it gave
//! none, or the adapter was away.

use std::borrow::Cow;
use std::io::{self, BufRead};
use std::time::Duration;

use chrono::{DateTime, FixedOffset, SecondsFormat};

use crate::live::LiveValue;

const TIMESTAMP: &str = "timestamp";
const ELAPSED: &str = "elapsed_s";
const LINE_END: &str = "\r\n";

/// The name of a value's column. Files are recognised by it: a change breaks the older ones.
pub fn header(value: LiveValue) -> String {
    let unit = value.decoded_unit().replace('°', "deg");
    format!("{} ({unit})", value.name())
}

/// The name and the unit in a header, as the app writes them: the other way round from [`header`].
/// Files of the Android app can also have values of a manufacturer.
pub fn name_and_unit(text: &str) -> (String, String) {
    // Ignoring case: units were once written "RPM" and "Km/h".
    let known = LiveValue::ALL
        .into_iter()
        .find(|value| header(*value).eq_ignore_ascii_case(text));
    if let Some(value) = known {
        return (value.name().to_owned(), value.decoded_unit().to_owned());
    }
    let parts = text
        .strip_suffix(')')
        .and_then(|text| text.rsplit_once(" ("));
    match parts {
        // "Tyre pressure (front left)" has no unit, but "kWh/100 km" is one.
        Some((name, unit))
            if !name.is_empty()
                && !unit.is_empty()
                && (!unit.contains(' ') || unit.contains('/')) =>
        {
            (name.to_owned(), symbols(unit))
        }
        _ => (text.to_owned(), String::new()),
    }
}

/// "degC" is "°C", "N.m" is "N·m", "uV" is "µV".
fn symbols(unit: &str) -> String {
    let mut unit = unit
        .replace("deg", "°")
        .replace("Ohm", "Ω")
        .replace("/s2", "/s²");
    let between_letters = unit.split_once('.').is_some_and(|(before, after)| {
        before.ends_with(char::is_alphabetic) && after.starts_with(char::is_alphabetic)
    });
    if between_letters {
        unit = unit.replace('.', "·");
    }
    match unit.strip_prefix('u') {
        Some("Hz" | "Ω" | "A" | "V" | "W" | "F" | "H" | "s" | "g" | "m") => {
            unit.replacen('u', "µ", 1)
        }
        _ => unit,
    }
}

/// What a header says, without the mark that a program may have put in front of the file.
pub fn column_name(header: &Row, index: usize) -> String {
    let text = header.text(index);
    text.trim_start_matches('\u{feff}').to_owned()
}

/// Whether a column has the time and not a value.
pub fn is_time(header: &str) -> bool {
    header == TIMESTAMP || header == ELAPSED
}

pub fn header_line(columns: &[LiveValue]) -> String {
    let names = [TIMESTAMP, ELAPSED].map(str::to_owned).into_iter();
    line(names.chain(columns.iter().map(|value| header(*value))))
}

/// `values` are in the order of the columns, `None` for one that the car didn't give.
pub fn row_line(
    at: DateTime<FixedOffset>,
    elapsed: Duration,
    values: impl IntoIterator<Item = Option<String>>,
) -> String {
    let tenths = (elapsed.as_millis() + 50) / 100;
    let times = [
        at.to_rfc3339_opts(SecondsFormat::Millis, true),
        format!("{}.{}", tenths / 10, tenths % 10),
    ];
    let values = values.into_iter().map(Option::unwrap_or_default);
    line(times.into_iter().chain(values))
}

fn line(fields: impl Iterator<Item = String>) -> String {
    let fields: Vec<String> = fields.map(escaped).collect();
    fields.join(",") + LINE_END
}

fn escaped(field: String) -> String {
    if field.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", field.replace('"', "\"\""))
    } else {
        field
    }
}

/// A row of a file. It is filled again for the next one: a long trip has over a million fields.
#[derive(Debug, Default)]
pub struct Row {
    text: Vec<u8>,
    /// Where each field ends in `text`.
    ends: Vec<usize>,
}

/// Longer than any real row. Past it the file is damaged: a quote that never closes would take in all
/// the rest of it.
const LONGEST_ROW: usize = 1_000_000;

impl Row {
    pub fn len(&self) -> usize {
        self.ends.len()
    }

    /// Empty also for a field that the row is too short to have.
    fn bytes(&self, index: usize) -> &[u8] {
        let Some(end) = self.ends.get(index) else {
            return &[];
        };
        &self.text[self.start(index)..*end]
    }

    pub fn text(&self, index: usize) -> Cow<'_, str> {
        String::from_utf8_lossy(self.bytes(index))
    }

    /// The field if it is a plain decimal number, as the app writes them. `parse` alone also takes
    /// "inf", "1e5" and "+1".
    pub fn number(&self, index: usize) -> Option<f64> {
        let text = str::from_utf8(self.bytes(index)).ok()?;
        let is_plain = |c: char| c.is_ascii_digit() || matches!(c, '.' | '-');
        text.parse().ok().filter(|_| text.chars().all(is_plain))
    }

    fn start(&self, index: usize) -> usize {
        index.checked_sub(1).map_or(0, |before| self.ends[before])
    }

    fn clear(&mut self) {
        self.text.clear();
        self.ends.clear();
    }

    fn push(&mut self, byte: u8) {
        if self.text.len() < LONGEST_ROW {
            self.text.push(byte);
        }
    }

    fn end_field(&mut self) {
        self.ends.push(self.text.len());
    }

    fn is_at_field_start(&self) -> bool {
        self.text.len() == self.start(self.len())
    }
}

/// Reads a file one row at a time, so that it doesn't matter how long it is.
pub struct Reader<R>(pub R);

impl<R: BufRead> Reader<R> {
    /// Reads the next row into `row`. `false` at the end of the file. A last line without its line
    /// end isn't a row: the recording was cut off while it was written, and its last field may be
    /// "78" for 782.
    pub fn read(&mut self, row: &mut Row) -> io::Result<bool> {
        row.clear();
        let mut quoted = false;
        while let Some(byte) = self.peek()? {
            self.0.consume(1);
            match byte {
                b'"' if quoted => {
                    if self.peek()? == Some(b'"') {
                        self.0.consume(1);
                        row.push(byte);
                    } else {
                        quoted = false;
                    }
                }
                _ if quoted => row.push(byte),
                b'"' if row.is_at_field_start() => quoted = true,
                b',' => row.end_field(),
                b'\n' => {
                    row.end_field();
                    return Ok(true);
                }
                b'\r' => {}
                _ => row.push(byte),
            }
        }
        Ok(false)
    }

    fn peek(&mut self) -> io::Result<Option<u8>> {
        loop {
            match self.0.fill_buf() {
                Ok(bytes) => return Ok(bytes.first().copied()),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
    }
}

/// The times of a trip's rows.
pub struct RowClock {
    column: usize,
    last: Duration,
}

impl RowClock {
    /// 23 days: more isn't a trip but a damaged row.
    const LONGEST_TRIP: f64 = 2_000_000.;

    /// `None` if `header` isn't that of a trip.
    pub fn of(header: &Row) -> Option<Self> {
        let column = (0..header.len()).find(|column| column_name(header, *column) == ELAPSED)?;
        Some(Self {
            column,
            last: Duration::ZERO,
        })
    }

    /// The time since the start of the trip. `None` if `row` is damaged, or from before the last one.
    pub fn read(&mut self, row: &Row) -> Option<Duration> {
        let seconds = row.number(self.column)?;
        if !(0. ..=Self::LONGEST_TRIP).contains(&seconds) {
            return None;
        }
        let time = Duration::from_millis((seconds * 1000.).round() as u64);
        if time < self.last {
            return None;
        }
        self.last = time;
        Some(time)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use chrono::DateTime;

    use super::{Reader, Row, RowClock, escaped, header, header_line, name_and_unit, row_line};
    use crate::live::LiveValue;

    /// The phone knows its columns by these names, and older files have them.
    #[test]
    fn the_columns_are_those_of_the_android_app() {
        let expected = "timestamp,elapsed_s,Engine speed (rpm),Vehicle speed (km/h),Coolant temp (degC),\
                        Engine load (%),Throttle (%),Intake pressure (kPa),Intake air temp (degC),\
                        Air flow (MAF) (g/s),Timing advance (deg),Short fuel trim B1 (%),\
                        Long fuel trim B1 (%),O2 sensor B1S1 (V),O2 sensor B1S2 (V),\
                        Catalyst temp B1S1 (degC),Battery voltage (V),ECU voltage (V),\
                        Ambient temp (degC),Barometric pressure (kPa),Fuel level (%),Oil temp (degC),\
                        Time since start (s)\r\n";
        assert_eq!(header_line(&LiveValue::ALL), expected);
    }

    #[test]
    fn a_header_says_the_name_and_the_unit() {
        for value in LiveValue::ALL {
            let expected = (value.name().to_owned(), value.decoded_unit().to_owned());
            assert_eq!(name_and_unit(&header(value)), expected);
        }
        let cases = [
            ("Engine speed (RPM)", "Engine speed", "rpm"),
            ("Oil temp [CAR_EOT] (degC)", "Oil temp [CAR_EOT]", "°C"),
            ("Average use (kWh/100 km)", "Average use", "kWh/100 km"),
            (
                "Tyre pressure (front left)",
                "Tyre pressure (front left)",
                "",
            ),
            (
                "Tyre pressure (front left) (bar)",
                "Tyre pressure (front left)",
                "bar",
            ),
            ("Torque (N.m)", "Torque", "N·m"),
            ("Bus (uOhm)", "Bus", "µΩ"),
            ("Fuel (us gal)", "Fuel (us gal)", ""),
            ("Acceleration (m/s2)", "Acceleration", "m/s²"),
            ("Isolation (kOhm)", "Isolation", "kΩ"),
            ("Gear", "Gear", ""),
            ("(x)", "(x)", ""),
            ("Odd ()", "Odd ()", ""),
            ("Odd (x) y", "Odd (x) y", ""),
            ("", "", ""),
        ];
        for (text, name, unit) in cases {
            assert_eq!(name_and_unit(text), (name.into(), unit.into()), "{text}");
        }
    }

    #[test]
    fn a_row_has_gaps_for_what_is_missing() {
        let at = |text| DateTime::parse_from_rfc3339(text).unwrap();
        let values = [Some("782".to_owned()), None, Some("45.3".to_owned()), None];
        assert_eq!(
            row_line(
                at("2026-12-17T14:03:22.512+01:00"),
                Duration::from_millis(1250),
                values
            ),
            "2026-12-17T14:03:22.512+01:00,1.3,782,,45.3,\r\n"
        );
        assert_eq!(
            row_line(at("2026-12-17T14:03:22Z"), Duration::ZERO, []),
            "2026-12-17T14:03:22.000Z,0.0\r\n"
        );
    }

    fn rows(text: &str) -> Vec<Vec<String>> {
        let (mut reader, mut row, mut rows) = (Reader(text.as_bytes()), Row::default(), Vec::new());
        while reader.read(&mut row).unwrap() {
            rows.push((0..row.len()).map(|i| row.text(i).into_owned()).collect());
        }
        rows
    }

    #[test]
    fn reads_what_it_writes() {
        for field in ["plain", "", "a,b", "say \"hi\"", "two\r\nlines", "\""] {
            let line = format!("x,{},\r\n", escaped(field.into()));
            assert_eq!(rows(&line), [["x", field, ""]], "{line}");
        }
        assert_eq!(escaped("say \"hi\"".into()), "\"say \"\"hi\"\"\"");
    }

    #[test]
    fn a_line_that_was_cut_off_is_no_row() {
        assert_eq!(rows("a,b\n1,2\n3,4"), [["a", "b"], ["1", "2"]]);
        assert_eq!(rows("a,\"b\n1,2\n"), Vec::<Vec<String>>::new());
        assert!(rows("").is_empty());
    }

    #[test]
    fn only_plain_numbers_are_numbers() {
        let mut row = Row::default();
        let text = "12,-3.5,,1e5,inf,+1,0:12,NaN,1-2,.\n";
        assert!(Reader(text.as_bytes()).read(&mut row).unwrap());
        let numbers: Vec<Option<f64>> = (0..11).map(|i| row.number(i)).collect();
        assert_eq!(numbers[..2], [Some(12.), Some(-3.5)]);
        assert!(numbers[2..].iter().all(Option::is_none), "{numbers:?}");
    }

    #[test]
    fn times_only_go_forward() {
        let text = "\u{feff}elapsed_s\n1.5\n\n1.4\n-1\n9999999\n2\n";
        let (mut reader, mut row) = (Reader(text.as_bytes()), Row::default());
        reader.read(&mut row).unwrap();
        let mut clock = RowClock::of(&row).unwrap();
        let mut times = Vec::new();
        while reader.read(&mut row).unwrap() {
            times.extend(clock.read(&row).map(|time| time.as_millis()));
        }
        assert_eq!(times, [1500, 2000]);

        Reader(&b"a,b\n"[..]).read(&mut row).unwrap();
        assert!(RowClock::of(&row).is_none());
    }
}
