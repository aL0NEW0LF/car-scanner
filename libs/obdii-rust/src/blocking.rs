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
use std::time::Duration;

use async_io::block_on;

use crate::{AdapterInfo, ConnectStep, ObdError, ObdOptions, ObdTransport, PidValue, TcpTransport};

/// [`TcpTransport::connect`], but waits for the connection.
///
/// # Errors
///
/// Those of [`TcpTransport::connect`].
pub fn connect_tcp(address: SocketAddr, timeout: Duration) -> io::Result<TcpTransport> {
    block_on(TcpTransport::connect(address, timeout))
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

    /// The battery voltage at the OBD port: see [`crate::ObdClient::read_battery_voltage`].
    ///
    /// # Errors
    ///
    /// Those of [`crate::ObdClient::read_battery_voltage`].
    pub fn read_battery_voltage(&self) -> Result<Option<f64>, ObdError> {
        block_on(self.inner.read_battery_voltage())
    }

    /// Closes the link, which ends a wait in another thread: see
    /// [`crate::ObdClient::close`].
    pub fn close(&self) {
        self.inner.close();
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
