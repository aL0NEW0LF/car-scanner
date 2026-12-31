use crate::MissingAnswer;

/// The car's emissions self-tests ("readiness monitors") and its check-engine light: see
/// [`ObdClient::read_readiness`](crate::ObdClient::read_readiness).
///
/// Clearing the codes or disconnecting the battery resets the tests to incomplete. They complete
/// again after the right driving conditions have been met. Many inspections check them.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Readiness {
    /// An ECU asks for the check-engine light.
    pub mil_on: bool,
    /// The number of confirmed codes, those of every ECU added up.
    pub stored_code_count: u32,
    /// A diesel engine, which has other tests than a petrol one.
    pub compression_ignition: bool,
    /// The tests, also those that this car doesn't have.
    pub monitors: Vec<Monitor>,
    /// Times the engine warmed up since the codes were cleared (PID 30); 255 may be more. `None`
    /// if the car doesn't say.
    pub warm_ups_since_clear: Option<u8>,
    /// Distance driven since the codes were cleared (PID 31); 65535 may be more. `None` if the car
    /// doesn't say.
    pub km_since_clear: Option<u16>,
    /// ECUs that have a status but didn't give it: they may ask for the light, count codes or
    /// have tests that aren't complete.
    pub missing: Vec<MissingAnswer>,
}

/// One of the car's self-tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct Monitor {
    /// In English, always the same for the same test. "A/C refrigerant" may be the petrol
    /// particulate filter: that is what newer editions of J1979 are said to use its place for.
    pub name: &'static str,
    /// Whether it has run.
    pub status: MonitorStatus,
    /// Runs all the time while driving, not only under certain conditions.
    pub continuous: bool,
}

/// Whether a [self-test](Monitor) has run since the codes were cleared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MonitorStatus {
    /// It has run. That says nothing about its result: a fault it found is a fault code.
    Complete,
    /// It hasn't run yet.
    Incomplete,
    /// This car doesn't have it.
    NotSupported,
}

const CONTINUOUS: [&str; 3] = ["Misfire", "Fuel system", "Components"];

/// The other tests of a petrol engine, by bit.
const SPARK: [Option<&str>; 8] = [
    Some("Catalyst"),
    Some("Heated catalyst"),
    Some("Evaporative system (EVAP)"),
    Some("Secondary air system"),
    Some("A/C refrigerant"),
    Some("Oxygen sensor"),
    Some("Oxygen sensor heater"),
    Some("EGR / VVT system"),
];

/// Those of a diesel.
const COMPRESSION: [Option<&str>; 8] = [
    Some("NMHC catalyst"),
    Some("NOx / SCR aftertreatment"),
    None,
    Some("Boost pressure"),
    None,
    Some("Exhaust gas sensor"),
    Some("Particulate filter (DPF)"),
    Some("EGR / VVT system"),
];

impl Readiness {
    /// The tests that this car has.
    pub fn supported(&self) -> impl Iterator<Item = &Monitor> {
        let is_supported = |monitor: &&Monitor| monitor.status != MonitorStatus::NotSupported;
        self.monitors.iter().filter(is_supported)
    }

    /// The tests that haven't run yet.
    pub fn incomplete(&self) -> impl Iterator<Item = &Monitor> {
        let is_incomplete = |monitor: &&Monitor| monitor.status == MonitorStatus::Incomplete;
        self.monitors.iter().filter(is_incomplete)
    }

    /// Whether every test has run. False, too, if an ECU's answer is
    /// [missing](Self::missing).
    pub fn all_complete(&self) -> bool {
        self.incomplete().next().is_none() && self.missing.is_empty()
    }

    /// The status of one ECU: the four data bytes of mode 01 PID 01.
    pub(crate) fn parse([a, b, c, d]: [u8; 4]) -> Self {
        let status =
            |supported: u8, supported_bit: usize, incomplete: u8, incomplete_bit: usize| {
                if supported >> supported_bit & 1 == 0 {
                    MonitorStatus::NotSupported
                } else if incomplete >> incomplete_bit & 1 == 1 {
                    MonitorStatus::Incomplete
                } else {
                    MonitorStatus::Complete
                }
            };
        let compression_ignition = b & 0x08 != 0;
        // Byte B: bits 0 to 2 are the tests that there are, bits 4 to 6 those not complete.
        let continuous = CONTINUOUS.iter().enumerate().map(|(bit, &name)| Monitor {
            name,
            status: status(b, bit, b, bit + 4),
            continuous: true,
        });
        // The same in bytes C and D. What a bit means depends on the engine.
        let others = if compression_ignition {
            COMPRESSION
        } else {
            SPARK
        };
        let others = others.into_iter().enumerate().filter_map(|(bit, name)| {
            Some(Monitor {
                name: name?,
                status: status(c, bit, d, bit),
                continuous: false,
            })
        });
        Self {
            mil_on: a & 0x80 != 0,
            stored_code_count: u32::from(a & 0x7F),
            compression_ignition,
            monitors: continuous.chain(others).collect(),
            warm_ups_since_clear: None,
            km_since_clear: None,
            missing: vec![],
        }
    }

    /// What the car as a whole reports, from the status of the engine and those of the `others`. A
    /// gearbox can ask for the light and has tests of its own. A test that several ECUs have is
    /// complete once all of them have run it, as an inspection sees it.
    pub(crate) fn combine(engine: Self, others: &[Self]) -> Self {
        let mut car = engine;
        for other in others {
            car.mil_on |= other.mil_on;
            car.stored_code_count += other.stored_code_count;
            // Other ECUs may not say that the engine is a diesel, so by name: what a bit means
            // depends on that.
            for &monitor in &other.monitors {
                let known = car
                    .monitors
                    .iter_mut()
                    .find(|known| known.name == monitor.name);
                match (known, monitor.status) {
                    (_, MonitorStatus::NotSupported) => {}
                    (None, _) => car.monitors.push(monitor),
                    (Some(known), MonitorStatus::Incomplete) => known.status = monitor.status,
                    (Some(known), MonitorStatus::Complete) => {
                        if known.status == MonitorStatus::NotSupported {
                            known.status = monitor.status;
                        }
                    }
                }
            }
        }
        car
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn incomplete(readiness: &Readiness) -> Vec<&str> {
        readiness.incomplete().map(|monitor| monitor.name).collect()
    }

    #[test]
    fn a_petrol_engine() {
        let readiness = Readiness::parse([0x82, 0x27, 0x65, 0x24]);
        assert!(readiness.mil_on);
        assert_eq!(readiness.stored_code_count, 2);
        assert!(!readiness.compression_ignition);
        assert_eq!(readiness.supported().count(), 7);
        assert_eq!(
            incomplete(&readiness),
            ["Fuel system", "Evaporative system (EVAP)", "Oxygen sensor"]
        );
        assert!(!readiness.all_complete());
        for name in ["Secondary air system", "EGR / VVT system"] {
            let mut monitors = readiness.monitors.iter();
            let monitor = monitors.find(|monitor| monitor.name == name).unwrap();
            assert_eq!(monitor.status, MonitorStatus::NotSupported);
        }
        let continuous = readiness.monitors.iter().map(|monitor| monitor.continuous);
        assert_eq!(continuous.filter(|&continuous| continuous).count(), 3);
    }

    #[test]
    fn all_complete_with_the_light_off() {
        let readiness = Readiness::parse([0x00, 0x07, 0x65, 0x00]);
        assert!(!readiness.mil_on);
        assert!(readiness.all_complete());
    }

    /// Bit 3 of B says so. Bit 6 is the particulate filter then.
    #[test]
    fn a_diesel_has_other_tests() {
        let readiness = Readiness::parse([0x00, 0x0F, 0x40, 0x40]);
        assert!(readiness.compression_ignition);
        assert_eq!(incomplete(&readiness), ["Particulate filter (DPF)"]);
    }
}
