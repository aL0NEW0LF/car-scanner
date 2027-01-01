use std::collections::BTreeSet;

/// A decoded live value.
#[derive(Debug, Clone, PartialEq)]
pub struct PidValue {
    /// Its mode 01 PID.
    pub pid: u8,
    /// Short English name, e.g. "Coolant temp".
    pub name: &'static str,
    /// The number, in [`unit`](Self::unit). `None` for values that are a state, such as the
    /// fuel system status.
    pub value: Option<f64>,
    /// Ready to display, with a `.` as the decimal separator: "68.6", "2140".
    pub text: String,
    /// "°C", "km/h", "%"… Empty for values without a unit.
    pub unit: &'static str,
}

/// A standard live value (mode 01 PID) and how to decode it, by the formulas of SAE J1979 / ISO
/// 15031-5.
#[derive(Debug)]
pub struct PidSpec {
    /// Its number, e.g. 0x0C.
    pub pid: u8,
    /// Short English name, e.g. "Engine speed".
    pub name: &'static str,
    /// "°C", "km/h", "%"… Empty for values without a unit.
    pub unit: &'static str,
    /// Number of data bytes in the reply.
    pub byte_count: usize,
    formula: Formula,
}

#[derive(Debug)]
enum Formula {
    /// The number, shown with this many decimals.
    Number(usize, fn(&[u8]) -> f64),
    State(fn(u8) -> String),
}

impl PidSpec {
    /// Every value that this library can decode, by PID.
    pub fn all() -> &'static [Self] {
        &ALL
    }

    /// How to decode `pid`, if this library knows it.
    pub fn find(pid: u8) -> Option<&'static Self> {
        ALL.iter().find(|spec| spec.pid == pid)
    }

    /// Decodes the data bytes, those after the service and the PID; `None` if there are too
    /// few.
    pub fn decode(&self, data: &[u8]) -> Option<PidValue> {
        let bytes = data.get(..self.byte_count)?;
        let (value, text) = match self.formula {
            Formula::Number(decimals, formula) => {
                let value = formula(bytes);
                (Some(value), to_fixed(value, decimals))
            }
            Formula::State(describe) => (None, describe(bytes[0])),
        };
        Some(PidValue {
            pid: self.pid,
            name: self.name,
            value,
            text,
            unit: self.unit,
        })
    }
}

const fn number(
    pid: u8,
    name: &'static str,
    unit: &'static str,
    byte_count: usize,
    decimals: usize,
    formula: fn(&[u8]) -> f64,
) -> PidSpec {
    PidSpec {
        pid,
        name,
        unit,
        byte_count,
        formula: Formula::Number(decimals, formula),
    }
}

fn a(bytes: &[u8]) -> f64 {
    f64::from(bytes[0])
}

fn ab(bytes: &[u8]) -> f64 {
    f64::from(u16::from_be_bytes([bytes[0], bytes[1]]))
}

fn percent(bytes: &[u8]) -> f64 {
    a(bytes) * 100.0 / 255.0
}

fn fuel_trim(bytes: &[u8]) -> f64 {
    (a(bytes) - 128.0) * 100.0 / 128.0
}

fn temperature(bytes: &[u8]) -> f64 {
    a(bytes) - 40.0
}

/// The second byte is the fuel trim of this sensor alone, FF if it isn't used for that: left out.
fn sensor_voltage(bytes: &[u8]) -> f64 {
    a(bytes) / 200.0
}

static ALL: [PidSpec; 42] = [
    PidSpec {
        pid: 0x03,
        name: "Fuel system",
        unit: "",
        byte_count: 2,
        formula: Formula::State(fuel_system_status),
    },
    number(0x04, "Engine load", "%", 1, 1, percent),
    number(0x05, "Coolant temp", "°C", 1, 0, temperature),
    number(0x06, "Short fuel trim B1", "%", 1, 1, fuel_trim),
    number(0x07, "Long fuel trim B1", "%", 1, 1, fuel_trim),
    number(0x08, "Short fuel trim B2", "%", 1, 1, fuel_trim),
    number(0x09, "Long fuel trim B2", "%", 1, 1, fuel_trim),
    number(0x0A, "Fuel pressure", "kPa", 1, 0, |b| a(b) * 3.0),
    number(0x0B, "Intake pressure", "kPa", 1, 0, a),
    number(0x0C, "Engine speed", "rpm", 2, 0, |b| ab(b) / 4.0),
    number(0x0D, "Vehicle speed", "km/h", 1, 0, a),
    number(0x0E, "Timing advance", "°", 1, 1, |b| a(b) / 2.0 - 64.0),
    number(0x0F, "Intake air temp", "°C", 1, 0, temperature),
    number(0x10, "Air flow (MAF)", "g/s", 2, 2, |b| ab(b) / 100.0),
    number(0x11, "Throttle", "%", 1, 1, percent),
    // Which sensors 16 to 1B are depends on the car (PID 13 or 1D says); these two are the same in
    // both layouts.
    number(0x14, "O2 sensor B1S1", "V", 2, 3, sensor_voltage),
    number(0x15, "O2 sensor B1S2", "V", 2, 3, sensor_voltage),
    number(0x1F, "Time since start", "s", 2, 0, ab),
    number(0x21, "Distance with MIL on", "km", 2, 0, ab),
    number(0x22, "Fuel rail pressure (relative)", "kPa", 2, 0, |b| {
        ab(b) * 0.079
    }),
    number(0x23, "Fuel rail pressure", "kPa", 2, 0, |b| ab(b) * 10.0),
    number(0x2C, "Commanded EGR", "%", 1, 1, percent),
    number(0x2F, "Fuel level", "%", 1, 1, percent),
    number(0x30, "Warm-ups since codes cleared", "", 1, 0, a),
    number(0x31, "Distance since codes cleared", "km", 2, 0, ab),
    number(0x33, "Barometric pressure", "kPa", 1, 0, a),
    number(0x3C, "Catalyst temp B1S1", "°C", 2, 1, |b| {
        ab(b) / 10.0 - 40.0
    }),
    number(0x42, "ECU voltage", "V", 2, 2, |b| ab(b) / 1000.0),
    number(0x43, "Absolute load", "%", 2, 1, |b| ab(b) * 100.0 / 255.0),
    number(0x44, "Commanded lambda", "", 2, 3, |b| {
        ab(b) * 2.0 / 65536.0
    }),
    number(0x45, "Relative throttle", "%", 1, 1, percent),
    number(0x46, "Ambient temp", "°C", 1, 0, temperature),
    number(0x47, "Throttle position B", "%", 1, 1, percent),
    number(0x49, "Accelerator pedal D", "%", 1, 1, percent),
    number(0x4A, "Accelerator pedal E", "%", 1, 1, percent),
    number(0x4C, "Commanded throttle", "%", 1, 1, percent),
    number(0x4D, "Time with MIL on", "min", 2, 0, ab),
    number(0x4E, "Time since codes cleared", "min", 2, 0, ab),
    number(0x52, "Ethanol", "%", 1, 1, percent),
    number(0x5A, "Relative accelerator pedal", "%", 1, 1, percent),
    number(0x5C, "Oil temp", "°C", 1, 0, temperature),
    number(0x5E, "Fuel rate", "L/h", 2, 2, |b| ab(b) / 20.0),
];

fn fuel_system_status(status: u8) -> String {
    match status {
        0x00 => "Not reported",
        0x01 => "Open loop: engine still cold",
        0x02 => "Closed loop (normal, using O2 sensor)",
        0x04 => "Open loop: load or deceleration",
        0x08 => "Open loop: system fault",
        0x10 => "Closed loop with a fault in the feedback (O2 sensor)",
        _ => return format!("Unknown (0x{status:02X})"),
    }
    .to_owned()
}

/// Rounded half away from zero, unlike `{:.1}`, and without a minus in front of a zero: -0.04
/// is "0.0".
pub(crate) fn to_fixed(value: f64, decimals: usize) -> String {
    let factor = 10f64.powi(i32::try_from(decimals).expect("a few decimals"));
    let rounded = (value.abs() * factor + 0.5).floor() / factor;
    let sign = if value < 0.0 && rounded != 0.0 {
        "-"
    } else {
        ""
    };
    format!("{sign}{rounded:.decimals$}")
}

/// The PIDs in the answer to PID 00, 20, 40…: the first bit of the 4 bytes in `mask` stands for
/// `base` + 1, the last one for `base` + 32, which says whether there is a next range.
pub(crate) fn supported_pids(mask: &[u8], base: u8) -> BTreeSet<u8> {
    let Some(&[a, b, c, d]) = mask.get(..4) else {
        return BTreeSet::new();
    };
    let bits = u32::from_be_bytes([a, b, c, d]);
    (1..=32)
        .filter(|position| bits >> (32 - position) & 1 == 1)
        .filter_map(|position| base.checked_add(position))
        .collect()
}

/// Splits a reply to a request for several PIDs, `41 0C 1A F8 0D 39 …`, into decoded values, in
/// any order. `None` if its first PID wasn't asked for: a reply to another request. Stops at a
/// byte that isn't a requested PID (padding from some clones) or at a truncated value.
pub(crate) fn split_multi_pid_reply(data: &[u8], requested: &[u8]) -> Option<Vec<PidValue>> {
    if data.get(1).is_some_and(|pid| !requested.contains(pid)) {
        return None;
    }
    let mut values: Vec<PidValue> = Vec::new();
    let mut rest = data.get(1..).unwrap_or_default();
    while let [pid, data @ ..] = rest {
        let spec = PidSpec::find(*pid).filter(|spec| requested.contains(&spec.pid));
        let Some((spec, value)) = spec.and_then(|spec| Some((spec, spec.decode(data)?))) else {
            break;
        };
        rest = &data[spec.byte_count..];
        // Repeated: the last one counts.
        values.retain(|earlier| earlier.pid != value.pid);
        values.push(value);
    }
    Some(values)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode(pid: u8, data: &[u8]) -> Option<PidValue> {
        PidSpec::find(pid)?.decode(data)
    }

    fn text(pid: u8, data: &[u8]) -> String {
        decode(pid, data).unwrap().text
    }

    #[test]
    fn values_are_decoded() {
        let rpm = decode(0x0C, &[0x21, 0x70]).unwrap();
        assert_eq!((rpm.name, rpm.unit), ("Engine speed", "rpm"));
        assert_eq!((rpm.value, rpm.text.as_str()), (Some(2140.0), "2140"));
        assert_eq!(text(0x05, &[128]), "88");
        assert_eq!(text(0x07, &[0x8B]), "8.6");
        assert_eq!(text(0x06, &[0x00]), "-100.0");
        assert_eq!(text(0x06, &[0x80]), "0.0");
        assert_eq!(text(0x1F, &[0x0E, 0x4D]), "3661");
        assert_eq!(text(0x3C, &[0x19, 0x7C]), "612.4");
        assert_eq!(text(0x42, &[0x37, 0x46]), "14.15");
        assert_eq!(
            text(0x03, &[0x02, 0x00]),
            "Closed loop (normal, using O2 sensor)"
        );
        assert_eq!(decode(0x03, &[0x02, 0x00]).unwrap().value, None);
        assert_eq!(decode(0x0C, &[0x21]), None, "too few bytes");
        assert_eq!(decode(0x99, &[1]), None, "unknown");
    }

    /// Two bytes each, though only the first is shown: in a reply with several values, the next
    /// one starts after both.
    #[test]
    fn oxygen_sensor_voltages() {
        let reply = [0x41, 0x14, 0x19, 0x7A, 0x15, 0x8D, 0xFF, 0x05, 0x80];
        let values = split_multi_pid_reply(&reply, &[0x14, 0x15, 0x05]).unwrap();
        let shown: Vec<_> = values.iter().map(|v| (v.text.as_str(), v.unit)).collect();
        assert_eq!(shown, [("0.125", "V"), ("0.705", "V"), ("88", "°C")]);
        assert_eq!(text(0x14, &[0xFF, 0xFF]), "1.275");
        assert_eq!(decode(0x14, &[0x8D]), None, "too few bytes");
    }

    #[test]
    fn any_bytes_can_be_decoded() {
        assert!(
            PidSpec::all().is_sorted_by(|a, b| a.pid < b.pid),
            "each one once"
        );
        for spec in PidSpec::all() {
            for high in 0..=0xFF {
                for low in [0x00, 0x7F, 0x80, 0xFF] {
                    let value = spec.decode(&[high, low]).unwrap();
                    assert!(!value.text.is_empty());
                    assert!(value.value.is_none_or(f64::is_finite));
                }
            }
        }
    }

    #[test]
    fn numbers_as_text() {
        assert_eq!(to_fixed(68.627, 1), "68.6");
        assert_eq!(to_fixed(-0.04, 1), "0.0");
        assert_eq!(to_fixed(-3.906, 1), "-3.9");
        assert_eq!(to_fixed(2140.25, 0), "2140");
        assert_eq!(to_fixed(0.05, 2), "0.05");
        assert_eq!(to_fixed(0.5, 0), "1");
    }

    #[test]
    fn supported_pid_masks() {
        let expected = [
            0x01, 0x03, 0x04, 0x05, 0x06, 0x07, 0x0B, 0x0C, 0x0D, 0x0E, 0x0F, 0x10, 0x11, 0x13,
            0x15, 0x1C, 0x1F, 0x20,
        ];
        assert_eq!(
            supported_pids(&[0xBE, 0x3F, 0xA8, 0x13], 0x00),
            expected.into()
        );
        assert_eq!(
            supported_pids(&[0x80, 0x00, 0x00, 0x01], 0x20),
            [0x21, 0x40].into()
        );
        assert_eq!(supported_pids(&[0xFF; 4], 0xE0).last(), Some(&0xFF));
        assert!(supported_pids(&[0x80], 0x00).is_empty());
    }

    #[test]
    fn replies_with_several_values() {
        let pids = |data: &[u8]| {
            let values = split_multi_pid_reply(data, &[0x0C, 0x0D])?;
            Some(values.iter().map(|value| value.pid).collect::<Vec<_>>())
        };
        assert_eq!(pids(&[0x41, 0x05, 0x7B]), None);
        // Trailing padding from a clone ends the reply.
        let padded = [0x41, 0x0C, 0x0C, 0x80, 0x0D, 0x00, 0x00, 0x00];
        assert_eq!(pids(&padded), Some(vec![0x0C, 0x0D]));
        assert_eq!(
            pids(&[0x41, 0x0D, 0x39, 0x0C, 0x1A]),
            Some(vec![0x0D]),
            "cut short"
        );
        assert_eq!(pids(&[0x41]), Some(vec![]));
    }
}
