//! OBD-II for ELM327-compatible adapters (USB, Bluetooth, Wi-Fi), built for the
//! quirks of cheap clone adapters.
//!
//! **Work in progress.** So far there is the driver, [`Elm327`], which sends one
//! command at a time and returns the adapter's reply lines, a transport for Wi-Fi
//! adapters, [`TcpTransport`], and a [`simulator`] to try them without a car. The
//! client that reads values and fault codes comes next. See the
//! [repository](https://github.com/aL0NEW0LF/car-scanner) for the plan.
//!
//! ```no_run
//! use std::time::Duration;
//! use obdii::{Elm327, TcpTransport};
//!
//! # async fn example() -> Result<(), Box<dyn std::error::Error>> {
//! let timeout = Duration::from_secs(5);
//! let transport = TcpTransport::connect(TcpTransport::DEFAULT_ADDRESS, timeout).await?;
//! let elm = Elm327::new(transport);
//! println!("{:?}", elm.send("ATI").await?); // ["ELM327 v1.5"]
//! println!("{:?}", elm.send("010C").await?); // engine speed, as the car sent it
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
//! In a program without async code, use [`blocking`], which has the same driver with
//! calls that wait.
//!
//! # Safety for the car
//!
//! [`Elm327`] sends whatever it is given, also commands that change something in
//! the car, such as `04`, which clears the fault codes. Ask the user first.

pub mod blocking;
mod dtc;
mod elm327;
mod error;
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "used by the client, which isn't ported yet")
)]
mod frame_parser;
mod hex;
pub mod simulator;
mod stream;
mod tcp;
#[cfg(test)]
mod test_support;
mod transport;

pub use elm327::Elm327;
pub use error::ObdError;
pub use stream::StreamTransport;
pub use tcp::TcpTransport;
pub use transport::ObdTransport;
