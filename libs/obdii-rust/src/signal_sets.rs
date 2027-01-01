//! Values of the manufacturers, beyond standard OBD-II: the odometer, oil temperature, gearbox data…
//! Needs the feature `signal-sets`.
//!
//! The [OBDb](https://github.com/OBDb) describes what the modules of each model report, and how to
//! ask for it. Every model has a repository there, whose `signalsets/v3/default.json` (and files for
//! some model years) this reads as a [`SignalSet`]. [`ObdClient::read_signals`] sends one of its
//! commands, and decodes the reply.
//!
//! ```
//! use obdii::ObdClient;
//! use obdii::signal_sets::SignalSet;
//! # use obdii::simulator::{DemoScenario, SimulatedElm327, SimulatedTime};
//!
//! # let json = r#"{ "commands": [{ "hdr": "714", "rax": "77E", "cmd": {"22": "2203"}, "freq": 30,
//! #     "signals": [{ "id": "ODO", "name": "Odometer",
//! #         "fmt": {"len": 24, "max": 16777215, "unit": "kilometers"} }] }] }"#;
//! # async_io::block_on(async {
//! # let car = SimulatedElm327::new(DemoScenario::IbizaRunning).with_time(SimulatedTime::new());
//! # let client = ObdClient::new(car);
//! # client.connect().await?;
//! let set: SignalSet = json.parse()?; // the text of a file
//! for command in set.commands_for(Some(2012)) {
//!     // Not every command can be sent, or is for the kind of CAN bus that this car has.
//!     if !command.address().is_some_and(|address| client.can_reach(address)) {
//!         continue;
//!     }
//!     match client.read_signals(command).await {
//!         Ok(values) => {
//!             for value in values {
//!                 let text = value.text.as_deref().unwrap_or("-");
//!                 println!("{}: {text} {}", value.signal.name, value.signal.unit_symbol());
//! #               assert!(text.parse::<u32>().is_ok(), "{text}");
//!             }
//!         }
//!         Err(error) => println!("{error}"), // most cars don't have every value
//!     }
//! }
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! # }).unwrap();
//! ```
//!
//! # The files are downloaded, and many people write them
//!
//! Whatever one says, it is only used to read: see [`SignalCommand::address`]. That holds even for a
//! client that [may write](crate::ObdOptions::allow_writes), as the file, not the user, chose the
//! command.
//!
//! # Their license
//!
//! This library contains no data of the OBDb, and downloads none. It is licensed
//! [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/) by the OBDb contributors: an app
//! that uses it must credit them, and they ask to be told before a product with their data launches.

use std::collections::BTreeSet;
use std::ops::RangeInclusive;

use crate::client::optional;
use crate::{ModuleAddress, ObdClient, ObdError};

mod address;
mod parse;
mod signal;
mod units;

pub use parse::ParseSignalSetError;
pub use signal::{Scaling, Signal, SignalFormat, SignalValue};
pub use units::unit_symbol;

/// What the modules of a car report beyond standard OBD-II: the requests, and how to decode the
/// replies. [`parse`](str::parse) reads one from the text of an OBDb file.
///
/// What a file has for services that this library doesn't know is left out, so those for a newer
/// schema still load. So is what isn't written as the schema says: nothing is guessed about a request.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct SignalSet {
    /// Every command, in the order of the file, including those for other model years.
    pub commands: Vec<SignalCommand>,
    /// The kind of module at each header: see [`module_type`](Self::module_type).
    pub modules: Vec<ModuleEntry>,
}

impl SignalSet {
    /// The commands for a car of this model year: those for all years, and those whose
    /// [filter](SignalCommand::years) matches it. Without a year, only those for all.
    pub fn commands_for(&self, model_year: Option<i32>) -> impl Iterator<Item = &SignalCommand> {
        (self.commands.iter()).filter(move |command| is_for(command.years.as_ref(), model_year))
    }

    /// The kind of module that `command` is for ("engine", "transmission", "gateway"…), if the file
    /// says so. If several entries match, the most specific one counts.
    pub fn module_type(&self, command: &SignalCommand, model_year: Option<i32>) -> Option<&str> {
        let same = |entry: &Option<String>, other: &Option<String>| match (entry, other) {
            (None, _) => true,
            (Some(entry), Some(other)) => entry.eq_ignore_ascii_case(other),
            (Some(_), None) => false,
        };
        let matching = self.modules.iter().filter(|entry| {
            entry.header.eq_ignore_ascii_case(&command.header)
                && same(&entry.extended_address, &command.extended_address)
                && same(&entry.receive_address, &command.receive_address)
                && is_for(entry.years.as_ref(), model_year)
        });
        // Backwards, as the last of equals wins here, and the first one should.
        let most_specific = matching.rev().max_by_key(|entry| {
            usize::from(entry.extended_address.is_some())
                + usize::from(entry.receive_address.is_some())
                + usize::from(entry.years.is_some())
        });
        most_specific.map(|entry| entry.module_type.as_str())
    }
}

fn is_for(years: Option<&YearFilter>, model_year: Option<i32>) -> bool {
    years.is_none_or(|years| years.matches(model_year))
}

/// The kind of module at a header: an entry of the file's `ecu` list.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ModuleEntry {
    /// As [`SignalCommand::header`].
    pub header: String,
    /// As [`SignalCommand::extended_address`]. `None` for any.
    pub extended_address: Option<String>,
    /// As [`SignalCommand::receive_address`]. `None` for any.
    pub receive_address: Option<String>,
    /// The model years it applies to; `None` for all.
    pub years: Option<YearFilter>,
    /// "engine", "transmission", "abs", "gateway"…
    pub module_type: String,
}

/// One request, and the signals in its reply.
///
/// Headers and addresses are kept as the file has them, in hexadecimal: a header has 3 digits on
/// 11-bit CAN and 4 on 29-bit CAN. [`address`](Self::address) is what they stand for.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct SignalCommand {
    /// Where the request goes.
    pub header: String,
    /// The CAN ID that the reply comes from, if the file says so. On 29-bit CAN, 8 digits are the
    /// whole ID, 6 its end, behind the [`priority`](Self::priority), and 2 the module's address in it.
    pub receive_address: Option<String>,
    /// The module's address in the first data byte, in front of the request (ISO 15765-2).
    pub extended_address: Option<String>,
    /// 0x01 (OBD-II), 0x21 (KWP2000, read by local identifier) or 0x22 (UDS, read by identifier).
    pub service: u8,
    /// What to read: the PID or the identifier.
    pub identifier: u16,
    /// How often it is worth reading again, in seconds.
    pub refresh_seconds: f64,
    /// The diagnostic session (service 10) that the module has to be in first, such as 0x03.
    pub diagnostic_session: Option<u8>,
    /// The session to switch back to afterwards. If there is none, it is left as it is, and the
    /// module goes back by itself after some seconds.
    pub session_after: Option<u8>,
    /// "15765-4-11bit", "15765-4-29bit", "14230" or "9141-2", if the file says so.
    pub protocol: Option<String>,
    /// The model years it applies to; `None` for all.
    pub years: Option<YearFilter>,
    /// The OBDb contributors are still verifying these values.
    pub debug: bool,
    /// What the reply holds.
    pub signals: Vec<Signal>,
    /// The first two digits of a 29-bit CAN ID; `None` for the usual 18.
    pub priority: Option<String>,
    /// The scan tool's address, at the end of a 29-bit ID or in front of a reply with
    /// [extended addressing](Self::extended_address); `None` for the usual F1.
    pub tester_address: Option<String>,
}

/// UDS's identifier for the VIN.
const VIN: u16 = 0xF190;

/// The services that read by identifier.
const READ_SERVICES: [u8; 3] = [0x01, 0x21, 0x22];

/// The sessions that a file may switch a module to: the default (01) and the extended one (03) of UDS,
/// the standard one of KWP2000 (81), those that Renault and Nissan (C0) and Mitsubishi (92) read values
/// in, and 00, which is no session, but which files for Ford have to end one. All others are refused,
/// not only those for programming (02, 82, 85): in the manufacturers' own ranges, nothing says what a
/// session is for.
const HARMLESS_SESSIONS: [u8; 6] = [0x00, 0x01, 0x03, 0x81, 0x92, 0xC0];

impl SignalCommand {
    /// The bytes of the request, such as `22 20 2F`.
    pub fn request(&self) -> Vec<u8> {
        let [high, low] = self.identifier.to_be_bytes();
        if self.has_long_identifier() {
            vec![self.service, high, low]
        } else {
            vec![self.service, low]
        }
    }

    fn has_long_identifier(&self) -> bool {
        self.service == 0x22 || self.identifier > 0xFF
    }

    /// Where the command is sent, or `None` if this library doesn't send it, because
    ///
    /// - it goes through a K-line, to a group of modules (7DF, DB33), or the file doesn't say where the
    ///   reply comes from.
    /// - it isn't a harmless read: it has another [`service`](Self::service), a session that isn't known
    ///   to be for reading (such as 02, for programming), or an 11-bit header below 200, where the car's
    ///   own urgent messages are.
    /// - it reads the VIN (22 F190), which is personal data.
    /// - it is for one of the extended addresses 01 to 07, and its values don't fit in one frame. The
    ///   rest of a longer reply can't be asked for safely: see
    ///   [`DiagnosticModule`](crate::DiagnosticModule).
    ///
    /// A car's bus has one kind of addresses only: see [`ObdClient::can_reach`].
    pub fn address(&self) -> Option<ModuleAddress> {
        let is_vin = self.service == 0x22 && self.identifier == VIN;
        if is_vin || !self.only_reads() {
            return None;
        }
        address::of(self)
    }

    fn only_reads(&self) -> bool {
        let mut sessions = [self.diagnostic_session, self.session_after]
            .into_iter()
            .flatten();
        READ_SERVICES.contains(&self.service)
            && (self.service == 0x22 || !self.has_long_identifier())
            && sessions.all(|session| HARMLESS_SESSIONS.contains(&session))
    }
}

/// The model years that something applies to: those [from](Self::from) one [to](Self::to) another,
/// both included, and any of [`years`](Self::years).
///
/// If `from` is after `to`, it is the years outside the gap between them: up to `to`, and from `from`
/// on.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct YearFilter {
    /// The first year.
    pub from: Option<i32>,
    /// The last year.
    pub to: Option<i32>,
    /// Single years.
    pub years: BTreeSet<i32>,
}

impl YearFilter {
    /// Whether it applies to a car of this year. Not if the year isn't known: it isn't for every
    /// car.
    pub fn matches(&self, model_year: Option<i32>) -> bool {
        let Some(year) = model_year else {
            return false;
        };
        let in_range = match (self.from, self.to) {
            (Some(from), Some(to)) if from <= to => RangeInclusive::new(from, to).contains(&year),
            (Some(from), Some(to)) => year >= from || year <= to,
            (Some(from), None) => year >= from,
            (None, Some(to)) => year <= to,
            (None, None) => false,
        };
        in_range || self.years.contains(&year)
    }
}

impl ObdClient {
    /// Sends `command` to its module, and decodes the signals in the reply, in the order of the
    /// command. Needs the feature `signal-sets`: see [`signal_sets`](crate::signal_sets).
    ///
    /// If the command needs a diagnostic session, the module is switched to it first, and afterwards to
    /// [`session_after`](SignalCommand::session_after). Nothing but harmless reads is ever sent, even
    /// if this client may write.
    ///
    /// # Errors
    ///
    /// [`ObdError::InvalidCommand`] if this library doesn't send the command
    /// ([`SignalCommand::address`] is `None`), and those of [`DiagnosticModule`](crate::DiagnosticModule).
    pub async fn read_signals(
        &self,
        command: &SignalCommand,
    ) -> Result<Vec<SignalValue>, ObdError> {
        let request = command.request();
        let Some(address) = command.address() else {
            let hex: String = request.iter().map(|byte| format!("{byte:02X}")).collect();
            return Err(ObdError::InvalidCommand {
                command: format!("{} {hex}", command.header),
                reason: "its address, service or session isn't supported in signal sets",
            });
        };
        let module = self.module(address);
        if let Some(session) = command.diagnostic_session {
            module.request(&[0x10, session]).await?;
        }
        let reply = module.request(&request).await;
        if let Some(session) = command.session_after {
            // If that fails, the module goes back to its default session by itself.
            optional(module.request(&[0x10, session]).await)?;
        }
        // The reply repeats the service (+ 40) and the identifier.
        let reply = reply?;
        let data = reply.get(request.len()..).unwrap_or_default();
        Ok((command.signals.iter())
            .map(|signal| signal.decode(data))
            .collect())
    }
}

#[cfg(test)]
mod tests;
