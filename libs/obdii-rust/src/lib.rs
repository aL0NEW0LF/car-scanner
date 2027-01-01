//! OBD-II for ELM327-compatible adapters (USB, Bluetooth, Wi-Fi), built for the
//! quirks of cheap clone adapters.
//!
//! **Work in progress**, not tried on a real car yet. [`ObdClient`] connects to the car, reads its live values
//! and [fault codes](TroubleCodes), the values [saved with one](FreezeFrame) and the
//! self-tests ([whether they have run](Readiness) and [their results](MonitorTests)),
//! [clears the codes](ObdClient::clear_trouble_codes), and sends requests of your own, to
//! every ECU or to [one module](DiagnosticModule). It also finds out [which modules there
//! are](ObdClient::scan_modules) and [what the adapter can do](ObdClient::identify_adapter).
//! Below it is the driver, [`Elm327`], which sends one command at a time and returns the adapter's reply
//! lines. [`SerialTransport`] is for USB and Bluetooth adapters, [`TcpTransport`] for
//! Wi-Fi ones, `BleTransport` for Bluetooth LE (with the feature `bluetooth-le`), and the [`simulator`] to try it all without a car. [`RecordingTransport`] records
//! a session with a real one, and [`ReplayTransport`] plays it back in a test. With the feature `signal-sets`, the module
//! `signal_sets` reads values of the manufacturers, such as the odometer.
//!
//! ```no_run
//! use std::time::Duration;
//! use obdii::{ObdClient, TcpTransport};
//!
//! # async fn example() -> Result<(), Box<dyn std::error::Error>> {
//! let timeout = Duration::from_secs(5);
//! let transport = TcpTransport::connect(TcpTransport::DEFAULT_ADDRESS, timeout).await?;
//! let client = ObdClient::new(transport);
//! client.connect().await?;
//! let speed = client.read_pid(0x0D).await?;
//! println!("{}: {} {}", speed.name, speed.text, speed.unit); // Vehicle speed: 57 km/h
//! # Ok(())
//! # }
//! ```
//!
//! # Async, or not
//!
//! The library works with any async runtime, and needs none: timers and sockets are
//! its own. A future can be dropped at any time, in a `select!` or by a timeout of
//! yours, without the replies getting out of step.
//!
//! In a program without async code, use [`blocking`], which has the same client and
//! driver with calls that wait.
//!
//! # Safety for the car
//!
//! [`ObdClient`] refuses requests that change something in the car, such as `04`, which
//! clears the fault codes, unless [`ObdOptions::allow_writes`] is set. If you set it, ask
//! the user before each one: [`ObdClient::is_write`] and [`ObdClient::is_unknown`] tell
//! which. [`Elm327`] on its own has no such guard and sends whatever it is given.

mod adapter_setup;
pub mod blocking;
#[cfg(feature = "bluetooth-le")]
mod bluetooth_le;
mod client;
mod dtc;
mod ecus;
mod elm327;
mod error;
mod frame_parser;
mod freeze_frame;
mod guard;
mod handover;
mod hex;
mod identification;
mod module;
mod module_address;
mod monitor_tests;
mod options;
mod pid;
mod readiness;
mod recording;
mod replay;
mod serial;
#[cfg(feature = "signal-sets")]
pub mod signal_sets;
pub mod simulator;
mod stream;
mod tcp;
#[cfg(test)]
mod test_support;
mod transcript;
mod transport;
mod trouble_codes;
mod uds_codes;

#[cfg(feature = "bluetooth-le")]
pub use bluetooth_le::{BleDevice, BleProfile, BleTransport};
pub use client::{
    AdapterCapability, AdapterFamily, AdapterIdentity, AdapterInfo, ConnectStep, ModuleScan,
    ObdClient, ScannedModule, UnansweredModule,
};
pub use dtc::{Dtc, ParseDtcError};
pub use elm327::Elm327;
pub use error::{ObdError, ProtocolAttempt};
pub use frame_parser::EcuResponse;
pub use freeze_frame::FreezeFrame;
pub use identification::ModuleIdentification;
pub use module::{DiagnosticModule, UdsSession};
pub use module_address::ModuleAddress;
pub use monitor_tests::{MonitorTest, MonitorTestStatus, MonitorTests};
pub use options::{ObdOptions, ObdProtocol};
pub use pid::{PidSpec, PidValue};
pub use readiness::{Monitor, MonitorStatus, Readiness};
pub use recording::{Recording, RecordingTransport};
pub use replay::{ReplayProgress, ReplayTransport};
pub use serial::SerialTransport;
pub use stream::StreamTransport;
pub use tcp::TcpTransport;
pub use transcript::{ParseTranscriptError, Transcript, TranscriptEvent, TranscriptEventKind};
pub use transport::ObdTransport;
pub use trouble_codes::{MissingAnswer, MissingReason, TroubleCodes};
pub use uds_codes::{DtcStatus, UdsTroubleCode};
