//! The results of the car's self-tests in detail (mode 06): what each number means, and how it
//! compares with its limits.

use std::fmt;

use crate::EcuResponse;
use crate::pid::to_fixed;

/// What [`ObdClient::read_monitor_tests`](crate::ObdClient::read_monitor_tests) found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct MonitorTests {
    /// Every result that was read, in the order of the monitor IDs.
    pub results: Vec<MonitorTest>,
    /// The IDs of monitors that the car lists, but whose results are missing or cut short, in
    /// order. 00, 20, 40… stand for the list of the 32 IDs after it, which couldn't be read.
    pub unread: Vec<u8>,
}

/// How the value of a [`MonitorTest`] compares with its limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MonitorTestStatus {
    /// It is within the limits that the car gives.
    Passed,
    /// It is outside them.
    Failed,
    /// The value and both limits are zero: this is how a car reports a test without a result since
    /// the codes were cleared.
    NotRun,
    /// There is nothing to compare it with: the car gives no limit, or limits that make no sense
    /// (the lowest above the highest, or both zero next to a value that isn't).
    NoLimits,
}

/// One result of an ECU's self-tests (mode 06): what it measured last, and the limits it compared
/// that with.
///
/// What is certain are the numbers, as the ECU sent them, and how they compare:
/// [`status`](Self::status) uses the raw ones, so nothing is lost to rounding. What isn't:
///
/// - Whether a test has run. The standard asks for zeros in all three numbers until it has, which
///   is what [`NotRun`](MonitorTestStatus::NotRun) looks for. A car that sends real limits with a
///   value of 0 instead shows as passed or failed, most likely soon after its codes were cleared.
/// - What a test with an ID from 80 on measures. The car maker decides, and only its
///   documentation says.
/// - What it means for the car. A failed test usually comes before a fault code, as most codes need
///   the failure to be seen again, but it isn't one.
///
/// Shown with `{}`, it is the value, its unit and the limits: `0.742 V, at least 0.600`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct MonitorTest {
    /// The ECU that sent it, as in [`EcuResponse::ecu`].
    pub ecu: String,
    /// The system tested (OBDMID), e.g. 0x21 for the first catalyst: see
    /// [`monitor_name`](Self::monitor_name).
    pub monitor_id: u8,
    /// Which test of that system (TID): see [`test_name`](Self::test_name).
    pub test_id: u8,
    /// The ID of the unit and scaling, which says how to read the numbers.
    pub scaling_id: u8,
    /// The two bytes of the value as sent, also for a scaling with negative values.
    pub raw_value: u16,
    /// Those of the lowest value allowed.
    pub raw_min: u16,
    /// Those of the highest value allowed.
    pub raw_max: u16,
}

impl MonitorTest {
    /// Whether this library knows the [scaling](Self::scaling_id). If not, the values and their
    /// texts are the raw numbers. How they compare holds all the same, as they share the scaling.
    pub fn is_scaling_known(&self) -> bool {
        scaling(self.scaling_id).is_some()
    }

    /// "V", "°C", "ms"… Empty for a plain number, and if the scaling isn't known.
    pub fn unit(&self) -> &'static str {
        scaling(self.scaling_id).map_or("", |scaling| scaling.unit)
    }

    /// The value, in [`unit`](Self::unit).
    pub fn value(&self) -> f64 {
        self.decode(self.raw_value)
    }

    /// The lowest value allowed, in [`unit`](Self::unit). `None` if there is no such limit: every
    /// value is above it.
    pub fn min(&self) -> Option<f64> {
        self.has_min().then(|| self.decode(self.raw_min))
    }

    /// The highest value allowed, in [`unit`](Self::unit). `None` if there is no such limit: every
    /// value is below it.
    pub fn max(&self) -> Option<f64> {
        self.has_max().then(|| self.decode(self.raw_max))
    }

    /// [`value`](Self::value) ready to be shown, with enough decimals to tell it from the next one.
    pub fn value_text(&self) -> String {
        self.text(self.raw_value)
    }

    /// The same for [`min`](Self::min).
    pub fn min_text(&self) -> Option<String> {
        self.has_min().then(|| self.text(self.raw_min))
    }

    /// The same for [`max`](Self::max).
    pub fn max_text(&self) -> Option<String> {
        self.has_max().then(|| self.text(self.raw_max))
    }

    /// How the value compares with the limits. Exactly at a limit is still within it.
    pub fn status(&self) -> MonitorTestStatus {
        let [value, min, max] =
            [self.raw_value, self.raw_min, self.raw_max].map(|n| self.number(n));
        if self.raw_min == 0 && self.raw_max == 0 {
            return if self.raw_value == 0 {
                MonitorTestStatus::NotRun
            } else {
                MonitorTestStatus::NoLimits
            };
        }
        let has_none = !self.has_min() && !self.has_max();
        if has_none || min > max || min == self.highest() || max == self.lowest() {
            MonitorTestStatus::NoLimits
        } else if value < min || value > max {
            MonitorTestStatus::Failed
        } else {
            MonitorTestStatus::Passed
        }
    }

    /// The system tested, in English, e.g. "Catalyst, bank 1". `None` if the standard leaves the ID
    /// to the car maker, or this library doesn't know it. Bank 1 is the side of cylinder 1, and
    /// sensor 1 the one closest to the engine.
    pub fn monitor_name(&self) -> Option<String> {
        MonitorTests::monitor_name(self.monitor_id)
    }

    /// What the test measures, in English. `None` from 80 on, where the car maker decides, and for
    /// IDs that the standard doesn't use.
    pub fn test_name(&self) -> Option<&'static str> {
        let index = usize::from(self.test_id).checked_sub(1)?;
        TESTS.get(index).copied()
    }

    /// The IDs from 80 on are for numbers with a sign, also those that this library doesn't know.
    fn is_signed(&self) -> bool {
        self.scaling_id >= 0x80
    }

    fn number(&self, raw: u16) -> i32 {
        if self.is_signed() {
            i16::from_be_bytes(raw.to_be_bytes()).into()
        } else {
            raw.into()
        }
    }

    fn lowest(&self) -> i32 {
        if self.is_signed() { i16::MIN.into() } else { 0 }
    }

    fn highest(&self) -> i32 {
        if self.is_signed() {
            i16::MAX.into()
        } else {
            u16::MAX.into()
        }
    }

    fn has_min(&self) -> bool {
        self.number(self.raw_min) != self.lowest()
    }

    fn has_max(&self) -> bool {
        self.number(self.raw_max) != self.highest()
    }

    fn decode(&self, raw: u16) -> f64 {
        let number = f64::from(self.number(raw));
        scaling(self.scaling_id).map_or(number, |scaling| number * scaling.factor + scaling.offset)
    }

    fn text(&self, raw: u16) -> String {
        let decimals = scaling(self.scaling_id).map_or(0, |scaling| scaling.decimals);
        to_fixed(self.decode(raw), decimals)
    }
}

impl fmt::Display for MonitorTest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.value_text())?;
        if !self.unit().is_empty() {
            write!(f, " {}", self.unit())?;
        }
        match (self.status(), self.min_text(), self.max_text()) {
            (MonitorTestStatus::NotRun, ..) => f.write_str(", not run"),
            (MonitorTestStatus::NoLimits, ..) | (_, None, None) => f.write_str(", no limits"),
            (_, Some(min), Some(max)) => write!(f, ", from {min} to {max}"),
            (_, Some(min), None) => write!(f, ", at least {min}"),
            (_, None, Some(max)) => write!(f, ", at most {max}"),
        }
    }
}

impl MonitorTests {
    /// The system behind a monitor ID, for those that are [`unread`](Self::unread): see
    /// [`MonitorTest::monitor_name`].
    pub fn monitor_name(id: u8) -> Option<String> {
        let bank = |first| format!("bank {}", id - first + 1);
        // The IDs go through the 4 sensors of a bank, then the next bank.
        let sensor = |first| {
            let index = id - first;
            format!("bank {}, sensor {}", index / 4 + 1, index % 4 + 1)
        };
        Some(match id {
            0x01..=0x10 => format!("Oxygen sensor, {}", sensor(0x01)),
            0x21..=0x24 => format!("Catalyst, {}", bank(0x21)),
            0x31..=0x34 => format!("EGR, {}", bank(0x31)),
            0x35..=0x38 => format!("Valve timing (VVT), {}", bank(0x35)),
            0x39 => "Fuel vapour leak (EVAP), cap off or 3.8 mm".to_owned(),
            0x3A => "Fuel vapour leak (EVAP), 2.3 mm".to_owned(),
            0x3B => "Fuel vapour leak (EVAP), 1 mm".to_owned(),
            0x3C => "Fuel vapour leak (EVAP), 0.5 mm".to_owned(),
            0x3D => "Fuel vapour purge flow".to_owned(),
            0x41..=0x50 => format!("Oxygen sensor heater, {}", sensor(0x41)),
            0x61..=0x64 => format!("Heated catalyst, {}", bank(0x61)),
            0x71..=0x74 => format!("Secondary air {}", id - 0x70),
            0x81..=0x84 => format!("Fuel system, {}", bank(0x81)),
            0x85..=0x86 => format!("Boost pressure, {}", bank(0x85)),
            0x90..=0x91 => format!("NOx trap, {}", bank(0x90)),
            0x98..=0x99 => format!("NOx catalyst, {}", bank(0x98)),
            0xA1 => "Misfires, all cylinders".to_owned(),
            0xA2..=0xAD => format!("Misfires, cylinder {}", id - 0xA1),
            0xB0..=0xB1 => format!("Particulate filter, {}", bank(0xB0)),
            _ => return None,
        })
    }
}

/// By test ID, from 01 on.
const TESTS: [&str; 12] = [
    "Voltage taken as the change from rich to lean",
    "Voltage taken as the change from lean to rich",
    "Low voltage the switching time is measured from",
    "High voltage the switching time is measured from",
    "Switching time, rich to lean",
    "Switching time, lean to rich",
    "Lowest voltage",
    "Highest voltage",
    "Time between two switches",
    "Length of a full cycle",
    "Average over the last 10 trips",
    "This trip or the last one",
];

/// Monitor ID, test ID, scaling ID, then value, lowest and highest allowed with two bytes each.
const RECORD_SIZE: usize = 9;

/// Splits `46`, then records that all start with the monitor ID. What doesn't fit that is left out,
/// and the second value is false.
pub(crate) fn parse(reply: &EcuResponse) -> (Vec<MonitorTest>, bool) {
    let data = reply.data.get(1..).unwrap_or_default();
    let records = data.chunks(RECORD_SIZE);
    let count = records.len();
    let tests: Vec<MonitorTest> = records
        .filter_map(|record| match *record {
            [monitor_id, test_id, scaling_id, a, b, c, d, e, f] if monitor_id == data[0] => {
                Some(MonitorTest {
                    ecu: reply.ecu.clone(),
                    monitor_id,
                    test_id,
                    scaling_id,
                    raw_value: u16::from_be_bytes([a, b]),
                    raw_min: u16::from_be_bytes([c, d]),
                    raw_max: u16::from_be_bytes([e, f]),
                })
            }
            _ => None,
        })
        .collect();
    let is_complete = !tests.is_empty() && tests.len() == count;
    (tests, is_complete)
}

/// The number sent times `factor`, plus `offset`, is in `unit`. `decimals` tell one step from the
/// next.
struct Scaling {
    factor: f64,
    unit: &'static str,
    decimals: usize,
    offset: f64,
}

impl Scaling {
    fn from(self, offset: f64) -> Self {
        Self { offset, ..self }
    }
}

fn by(factor: f64, unit: &'static str, decimals: usize) -> Scaling {
    Scaling {
        factor,
        unit,
        decimals,
        offset: 0.0,
    }
}

/// The unit and scaling IDs of SAE J1979 / ISO 15031-5. Metric, as everywhere in this library, but
/// for 32 (inches).
fn scaling(id: u8) -> Option<Scaling> {
    Some(match id {
        0x01 => by(1.0, "", 0),
        0x02 => by(0.1, "", 1),
        0x03 => by(0.01, "", 2),
        0x04 => by(0.001, "", 3),
        0x05 => by(1.0 / 32768.0, "", 5),
        0x06 => by(10.0 / 32768.0, "", 4),
        0x07 => by(0.25, "rpm", 2),
        0x08 => by(0.01, "km/h", 2),
        0x09 => by(1.0, "km/h", 0),
        0x0A => by(4000.0 / 32768.0, "mV", 1),
        0x0B => by(0.001, "V", 3),
        0x0C => by(0.01, "V", 2),
        0x0D => by(1.0 / 256.0, "mA", 3),
        0x0E => by(0.001, "A", 3),
        0x0F => by(0.01, "A", 2),
        0x10 => by(1.0, "ms", 0),
        0x11 => by(0.1, "s", 1),
        0x12 => by(1.0, "s", 0),
        0x13 => by(1.0, "mΩ", 0),
        0x14 => by(1.0, "Ω", 0),
        0x15 => by(1.0, "kΩ", 0),
        0x16 => by(0.1, "°C", 1).from(-40.0),
        0x17 => by(0.01, "kPa", 2),
        0x18 => by(0.0117, "kPa", 2),
        0x19 => by(0.079, "kPa", 2),
        0x1A => by(1.0, "kPa", 0),
        0x1B => by(10.0, "kPa", 0),
        0x1C => by(0.01, "°", 2),
        0x1D => by(0.5, "°", 1),
        0x1E => by(1.0 / 32768.0, "λ", 5),
        0x1F => by(0.05, "A/F", 2), // air to fuel, by mass
        0x20 => by(1.0 / 256.0, "", 3),
        0x21 => by(0.001, "Hz", 3),
        0x22 => by(1.0, "Hz", 0),
        0x23 => by(1.0, "kHz", 0),
        0x24 => by(1.0, "", 0),
        0x25 => by(1.0, "km", 0),
        0x26 => by(0.1, "mV/ms", 1),
        0x27 => by(0.01, "g/s", 2),
        0x28 => by(1.0, "g/s", 0),
        0x29 => by(0.25, "Pa/s", 2),
        0x2A => by(0.001, "kg/h", 3),
        0x2B => by(1.0, "", 0), // switches
        0x2C => by(0.01, "g/cyl", 2),
        0x2D => by(0.01, "mg/stroke", 2),
        0x2E => by(1.0, "", 0), // no or yes
        0x2F => by(0.01, "%", 2),
        0x30 => by(100.0 / 65535.0, "%", 3),
        0x31 => by(0.001, "L", 3),
        0x32 => by(1.0 / 32768.0, "in", 5),
        0x33 => by(1.0 / 4096.0, "λ", 4),
        0x34 => by(1.0, "min", 0),
        0x35 => by(10.0, "ms", 0),
        0x36 => by(0.01, "g", 2),
        0x37 => by(0.1, "g", 1),
        0x38 => by(1.0, "g", 0),
        0x39 => by(0.01, "%", 2).from(-327.68),
        0x3A => by(0.001, "g", 3),
        0x3B => by(0.0001, "g", 4),
        0x3C => by(0.1, "µs", 1),
        0x3D => by(0.01, "mA", 2),
        0x3E => by(4.0 / 65536.0, "mm²", 5),
        0x3F => by(0.01, "L", 2),
        0x40 => by(1.0, "ppm", 0),
        0x41 => by(0.01, "µA", 2),
        0x81 => by(1.0, "", 0),
        0x82 => by(0.1, "", 1),
        0x83 => by(0.01, "", 2),
        0x84 => by(0.001, "", 3),
        0x85 => by(1.0 / 32768.0, "", 5),
        0x86 => by(10.0 / 32768.0, "", 4),
        0x87 => by(1.0, "ppm", 0),
        0x8A => by(4000.0 / 32768.0, "mV", 1),
        0x8B => by(0.001, "V", 3),
        0x8C => by(0.01, "V", 2),
        0x8D => by(1.0 / 256.0, "mA", 3),
        0x8E => by(0.001, "A", 3),
        0x90 => by(1.0, "ms", 0),
        0x96 => by(0.1, "°C", 1),
        0x99 => by(0.1, "kPa", 1),
        0x9C => by(0.01, "°", 2),
        0x9D => by(0.5, "°", 1),
        0xA8 => by(1.0, "g/s", 0),
        0xA9 => by(0.25, "Pa/s", 2),
        0xAD => by(0.01, "mg/stroke", 2),
        0xAE => by(0.1, "mg/stroke", 1),
        0xAF => by(0.01, "%", 2),
        0xB0 => by(100.0 / 32768.0, "%", 3),
        0xB1 => by(2.0, "mV/s", 0),
        0xFC => by(0.01, "kPa", 2),
        0xFD => by(0.001, "kPa", 3),
        0xFE => by(0.25, "Pa", 2),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::MonitorTestStatus::{Failed, NoLimits, NotRun, Passed};
    use super::*;

    fn test(scaling_id: u8, [raw_value, raw_min, raw_max]: [u16; 3]) -> MonitorTest {
        MonitorTest {
            ecu: "7E8".into(),
            monitor_id: 0x21,
            test_id: 0x81,
            scaling_id,
            raw_value,
            raw_min,
            raw_max,
        }
    }

    fn status(scaling_id: u8, numbers: [u16; 3]) -> MonitorTestStatus {
        test(scaling_id, numbers).status()
    }

    // ---- Comparing: value, lowest and highest allowed ----

    #[test]
    fn a_value_at_its_limit_is_within_it() {
        assert_eq!(status(0x24, [100, 100, 200]), Passed);
        assert_eq!(status(0x24, [200, 100, 200]), Passed);
        assert_eq!(status(0x24, [99, 100, 200]), Failed);
        assert_eq!(status(0x24, [201, 100, 200]), Failed);
    }

    #[test]
    fn only_zeros_mean_that_the_test_has_not_run() {
        assert_eq!(status(0x24, [0, 0, 0]), NotRun);
        assert_eq!(status(0x96, [0, 0, 0]), NotRun);
        // With limits, 0 can be a real value: no misfire.
        assert_eq!(status(0x24, [0, 0, 50]), Passed);
    }

    #[test]
    fn a_limit_that_nothing_can_cross_is_none() {
        let no_min = test(0x24, [51, 0, 50]);
        assert_eq!((no_min.min(), no_min.min_text()), (None, None));
        assert_eq!(no_min.max(), Some(50.0));
        assert_eq!(no_min.status(), Failed);
        let no_max = test(0x24, [60_000, 50, 0xFFFF]);
        assert_eq!((no_max.max(), no_max.max_text()), (None, None));
        assert_eq!(no_max.status(), Passed);

        // With a sign, 0 and FFFF (-1) are limits like any other.
        let signed = test(0x81, [0xFFFE, 0xFFFF, 0]);
        assert_eq!((signed.min(), signed.max()), (Some(-1.0), Some(0.0)));
        assert_eq!(signed.status(), Failed);
        let no_min = test(0x81, [0x8001, 0x8000, 0]);
        assert_eq!((no_min.min(), no_min.status()), (None, Passed));
        assert_eq!(test(0x81, [0, 0, 0x7FFF]).max(), None);
    }

    #[test]
    fn without_usable_limits_nothing_passes_or_fails() {
        for numbers in [
            [7, 0, 0xFFFF],
            [7, 0, 0],
            [7, 200, 100],
            [0xFFFF, 0xFFFF, 0xFFFF],
            [7, 0xFFFF, 0xFFFF],
        ] {
            assert_eq!(status(0x24, numbers), NoLimits, "{numbers:?}");
        }
        assert_eq!(status(0x81, [0, 0x8000, 0x7FFF]), NoLimits);
        assert_eq!(status(0x81, [0x8000, 0x8000, 0x8000]), NoLimits);
    }

    #[test]
    fn one_step_is_never_rounded_away() {
        assert_eq!(status(0x18, [1000, 1001, 0xFFFF]), Failed); // 0.0117 kPa a step
        for id in 0..=0xFF {
            let step = test(id, [1000, 1001, 1002]);
            assert_ne!(Some(step.value_text()), step.min_text(), "{id:02X}");
        }
    }

    // ---- Scaling ----

    #[test]
    fn values_are_scaled() {
        for (id, raw, value, text, unit) in [
            (0x05, 0x8000, 1.0, "1.00000", ""),
            (0x07, 3248, 812.0, "812.00", "rpm"),
            (0x0A, 3687, 450.073, "450.1", "mV"),
            (0x0B, 745, 0.745, "0.745", "V"),
            (0x11, 12, 1.2, "1.2", "s"),
            (0x16, 0, -40.0, "-40.0", "°C"),
            (0x39, 0x8000, 0.0, "0.00", "%"),
            (0x30, 0xFFFF, 100.0, "100.000", "%"),
            // With a sign.
            (0x81, 0xFFFF, -1.0, "-1", ""),
            (0x96, 0xFF83, -12.5, "-12.5", "°C"),
            (0xFE, 0x8000, -8192.0, "-8192.00", "Pa"),
            (0xAF, 0x7FFF, 327.67, "327.67", "%"),
        ] {
            let test = test(id, [raw, 0, 0]);
            assert!(test.is_scaling_known());
            assert!((test.value() - value).abs() < 0.0005, "{}", test.value());
            assert_eq!((test.value_text().as_str(), test.unit()), (text, unit));
        }
    }

    #[test]
    fn an_unknown_scaling_gives_raw_numbers_and_the_same_verdict() {
        let unsigned = test(0x7E, [0xFFF0, 0, 0xFFEF]);
        assert!(!unsigned.is_scaling_known());
        assert_eq!(unsigned.to_string(), "65520, at most 65519");
        assert_eq!(unsigned.status(), Failed);
        let signed = test(0xC0, [0xFFF0, 0xFFE0, 100]);
        assert!(!signed.is_scaling_known());
        assert_eq!(signed.to_string(), "-16, from -32 to 100");
        assert_eq!(signed.status(), Passed);
    }

    #[test]
    fn a_result_is_shown_with_its_limits() {
        let shown = |numbers| test(0x0B, numbers).to_string();
        assert_eq!(shown([742, 600, 0xFFFF]), "0.742 V, at least 0.600");
        assert_eq!(shown([95, 0, 250]), "0.095 V, at most 0.250");
        assert_eq!(shown([95, 90, 250]), "0.095 V, from 0.090 to 0.250");
        assert_eq!(shown([0, 0, 0]), "0.000 V, not run");
        assert_eq!(shown([95, 250, 90]), "0.095 V, no limits");
    }

    // ---- Names ----

    #[test]
    fn monitors_and_tests_have_names() {
        for (id, name) in [
            (0x01, "Oxygen sensor, bank 1, sensor 1"),
            (0x05, "Oxygen sensor, bank 2, sensor 1"),
            (0x10, "Oxygen sensor, bank 4, sensor 4"),
            (0x42, "Oxygen sensor heater, bank 1, sensor 2"),
            (0x21, "Catalyst, bank 1"),
            (0xA2, "Misfires, cylinder 1"),
            (0xAD, "Misfires, cylinder 12"),
        ] {
            assert_eq!(MonitorTests::monitor_name(id).unwrap(), name);
        }
        for unknown in [0x00, 0x11, 0x20, 0x40, 0xAE, 0xE1, 0xFF] {
            assert_eq!(MonitorTests::monitor_name(unknown), None, "{unknown:02X}");
        }

        let name = |test_id| {
            let numbers = [0, 0, 0];
            let test = MonitorTest {
                test_id,
                ..test(0x24, numbers)
            };
            assert_eq!(test.monitor_name().unwrap(), "Catalyst, bank 1");
            test.test_name()
        };
        assert_eq!(name(0x05), Some("Switching time, rich to lean"));
        assert_eq!(name(0x0C), Some("This trip or the last one"));
        for unknown in [0x00, 0x0D, 0x80, 0xFF] {
            assert_eq!(name(unknown), None, "{unknown:02X}");
        }
    }

    // ---- Records ----

    fn parsed(data: &[u8]) -> (Vec<u8>, bool) {
        let (ecu, data) = ("7E8".to_owned(), data.to_vec());
        let (tests, is_complete) = parse(&EcuResponse { ecu, data });
        let ids = tests.iter().map(|test| test.test_id);
        (ids.collect(), is_complete)
    }

    #[test]
    fn what_is_not_a_record_of_the_monitor_is_left_out() {
        let first = [0x21, 0x80, 5, 0, 1, 0, 0, 0, 2];
        let second = [0x21, 0x81, 5, 0, 1, 0, 0, 0, 2];
        let other = [0x22, 0x82, 5, 0, 1, 0, 0, 0, 2];
        let reply = |records: &[&[u8]]| [&[0x46], &records.concat()[..]].concat();
        assert_eq!(parsed(&reply(&[&first, &second])), (vec![0x80, 0x81], true));
        assert_eq!(parsed(&reply(&[&first, &other])), (vec![0x80], false));
        assert_eq!(parsed(&reply(&[&first, &second[..8]])), (vec![0x80], false));
        assert_eq!(parsed(&[0x46, 0x21]), (vec![], false));
        assert_eq!(parsed(&[0x46]), (vec![], false));
        assert_eq!(parsed(&[]), (vec![], false));
    }
}
