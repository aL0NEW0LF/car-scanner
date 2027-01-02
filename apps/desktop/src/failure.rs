//! Why a connection or a request failed, in the user's words, and what to do about it. The texts are those of the
//! Android app (`FailureReasons.kt`), where they apply to a computer.

use std::io::{self, ErrorKind};

use obdii::{MissingReason, ObdError, ObdProtocol, ProtocolAttempt};

use crate::adapter::Adapter;
use crate::t;
use crate::words::Text;

/// What can end an attempt to connect.
#[derive(Debug)]
pub enum ConnectError {
    /// The link to the adapter couldn't be opened.
    Link(io::Error),
    /// The adapter is there, but something else went wrong.
    Obd(ObdError),
}

impl ConnectError {
    pub fn message(&self, adapter: &Adapter) -> Text {
        match self {
            Self::Link(error) => link_failed(adapter, error),
            Self::Obd(ObdError::EcuNotResponding { attempts }) => car_not_reached(attempts),
            Self::Obd(ObdError::ConnectionLost { .. }) => unreachable(adapter),
            Self::Obd(ObdError::Timeout { .. }) => t!(
                "{adapter} doesn't answer. Check that it is the OBD adapter, unplug it, plug it back in and retry. \
                 If it keeps happening, try another adapter.",
                adapter = adapter.name()
            ),
            Self::Obd(error) => t!("Connection failed: {reason}.", reason = reason(error)),
        }
    }

    /// As part of a sentence, while the app connects again by itself.
    pub fn short(&self) -> Text {
        match self {
            Self::Link(error) => match error.kind() {
                ErrorKind::ResourceBusy => t!("the port is still busy with the last connection"),
                // On Linux it is about the user's rights, as the exclusive use has its own error.
                ErrorKind::PermissionDenied if !cfg!(target_os = "linux") => {
                    t!("another program is using the port")
                }
                _ => t!("the adapter can't be reached"),
            },
            Self::Obd(ObdError::ConnectionLost { .. }) => t!("the connection dropped again"),
            Self::Obd(ObdError::Timeout { .. }) => t!("the adapter doesn't answer"),
            Self::Obd(ObdError::EcuNotResponding { attempts }) => {
                if car_is_silent(attempts) {
                    return t!("the car didn't answer (ignition off?)");
                }
                let mut reasons: Vec<Text> = Vec::new();
                let heard = attempts.iter().filter(|a| !nothing_answered(&a.error));
                for reason in heard.map(|attempt| reason(&attempt.error)) {
                    if !reasons.contains(&reason) {
                        reasons.push(reason);
                    }
                }
                Text::joined(reasons, ", ")
            }
            Self::Obd(error) => reason(error),
        }
    }
}

fn unreachable(adapter: &Adapter) -> Text {
    t!(
        "Couldn't connect to {adapter}. Check that it is plugged in, the ignition is ON, and no other device or app is \
         connected to it.",
        adapter = adapter.name()
    )
}

fn link_failed(adapter: &Adapter, error: &io::Error) -> Text {
    let name = adapter.name();
    match adapter {
        Adapter::Wifi { .. } => t!(
            "No adapter answered at {name}. Check that this computer is on the adapter's Wi-Fi network, the adapter \
             is plugged in with the ignition ON, no other app is connected to it, and the address (usually \
             192.168.0.10:35000).",
            name
        ),
        Adapter::Serial { .. } => match error.kind() {
            ErrorKind::NotFound => {
                t!(
                    "There is no port {name} any more. Plug the adapter in and refresh the list.",
                    name
                )
            }
            ErrorKind::PermissionDenied if cfg!(target_os = "linux") => t!(
                "You aren't allowed to use {name}. Add your user to the group for serial ports, mostly \"dialout\", \
                 then sign out and in again.",
                name
            ),
            ErrorKind::PermissionDenied => {
                t!("Another program is using {name}. Close it and retry.", name)
            }
            ErrorKind::ResourceBusy => {
                t!(
                    "{name} is still busy with the last connection. Wait a few seconds and retry.",
                    name
                )
            }
            _ => unreachable(adapter),
        },
        Adapter::Demo(_) => unreachable(adapter),
    }
}

/// The adapter works, but the car couldn't be reached.
fn car_not_reached(attempts: &[ProtocolAttempt]) -> Text {
    if car_is_silent(attempts) {
        return t!(
            "The adapter works, but the car didn't answer. Turn the ignition ON (or start the engine) and retry."
        );
    }
    if attempts
        .iter()
        .all(|attempt| matches!(attempt.error, ObdError::Timeout { .. }))
    {
        return t!(
            "The adapter answers, but it didn't finish its replies when asked to reach the car. Unplug it, plug it \
             back in and retry. If it keeps happening, try another adapter."
        );
    }
    // A protocol is tried more than once, usually with the same result.
    let mut tried: Vec<Text> = Vec::new();
    for attempt in attempts {
        let protocol = match attempt.protocol {
            ObdProtocol::Auto => t!("automatic search"),
            protocol => Text::raw(protocol.to_string()),
        };
        let text = t!(
            "{protocol}: {reason}",
            protocol,
            reason = reason(&attempt.error)
        );
        if !tried.contains(&text) {
            tried.push(text);
        }
    }
    t!(
        "The adapter works, but it couldn't reach the car. Turn the ignition ON (or start the engine) and retry. What \
         was tried: {attempts}.",
        attempts = Text::joined(tried, "; ")
    )
}

/// The adapter did its job and heard nothing. `UNABLE TO CONNECT` is how the automatic search says
/// so, and what a car with the ignition off usually gives.
fn nothing_answered(error: &ObdError) -> bool {
    match error {
        ObdError::NoData { .. } => true,
        ObdError::Adapter { reply, .. } => reply.contains("UNABLE TO CONNECT"),
        _ => false,
    }
}

/// On a connection where the car has answered before: it probably fell asleep. With the ignition off,
/// no module is awake to acknowledge a CAN frame or to answer the start of a K-line connection, and
/// the adapter says so in these words.
pub fn car_may_be_asleep(error: &ObdError) -> bool {
    let nobody_there = |reply: &str| {
        let bus_init = reply.split_once("BUS INIT:");
        reply.contains("CAN ERROR") || bus_init.is_some_and(|(_, rest)| rest.contains("ERROR"))
    };
    nothing_answered(error)
        || matches!(error, ObdError::Adapter { reply, .. } if nobody_there(reply))
}

/// The car said that its answer would take longer (`7F xx 78`, "response pending"), and nothing else
/// came. Many clones stop listening then, also those that claim to be a version that waits.
fn answer_never_came(command: &str, reply: &str) -> bool {
    let Some(service) = command.get(..2) else {
        return false;
    };
    let pending = format!("7F{service}78");
    reply
        .split(" / ")
        .all(|line| line.replace(' ', "").contains(&pending))
}

/// Whether every attempt fits a car that is asleep. With the ignition off, no module is awake to
/// acknowledge a frame, which the adapter may report as `CAN ERROR` on a fixed protocol. That only
/// counts as silence if the automatic search heard nothing either.
fn car_is_silent(attempts: &[ProtocolAttempt]) -> bool {
    let search_heard_nothing = attempts
        .iter()
        .any(|attempt| attempt.protocol == ObdProtocol::Auto && nothing_answered(&attempt.error));
    attempts.iter().all(|attempt| {
        nothing_answered(&attempt.error)
            || (search_heard_nothing
                && matches!(&attempt.error, ObdError::Adapter { reply, .. } if reply.contains("CAN ERROR")))
    })
}

/// Why one request failed, as part of a sentence. The adapter's own words are kept as they are.
pub fn reason(error: &ObdError) -> Text {
    match error {
        ObdError::NoData { .. } => t!("no answer"),
        ObdError::Timeout { .. } => t!("the adapter didn't finish its reply"),
        // The library's words, not the adapter's.
        ObdError::Adapter { reply, .. } if reply == "(empty reply)" => {
            t!("the adapter sent an empty reply")
        }
        ObdError::Adapter { command, reply } if answer_never_came(command, reply) => {
            t!("the car asked for more time, but its answer never came")
        }
        ObdError::Adapter { reply, .. } => {
            let reply = reply.strip_prefix("unexpected reply: ").unwrap_or(reply);
            t!("the adapter replied \"{reply}\"", reply)
        }
        ObdError::NegativeResponse { code, .. } => refused(MissingReason::Refused { code: *code }),
        ObdError::ConnectionLost { .. } => t!("the connection to the adapter was lost"),
        error => Text::raw(error.to_string()),
    }
}

/// "refused: conditions not correct (22)", in the library's words.
pub fn refused(reason: MissingReason) -> Text {
    match refusal(reason) {
        Some((reason, code)) => t!("refused: {reason} ({code})", reason, code),
        None => Text::raw(reason.to_string()),
    }
}

/// Why it was refused, and the code that says it. `None` if it wasn't.
pub fn refusal(reason: MissingReason) -> Option<(Text, String)> {
    let english = reason.to_string();
    let (reason, code) = english.strip_prefix("refused: ")?.rsplit_once(" (")?;
    Some((Text::known(reason), code.trim_end_matches(')').to_owned()))
}

#[cfg(test)]
mod tests {
    use std::io::{Error, ErrorKind};

    use obdii::simulator::DemoScenario;
    use obdii::{ObdError, ObdProtocol, ProtocolAttempt};

    use super::{ConnectError, car_may_be_asleep, car_not_reached, reason};
    use crate::adapter::Adapter;

    fn adapter_error(reply: &str) -> ObdError {
        ObdError::Adapter {
            command: "0100".into(),
            reply: reply.into(),
        }
    }

    fn attempts(errors: [(ObdProtocol, ObdError); 2]) -> Vec<ProtocolAttempt> {
        errors
            .into_iter()
            .map(|(protocol, error)| ProtocolAttempt { protocol, error })
            .collect()
    }

    const CAN: ObdProtocol = ObdProtocol::Iso15765Can11Bit500;

    #[test]
    fn a_sleeping_car_is_about_the_ignition() {
        let text = car_not_reached(&attempts([
            (CAN, adapter_error("CAN ERROR")),
            (ObdProtocol::Auto, adapter_error("UNABLE TO CONNECT")),
        ]));
        assert!(text.contains("the car didn't answer"), "{text}");
        assert!(!text.contains("CAN ERROR"), "{text}");
    }

    #[test]
    fn a_bus_error_alone_is_told_as_it_is() {
        let text = car_not_reached(&attempts([
            (CAN, adapter_error("CAN ERROR")),
            (ObdProtocol::Auto, adapter_error("BUS INIT: ...ERROR")),
        ]));
        assert!(
            text.contains("(11 bit, 500 kbps): the adapter replied \"CAN ERROR\""),
            "{text}"
        );
        assert!(text.contains("automatic search: "), "{text}");
    }

    #[test]
    fn an_adapter_that_hangs_isn_t_about_the_car() {
        let hangs = || ObdError::Timeout {
            command: "0100".into(),
        };
        let text = car_not_reached(&attempts([(CAN, hangs()), (ObdProtocol::Auto, hangs())]));
        assert!(text.contains("didn't finish its replies"), "{text}");
    }

    #[test]
    fn a_car_that_answered_before_may_be_asleep() {
        let asleep = |reply: &str| car_may_be_asleep(&adapter_error(reply));
        assert!(asleep("CAN ERROR"));
        assert!(asleep("UNABLE TO CONNECT"));
        assert!(asleep("BUS INIT: ...ERROR"));
        assert!(!asleep("BUFFER FULL"));
        assert!(!asleep("?"));
        assert!(car_may_be_asleep(&ObdError::NoData {
            command: "03".into()
        }));
    }

    #[test]
    fn an_answer_that_was_announced_but_never_came_is_not_garbage() {
        let text = reason(&adapter_error("7E8 03 7F 01 78"));
        assert!(text.contains("asked for more time"), "{text}");
        let text = reason(&adapter_error("7E8037F0178 / BUFFER FULL"));
        assert!(text.contains("the adapter replied"), "{text}");
    }

    #[test]
    fn says_what_is_wrong_with_a_port() {
        let port = Adapter::Serial {
            port: "COM5".into(),
            baud_rate: 38_400,
        };
        let text = |kind: ErrorKind| ConnectError::Link(Error::from(kind)).message(&port);
        assert!(text(ErrorKind::NotFound).contains("no port COM5"));
        assert!(text(ErrorKind::ResourceBusy).contains("still busy"));
        assert!(text(ErrorKind::TimedOut).contains("plugged in"));
    }

    #[test]
    fn a_failed_attempt_to_reconnect_is_told_in_a_few_words() {
        let not_reached = |errors| {
            let attempts = attempts(errors);
            ConnectError::Obd(ObdError::EcuNotResponding { attempts }).short()
        };
        let asleep = [
            (CAN, adapter_error("CAN ERROR")),
            (ObdProtocol::Auto, adapter_error("UNABLE TO CONNECT")),
        ];
        assert_eq!(not_reached(asleep), "the car didn't answer (ignition off?)");
        let same = [
            (CAN, adapter_error("CAN ERROR")),
            (ObdProtocol::Auto, adapter_error("CAN ERROR")),
        ];
        assert_eq!(not_reached(same), "the adapter replied \"CAN ERROR\"");
        let short = |kind: ErrorKind| ConnectError::Link(Error::from(kind)).short();
        assert_eq!(short(ErrorKind::TimedOut), "the adapter can't be reached");
        assert!(short(ErrorKind::ResourceBusy).contains("still busy"));
        let lost = ConnectError::Obd(ObdError::ConnectionLost { cause: None });
        assert_eq!(lost.short(), "the connection dropped again");
    }

    #[test]
    fn a_link_that_drops_while_connecting_couldn_t_be_reached() {
        let lost = ConnectError::Obd(ObdError::ConnectionLost { cause: None });
        let text = lost.message(&Adapter::Demo(DemoScenario::IbizaRunning));
        assert!(text.starts_with("Couldn't connect to Demo"), "{text}");
    }
}
