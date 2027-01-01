//! The library for programs without async code: the same things, with calls that wait.
//!
//! ```no_run
//! use std::time::Duration;
//! use obdii::{TcpTransport, blocking};
//!
//! let timeout = Duration::from_secs(5);
//! let transport = blocking::connect_tcp(TcpTransport::DEFAULT_ADDRESS, timeout)?;
//! let client = blocking::ObdClient::new(transport);
//! client.connect()?;
//! println!("{} rpm", client.read_pid(0x0C)?.text);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! In an app with a user interface, call these from a background thread. Don't call them
//! from async code: they would hold up its runtime.

use std::collections::BTreeSet;
use std::io;
use std::net::SocketAddr;
use std::path::Path;
use std::time::Duration;

use async_io::block_on;

use crate::{
    AdapterIdentity, AdapterInfo, ConnectStep, EcuResponse, FreezeFrame, ModuleAddress,
    ModuleIdentification, ModuleScan, MonitorTests, ObdError, ObdOptions, ObdTransport, PidValue,
    Readiness, SerialTransport, TcpTransport, TroubleCodes, UdsSession, UdsTroubleCode,
};

/// [`TcpTransport::connect`], but waits for the connection.
///
/// # Errors
///
/// Those of [`TcpTransport::connect`].
pub fn connect_tcp(address: SocketAddr, timeout: Duration) -> io::Result<TcpTransport> {
    block_on(TcpTransport::connect(address, timeout))
}

/// [`SerialTransport::open`], but waits for the port.
///
/// # Errors
///
/// Those of [`SerialTransport::open`].
pub fn open_serial(
    port: impl AsRef<Path>,
    baud_rate: u32,
    timeout: Duration,
) -> io::Result<SerialTransport> {
    block_on(SerialTransport::open(port, baud_rate, timeout))
}

/// [`BleTransport::scan`](crate::BleTransport::scan), but waits for the end of it.
///
/// # Errors
///
/// Those of [`BleTransport::scan`](crate::BleTransport::scan).
#[cfg(feature = "bluetooth-le")]
pub fn scan_bluetooth_le(time: Duration) -> io::Result<Vec<crate::BleDevice>> {
    block_on(crate::BleTransport::scan(time))
}

/// [`BleTransport::scan_with`](crate::BleTransport::scan_with), but waits for the end of it.
///
/// # Errors
///
/// Those of [`BleTransport::scan`](crate::BleTransport::scan).
#[cfg(feature = "bluetooth-le")]
pub fn scan_bluetooth_le_with(
    time: Duration,
    on_device: impl FnMut(crate::BleDevice),
) -> io::Result<()> {
    block_on(crate::BleTransport::scan_with(time, on_device))
}

/// [`BleTransport::connect`](crate::BleTransport::connect), but waits for the connection.
///
/// # Errors
///
/// Those of [`BleTransport::connect`](crate::BleTransport::connect).
#[cfg(feature = "bluetooth-le")]
pub fn connect_bluetooth_le(id: &str, timeout: Duration) -> io::Result<crate::BleTransport> {
    block_on(crate::BleTransport::connect(id, timeout))
}

/// [`BleTransport::connect_with`](crate::BleTransport::connect_with), but waits for the connection.
///
/// # Errors
///
/// Those of [`BleTransport::connect`](crate::BleTransport::connect).
#[cfg(feature = "bluetooth-le")]
pub fn connect_bluetooth_le_with(
    id: &str,
    profiles: &[crate::BleProfile],
    timeout: Duration,
) -> io::Result<crate::BleTransport> {
    block_on(crate::BleTransport::connect_with(id, profiles, timeout))
}

/// [`crate::Elm327`] with calls that wait for the adapter.
///
/// It can be shared between threads: their commands wait for each other.
#[derive(Debug)]
pub struct Elm327 {
    inner: crate::Elm327,
}

impl Elm327 {
    /// A driver for the adapter at the other end of `transport`.
    pub fn new(transport: impl ObdTransport + 'static) -> Self {
        Self {
            inner: crate::Elm327::new(transport),
        }
    }

    /// Sends a command and waits for its reply: see [`crate::Elm327::send`].
    ///
    /// # Errors
    ///
    /// Those of [`crate::Elm327::send`].
    pub fn send(&self, command: &str) -> Result<Vec<String>, ObdError> {
        block_on(self.inner.send(command))
    }

    /// The same with another time to wait: see [`crate::Elm327::send_timeout`].
    ///
    /// # Errors
    ///
    /// Those of [`crate::Elm327::send`].
    pub fn send_timeout(&self, command: &str, timeout: Duration) -> Result<Vec<String>, ObdError> {
        block_on(self.inner.send_timeout(command, timeout))
    }

    /// Closes the link, which ends a wait in another thread: see
    /// [`crate::Elm327::close`].
    pub fn close(&self) {
        self.inner.close();
    }
}

/// [`crate::ObdClient`] with calls that wait for the adapter.
///
/// It can be shared between threads: their requests wait for each other.
///
/// ```
/// use obdii::blocking::ObdClient;
/// use obdii::simulator::{DemoScenario, SimulatedElm327, SimulatedTime};
///
/// let car = SimulatedElm327::new(DemoScenario::IbizaRunning).with_time(SimulatedTime::new());
/// let client = ObdClient::new(car);
/// client.connect()?;
/// println!("{} rpm", client.read_pid(0x0C)?.text);
/// # Ok::<(), obdii::ObdError>(())
/// ```
#[derive(Debug)]
pub struct ObdClient {
    inner: crate::ObdClient,
}

impl ObdClient {
    /// A client for the adapter at the other end of `transport`, with the default options.
    pub fn new(transport: impl ObdTransport + 'static) -> Self {
        Self::with_options(transport, ObdOptions::default())
    }

    /// A client with other options.
    pub fn with_options(transport: impl ObdTransport + 'static, options: ObdOptions) -> Self {
        Self {
            inner: crate::ObdClient::with_options(transport, options),
        }
    }

    /// Finds the car and reads basic info: see [`crate::ObdClient::connect`].
    ///
    /// # Errors
    ///
    /// Those of [`crate::ObdClient::connect`].
    pub fn connect(&self) -> Result<AdapterInfo, ObdError> {
        block_on(self.inner.connect())
    }

    /// The same, telling `on_step` what it is doing: see [`crate::ObdClient::connect_with`].
    ///
    /// # Errors
    ///
    /// Those of [`crate::ObdClient::connect`].
    pub fn connect_with(&self, on_step: impl FnMut(ConnectStep)) -> Result<AdapterInfo, ObdError> {
        block_on(self.inner.connect_with(on_step))
    }

    /// Finds out what the adapter is and can do: see [`crate::ObdClient::identify_adapter`].
    ///
    /// # Errors
    ///
    /// Those of [`crate::ObdClient::identify_adapter`].
    pub fn identify_adapter(&self) -> Result<AdapterIdentity, ObdError> {
        block_on(self.inner.identify_adapter())
    }

    /// See [`crate::ObdClient::supported_pids`].
    pub fn supported_pids(&self) -> BTreeSet<u8> {
        self.inner.supported_pids()
    }

    /// Reads a live value: see [`crate::ObdClient::read_pid`].
    ///
    /// # Errors
    ///
    /// Those of [`crate::ObdClient::read_pid`].
    pub fn read_pid(&self, pid: u8) -> Result<PidValue, ObdError> {
        block_on(self.inner.read_pid(pid))
    }

    /// Reads several live values: see [`crate::ObdClient::read_pids`].
    ///
    /// # Errors
    ///
    /// Those of [`crate::ObdClient::read_pids`].
    pub fn read_pids(&self, pids: &[u8]) -> Result<Vec<PidValue>, ObdError> {
        block_on(self.inner.read_pids(pids))
    }

    /// Reads the car's VIN again: see [`crate::ObdClient::read_vin`].
    ///
    /// # Errors
    ///
    /// Those of [`crate::ObdClient::read_vin`].
    pub fn read_vin(&self) -> Result<Option<String>, ObdError> {
        block_on(self.inner.read_vin())
    }

    /// The battery voltage at the OBD port: see [`crate::ObdClient::read_battery_voltage`].
    ///
    /// # Errors
    ///
    /// Those of [`crate::ObdClient::read_battery_voltage`].
    pub fn read_battery_voltage(&self) -> Result<Option<f64>, ObdError> {
        block_on(self.inner.read_battery_voltage())
    }

    /// Reads values of the manufacturer: see [`crate::ObdClient::read_signals`].
    ///
    /// # Errors
    ///
    /// Those of [`crate::ObdClient::read_signals`].
    #[cfg(feature = "signal-sets")]
    pub fn read_signals(
        &self,
        command: &crate::signal_sets::SignalCommand,
    ) -> Result<Vec<crate::signal_sets::SignalValue>, ObdError> {
        block_on(self.inner.read_signals(command))
    }

    /// Reads the fault codes of every ECU: see [`crate::ObdClient::read_trouble_codes`].
    ///
    /// # Errors
    ///
    /// Those of [`crate::ObdClient::read_trouble_codes`].
    pub fn read_trouble_codes(&self) -> Result<TroubleCodes, ObdError> {
        block_on(self.inner.read_trouble_codes())
    }

    /// Clears the fault codes, freeze frames and self-tests of every ECU: see
    /// [`crate::ObdClient::clear_trouble_codes`]. Ask the user first.
    ///
    /// # Errors
    ///
    /// Those of [`crate::ObdClient::clear_trouble_codes`].
    pub fn clear_trouble_codes(&self) -> Result<(), ObdError> {
        block_on(self.inner.clear_trouble_codes())
    }

    /// See [`crate::ObdClient::ecus_with_fault_codes`].
    pub fn ecus_with_fault_codes(&self) -> Vec<String> {
        self.inner.ecus_with_fault_codes()
    }

    /// Reads the values saved with a fault code: see [`crate::ObdClient::read_freeze_frame`].
    ///
    /// # Errors
    ///
    /// Those of [`crate::ObdClient::read_freeze_frame`].
    pub fn read_freeze_frame(&self, frame: u8) -> Result<Option<FreezeFrame>, ObdError> {
        block_on(self.inner.read_freeze_frame(frame))
    }

    /// Reads the check-engine light and the self-tests: see
    /// [`crate::ObdClient::read_readiness`].
    ///
    /// # Errors
    ///
    /// Those of [`crate::ObdClient::read_readiness`].
    pub fn read_readiness(&self) -> Result<Option<Readiness>, ObdError> {
        block_on(self.inner.read_readiness())
    }

    /// Reads the results of the self-tests in detail (mode 06): see
    /// [`crate::ObdClient::read_monitor_tests`].
    ///
    /// # Errors
    ///
    /// Those of [`crate::ObdClient::read_monitor_tests`].
    pub fn read_monitor_tests(&self) -> Result<Option<MonitorTests>, ObdError> {
        block_on(self.inner.read_monitor_tests())
    }

    /// The same, with `on_progress` told how far it is: see
    /// [`crate::ObdClient::read_monitor_tests_with`].
    ///
    /// # Errors
    ///
    /// Those of [`crate::ObdClient::read_monitor_tests`].
    pub fn read_monitor_tests_with(
        &self,
        on_progress: impl FnMut(usize, usize),
    ) -> Result<Option<MonitorTests>, ObdError> {
        block_on(self.inner.read_monitor_tests_with(on_progress))
    }

    /// Sends any request to all ECUs: see [`crate::ObdClient::request`].
    ///
    /// # Errors
    ///
    /// Those of [`crate::ObdClient::request`].
    pub fn request(&self, request: &[u8]) -> Result<Vec<EcuResponse>, ObdError> {
        block_on(self.inner.request(request))
    }

    /// The same with another time to wait: see [`crate::ObdClient::request_timeout`].
    ///
    /// # Errors
    ///
    /// Those of [`crate::ObdClient::request`].
    pub fn request_timeout(
        &self,
        request: &[u8],
        timeout: Duration,
    ) -> Result<Vec<EcuResponse>, ObdError> {
        block_on(self.inner.request_timeout(request, timeout))
    }

    /// One control module, at its own address: see [`crate::ObdClient::module`].
    pub fn module(&self, address: ModuleAddress) -> DiagnosticModule<'_> {
        DiagnosticModule {
            inner: self.inner.module(address),
        }
    }

    /// Whether requests to `address` can be sent in this car: see
    /// [`crate::ObdClient::can_reach`].
    pub fn can_reach(&self, address: ModuleAddress) -> bool {
        self.inner.can_reach(address)
    }

    /// Where the standard OBD-II ECUs are: see [`crate::ObdClient::obd_modules`].
    pub fn obd_modules(&self) -> Vec<ModuleAddress> {
        self.inner.obd_modules()
    }

    /// Finds out which modules answer, and reads what they have to say: see
    /// [`crate::ObdClient::scan_modules`].
    ///
    /// # Errors
    ///
    /// Those of [`crate::ObdClient::scan_modules`].
    pub fn scan_modules(&self, addresses: &[ModuleAddress]) -> Result<ModuleScan, ObdError> {
        block_on(self.inner.scan_modules(addresses))
    }

    /// The same, with `on_progress` told how far it is: see
    /// [`crate::ObdClient::scan_modules_with`].
    ///
    /// # Errors
    ///
    /// Those of [`crate::ObdClient::scan_modules`].
    pub fn scan_modules_with(
        &self,
        addresses: &[ModuleAddress],
        on_progress: impl FnMut(usize, usize),
    ) -> Result<ModuleScan, ObdError> {
        block_on(self.inner.scan_modules_with(addresses, on_progress))
    }

    /// Sends a command typed by a user: see [`crate::ObdClient::send_raw`]. Ask first if it
    /// changes something in the car: [`crate::ObdClient::is_write`] and
    /// [`crate::ObdClient::is_unknown`] tell.
    ///
    /// # Errors
    ///
    /// Those of [`crate::ObdClient::send_raw`].
    pub fn send_raw(&self, command: &str) -> Result<Vec<String>, ObdError> {
        block_on(self.inner.send_raw(command))
    }

    /// The same with another time to wait: see [`crate::ObdClient::send_raw_timeout`].
    ///
    /// # Errors
    ///
    /// Those of [`crate::ObdClient::send_raw`].
    pub fn send_raw_timeout(
        &self,
        command: &str,
        timeout: Duration,
    ) -> Result<Vec<String>, ObdError> {
        block_on(self.inner.send_raw_timeout(command, timeout))
    }

    /// Closes the link, which ends a wait in another thread: see
    /// [`crate::ObdClient::close`].
    pub fn close(&self) {
        self.inner.close();
    }
}

/// [`crate::DiagnosticModule`] with calls that wait for the adapter. Get one with
/// [`ObdClient::module`].
#[derive(Debug, Clone, Copy)]
pub struct DiagnosticModule<'a> {
    inner: crate::DiagnosticModule<'a>,
}

impl DiagnosticModule<'_> {
    /// Where the module is.
    pub fn address(&self) -> ModuleAddress {
        self.inner.address()
    }

    /// Sends any request: see [`crate::DiagnosticModule::request`].
    ///
    /// # Errors
    ///
    /// Those of [`crate::DiagnosticModule`].
    pub fn request(&self, request: &[u8]) -> Result<Vec<u8>, ObdError> {
        block_on(self.inner.request(request))
    }

    /// The same with another time to wait: see [`crate::DiagnosticModule::request_timeout`].
    ///
    /// # Errors
    ///
    /// Those of [`crate::DiagnosticModule`].
    pub fn request_timeout(&self, request: &[u8], timeout: Duration) -> Result<Vec<u8>, ObdError> {
        block_on(self.inner.request_timeout(request, timeout))
    }

    /// Switches the module to `session`: see [`crate::DiagnosticModule::start_session`].
    ///
    /// # Errors
    ///
    /// Those of [`crate::DiagnosticModule`].
    pub fn start_session(&self, session: UdsSession) -> Result<(), ObdError> {
        block_on(self.inner.start_session(session))
    }

    /// Keeps the module in its session: see [`crate::DiagnosticModule::tester_present`].
    ///
    /// # Errors
    ///
    /// Those of [`crate::DiagnosticModule`].
    pub fn tester_present(&self) -> Result<(), ObdError> {
        block_on(self.inner.tester_present())
    }

    /// Reads a data identifier: see [`crate::DiagnosticModule::read_identifier`].
    ///
    /// # Errors
    ///
    /// Those of [`crate::DiagnosticModule`].
    pub fn read_identifier(&self, identifier: u16) -> Result<Vec<u8>, ObdError> {
        block_on(self.inner.read_identifier(identifier))
    }

    /// Reads what the module says about itself: see
    /// [`crate::DiagnosticModule::read_identification`].
    ///
    /// # Errors
    ///
    /// Those of [`crate::DiagnosticModule::read_identification`].
    pub fn read_identification(&self) -> Result<ModuleIdentification, ObdError> {
        block_on(self.inner.read_identification())
    }

    /// Reads the fault codes that failed: see [`crate::DiagnosticModule::read_fault_codes`].
    ///
    /// # Errors
    ///
    /// Those of [`crate::DiagnosticModule`].
    pub fn read_fault_codes(&self) -> Result<Vec<UdsTroubleCode>, ObdError> {
        block_on(self.inner.read_fault_codes())
    }

    /// The same for other codes: see [`crate::DiagnosticModule::read_fault_codes_with`].
    ///
    /// # Errors
    ///
    /// Those of [`crate::DiagnosticModule`].
    pub fn read_fault_codes_with(&self, mask: u8) -> Result<Vec<UdsTroubleCode>, ObdError> {
        block_on(self.inner.read_fault_codes_with(mask))
    }

    /// Clears the fault codes, which changes something in the car: see
    /// [`crate::DiagnosticModule::clear_fault_codes`].
    ///
    /// # Errors
    ///
    /// Those of [`crate::DiagnosticModule::clear_fault_codes`].
    pub fn clear_fault_codes(&self) -> Result<(), ObdError> {
        block_on(self.inner.clear_fault_codes())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::thread;

    use super::*;
    use crate::test_support::{ScriptedTransport, echo, ms};

    #[test]
    fn commands_of_several_threads_wait_for_each_other() {
        // Panics if a command is written before the reply to the one before was read.
        let (transport, log) = ScriptedTransport::new(|command| echo(command, ms(20)));
        let elm = Arc::new(Elm327::new(transport.strict()));
        let threads: Vec<_> = (0..8)
            .map(|thread| {
                let elm = Arc::clone(&elm);
                thread::spawn(move || {
                    for i in 0..25 {
                        let command = format!("{thread}-{i}");
                        assert_eq!(elm.send(&command).unwrap(), [format!("{command}-reply")]);
                    }
                })
            })
            .collect();
        for thread in threads {
            thread.join().unwrap();
        }
        assert_eq!(log.sent().len(), 200);
    }

    #[test]
    fn it_is_the_same_driver() {
        let (transport, log) = ScriptedTransport::new(|command| match command {
            "SLOW" => echo(command, ms(2_000)),
            _ => echo(command, ms(20)),
        });
        let elm = Elm327::new(transport);
        let slow = elm.send_timeout("SLOW", ms(1_500));
        assert!(matches!(slow, Err(ObdError::Timeout { .. })));
        assert_eq!(elm.send("ATI").unwrap(), ["ATI-reply"]);
        elm.close();
        assert!(matches!(
            elm.send("ATI"),
            Err(ObdError::ConnectionLost { .. })
        ));
        assert_eq!(log.sent(), ["SLOW", "ATI"]);
    }
}
