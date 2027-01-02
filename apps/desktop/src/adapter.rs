//! The adapters that the user can connect to.

use std::io;
use std::net::ToSocketAddrs;
use std::path::PathBuf;
use std::time::Duration;

use obdii::simulator::{DemoScenario, SimulatedElm327};
use obdii::{ObdTransport, SerialTransport, TcpTransport};

use crate::words::Text;

/// A system can need 20 seconds to find out that a Bluetooth adapter isn't there.
const SERIAL_TIMEOUT: Duration = Duration::from_secs(20);
const WIFI_TIMEOUT: Duration = Duration::from_secs(5);

/// Where nearly all Wi-Fi adapters are.
pub const DEFAULT_WIFI_ADDRESS: &str = "192.168.0.10:35000";
const DEFAULT_WIFI_PORT: u16 = 35000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Adapter {
    /// A simulated adapter and car.
    Demo(DemoScenario),
    /// USB, or Bluetooth Classic: both are serial ports on a computer.
    Serial {
        port: PathBuf,
        baud_rate: u32,
    },
    Wifi {
        host: String,
        port: u16,
    },
}

impl Adapter {
    /// An adapter at the address that the user typed, `None` if it can't be one. The port may be
    /// left out.
    pub fn at_address(text: &str) -> Option<Self> {
        let text = text.trim();
        let (host, port) = match text.rsplit_once(':') {
            Some((host, port)) => (host, port.parse().ok().filter(|port| *port != 0)?),
            None => (text, DEFAULT_WIFI_PORT),
        };
        let is_name = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_');
        if host.is_empty() || !host.chars().all(is_name) {
            return None;
        }
        Some(Self::Wifi {
            host: host.to_owned(),
            port,
        })
    }

    pub fn name(&self) -> Text {
        match self {
            Self::Demo(scenario) => Text::known(scenario.display_name()),
            Self::Serial { port, .. } => Text::raw(port.display().to_string()),
            Self::Wifi { host, port } => Text::raw(format!("{host}:{port}")),
        }
    }

    /// Opens the link to the adapter, without saying anything to it yet. Finding the address of a
    /// name can block: run it in the background.
    pub async fn open(&self) -> io::Result<Box<dyn ObdTransport>> {
        Ok(match self {
            Self::Demo(scenario) => Box::new(simulated(*scenario)),
            Self::Serial { port, baud_rate } => {
                Box::new(SerialTransport::open(port, *baud_rate, SERIAL_TIMEOUT).await?)
            }
            Self::Wifi { host, port } => {
                let address = (host.as_str(), *port).to_socket_addrs()?.next();
                let address = address.ok_or(io::ErrorKind::NotFound)?;
                Box::new(TcpTransport::connect(address, WIFI_TIMEOUT).await?)
            }
        })
    }
}

/// The serial ports of this computer.
#[cfg(not(test))]
pub fn serial_ports() -> io::Result<Vec<PathBuf>> {
    SerialTransport::ports()
}

/// In tests, the same on every computer: some have dozens, which push the rest of the page away.
#[cfg(test)]
pub fn serial_ports() -> io::Result<Vec<PathBuf>> {
    Ok(vec!["COM5".into()])
}

#[cfg(not(test))]
fn simulated(scenario: DemoScenario) -> SimulatedElm327 {
    SimulatedElm327::new(scenario)
}

/// In tests, the simulated seconds pass at once.
#[cfg(test)]
fn simulated(scenario: DemoScenario) -> SimulatedElm327 {
    SimulatedElm327::new(scenario).with_time(obdii::simulator::SimulatedTime::new())
}

#[cfg(test)]
mod tests {
    use super::{Adapter, DEFAULT_WIFI_ADDRESS};

    fn wifi(host: &str, port: u16) -> Option<Adapter> {
        let host = host.to_owned();
        Some(Adapter::Wifi { host, port })
    }

    #[test]
    fn reads_what_was_typed_as_an_address() {
        assert_eq!(
            Adapter::at_address(DEFAULT_WIFI_ADDRESS),
            wifi("192.168.0.10", 35000)
        );
        assert_eq!(
            Adapter::at_address(" 192.168.4.1 "),
            wifi("192.168.4.1", 35000)
        );
        assert_eq!(Adapter::at_address("localhost:23"), wifi("localhost", 23));
    }

    #[test]
    fn refuses_what_is_no_address() {
        for text in [
            "",
            "  ",
            ":35000",
            "host:",
            "host:0",
            "host:70000",
            "a b",
            "http://host",
            "::1",
        ] {
            assert_eq!(Adapter::at_address(text), None, "{text:?}");
        }
    }
}
