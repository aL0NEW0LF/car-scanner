//! Commands that the user types, for the adapter or the car, and what came back (`ConsoleActions.kt`). The
//! scanner sends them, see `scanner/console.rs`.

mod clearing;
mod settings;

use gpui_kit::Task;
use obdii::{ObdClient, ObdError};

use crate::codes::Ending;
use crate::failure::reason;
use crate::t;
use crate::words::Text;
pub use clearing::CommandClear;
use clearing::{ClearingCommand, clear_from_reply};
use settings::Settings;

/// The oldest lines go first.
const MOST_LINES: usize = 500;

/// What was typed since the app connected to this car, and the answers. Like the fault codes, it can be
/// looked at after the connection.
#[derive(Default)]
pub struct Console {
    pub lines: Vec<Line>,
    /// The command that the user is asked about. Only the connection that it was asked on may send it.
    pub asking: Option<Question>,
    sending: Option<Sending>,
    settings: Settings,
    said: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub kind: LineKind,
    pub text: Text,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    Sent,
    /// What the adapter or the car said, as it is.
    Reply,
    /// What the app says about it.
    Problem,
}

/// Whether to send a command that changes something in the car, or may.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    pub command: String,
    /// Where it goes, as a sentence, if the command itself doesn't say so.
    destination: Option<Text>,
    /// Whether the app knows that it changes something, as opposed to knowing nothing about it.
    is_known: bool,
}

impl Question {
    pub fn text(&self) -> Text {
        let command = &self.command;
        let what = if self.is_known {
            t!(
                "{command} can change something in the car, such as its fault codes or its settings. Only send it if \
                 you know what it does.",
                command
            )
        } else {
            t!(
                "The app doesn't know what {command} does: it may change something in the car. Only send it if you \
                 know.",
                command
            )
        };
        match &self.destination {
            Some(destination) => what.then(destination.clone()),
            None => what,
        }
    }
}

struct Sending {
    command: String,
    /// Dropping it ends it.
    _task: Task<()>,
}

/// What to do with a command that the user wants to send.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Send,
    /// Only once the user has confirmed it: see [`Console::asking`].
    Ask,
    /// Settings typed before no longer apply since the connection was lost. The user was told, and can
    /// send it again.
    HoldBack,
}

/// A command the way it is sent and shown.
pub fn tidy(text: &str) -> String {
    text.trim().to_uppercase()
}

/// Whether the user has to be asked before `command` is sent.
fn may_change_car(command: &str) -> bool {
    ObdClient::is_write(command) || ObdClient::is_unknown(command)
}

impl Console {
    pub fn is_sending(&self) -> bool {
        self.sending.is_some()
    }

    /// How many lines there have been, with those that are gone.
    pub fn said(&self) -> usize {
        self.said
    }

    /// The commands sent before, the oldest first.
    pub fn history(&self) -> impl DoubleEndedIterator<Item = &str> {
        let sent = self.lines.iter().filter(|line| line.kind == LineKind::Sent);
        sent.filter_map(|line| match &line.text {
            Text::Raw(command) => Some(command.as_str()),
            _ => None,
        })
    }

    /// Everything on the page, to be copied.
    pub fn text(&self) -> String {
        let lines = self.lines.iter().map(|line| match line.kind {
            LineKind::Sent => format!("> {}", line.text),
            _ => line.text.to_string(),
        });
        lines.collect::<Vec<_>>().join("\n")
    }

    fn say(&mut self, kind: LineKind, text: Text) {
        self.lines.push(Line { kind, text });
        self.said += 1;
        let extra = self.lines.len().saturating_sub(MOST_LINES);
        self.lines.drain(..extra);
    }

    /// Before `command` is sent. Unless the verdict is to send it, the user is told or asked.
    pub fn consider(&mut self, command: &str) -> Verdict {
        if self.settings.holds_back(command) {
            let lost = self.settings.take_lost();
            let text = t!(
                "{command} was not sent: these settings, typed before the connection was lost, no longer apply: \
                 {lost}. Type them again first, or send {command} again to send it without them.",
                command,
                lost
            );
            let to = self.settings.destination(command);
            self.say(
                LineKind::Problem,
                Text::joined([text].into_iter().chain(to), " "),
            );
            return Verdict::HoldBack;
        }
        if may_change_car(command) {
            self.asking = Some(Question {
                command: command.to_owned(),
                destination: self.settings.destination(command),
                is_known: ObdClient::is_write(command),
            });
            return Verdict::Ask;
        }
        Verdict::Send
    }

    pub fn sending(&mut self, command: String, task: Task<()>) {
        self.say(LineKind::Sent, Text::raw(&command));
        self.sending = Some(Sending {
            command,
            _task: task,
        });
    }

    /// The command was sent, or couldn't be. Returns what it did to the fault codes. Not for a lost
    /// connection, which ends everything: see [`connection_ended`](Self::connection_ended).
    pub fn answered(
        &mut self,
        result: &Result<Vec<String>, ObdError>,
        ecus_with_codes: &[String],
    ) -> Option<CommandClear> {
        let Sending { command, .. } = self.sending.take()?;
        let clearing = ClearingCommand::of(&command);
        let reply = result.as_deref().ok();
        self.settings.after(&command, reply);
        match result {
            Ok(reply) => {
                let empty = reply.iter().all(|line| line.trim().is_empty());
                let text = if empty {
                    t!("(empty reply)")
                } else {
                    Text::raw(reply.join("\n"))
                };
                self.say(LineKind::Reply, text);
                let clearing = clearing?;
                let clear = clear_from_reply(clearing.service, reply, ecus_with_codes)?;
                Some(if clearing.reply_confirms {
                    clear
                } else {
                    clearing.unconfirmed()
                })
            }
            Err(error) => {
                // It may have been a setting before the command that got no reply: then it wasn't sent.
                let was_sent = matches!(error, ObdError::Timeout { command: late } if *late == plain(&command));
                if was_sent && may_change_car(&command) {
                    let text = t!(
                        "The car didn't confirm the command: {reason}. It isn't known whether the car carried it out.",
                        reason = reason(error)
                    );
                    self.say(LineKind::Problem, text);
                    return clearing.map(|clearing| clearing.unconfirmed());
                }
                self.say(LineKind::Problem, not_done(&command, error));
                None
            }
        }
    }

    /// The adapter's settings are gone with the connection, and so is the question: the next connection may
    /// be to another car. Returns what a command on its way may have done to the fault codes.
    pub fn connection_ended(&mut self, how: Ending) -> Option<CommandClear> {
        let asked = self.asking.take();
        let sending = self.sending.take().map(|sending| sending.command);
        let what = match how {
            Ending::Lost => t!("Connection lost."),
            Ending::ByUser => t!("You disconnected."),
        };
        if let Some(command) = &sending {
            let text = if may_change_car(command) {
                what.then(t!(
                    "It isn't known whether the car carried out the command."
                ))
            } else {
                what
            };
            self.say(LineKind::Problem, text);
        }
        if how == Ending::Lost {
            if let Some(Question { command, .. }) = asked {
                let text = t!(
                    "{command} was not sent: the connection was lost before you confirmed it.",
                    command
                );
                self.say(LineKind::Problem, text);
            }
            if let Some(applied) = self.settings.applied() {
                let text = t!(
                    "The connection was lost. These settings typed before no longer apply: {applied}. Type them again \
                     once the app has reconnected, if you still need them.",
                    applied
                );
                self.say(LineKind::Problem, text);
            }
        }
        self.settings.connection_lost(sending.as_deref());
        let clearing = ClearingCommand::of(&sending?)?;
        Some(clearing.unconfirmed())
    }
}

/// A command as the adapter gets it.
fn plain(command: &str) -> String {
    command.split_whitespace().collect()
}

/// Nothing in the car has changed.
fn not_done(command: &str, error: &ObdError) -> Text {
    match error {
        // The library says it to programs.
        ObdError::InvalidCommand { reason, .. } if reason.contains("reconnect") => t!(
            "{command} wasn't sent: it would change adapter settings that the app relies on. To reset the adapter, \
             disconnect and connect again.",
            command
        ),
        ObdError::InvalidCommand { reason, .. } => t!(
            "{command} wasn't sent: {reason}.",
            command,
            reason = Text::known(*reason)
        ),
        error => t!("The command failed: {reason}.", reason = reason(error)),
    }
}

#[cfg(test)]
mod tests;
