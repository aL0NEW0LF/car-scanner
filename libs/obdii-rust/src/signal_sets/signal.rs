use std::collections::BTreeMap;

use super::unit_symbol;
use crate::pid::to_fixed;

/// One value in the reply to a [`SignalCommand`](super::SignalCommand).
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Signal {
    /// Unique in its file, such as "IBIZA_ODO".
    pub id: String,
    /// A short name in English, such as "Odometer".
    pub name: String,
    /// More about it, if there is something to say.
    pub description: Option<String>,
    /// Where it belongs, such as "Engine" or "Trips". The first part is one of a fixed list.
    pub path: Option<String>,
    /// Not meant to be shown on its own: another value is computed from it, for example.
    pub hidden: bool,
    /// What it stands for, if that is something many cars have: "odometer", "engineOilTemperature"…
    pub suggested_metric: Option<String>,
    /// Where it starts in the data: bits are counted from the highest one of the first byte.
    pub bit_offset: u32,
    /// How many bits it has.
    pub bit_length: u32,
    /// What its bits mean.
    pub format: SignalFormat,
}

/// How to read the bits of a [`Signal`].
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum SignalFormat {
    /// A number, or a text if the [unit](Scaling::unit) says so.
    Scaled(Scaling),
    /// A state: the names of the raw values.
    Enumerated(BTreeMap<i64, String>),
}

/// How a number is stored: it is `raw * mul / div + add`, kept between `min` and `max`.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Scaling {
    /// The bytes of a number with more than 8 bits come in reverse, the lowest first.
    pub lsb_first: bool,
    /// Two's complement.
    pub signed: bool,
    /// The lowest value. There is no limit if this isn't below [`max`](Self::max).
    pub min: f64,
    /// The highest value.
    pub max: f64,
    /// Added last.
    pub add: f64,
    /// Multiplied with.
    pub mul: f64,
    /// Divided by.
    pub div: f64,
    /// The OBDb's name of the unit: "celsius", "kilometers", "offon", "ascii"… See
    /// [`unit_symbol`].
    pub unit: String,
    /// A value at or below this means that there is none, as for a sensor that the car doesn't have.
    pub null_min: Option<f64>,
    /// The same for a value at or above this.
    pub null_max: Option<f64>,
}

/// A decoded [`Signal`].
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct SignalValue {
    /// What it is the value of.
    pub signal: Signal,
    /// The number, or that of a state. `None` for a text, and if the car has no value.
    pub value: Option<f64>,
    /// For showing, in front of [`Signal::unit_symbol`]: "15501", "26.5", "on", "PARK". The decimal
    /// separator is always a point.
    ///
    /// `None` if the car has no value: the reply is too short, the value is marked as missing, or the
    /// file has no name for the state.
    pub text: Option<String>,
}

/// As close to a limit as this is on it.
const EPSILON: f64 = f64::EPSILON;

impl Signal {
    /// The unit to show behind [`SignalValue::text`]: "°C", "km"… Empty if the text says it all.
    pub fn unit_symbol(&self) -> &str {
        match &self.format {
            SignalFormat::Scaled(scaling) => unit_symbol(&scaling.unit),
            SignalFormat::Enumerated(_) => "",
        }
    }

    /// Decodes this signal from the data of a reply, which is what follows the service and the
    /// identifier: `00 3C 8D` of `62 22 03 00 3C 8D`.
    pub fn decode(&self, data: &[u8]) -> SignalValue {
        let (value, text) = self.read(data).unwrap_or_default();
        SignalValue {
            signal: self.clone(),
            value,
            text,
        }
    }

    /// The bit after the last one.
    pub(super) fn end_bit(&self) -> u64 {
        u64::from(self.bit_offset) + u64::from(self.bit_length)
    }

    fn read(&self, data: &[u8]) -> Option<(Option<f64>, Option<String>)> {
        if self.bit_length == 0 || self.end_bit() > data.len() as u64 * 8 {
            return None;
        }
        let (offset, length) = (self.bit_offset as usize, self.bit_length as usize);
        let scaling = match &self.format {
            SignalFormat::Scaled(scaling) => scaling,
            SignalFormat::Enumerated(states) => {
                let raw = bits(data, offset, length, false);
                return Some((Some(raw as f64), states.get(&raw).cloned()));
            }
        };
        let bytes = &data[offset / 8..(offset + length).div_ceil(8)];
        match scaling.unit.as_str() {
            "ascii" => {
                let text: String = bytes.iter().copied().map(char::from).collect();
                let text = text.trim_matches(|c| c <= ' ').to_owned();
                Some((None, Some(text)))
            }
            "hex" => {
                let text = bytes.iter().map(|byte| format!("{byte:02X}")).collect();
                Some((None, Some(text)))
            }
            _ => {
                let value = scaling.number(data, offset, length)?;
                Some((Some(value), Some(scaling.text(value))))
            }
        }
    }
}

impl Scaling {
    /// `None` if there is no value.
    fn number(&self, data: &[u8], offset: usize, length: usize) -> Option<f64> {
        if length > 63 {
            return None;
        }
        let mut raw = bits(data, offset, length, self.lsb_first);
        if self.signed {
            let unused = 64 - length;
            raw = raw << unused >> unused; // which repeats the sign
        }
        let mut value = raw as f64 * self.mul / self.div + self.add;
        if !value.is_finite() {
            return None; // for example in a file that divides by 0
        }
        if self.max > self.min {
            value = value.clamp(self.min, self.max);
        }
        let is_missing = (self.null_min).is_some_and(|limit| value <= limit + EPSILON)
            || (self.null_max).is_some_and(|limit| value >= limit - EPSILON);
        (!is_missing).then_some(value)
    }

    fn text(&self, value: f64) -> String {
        // The two words are for 0 and for everything else.
        let [zero, other] = match self.unit.as_str() {
            "offon" => ["off", "on"],
            "onoff" => ["on", "off"],
            "noyes" => ["no", "yes"],
            "yesno" => ["yes", "no"],
            _ => return to_fixed(value, self.decimals()),
        };
        if value == 0.0 { zero } else { other }.to_owned()
    }

    /// Enough to show one step of the value, and no more than 3: 1 for 0.5, 2 for 0.0977.
    fn decimals(&self) -> usize {
        let step = (self.mul / self.div).abs();
        let for_step = (0..3).find(|&decimals| step * 10f64.powi(decimals) >= 1.0 - 1e-9);
        let for_offset = (0..3).find(|&decimals| {
            let shifted = self.add * 10f64.powi(decimals);
            (shifted - shifted.round()).abs() < 1e-6
        });
        let most = for_step.unwrap_or(3).max(for_offset.unwrap_or(3));
        usize::try_from(most).unwrap_or(3)
    }
}

/// `length` bits from `offset`, the highest first. With `lsb_first`, the bytes are put in reverse order
/// before, as many as the value needs. Of more than 64 bits, the last ones count.
pub(super) fn bits(data: &[u8], offset: usize, length: usize, lsb_first: bool) -> i64 {
    let first = offset / 8;
    let count = length.div_ceil(8);
    let byte = |index: usize| {
        if lsb_first && index < first + count {
            data[2 * first + count - 1 - index]
        } else {
            data[index]
        }
    };
    (offset..offset + length).fold(0, |bits, bit| {
        bits << 1 | i64::from(byte(bit / 8) >> (7 - bit % 8) & 1)
    })
}
