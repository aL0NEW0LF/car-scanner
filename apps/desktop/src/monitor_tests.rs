//! The results of the car's self-tests in detail (mode 06), put in order and into words: a port of the
//! Android app's `MonitorTestList.kt` and `MonitorTestsReader.kt`, with its texts.

use obdii::{MonitorTest, MonitorTestStatus, MonitorTests};

use crate::t;
use crate::units::Units;
use crate::words::Text;

/// How near to a limit counts as close: this part of the room between the limits, or of the only
/// limit.
const CLOSE: f64 = 0.10;

/// The first tests are voltages that the car only uses to tell rich from lean: settings, not
/// measurements.
const LAST_SETTING: u8 = 0x04;

/// Monitor IDs in a list: `20` stands for the list of 21 to 40.
const RANGE: u8 = 0x20;

/// What the page with the fault codes shows of them.
#[derive(Default)]
pub struct DetailedTests {
    /// Those of the last read, unless the codes were cleared since.
    pub results: Option<MonitorTests>,
    /// While they are read.
    pub progress: Option<Progress>,
    /// Why there are none.
    pub message: Option<Text>,
}

/// How many of the car's systems are read. The total is 0 until the car has listed them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Progress {
    pub done: usize,
    pub total: usize,
}

impl Progress {
    pub fn text(self) -> Text {
        match self {
            Self { total: 0, .. } => t!("Asking the car which tests it has…"),
            Self { done, total } => t!("Reading the results: {done} of {total}…", done, total),
        }
    }
}

impl DetailedTests {
    pub fn start(&mut self) {
        *self = Self {
            progress: Some(Progress::default()),
            ..Self::default()
        };
    }

    /// `None`: the car doesn't report them.
    pub fn read(&mut self, tests: Option<MonitorTests>) {
        let tests = tests.filter(|tests| !tests.results.is_empty() || !tests.unread.is_empty());
        if tests.is_none() {
            self.ended(t!(
                "The car doesn't report detailed test results in the standard way. That is normal for cars that don't \
                 use CAN (many until about 2008)."
            ));
        }
        self.progress = None;
        self.results = tests;
    }

    /// Nothing comes of the read that is under way, if there is one.
    pub fn ended(&mut self, why: Text) {
        if self.progress.take().is_some() {
            self.message = Some(why);
        }
    }

    /// The codes were cleared, or may have been: that resets these results in the car too.
    pub fn forget(&mut self, confirmed: bool) {
        if self.results.is_none() && self.progress.is_none() {
            return;
        }
        let message = if confirmed {
            t!(
                "Fault codes were cleared, which resets these results too, so those from before are no longer shown."
            )
        } else {
            t!(
                "Fault codes may have been cleared, which resets these results too, so those from before are no longer \
                 shown."
            )
        };
        *self = Self {
            message: Some(message),
            ..Self::default()
        };
    }
}

/// Whether a result within its limits is close to one. There is no standard for this, so it leaves
/// out whatever it can't judge:
///
/// - A limit of 0 is usually where a scale starts or a deviation is ideal: being near it says
///   nothing.
/// - With a single limit, "10% of it" needs a scale that starts at 0, which °C doesn't.
fn is_close_to_limit(test: &MonitorTest) -> bool {
    if test.status() != MonitorTestStatus::Passed || (1..=LAST_SETTING).contains(&test.test_id) {
        return false;
    }
    // Some scales reach 0 through an offset, so rounding can leave a trace.
    let is_not_zero = |limit: &f64| limit.abs() > 1e-9;
    let (min, max) = (
        test.min().filter(is_not_zero),
        test.max().filter(is_not_zero),
    );
    let room = match (min, max) {
        (Some(min), Some(max)) => max - min,
        (Some(limit), None) | (None, Some(limit)) if test.unit() != "°C" => limit.abs(),
        _ => return false,
    };
    // No room at all: both limits are the value itself.
    room > 0.0
        && (min.is_some_and(|min| test.value() - min <= room * CLOSE)
            || max.is_some_and(|max| max - test.value() <= room * CLOSE))
}

/// The results in the order that matters, each group in the car's own order.
pub struct Groups<'a> {
    pub failed: Vec<&'a MonitorTest>,
    pub close: Vec<&'a MonitorTest>,
    /// With a result first, then those that haven't run.
    pub others: Vec<&'a MonitorTest>,
    pub within_limits: usize,
    /// More than one computer answered, so the names need to say which.
    several_ecus: bool,
}

impl<'a> Groups<'a> {
    pub fn of(results: &'a [MonitorTest]) -> Self {
        let has = |test: &MonitorTest, status| test.status() == status;
        let (failed, rest): (Vec<_>, Vec<_>) = results
            .iter()
            .partition(|test| has(test, MonitorTestStatus::Failed));
        let (close, mut others): (Vec<_>, Vec<_>) =
            rest.into_iter().partition(|test| is_close_to_limit(test));
        others.sort_by_key(|test| has(test, MonitorTestStatus::NotRun));
        Self {
            failed,
            close,
            others,
            within_limits: results
                .iter()
                .filter(|test| has(test, MonitorTestStatus::Passed))
                .count(),
            several_ecus: results.windows(2).any(|pair| pair[0].ecu != pair[1].ecu),
        }
    }

    /// The system tested, with its computer's address if several answered.
    pub fn system(&self, test: &MonitorTest) -> Text {
        let name = system(test.monitor_id);
        if self.several_ecus && !test.ecu.is_empty() {
            t!("{name} ({ecu})", name, ecu = &test.ecu)
        } else {
            name
        }
    }
}

fn system(id: u8) -> Text {
    MonitorTests::monitor_name(id).map_or_else(
        || {
            t!(
                "System {id} (defined by the car maker)",
                id = format!("{id:02X}")
            )
        },
        Text::known,
    )
}

/// What a test measures; its number if the car maker defined it.
pub fn measured(test: &MonitorTest) -> Text {
    test.test_name().map_or_else(
        || t!("Test {id}", id = format!("{:02X}", test.test_id)),
        Text::known,
    )
}

/// "0.745 V", or that it hasn't run.
pub fn value(test: &MonitorTest, units: Units) -> Text {
    if test.status() == MonitorTestStatus::NotRun {
        return t!("Not run yet");
    }
    Text::raw(with_unit(&test.value_text(), test, units))
}

/// What the car allows: "At least 0.600 V", "At most 50", "Allowed: 2 – 30 Ω". `None` if the test
/// hasn't run.
pub fn limits(test: &MonitorTest, units: Units) -> Option<Text> {
    match test.status() {
        MonitorTestStatus::NotRun => return None,
        MonitorTestStatus::NoLimits => return Some(t!("No usable limits")),
        _ => {}
    }
    Some(match (test.min_text(), test.max_text()) {
        (Some(min), Some(max)) => {
            let (min, _) = units.show(&min, test.unit());
            t!(
                "Allowed: {min} – {max}",
                min,
                max = with_unit(&max, test, units)
            )
        }
        (Some(min), None) => t!("At least {limit}", limit = with_unit(&min, test, units)),
        (None, Some(max)) => t!("At most {limit}", limit = with_unit(&max, test, units)),
        (None, None) => return None,
    })
}

fn with_unit(text: &str, test: &MonitorTest, units: Units) -> String {
    let (text, unit) = units.show(text, test.unit());
    format!("{text} {unit}").trim_end().to_owned()
}

/// The systems that couldn't be read.
pub fn unread(ids: &[u8]) -> Text {
    let names = ids.iter().map(|id| {
        if id % RANGE == 0 {
            let last = id.saturating_add(RANGE);
            t!(
                "systems {first} to {last}",
                first = format!("{:02X}", id + 1),
                last = format!("{last:02X}")
            )
        } else {
            system(*id)
        }
    });
    Text::joined(names, "; ")
}

#[cfg(test)]
mod tests {
    use obdii::simulator::{DemoScenario, SimulatedElm327, SimulatedTime};
    use obdii::{MonitorTest, blocking};

    use crate::units::{TemperatureUnit, Units};

    use super::{Groups, is_close_to_limit, limits, measured, unread, value};

    const VOLTS: u8 = 0x0B;
    const CELSIUS: u8 = 0x16;
    const COUNT: u8 = 0x24;
    const OFFSET_PERCENT: u8 = 0x39;
    const SIGNED_COUNT: u8 = 0x81;
    const NO_MAX: u16 = 0xFFFF;

    /// Makes results, as the library doesn't let others do it from nothing.
    struct Maker(MonitorTest);

    impl Maker {
        fn new() -> Self {
            let car = SimulatedElm327::new(DemoScenario::IbizaRunning);
            let client = blocking::ObdClient::new(car.with_time(SimulatedTime::new()));
            client.connect().unwrap();
            let tests = client.read_monitor_tests().unwrap().unwrap();
            let mut test = tests.results[0].clone();
            (test.monitor_id, test.test_id, test.ecu) = (0x21, 0x81, "7E8".into());
            Self(test)
        }

        fn test(&self, value: u16, min: u16, max: u16, scaling: u8) -> MonitorTest {
            let mut test = self.0.clone();
            (test.raw_value, test.raw_min, test.raw_max) = (value, min, max);
            test.scaling_id = scaling;
            test
        }

        fn is_close(&self, value: u16, min: u16, max: u16, scaling: u8) -> bool {
            is_close_to_limit(&self.test(value, min, max, scaling))
        }
    }

    fn signed(number: i16) -> u16 {
        number.cast_unsigned()
    }

    #[test]
    fn a_tenth_of_the_room_between_the_limits_is_close() {
        let maker = Maker::new();
        for (value, is_close) in [
            (110, true),
            (111, false),
            (189, false),
            (190, true),
            (200, true),
        ] {
            assert_eq!(maker.is_close(value, 100, 200, COUNT), is_close, "{value}");
        }
    }

    #[test]
    fn a_single_limit_is_measured_by_its_size() {
        let maker = Maker::new();
        assert!(maker.is_close(45, 0, 50, COUNT));
        assert!(!maker.is_close(44, 0, 50, COUNT));
        // No misfire at all: 0 is the best there is, not a limit.
        assert!(!maker.is_close(0, 0, 50, COUNT));
        assert!(maker.is_close(660, 600, NO_MAX, COUNT));
        assert!(!maker.is_close(661, 600, NO_MAX, COUNT));
        // Near the end of the scale without a limit there.
        assert!(!maker.is_close(0xFFFE, 600, NO_MAX, COUNT));
    }

    #[test]
    fn negative_limits_work_the_same_way() {
        let maker = Maker::new();
        let at_most_minus_200 =
            |value| maker.is_close(signed(value), signed(i16::MIN), signed(-200), SIGNED_COUNT);
        assert!(at_most_minus_200(-219));
        assert!(!at_most_minus_200(-300));
        // A deviation of 0 in the middle of its limits, and at a limit of 0.
        assert!(!maker.is_close(0, signed(-100), 100, SIGNED_COUNT));
        assert!(!maker.is_close(0, 0, 100, SIGNED_COUNT));
        assert!(!maker.is_close(32768, 32768, 33268, OFFSET_PERCENT));
    }

    #[test]
    fn what_cannot_be_judged_is_not_close() {
        let maker = Maker::new();
        assert!(!maker.is_close(51, 0, 50, COUNT), "failed");
        assert!(!maker.is_close(0, 0, 0, COUNT), "not run");
        assert!(!maker.is_close(0xFFF0, 0, NO_MAX, COUNT), "no limits");
        assert!(!maker.is_close(450, 450, 450, COUNT), "no room");
        let mut setting = maker.test(450, 450, 900, COUNT);
        assert!(is_close_to_limit(&setting));
        setting.test_id = 0x01;
        assert!(!is_close_to_limit(&setting));
        // 10% of a temperature means nothing, 10% of a range does.
        assert!(!maker.is_close(1590, 0, 1600, CELSIUS));
        assert!(maker.is_close(1590, 600, 1600, CELSIUS));
        // The numbers compare whatever their unit.
        assert!(maker.is_close(45, 0, 50, 0x7E));
    }

    #[test]
    fn failed_comes_first_then_close_then_the_rest() {
        let maker = Maker::new();
        let count = |value, max| maker.test(value, 0, max, COUNT);
        let (not_run, fine, failed) = (count(0, 0), count(1, 50), count(51, 50));
        let (close, no_limits) = (count(49, 50), count(9, NO_MAX));
        let all = [&not_run, &fine, &failed, &close, &no_limits].map(Clone::clone);
        let groups = Groups::of(&all);
        assert_eq!(groups.failed, [&failed]);
        assert_eq!(groups.close, [&close]);
        assert_eq!(groups.others, [&fine, &no_limits, &not_run]);
        assert_eq!(groups.within_limits, 2);
        assert_eq!(groups.system(&fine), "Catalyst, bank 1");

        let (mut gearbox, mut unknown) = (fine.clone(), fine.clone());
        gearbox.ecu = "7E9".into();
        unknown.ecu = String::new();
        let all = [fine.clone(), gearbox.clone(), unknown.clone()];
        let groups = Groups::of(&all);
        assert_eq!(groups.system(&fine), "Catalyst, bank 1 (7E8)");
        assert_eq!(groups.system(&gearbox), "Catalyst, bank 1 (7E9)");
        assert_eq!(groups.system(&unknown), "Catalyst, bank 1");
    }

    #[test]
    fn what_has_no_name_has_its_number() {
        let mut test = Maker::new().test(1, 0, 2, COUNT);
        assert_eq!(measured(&test), "Test 81");
        (test.monitor_id, test.test_id) = (0xE1, 0x05);
        assert_eq!(measured(&test), "Switching time, rich to lean");
        let expected = "System E1 (defined by the car maker)";
        assert_eq!(Groups::of(&[]).system(&test), expected);
        assert_eq!(unread(&[0x21, 0x40]), "Catalyst, bank 1; systems 41 to 60");
        // The last range has no 0x100.
        assert_eq!(unread(&[0xE0]), "systems E1 to FF");
    }

    #[test]
    fn values_and_limits_have_their_unit() {
        let maker = Maker::new();
        let text = |value_, min, max, scaling| {
            let test = maker.test(value_, min, max, scaling);
            let units = Units::DEFAULT;
            (
                value(&test, units).to_string(),
                limits(&test, units).unwrap_or_default().to_string(),
            )
        };
        let texts = |value: &str, limits: &str| (value.to_owned(), limits.to_owned());
        assert_eq!(
            text(742, 600, NO_MAX, VOLTS),
            texts("0.742 V", "At least 0.600 V")
        );
        assert_eq!(text(1, 0, 50, COUNT), texts("1", "At most 50"));
        assert_eq!(text(9, 2, 30, COUNT), texts("9", "Allowed: 2 – 30"));
        assert_eq!(text(9, 0, NO_MAX, COUNT), texts("9", "No usable limits"));
        assert_eq!(text(0, 0, 0, COUNT), texts("Not run yet", ""));
        assert_eq!(
            text(1300, 600, 1600, CELSIUS),
            texts("90.0 °C", "Allowed: 20.0 – 120.0 °C")
        );

        let units = Units {
            temperature: TemperatureUnit::Fahrenheit,
            ..Units::DEFAULT
        };
        let hot = maker.test(1300, 600, 1600, CELSIUS);
        assert_eq!(value(&hot, units), "194.0 °F");
        assert_eq!(limits(&hot, units).unwrap(), "Allowed: 68.0 – 248.0 °F");
    }
}
