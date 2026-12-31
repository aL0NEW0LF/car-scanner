use std::error::Error;
use std::fmt;
use std::io;

use crate::ObdProtocol;

/// Every error reported by this library.
///
/// More kinds will come, so a `match` needs a `_` arm.
#[derive(Debug)]
#[non_exhaustive]
pub enum ObdError {
    /// The link to the adapter is gone: Bluetooth dropped, adapter unplugged,
    /// connection closed.
    ConnectionLost {
        /// What the operating system said, if it was an error there.
        cause: Option<io::Error>,
    },
    /// The adapter didn't finish its reply (no `>` prompt) in time.
    Timeout {
        /// The command it was the reply to.
        command: String,
    },
    /// The command can't be sent as it is: it holds a line break, so it would be
    /// more than one command. Nothing was sent.
    InvalidCommand {
        /// The command that was refused.
        command: String,
    },
    /// The adapter answered `NO DATA`: no ECU replied while it waited, because the car
    /// doesn't have what was asked for, or the ignition is off.
    NoData {
        /// The request.
        command: String,
    },
    /// The adapter reported an error instead of data (`CAN ERROR`, `BUS INIT:
    /// ...ERROR`, `?`, `STOPPED`…), or the reply couldn't be understood.
    Adapter {
        /// The command or request.
        command: String,
        /// The adapter's lines, separated by " / ".
        reply: String,
    },
    /// The ECU refused the request with a negative response (`7F <service> <code>`).
    NegativeResponse {
        /// The service that was asked for, e.g. 0x01.
        service: u8,
        /// Why it was refused, e.g. 0x11 for "service not supported".
        code: u8,
    },
    /// The adapter works, but no ECU gave a usable answer on any protocol tried.
    /// Usually the ignition is off.
    EcuNotResponding {
        /// Every attempt made, in order, to tell a silent car from a bus that failed to
        /// initialise. A protocol is tried more than once.
        attempts: Vec<ProtocolAttempt>,
    },
    /// This library doesn't know how to decode this value. Nothing was sent.
    UnknownPid {
        /// The mode 01 PID that was asked for.
        pid: u8,
    },
}

/// One attempt to reach the car while connecting: the protocol, and why it failed.
#[derive(Debug)]
pub struct ProtocolAttempt {
    /// The protocol selected.
    pub protocol: ObdProtocol,
    /// For example [`ObdError::NoData`] (no ECU replied), [`ObdError::Adapter`] (`BUS
    /// INIT: ...ERROR`, `UNABLE TO CONNECT`…) or [`ObdError::Timeout`] (the adapter
    /// itself didn't finish its reply).
    pub error: ObdError,
}

impl ObdError {
    pub(crate) fn closed() -> Self {
        Self::ConnectionLost { cause: None }
    }

    /// Whether to go on after an error of one request among several.
    pub(crate) fn is_connection_lost(&self) -> bool {
        matches!(self, Self::ConnectionLost { .. })
    }
}

impl fmt::Display for ObdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            // The cause is left to `source`, as error reporters print it too.
            Self::ConnectionLost { .. } => f.write_str("the connection to the adapter was lost"),
            Self::Timeout { command } => write!(f, "no complete reply to {command} in time"),
            Self::InvalidCommand { command } => {
                write!(f, "not one single command: {command:?}")
            }
            Self::NoData { command } => write!(f, "NO DATA for {command}"),
            Self::Adapter { command, reply } => write!(f, "{command}: {reply}"),
            Self::NegativeResponse { service, code } => {
                let reason = describe_refusal(*code);
                write!(
                    f,
                    "the ECU refused service {service:02X}: {reason} ({code:02X})"
                )
            }
            Self::EcuNotResponding { attempts } => {
                f.write_str("the adapter answered but no ECU did; is the ignition on?")?;
                // A protocol is tried twice, mostly with the same result.
                let mut reasons: Vec<String> = Vec::new();
                for ProtocolAttempt { protocol, error } in attempts {
                    let reason = format!("{protocol}: {error}");
                    if !reasons.contains(&reason) {
                        reasons.push(reason);
                    }
                }
                if reasons.is_empty() {
                    Ok(())
                } else {
                    write!(f, " ({})", reasons.join("; "))
                }
            }
            Self::UnknownPid { pid } => write!(f, "no decoder for PID {pid:02X}"),
        }
    }
}

fn describe_refusal(code: u8) -> &'static str {
    match code {
        0x10 => "general reject",
        0x11 => "service not supported",
        0x12 => "sub-function not supported",
        0x13 => "wrong message length or format",
        0x14 => "response too long",
        0x21 => "busy, repeat request",
        0x22 => "conditions not correct",
        0x24 => "request sequence error",
        0x31 => "request out of range",
        0x33 => "security access denied",
        0x7E => "sub-function not supported in active session",
        0x7F => "service not supported in active session",
        _ => "negative response",
    }
}

impl Error for ObdError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::ConnectionLost { cause } => cause.as_ref().map(|cause| cause as _),
            _ => None,
        }
    }
}

/// A failed read or write means that the link is gone.
impl From<io::Error> for ObdError {
    fn from(cause: io::Error) -> Self {
        Self::ConnectionLost { cause: Some(cause) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_silent_car_says_what_was_tried() {
        let attempt = |protocol, reply: &str| ProtocolAttempt {
            protocol,
            error: ObdError::Adapter {
                command: "0100".into(),
                reply: reply.into(),
            },
        };
        let can = ObdProtocol::Iso15765Can11Bit500;
        let error = ObdError::EcuNotResponding {
            attempts: vec![
                attempt(can, "CAN ERROR"),
                attempt(can, "CAN ERROR"),
                attempt(ObdProtocol::Auto, "UNABLE TO CONNECT"),
            ],
        };
        assert_eq!(
            error.to_string(),
            "the adapter answered but no ECU did; is the ignition on? \
             (ISO 15765-4 CAN (11 bit, 500 kbps): 0100: CAN ERROR; \
             automatic search: 0100: UNABLE TO CONNECT)"
        );
    }

    #[test]
    fn a_refusal_is_put_into_words() {
        let error = ObdError::NegativeResponse {
            service: 0x0A,
            code: 0x11,
        };
        assert_eq!(
            error.to_string(),
            "the ECU refused service 0A: service not supported (11)"
        );
    }
}
