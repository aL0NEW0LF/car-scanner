use std::error::Error;
use std::fmt;
use std::io;

use crate::frame_parser::Bus;
use crate::{MissingAnswer, ModuleAddress, ObdProtocol};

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
    /// The command or request can't be sent, whatever the options. Nothing was sent.
    InvalidCommand {
        /// What was refused.
        command: String,
        /// Why, in English.
        reason: &'static str,
    },
    /// The command can change something in the car, and
    /// [`ObdOptions::allow_writes`](crate::ObdOptions::allow_writes) isn't set. Nothing was sent.
    WriteNotAllowed {
        /// The command or request.
        command: String,
    },
    /// The adapter answered `NO DATA`: no ECU replied while it waited, because the car
    /// doesn't have what was asked for, or the ignition is off. An ECU may still have
    /// carried the request out, and answered too late.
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
    /// [`ObdClient::clear_trouble_codes`](crate::ObdClient::clear_trouble_codes) didn't reach
    /// every ECU that keeps fault codes.
    IncompleteClear {
        /// The addresses of those that confirmed it. If there are none, at least one refused
        /// while the answer of another got lost.
        cleared: Vec<String>,
        /// Those that refused, or may not have done it.
        missing: Vec<MissingAnswer>,
    },
    /// The adapter doesn't know a command that only some kinds of [`ModuleAddress`] need,
    /// for example `ATCEA` for extended addresses. The request wasn't sent. Modules at
    /// other kinds of address can still answer.
    UnsupportedAddress {
        /// Where the module is.
        address: ModuleAddress,
        /// The adapter command.
        command: String,
        /// The adapter's lines, separated by " / ".
        reply: String,
    },
    /// The address is for another kind of bus than this car has: 11-bit addresses need
    /// 11-bit CAN, and 29-bit ones 29-bit CAN. Nothing was sent.
    WrongBus {
        /// Where the module would be.
        address: ModuleAddress,
    },
    /// Only the start of a module's reply arrived. The rest needs a flow control message,
    /// which isn't sent to this module (see
    /// [`DiagnosticModule`](crate::DiagnosticModule)), or which the adapter can't send as
    /// it is needed here.
    LongReply {
        /// The request.
        command: String,
        /// The adapter's lines, separated by " / ".
        reply: String,
    },
    /// The adapter works, but no ECU gave a usable answer on any protocol tried.
    /// Usually the ignition is off.
    EcuNotResponding {
        /// Every attempt made, in order, to tell a silent car from a bus that failed to
        /// initialise. A protocol is tried more than once.
        attempts: Vec<ProtocolAttempt>,
    },
    /// The client didn't send what the recorded one did, so a
    /// [`ReplayTransport`](crate::ReplayTransport) can't go on: the requests have changed since
    /// then, or the recording ends here.
    ReplayMismatch {
        /// What was sent, and what the recording has instead.
        problem: String,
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

    /// Whether no other request can work after this error, so that there is no point in going on
    /// without the answer to this one.
    pub(crate) fn is_fatal(&self) -> bool {
        matches!(
            self,
            Self::ConnectionLost { .. } | Self::ReplayMismatch { .. }
        )
    }

    /// Whether the adapter refused a setting (`AT…`). Without those that point it at a module,
    /// nothing can be asked there.
    pub(crate) fn is_refused_setting(&self) -> bool {
        matches!(self, Self::Adapter { command, .. } if command.starts_with("AT"))
    }
}

impl fmt::Display for ObdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            // The cause is left to `source`, as error reporters print it too.
            Self::ConnectionLost { .. } => f.write_str("the connection to the adapter was lost"),
            Self::Timeout { command } => write!(f, "no complete reply to {command} in time"),
            Self::InvalidCommand { command, reason } => {
                write!(f, "{command:?} can't be sent: {reason}")
            }
            Self::WriteNotAllowed { command } => write!(
                f,
                "{command} can change something in the car; set ObdOptions::allow_writes to send it"
            ),
            Self::NoData { command } => write!(f, "NO DATA for {command}"),
            Self::Adapter { command, reply } => write!(f, "{command}: {reply}"),
            Self::UnsupportedAddress {
                address,
                command,
                reply,
            } => write!(
                f,
                "the adapter can't reach a module at {address}: {command}: {reply}"
            ),
            Self::WrongBus { address } => {
                let bits = if address.bus() == Bus::Can11 { 11 } else { 29 };
                write!(
                    f,
                    "{address} needs {bits}-bit CAN, and this car uses another protocol"
                )
            }
            Self::LongReply { command, reply } => {
                write!(f, "{command}: only the start of a long reply: {reply}")
            }
            Self::NegativeResponse { service, code } => {
                let reason = describe_refusal(*code);
                write!(
                    f,
                    "the ECU refused service {service:02X}: {reason} ({code:02X})"
                )
            }
            Self::IncompleteClear { cleared, missing } => {
                let or_unknown = |ecu: &str| match ecu {
                    "" => "an unknown ECU".to_owned(),
                    ecu => ecu.to_owned(),
                };
                let cleared: Vec<_> = cleared.iter().map(|ecu| or_unknown(ecu)).collect();
                let cleared = if cleared.is_empty() {
                    "none".to_owned()
                } else {
                    cleared.join(", ")
                };
                let missing: Vec<_> = (missing.iter())
                    .map(|answer| format!("{} ({})", or_unknown(&answer.ecu), answer.reason))
                    .collect();
                write!(
                    f,
                    "fault codes cleared by {cleared}, not confirmed by {}",
                    missing.join(", ")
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
            Self::ReplayMismatch { problem } => write!(f, "not as recorded: {problem}"),
            Self::UnknownPid { pid } => write!(f, "no decoder for PID {pid:02X}"),
        }
    }
}

pub(crate) fn describe_refusal(code: u8) -> &'static str {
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
    use crate::MissingReason;

    #[test]
    fn who_did_not_clear_is_told() {
        let missing = |ecu: &str, reason| MissingAnswer::new(ecu, 0x04, reason);
        let error = |cleared: &[&str], missing: &[MissingAnswer]| {
            let cleared = cleared.iter().map(|&ecu| ecu.to_owned()).collect();
            let missing = missing.to_vec();
            ObdError::IncompleteClear { cleared, missing }.to_string()
        };
        assert_eq!(
            error(
                &["7E8", "7EA"],
                &[
                    missing("7E9", MissingReason::NoAnswer),
                    missing("7EB", MissingReason::Refused { code: 0x22 })
                ]
            ),
            "fault codes cleared by 7E8, 7EA, not confirmed by 7E9 (no answer), \
             7EB (refused: conditions not correct (22))"
        );
        assert_eq!(
            error(&[], &[missing("", MissingReason::Damaged)]),
            "fault codes cleared by none, not confirmed by an unknown ECU (damaged answer)"
        );
    }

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
