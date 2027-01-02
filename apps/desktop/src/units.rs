//! The units that values are shown in (`Units.kt`). The library decodes to metric, and so does all that the
//! app keeps: values are only converted on screen, so the trip files stay the same.

/// One of a few things that the user can choose.
pub trait Choice: Copy + PartialEq + 'static {
    const ALL: &'static [Self];

    /// As it is written in the file with the settings: changing it makes the app forget the choice.
    fn key(self) -> &'static str;

    /// As it is shown.
    fn label(self) -> &'static str;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DistanceUnit {
    #[default]
    Kilometers,
    Miles,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TemperatureUnit {
    #[default]
    Celsius,
    Fahrenheit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PressureUnit {
    #[default]
    Kilopascals,
    Bar,
    Psi,
}

impl DistanceUnit {
    fn distance(self) -> &'static str {
        match self {
            Self::Kilometers => "km",
            Self::Miles => "mi",
        }
    }

    fn speed(self) -> &'static str {
        match self {
            Self::Kilometers => "km/h",
            Self::Miles => "mph",
        }
    }

    /// A distance in a sentence, in whole units: "1873 km", "1164 mi".
    pub fn text(self, km: u16) -> String {
        let units = Units {
            distance: self,
            ..Units::DEFAULT
        };
        let (number, unit) = units.show(&km.to_string(), "km");
        format!("{number} {unit}")
    }

    /// A speed that the car's self-tests need for a while, in round numbers.
    pub fn steady_speed(self) -> &'static str {
        match self {
            Self::Kilometers => "80–100 km/h",
            Self::Miles => "50–60 mph",
        }
    }
}

impl Choice for DistanceUnit {
    const ALL: &'static [Self] = &[Self::Kilometers, Self::Miles];

    fn key(self) -> &'static str {
        self.distance()
    }

    fn label(self) -> &'static str {
        match self {
            Self::Kilometers => "km, km/h",
            Self::Miles => "mi, mph",
        }
    }
}

impl Choice for TemperatureUnit {
    const ALL: &'static [Self] = &[Self::Celsius, Self::Fahrenheit];

    fn key(self) -> &'static str {
        self.label()
    }

    fn label(self) -> &'static str {
        match self {
            Self::Celsius => "°C",
            Self::Fahrenheit => "°F",
        }
    }
}

impl Choice for PressureUnit {
    const ALL: &'static [Self] = &[Self::Kilopascals, Self::Bar, Self::Psi];

    fn key(self) -> &'static str {
        self.label()
    }

    fn label(self) -> &'static str {
        match self {
            Self::Kilopascals => "kPa",
            Self::Bar => "bar",
            Self::Psi => "psi",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Units {
    pub distance: DistanceUnit,
    pub temperature: TemperatureUnit,
    pub pressure: PressureUnit,
}

impl Units {
    pub const DEFAULT: Self = Self {
        distance: DistanceUnit::Kilometers,
        temperature: TemperatureUnit::Celsius,
        pressure: PressureUnit::Kilopascals,
    };

    /// `text`, a number in `unit`, in these units: 90 °C becomes 194 °F. Anything else, such as a state
    /// or a unit that isn't converted, stays as it is. It is as precise as before: 101 kPa is 14.6 psi
    /// and 1.01 bar.
    pub fn show<'a>(self, text: &str, unit: &'a str) -> (String, &'a str) {
        let conversion = self.conversion(unit);
        let number = text.parse::<f64>().ok().filter(|value| value.is_finite());
        match number {
            Some(value) if conversion != Conversion::NONE => {
                let decimals = text.split_once('.').map_or(0, |(_, after)| after.len());
                let number = number_text(conversion.value(value), conversion.decimals(decimals));
                (number, self.symbol(unit))
            }
            _ => (text.to_owned(), unit),
        }
    }

    /// What `unit` is shown as in these units: "mph" for "km/h".
    pub fn symbol(self, unit: &str) -> &str {
        LinearUnit::find(unit).map_or(unit, |unit| self.target(unit.quantity).symbol)
    }

    /// From `unit` to these units.
    pub fn conversion(self, unit: &str) -> Conversion {
        let Some(from) = LinearUnit::find(unit) else {
            return Conversion::NONE;
        };
        let to = self.target(from.quantity);
        if to.symbol == from.symbol {
            return Conversion::NONE;
        }
        Conversion {
            factor: from.factor / to.factor,
            offset: (from.offset - to.offset) / to.factor,
            more_decimals: (to.factor / from.factor).log10().round() as isize,
        }
    }

    fn target(self, quantity: Quantity) -> &'static LinearUnit {
        let symbol = match quantity {
            Quantity::Distance => self.distance.distance(),
            Quantity::Speed => self.distance.speed(),
            Quantity::Temperature => self.temperature.label(),
            Quantity::Pressure => self.pressure.label(),
        };
        LinearUnit::find(symbol).expect("a unit of the table")
    }
}

/// How to get from one unit to another.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Conversion {
    factor: f64,
    offset: f64,
    /// A larger unit needs more decimals to say as much.
    more_decimals: isize,
}

impl Conversion {
    pub const NONE: Self = Self {
        factor: 1.0,
        offset: 0.0,
        more_decimals: 0,
    };

    pub fn value(self, value: f64) -> f64 {
        value * self.factor + self.offset
    }

    /// How many to write a number with that had `decimals` before.
    pub fn decimals(self, decimals: usize) -> usize {
        decimals.saturating_add_signed(self.more_decimals)
    }
}

/// Never "-0.0".
fn number_text(value: f64, decimals: usize) -> String {
    let text = format!("{value:.decimals$}");
    match text.strip_prefix('-') {
        Some(zero) if zero.chars().all(|digit| matches!(digit, '0' | '.')) => zero.to_owned(),
        _ => text,
    }
}

#[derive(Clone, Copy)]
enum Quantity {
    Distance,
    Speed,
    Temperature,
    Pressure,
}

/// A value in this unit is `value * factor + offset` in the metric unit of its quantity.
struct LinearUnit {
    symbol: &'static str,
    quantity: Quantity,
    factor: f64,
    offset: f64,
}

impl LinearUnit {
    const fn new(symbol: &'static str, quantity: Quantity, factor: f64, offset: f64) -> Self {
        Self {
            symbol,
            quantity,
            factor,
            offset,
        }
    }

    fn find(symbol: &str) -> Option<&'static Self> {
        LINEAR_UNITS.iter().find(|unit| unit.symbol == symbol)
    }
}

const KM_PER_MILE: f64 = 1.609344;

static LINEAR_UNITS: [LinearUnit; 9] = [
    LinearUnit::new("km", Quantity::Distance, 1.0, 0.0),
    LinearUnit::new("mi", Quantity::Distance, KM_PER_MILE, 0.0),
    LinearUnit::new("km/h", Quantity::Speed, 1.0, 0.0),
    LinearUnit::new("mph", Quantity::Speed, KM_PER_MILE, 0.0),
    LinearUnit::new("°C", Quantity::Temperature, 1.0, 0.0),
    LinearUnit::new("°F", Quantity::Temperature, 5.0 / 9.0, -32.0 * 5.0 / 9.0),
    LinearUnit::new("kPa", Quantity::Pressure, 1.0, 0.0),
    LinearUnit::new("bar", Quantity::Pressure, 100.0, 0.0),
    LinearUnit::new("psi", Quantity::Pressure, 6.894757, 0.0),
];

/// Android's `UnitsTest`.
#[cfg(test)]
mod tests {
    use super::{Choice as _, DistanceUnit, PressureUnit, TemperatureUnit, Units};

    const METRIC: Units = Units::DEFAULT;
    const US: Units = Units {
        distance: DistanceUnit::Miles,
        temperature: TemperatureUnit::Fahrenheit,
        pressure: PressureUnit::Psi,
    };

    /// `value` and the result are like "90 °C".
    fn check(units: Units, value: &str, expected: &str) {
        let (text, unit) = value.split_once(' ').unwrap();
        let (shown, symbol) = units.show(text, unit);
        assert_eq!(format!("{shown} {symbol}"), expected, "{value}");
    }

    #[test]
    fn metric_shows_the_values_of_the_car_as_they_are() {
        assert_eq!(Units::default(), METRIC);
        for value in ["90 °C", "101 kPa", "50 km/h", "007 km"] {
            check(METRIC, value, value);
        }
    }

    #[test]
    fn converts_each_quantity_to_the_chosen_unit() {
        check(US, "90 °C", "194 °F");
        check(US, "-40 °C", "-40 °F");
        check(US, "50 km/h", "31 mph");
        check(US, "2000 km", "1243 mi");
        check(US, "101 kPa", "14.6 psi");
    }

    #[test]
    fn keeps_the_precision_for_the_size_of_the_new_unit() {
        let bar = Units {
            pressure: PressureUnit::Bar,
            ..METRIC
        };
        check(US, "37.0 °C", "98.6 °F");
        check(bar, "101 kPa", "1.01 bar");
        check(METRIC, "2.50 bar", "250 kPa");
        check(US, "2.1 bar", "30 psi");
    }

    #[test]
    fn converts_from_the_other_system_too() {
        check(METRIC, "212 °F", "100 °C");
        check(METRIC, "60 mph", "97 km/h");
    }

    #[test]
    fn leaves_alone_what_is_no_number_or_has_another_unit() {
        for value in ["PARK ", "on °C", "NaN °C", "812 rpm", "12.6 V", "00:01:15 "] {
            check(US, value, value);
        }
    }

    #[test]
    fn never_shows_minus_zero() {
        check(US, "-18 °C", "0 °F");
        check(US, "-17.8 °C", "0.0 °F");
        check(US, "-17.9 °C", "-0.2 °F");
        check(US, "-0 km/h", "0 mph");
    }

    #[test]
    fn charts_get_the_numbers_and_the_symbol() {
        let speed = US.conversion("km/h");
        assert!((speed.value(160.9344) - 100.0).abs() < 1e-9);
        assert!((US.conversion("°C").value(90.0) - 194.0).abs() < 1e-9);
        assert_eq!(US.conversion("rpm").value(812.0), 812.0);
        assert_eq!((US.symbol("km/h"), US.symbol("rpm")), ("mph", "rpm"));
        assert_eq!(METRIC.symbol("km/h"), "km/h");
    }

    #[test]
    fn distances_in_sentences_are_whole_units() {
        assert_eq!(DistanceUnit::Kilometers.text(1873), "1873 km");
        assert_eq!(DistanceUnit::Miles.text(1873), "1164 mi");
        assert!(DistanceUnit::Miles.steady_speed().ends_with("mph"));
    }

    #[test]
    fn every_choice_is_a_unit_that_can_be_converted_to() {
        for temperature in TemperatureUnit::ALL {
            assert_eq!(US.conversion(temperature.label()).decimals(0), 0);
        }
        for pressure in PressureUnit::ALL {
            let units = Units {
                pressure: *pressure,
                ..METRIC
            };
            assert_eq!(units.symbol("kPa"), pressure.label());
        }
    }
}
