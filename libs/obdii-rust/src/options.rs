use std::fmt;
use std::time::Duration;

/// OBD-II bus protocols.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ObdProtocol {
    /// The adapter tries each protocol in turn.
    Auto,
    /// SAE J1850 PWM.
    J1850Pwm,
    /// SAE J1850 VPW.
    J1850Vpw,
    /// ISO 9141-2.
    Iso9141,
    /// ISO 14230-4 KWP, 5 baud init.
    KwpSlowInit,
    /// ISO 14230-4 KWP, fast init.
    KwpFastInit,
    /// ISO 15765-4 CAN, 11 bit, 500 kbps: most cars from about 2008 on.
    Iso15765Can11Bit500,
    /// ISO 15765-4 CAN, 29 bit, 500 kbps.
    Iso15765Can29Bit500,
    /// ISO 15765-4 CAN, 11 bit, 250 kbps.
    Iso15765Can11Bit250,
    /// ISO 15765-4 CAN, 29 bit, 250 kbps.
    Iso15765Can29Bit250,
}

impl ObdProtocol {
    /// Its number on an ELM327 (`ATSPn`).
    pub(crate) fn elm_number(self) -> char {
        match self {
            Self::Auto => '0',
            Self::J1850Pwm => '1',
            Self::J1850Vpw => '2',
            Self::Iso9141 => '3',
            Self::KwpSlowInit => '4',
            Self::KwpFastInit => '5',
            Self::Iso15765Can11Bit500 => '6',
            Self::Iso15765Can29Bit500 => '7',
            Self::Iso15765Can11Bit250 => '8',
            Self::Iso15765Can29Bit250 => '9',
        }
    }
}

impl fmt::Display for ObdProtocol {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Auto => "automatic search",
            Self::J1850Pwm => "SAE J1850 PWM",
            Self::J1850Vpw => "SAE J1850 VPW",
            Self::Iso9141 => "ISO 9141-2",
            Self::KwpSlowInit => "ISO 14230-4 KWP (5 baud init)",
            Self::KwpFastInit => "ISO 14230-4 KWP (fast init)",
            Self::Iso15765Can11Bit500 => "ISO 15765-4 CAN (11 bit, 500 kbps)",
            Self::Iso15765Can29Bit500 => "ISO 15765-4 CAN (29 bit, 500 kbps)",
            Self::Iso15765Can11Bit250 => "ISO 15765-4 CAN (11 bit, 250 kbps)",
            Self::Iso15765Can29Bit250 => "ISO 15765-4 CAN (29 bit, 250 kbps)",
        })
    }
}

/// Settings for [`ObdClient`](crate::ObdClient).
///
/// ```
/// use std::time::Duration;
/// use obdii::ObdOptions;
///
/// let mut options = ObdOptions::default();
/// options.command_timeout = Duration::from_secs(8);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ObdOptions {
    /// Protocols tried in order when connecting. The default tries CAN 11-bit 500 kbps
    /// first, used by most cars from about 2008 on (selecting it directly is faster and
    /// more reliable with clone adapters than the search), then falls back to the
    /// adapter's automatic search.
    pub protocols: Vec<ObdProtocol>,
    /// Allows requests that change something in the car: clearing fault codes (mode 04), on-board
    /// tests (mode 08), and UDS writes, routines, resets and security access. Off by default, so
    /// that a program or its user can't do this by accident; without it, they fail with
    /// [`ObdError::WriteNotAllowed`](crate::ObdError::WriteNotAllowed). If you turn it on, ask the
    /// user before each one: [`ObdClient::is_write`](crate::ObdClient::is_write) tells which.
    pub allow_writes: bool,
    /// How long to wait for a reply to a normal request. An ECU can ask for more time.
    pub command_timeout: Duration,
    /// How long the adapter's automatic protocol search may take (it tries each protocol
    /// in turn).
    pub search_timeout: Duration,
}

impl Default for ObdOptions {
    fn default() -> Self {
        Self {
            protocols: vec![ObdProtocol::Iso15765Can11Bit500, ObdProtocol::Auto],
            allow_writes: false,
            command_timeout: Duration::from_secs(5),
            search_timeout: Duration::from_secs(20),
        }
    }
}
