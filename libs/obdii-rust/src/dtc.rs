use std::borrow::Cow;
use std::error::Error;
use std::fmt;
use std::num::NonZeroU16;
use std::str::FromStr;

mod descriptions;

/// A fault code (diagnostic trouble code), such as `P0301`.
///
/// ```
/// use obdii::Dtc;
///
/// let code: Dtc = "P0301".parse()?;
/// assert_eq!(code.to_string(), "P0301");
/// assert_eq!(code.description().unwrap(), "Cylinder 1 misfire detected");
/// assert_eq!(code.system(), "Ignition system or misfire");
/// # Ok::<(), obdii::ParseDtcError>(())
/// ```
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Dtc(NonZeroU16);

impl Dtc {
    /// From the two bytes that an ECU sends: `03 01` is `P0301`. `None` for `00 00`, which fills
    /// up a list without being a code.
    pub fn from_bytes(bytes: [u8; 2]) -> Option<Self> {
        NonZeroU16::new(u16::from_be_bytes(bytes)).map(Self)
    }

    /// The two bytes that stand for it.
    pub fn to_bytes(self) -> [u8; 2] {
        self.0.get().to_be_bytes()
    }

    /// What it means, in English and in this library's own words, if it is one of the common
    /// generic codes. What a [manufacturer's own](Self::is_manufacturer_specific) code means depends
    /// on the car.
    pub fn description(self) -> Option<Cow<'static, str>> {
        if self.is_manufacturer_specific() {
            return None;
        }
        descriptions::description(&self.to_string())
    }

    /// Whether each car maker gives this code a meaning of its own: `P1…`, most of `P3…`, and `1`
    /// or `2` after `B`, `C` or `U`.
    pub fn is_manufacturer_specific(self) -> bool {
        match (self.letter(), self.digit(0), self.digit(1)) {
            ('P', first, second) => first == 1 || (first == 3 && second <= 3),
            (_, first, _) => first == 1 || first == 2,
        }
    }

    /// The part of the car that it is about, in English. This follows from the number, so every
    /// code has one.
    pub fn system(self) -> &'static str {
        match (self.letter(), self.digit(0), self.digit(1)) {
            ('C', ..) => "Chassis (ABS, steering, suspension)",
            ('B', ..) => "Body (airbag, comfort, lighting)",
            ('U', ..) => "Network communication",
            (_, 1, _) | (_, 3, 0..=3) => "Powertrain · manufacturer-specific",
            (_, 3, 4) => "Powertrain · cylinder deactivation",
            (_, 0 | 2, 3) => "Ignition system or misfire",
            (_, 0 | 2, 6) => "Computer and output circuits",
            (_, 0 | 2, 7 | 8) | (_, 0, 9) => "Transmission",
            (_, 0, 0..=2) => "Fuel and air metering",
            (_, 0, 4) => "Auxiliary emission controls",
            (_, 0, 5) => "Vehicle speed, idle control and auxiliary inputs",
            (_, 0, 0xA..=0xE) => "Hybrid propulsion",
            (_, 2, 5) => "Auxiliary inputs",
            (_, 2, 0..=2 | 4 | 0xA | 0xB) => "Powertrain · fuel, air or emissions",
            _ => "Powertrain",
        }
    }

    fn letter(self) -> char {
        char::from(b"PCBU"[usize::from(self.0.get() >> 14)])
    }

    /// One of the four digits after the letter, from the left. The first is 0 to 3.
    fn digit(self, position: u32) -> u16 {
        (self.0.get() & 0x3FFF) >> (12 - 4 * position) & 0xF
    }
}

impl fmt::Display for Dtc {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // As one text, so that a width such as {:>8} works.
        f.pad(&format!("{}{:04X}", self.letter(), self.0.get() & 0x3FFF))
    }
}

impl fmt::Debug for Dtc {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Dtc({self})")
    }
}

/// Reads a code as people write it, in capitals or not. `P0000` isn't one.
impl FromStr for Dtc {
    type Err = ParseDtcError;

    fn from_str(text: &str) -> Result<Self, ParseDtcError> {
        let (letter, digits) = text.split_at_checked(1).ok_or(ParseDtcError)?;
        let system = match letter {
            "P" | "p" => 0,
            "C" | "c" => 1,
            "B" | "b" => 2,
            "U" | "u" => 3,
            _ => return Err(ParseDtcError),
        };
        // from_str_radix would take a sign too.
        if digits.len() != 4 || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(ParseDtcError);
        }
        let number = u16::from_str_radix(digits, 16).map_err(|_| ParseDtcError)?;
        if number > 0x3FFF {
            return Err(ParseDtcError);
        }
        NonZeroU16::new(system << 14 | number)
            .map(Self)
            .ok_or(ParseDtcError)
    }
}

/// The text isn't a fault code: a letter of `P`, `C`, `B` and `U`, a digit from 0 to 3, and three
/// digits from 0 to F.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct ParseDtcError;

impl fmt::Display for ParseDtcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("not a fault code such as P0301")
    }
}

impl Error for ParseDtcError {}

#[cfg(test)]
mod tests {
    use super::*;

    fn dtc(code: &str) -> Dtc {
        code.parse().unwrap()
    }

    fn description(code: &str) -> String {
        dtc(code).description().unwrap().into_owned()
    }

    #[test]
    fn fault_codes_as_bytes() {
        for (code, bytes) in [
            ("P0301", [0x03, 0x01]),
            ("U0100", [0xC1, 0x00]),
            ("P2A00", [0x2A, 0x00]),
            ("C0035", [0x40, 0x35]),
            ("B1234", [0x92, 0x34]),
            ("U1100", [0xD1, 0x00]),
            ("U3FFF", [0xFF, 0xFF]),
        ] {
            assert_eq!(dtc(code).to_bytes(), bytes);
            assert_eq!(Dtc::from_bytes(bytes), Some(dtc(code)));
            assert_eq!(dtc(code).to_string(), code);
        }
        assert_eq!(Dtc::from_bytes([0, 0]), None);
    }

    #[test]
    fn every_code_can_be_written_and_read() {
        for number in 1..=u16::MAX {
            let code = Dtc::from_bytes(number.to_be_bytes()).unwrap();
            assert_eq!(code.to_string().parse(), Ok(code));
            assert_eq!(code.to_string().to_lowercase().parse(), Ok(code));
            // Neither may panic.
            let (_, _) = (code.description(), code.system());
        }
    }

    #[test]
    fn what_is_no_code() {
        for wrong in [
            "",
            "P",
            "P030",
            "P03011",
            "P4000",
            "X0301",
            "P+301",
            "P0-12",
            "P0 12",
            "é0301",
            "P\u{663}012",
            " P0301",
            "P0000",
        ] {
            assert_eq!(wrong.parse::<Dtc>(), Err(ParseDtcError), "{wrong}");
        }
    }

    #[test]
    fn how_it_is_shown() {
        assert_eq!(format!("{:>7}|{0:<7}|", dtc("P0301")), "  P0301|P0301  |");
        assert_eq!(format!("{:?}", dtc("P0301")), "Dtc(P0301)");
    }

    #[test]
    fn common_codes_have_descriptions() {
        assert_eq!(description("P0171"), "System too lean (Bank 1)");
        assert_eq!(
            description("P0420"),
            "Catalyst system efficiency below threshold (Bank 1)"
        );
        assert_eq!(description("U0100"), "Lost communication with ECM/PCM A");
    }

    #[test]
    fn numbered_families() {
        for (code, expected) in [
            ("P0301", "Cylinder 1 misfire detected"),
            ("P0312", "Cylinder 12 misfire detected"),
            ("P0202", "Injector circuit malfunction, cylinder 2"),
            (
                "P0351",
                "Ignition coil A (cylinder 1) primary/secondary circuit malfunction",
            ),
            (
                "P0362",
                "Ignition coil L (cylinder 12) primary/secondary circuit malfunction",
            ),
            ("P0261", "Cylinder 1 injector circuit low"),
            ("P0265", "Cylinder 2 injector circuit high"),
            ("P0263", "Cylinder 1 contribution/balance fault"),
            ("P0296", "Cylinder 12 contribution/balance fault"),
            (
                "P0141",
                "O2 sensor heater circuit malfunction (Bank 1 Sensor 2)",
            ),
            ("P0133", "O2 sensor circuit slow response (Bank 1 Sensor 1)"),
            ("P0162", "O2 sensor circuit malfunction (Bank 2 Sensor 3)"),
        ] {
            assert_eq!(description(code), expected);
        }
    }

    #[test]
    fn a_makers_own_codes_have_no_generic_meaning() {
        for code in ["P1570", "U1100", "B2AAA", "C1234", "P3000", "P33FF"] {
            assert!(dtc(code).is_manufacturer_specific());
            assert_eq!(dtc(code).description(), None);
        }
        for code in ["P0301", "P2004", "P3400", "U0100", "U3000", "B0001"] {
            assert!(!dtc(code).is_manufacturer_specific());
        }
        assert_eq!(dtc("P1570").system(), "Powertrain · manufacturer-specific");
    }

    #[test]
    fn every_code_has_a_system() {
        assert_eq!(dtc("P0399").description(), None);
        for (code, system) in [
            ("P0399", "Ignition system or misfire"),
            ("P2300", "Ignition system or misfire"),
            ("P2463", "Powertrain · fuel, air or emissions"),
            ("P2563", "Auxiliary inputs"),
            ("P2610", "Computer and output circuits"),
            ("P2711", "Transmission"),
            ("P2A00", "Powertrain · fuel, air or emissions"),
            ("P0A80", "Hybrid propulsion"),
            ("P0D4F", "Hybrid propulsion"),
            ("P0F00", "Powertrain"),
            ("P3401", "Powertrain · cylinder deactivation"),
            ("P3900", "Powertrain"),
            ("C0035", "Chassis (ABS, steering, suspension)"),
            ("B0001", "Body (airbag, comfort, lighting)"),
            ("U0100", "Network communication"),
        ] {
            assert_eq!(dtc(code).system(), system, "{code}");
        }
    }
}
