//! The library for programs without async code: the same things, with calls that wait.
//!
//! ```no_run
//! use std::time::Duration;
//! use obdii::{TcpTransport, blocking};
//!
//! let timeout = Duration::from_secs(5);
//! let transport = blocking::connect_tcp(TcpTransport::DEFAULT_ADDRESS, timeout)?;
//! let elm = blocking::Elm327::new(transport);
//! println!("{:?}", elm.send("ATI")?); // ["ELM327 v1.5"]
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! In an app with a user interface, call these from a background thread. Don't call them
//! from async code: they would hold up its runtime.

use std::io;
use std::net::SocketAddr;
use std::time::Duration;

use async_io::block_on;

use crate::{ObdError, ObdTransport, TcpTransport};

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
