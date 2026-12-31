//! A simulated adapter and car, so an app can be developed, tested and shown without either.
//!
//! [`SimulatedElm327`] is an [`ObdTransport`](crate::ObdTransport): give it to
//! [`Elm327`](crate::Elm327) instead of a connection. [`DemoScenario`] picks the car and what is
//! wrong with it.
//!
//! The car is made up, roughly a 2012 SEAT Ibiza with a petrol engine. Outside 7E0-7E7 its
//! modules' addresses aren't those of a real car.

mod adapter;
mod addressing;
mod engine;
mod gearbox;
mod modules;
mod monitor_tests;
mod random;

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

pub use adapter::SimulatedElm327;

use crate::ModuleAddress;
use modules::Car;

/// The cars and adapters that can be simulated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DemoScenario {
    /// Live data on a drive loop, 2 stored and 1 pending fault code. Gearbox, ABS, airbag, body
    /// and cluster modules answer UDS.
    IbizaRunning,
    /// The same car, but its engine fault codes were cleared just before.
    CodesCleared,
    /// The same car behind a slow adapter that drops replies and rejects some commands.
    FlakyClone,
    /// The adapter answers, but the car doesn't.
    IgnitionOff,
    /// The same engine in a car with longer module addresses, as many Hondas, Fiats and Volvos
    /// have.
    Can29Bit,
    /// The Ibiza with nothing wrong in its engine: the gearbox ECU turned on the check-engine
    /// light, with 1 stored and 1 pending fault code of its own.
    GearboxFault,
}

impl DemoScenario {
    /// All of them, for a list in an app.
    pub const ALL: [Self; 6] = [
        Self::IbizaRunning,
        Self::CodesCleared,
        Self::FlakyClone,
        Self::IgnitionOff,
        Self::Can29Bit,
        Self::GearboxFault,
    ];

    /// A short name in English, for a list in an app.
    pub fn display_name(self) -> &'static str {
        match self {
            Self::IbizaRunning => "Demo · Ibiza 1.2 engine running",
            Self::CodesCleared => "Demo · codes just cleared",
            Self::FlakyClone => "Demo · flaky clone adapter",
            Self::IgnitionOff => "Demo · ignition off",
            Self::Can29Bit => "Demo · car on 29-bit CAN",
            Self::GearboxFault => "Demo · gearbox fault",
        }
    }

    /// Where the car's modules are: engine, gearbox, ABS and others. Outside 7E0-7E7 the
    /// addresses are made up for the demo, not taken from a real car.
    ///
    /// The cars on 11-bit CAN have one module more, not listed here, to try extended addresses
    /// with: `6F1:40/640:F1`.
    pub fn module_addresses(self) -> Vec<ModuleAddress> {
        let car = match self {
            Self::Can29Bit => Car::on_29_bit_can(0),
            _ => Car::on_11_bit_can(0, false),
        };
        car.modules
            .iter()
            .filter(|module| module.extended_address.is_none())
            .filter_map(|module| ModuleAddress::new(module.request_id, module.response_id))
            .collect()
    }

    /// What it shows, in English.
    pub fn description(self) -> &'static str {
        match self {
            Self::IbizaRunning => {
                "Simulated ELM327 v2.1 and engine ECU: live data on a drive loop, 2 stored + 1 \
                 pending fault code; gearbox, ABS, airbag, body and cluster modules answer UDS"
            }
            Self::CodesCleared => {
                "Same car, but its engine fault codes were cleared just before you connected, as a \
                 seller might do: the light is off and the self-tests start again. The other \
                 modules keep their codes"
            }
            Self::FlakyClone => {
                "Same car, but the adapter is slow, drops some replies and rejects some AT commands"
            }
            Self::IgnitionOff => "The adapter answers but the car doesn't (tests the error path)",
            Self::Can29Bit => {
                "The same engine in a car with longer module addresses, as many Hondas, Fiats and \
                 Volvos have: gearbox, ABS and battery modules answer UDS"
            }
            Self::GearboxFault => {
                "The Ibiza with nothing wrong in its engine: the gearbox ECU turned on the \
                 check-engine light, with 1 stored + 1 pending fault code of its own"
            }
        }
    }
}

/// Which adapter a [`SimulatedElm327`] is: what it says it is, and which commands it knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SimulatedAdapter {
    /// Knows the ELM327's commands and answers `?` to the others.
    Elm327,
    /// An STN chip, as in OBDLink adapters: also names its firmware (`STI`) and hardware
    /// (`STDI`).
    Stn2120,
    /// Claims to be a v2.1 but refuses extended addressing (`AT CEA`) and custom flow control
    /// (`AT FC`).
    LimitedClone,
    /// Like [`Self::LimitedClone`], but a command it doesn't know gets no answer at all, not even
    /// the prompt.
    SilentClone,
}

impl SimulatedAdapter {
    fn version(self) -> &'static str {
        match self {
            Self::Stn2120 => "ELM327 v1.4b",
            _ => "ELM327 v2.1",
        }
    }
}

/// A clock that moves on only while someone waits for the adapter, or by
/// [`advance`](Self::advance). Clones show the same time.
#[derive(Debug, Clone)]
pub struct SimulatedTime(Arc<Mutex<Instant>>);

impl SimulatedTime {
    /// A new clock.
    pub fn new() -> Self {
        Self(Arc::new(Mutex::new(Instant::now())))
    }

    /// Lets `time` pass, for example until the car has finished its self-tests.
    pub fn advance(&self, time: Duration) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) += time;
    }

    fn now(&self) -> Instant {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn move_to(&self, time: Instant) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = time;
    }
}

impl Default for SimulatedTime {
    fn default() -> Self {
        Self::new()
    }
}

// ---- Shared by the simulated ECUs ----

/// An ECU's answer to one request.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Reply {
    Positive(Vec<u8>),
    NoData,
    /// `7F <service> <code>`.
    Negative {
        service: u8,
        code: u8,
    },
}

/// A UDS fault code: the J2012 code, its failure type byte and its status byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Dtc {
    code: &'static str,
    failure_type: u8,
    status: u8,
}

/// UDS status bits (ISO 14229-1 DTC status byte).
const PENDING: u8 = 0x04;
const CONFIRMED: u8 = 0x08;
const TEST_FAILED_SINCE_LAST_CLEAR: u8 = 0x20;
const WARNING_INDICATOR: u8 = 0x80;

/// Not tested since the last clear, nor in this cycle: what a clear leaves of every code.
const NOT_TESTED: u8 = 0x50;

/// The codes of modes 03 (`stored`) and 07 (`pending`) as UDS reports them. The stored ones light
/// the lamp. UDS also has those that were cleared and whose tests haven't run again (`untested`).
fn obd_codes(
    stored: &[&'static str],
    pending: &[&'static str],
    untested: &[&'static str],
) -> Vec<Dtc> {
    let dtc = |code, status| Dtc {
        code,
        failure_type: 0x00,
        status,
    };
    let mut codes: Vec<Dtc> = untested
        .iter()
        .filter(|code| !stored.contains(code) && !pending.contains(code))
        .map(|code| dtc(*code, NOT_TESTED))
        .collect();
    let confirmed = CONFIRMED | WARNING_INDICATOR | TEST_FAILED_SINCE_LAST_CLEAR;
    codes.extend(stored.iter().map(|code| dtc(*code, confirmed)));
    for code in pending {
        match codes.iter_mut().find(|known| known.code == *code) {
            Some(known) => known.status |= PENDING,
            None => codes.push(dtc(*code, TEST_FAILED_SINCE_LAST_CLEAR | PENDING)),
        }
    }
    codes
}

/// The simulated cars only have valid codes.
fn dtc_bytes(code: &str) -> [u8; 2] {
    let code: crate::Dtc = code.parse().expect("a valid fault code");
    code.to_bytes()
}

/// Which of the 32 IDs after `base` are `supported`, as bits; the last one if any beyond them is.
fn support_mask(base: u8, supported: &[u8]) -> [u8; 4] {
    let bit = |id: u8| {
        let position = u32::from(id - base).min(32);
        1 << (32 - position)
    };
    supported
        .iter()
        .filter(|&&id| id > base)
        .fold(0u32, |bits, &id| bits | bit(id))
        .to_be_bytes()
}
