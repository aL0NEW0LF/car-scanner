//! The live values: which ones a car has, what was read, and what they were in the last two minutes.

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use obdii::{AdapterInfo, PidSpec, PidValue};

use crate::words::Text;

/// How long a value is remembered for its chart.
pub const HISTORY: Duration = Duration::from_secs(120);

/// A value on the Live values page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LiveValue {
    /// A standard value, by its mode 01 PID.
    Pid(u8),
    /// The voltage at the OBD port. The adapter measures it, so it isn't asked from the car.
    Battery,
}

const RUN_TIME: LiveValue = LiveValue::Pid(0x1F);

impl LiveValue {
    pub const VEHICLE_SPEED: Self = Self::Pid(0x0D);

    /// The values that can be shown, in their order on the page: the same as in the Android app.
    pub const ALL: [Self; 21] = [
        Self::Pid(0x0C),
        Self::Pid(0x0D),
        Self::Pid(0x05),
        Self::Pid(0x04),
        Self::Pid(0x11),
        Self::Pid(0x0B),
        Self::Pid(0x0F),
        Self::Pid(0x10),
        Self::Pid(0x0E),
        Self::Pid(0x06),
        Self::Pid(0x07),
        Self::Pid(0x14),
        Self::Pid(0x15),
        Self::Pid(0x3C),
        Self::Battery,
        Self::Pid(0x42),
        Self::Pid(0x46),
        Self::Pid(0x33),
        Self::Pid(0x2F),
        Self::Pid(0x5C),
        RUN_TIME,
    ];

    /// Those that this car and adapter have.
    pub fn of_car(info: &AdapterInfo) -> Vec<Self> {
        let mut values = Self::ALL.to_vec();
        values.retain(|value| match value {
            Self::Pid(pid) => info.supported_pids.contains(pid),
            Self::Battery => info.battery_voltage.is_some(),
        });
        values
    }

    /// What it is called in the file with the settings.
    pub fn key(self) -> String {
        match self {
            Self::Pid(pid) => format!("{pid:02X}"),
            Self::Battery => "battery".into(),
        }
    }

    pub fn of_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|value| value.key() == key)
    }

    pub fn pid(self) -> Option<u8> {
        match self {
            Self::Pid(pid) => Some(pid),
            Self::Battery => None,
        }
    }

    /// In English, as in the trip files.
    pub fn name(self) -> &'static str {
        match self {
            Self::Pid(pid) => PidSpec::find(pid).map_or("", |spec| spec.name),
            Self::Battery => "Battery voltage",
        }
    }

    /// As it is shown.
    pub fn label(self) -> Text {
        Text::known(self.name())
    }

    pub fn unit(self) -> &'static str {
        match self {
            // Shown as hours, minutes and seconds.
            RUN_TIME => "",
            value => value.decoded_unit(),
        }
    }

    /// The unit that it is read in, and recorded.
    pub fn decoded_unit(self) -> &'static str {
        match self {
            Self::Pid(pid) => PidSpec::find(pid).map_or("", |spec| spec.unit),
            Self::Battery => "V",
        }
    }

    /// What a trip has of it: a number in its unit, seconds for a time.
    pub fn recorded(self, reading: &Reading) -> String {
        match reading.number {
            Some(number) if self == RUN_TIME => number.to_string(),
            _ => reading.text.clone(),
        }
    }
}

/// What was read, as it is shown.
#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    pub text: String,
    pub number: Option<f64>,
}

impl Reading {
    pub fn of_pid(value: &PidValue) -> Self {
        let text = match value.value {
            Some(seconds) if LiveValue::Pid(value.pid) == RUN_TIME => run_time(seconds),
            _ => value.text.clone(),
        };
        // The chart has the numbers of the tile, not more precise ones: 951 rpm, not 950.75.
        let number = value.text.parse().ok().or(value.value);
        Self { text, number }
    }

    pub fn of_battery(volts: f64) -> Self {
        let text = format!("{volts:.1}");
        Self {
            number: text.parse().ok(),
            text,
        }
    }
}

fn run_time(seconds: f64) -> String {
    let seconds = seconds as u64;
    let (hours, minutes) = (seconds / 3600, seconds % 3600 / 60);
    format!("{hours:02}:{minutes:02}:{:02}", seconds % 60)
}

/// One point of a chart.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    pub at: Instant,
    pub value: f64,
    /// The value wasn't read for a while before, because the car didn't answer or nobody asked:
    /// nothing is known about that time.
    pub after_gap: bool,
}

/// What was read since the connection to the car.
#[derive(Debug, Default)]
pub struct LiveData {
    /// The latest answers. `None` for a value that the car didn't give when it was last asked.
    readings: HashMap<LiveValue, Option<Reading>>,
    history: HashMap<LiveValue, VecDeque<Sample>>,
}

impl LiveData {
    pub fn record(&mut self, value: LiveValue, reading: Option<Reading>, at: Instant) {
        let after_gap = self.reading(value).is_none();
        if let Some(number) = reading.as_ref().and_then(|reading| reading.number) {
            let history = self.history.entry(value).or_default();
            history.push_back(Sample {
                at,
                value: number,
                after_gap,
            });
            while history
                .front()
                .is_some_and(|sample| at.saturating_duration_since(sample.at) > HISTORY)
            {
                history.pop_front();
            }
        }
        self.readings.insert(value, reading);
    }

    /// Nothing was asked for a while: what was read before isn't what the car says now. The charts
    /// keep it, with a gap.
    pub fn pause(&mut self) {
        self.readings.clear();
    }

    /// The others aren't asked for any more, as with [`pause`](Self::pause) for all.
    pub fn keep_only(&mut self, values: &[LiveValue]) {
        self.readings.retain(|value, _| values.contains(value));
    }

    pub fn reading(&self, value: LiveValue) -> Option<&Reading> {
        self.readings.get(&value)?.as_ref()
    }

    /// Whether the car was asked for it and didn't give it.
    pub fn is_missing(&self, value: LiveValue) -> bool {
        matches!(self.readings.get(&value), Some(None))
    }

    pub fn history(&self, value: LiveValue) -> Vec<Sample> {
        self.history
            .get(&value)
            .map(|samples| samples.iter().copied().collect())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use obdii::PidSpec;

    use super::{HISTORY, LiveData, LiveValue, RUN_TIME, Reading};

    const SPEED: LiveValue = LiveValue::Pid(0x0D);

    fn reading(number: f64) -> Option<Reading> {
        Some(Reading {
            text: number.to_string(),
            number: Some(number),
        })
    }

    #[test]
    fn the_library_can_decode_every_value() {
        for value in LiveValue::ALL {
            assert_ne!(value.name(), "", "{value:?}");
        }
    }

    #[test]
    fn shows_the_run_time_as_a_clock() {
        let spec = PidSpec::find(0x1F).unwrap();
        let reading = Reading::of_pid(&spec.decode(&[0x0E, 0x7B]).unwrap());
        assert_eq!(reading.text, "01:01:47");
        assert_eq!(reading.number, Some(3707.0));
        assert_eq!(RUN_TIME.unit(), "");
        assert_eq!(RUN_TIME.recorded(&reading), "3707");
    }

    #[test]
    fn a_chart_has_the_number_of_the_tile() {
        let spec = PidSpec::find(0x0C).unwrap();
        let reading = Reading::of_pid(&spec.decode(&[0x0E, 0xDB]).unwrap());
        assert_eq!(reading.text, "951");
        assert_eq!(reading.number, Some(951.0));
        assert_eq!(Reading::of_battery(12.449).number, Some(12.4));
    }

    #[test]
    fn a_value_that_was_missing_leaves_a_gap() {
        let start = Instant::now();
        let second = Duration::from_secs(1);
        let mut live = LiveData::default();
        live.record(SPEED, reading(10.0), start);
        live.record(SPEED, reading(11.0), start + second);
        live.record(SPEED, None, start + second * 2);
        assert!(live.is_missing(SPEED));
        live.record(SPEED, reading(12.0), start + second * 3);

        let gaps = live
            .history(SPEED)
            .iter()
            .map(|s| s.after_gap)
            .collect::<Vec<_>>();
        assert_eq!(gaps, [true, false, true]);
    }

    #[test]
    fn a_pause_leaves_a_gap_and_nothing_to_show() {
        let start = Instant::now();
        let mut live = LiveData::default();
        live.record(SPEED, reading(10.0), start);
        live.pause();
        assert_eq!(live.reading(SPEED), None);
        assert!(!live.is_missing(SPEED));
        live.record(SPEED, reading(11.0), start + Duration::from_secs(30));
        assert!(live.history(SPEED)[1].after_gap);
    }

    #[test]
    fn a_value_that_is_not_read_for_a_while_leaves_a_gap() {
        let start = Instant::now();
        let mut live = LiveData::default();
        for value in [SPEED, LiveValue::Battery] {
            live.record(value, reading(10.0), start);
        }
        live.keep_only(&[LiveValue::Battery]);
        assert_eq!(live.reading(SPEED), None);
        for value in [SPEED, LiveValue::Battery] {
            live.record(value, reading(11.0), start + Duration::from_secs(1));
        }
        assert!(live.history(SPEED)[1].after_gap);
        assert!(!live.history(LiveValue::Battery)[1].after_gap);
    }

    #[test]
    fn forgets_what_is_too_old_for_the_chart() {
        let start = Instant::now();
        let mut live = LiveData::default();
        live.record(SPEED, reading(1.0), start);
        live.record(SPEED, reading(2.0), start + HISTORY);
        assert_eq!(live.history(SPEED).len(), 2);
        live.record(
            SPEED,
            reading(3.0),
            start + HISTORY + Duration::from_millis(1),
        );
        assert_eq!(live.history(SPEED).len(), 2);
    }
}
