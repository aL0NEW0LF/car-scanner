//! Reading the car's fault codes and clearing them, as the Android app does it (`DtcActions.kt`):
//! what is told to the user is never more than what the car has confirmed.

pub mod texts;

use std::time::Duration;

use gpui_kit::BackgroundExecutor;
use obdii::{FreezeFrame, MissingReason, ObdClient, ObdError, Readiness, TroubleCodes};

use crate::console::CommandClear;
use crate::failure::{car_may_be_asleep, reason};
use crate::monitor_tests::DetailedTests;
use texts::missing_reasons;

/// Mode 01 PID 01: the check-engine light and the self-tests.
const STATUS_PID: u8 = 0x01;

/// How long a car that said nothing gets before the codes are asked for again: it may be busy
/// clearing them.
const CLEARING_TIME: Duration = Duration::from_secs(2);

/// What the page with the fault codes shows. It outlives the connection: the codes can be looked at
/// with the adapter unplugged, and what became of a clear must not get lost.
#[derive(Default)]
pub struct FaultCodes {
    pub report: Option<Report>,
    /// What came of the last thing that the user asked for, if the report doesn't say it.
    pub notice: Option<Notice>,
    pub work: Option<Work>,
    /// Read on their own, as that can take dozens of requests.
    pub tests: DetailedTests,
    /// The user is asked whether to clear the codes. Only the connection that it was asked on may
    /// clear them.
    pub asking: bool,
    /// A command typed on the Console cleared them during `work`, which may have read them before.
    cleared_meanwhile: Option<CommandClear>,
    /// The VIN of the car that all this is about, if it is known. Never shown or saved.
    pub vin: Option<String>,
}

/// What the car reports.
pub struct Report {
    pub codes: TroubleCodes,
    pub freeze_frame: Option<FreezeFrame>,
    pub readiness: Option<Readiness>,
    /// False if the car doesn't have the light and the self-tests, as opposed to not answering.
    pub status_reported: bool,
}

pub enum Work {
    Reading,
    /// With what is known about the clear, once the car had its chance to confirm it: then the codes
    /// are read again.
    Clearing(Option<Clear>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub is_good: bool,
    pub title: String,
    pub text: String,
}

impl Notice {
    pub fn good(title: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            is_good: true,
            ..Self::bad(title, text)
        }
    }

    pub fn bad(title: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            is_good: false,
            title: title.into(),
            text: text.into(),
        }
    }
}

/// How a connection ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ending {
    Lost,
    ByUser,
}

impl Ending {
    fn text(self) -> &'static str {
        match self {
            Self::Lost => "the connection was lost",
            Self::ByUser => "you disconnected",
        }
    }
}

impl FaultCodes {
    /// The connection is gone, and with it the question and whatever was going on.
    pub fn connection_ended(&mut self, how: Ending) {
        self.cleared_meanwhile = None;
        let asked = std::mem::take(&mut self.asking);
        self.tests.ended(match how {
            Ending::Lost => "The connection was lost before all results were read.",
            Ending::ByUser => "Reading stopped.",
        });
        match self.work.take() {
            Some(Work::Clearing(clear)) => {
                if clear.is_none() {
                    self.tests.forget(false);
                }
                // Those read before may be gone.
                self.report = None;
                self.notice = Some(Clear::notice_without_connection(clear.as_ref(), how));
            }
            Some(Work::Reading) if how == Ending::Lost => {
                let text = "The connection was lost before the car had reported everything.";
                self.could_not_read(text, true);
            }
            _ if asked && how == Ending::Lost => {
                self.notice = Some(Notice::bad(
                    "The fault codes were not cleared",
                    "The connection was lost before you confirmed. To clear them, click Clear codes once the app is \
                     connected again.",
                ));
            }
            _ => {}
        }
    }

    /// What the user asked for has ended, and it is known what came of it.
    pub fn work_done(&mut self) {
        self.work = None;
        if let Some(clear) = self.cleared_meanwhile.take() {
            self.forget(clear);
        }
    }

    /// A command typed on the Console cleared the codes, or may have.
    pub fn cleared_by_command(&mut self, clear: CommandClear) {
        self.tests.forget(clear.is_confirmed);
        self.forget(clear);
        if self.work.is_some() {
            self.cleared_meanwhile = Some(clear);
        }
    }

    /// Codes read before `clear` are no longer shown.
    fn forget(&mut self, clear: CommandClear) {
        if self.report.take().is_none() {
            return;
        }
        // A module's 14 was maybe for the engine too, maybe not.
        self.notice = Some(if !clear.cleared_obd_codes() {
            Notice::bad(
                "The fault codes may have been cleared",
                "A command sent from the Console may have done it, so those read before are no longer shown. Leave \
                 the ignition ON and click Read to see.",
            )
        } else if clear.is_everywhere {
            Notice::bad(
                CLEARED,
                "That was done from the Console, so those read before are no longer shown. Leave the ignition ON and \
                 click Read to see what the car reports now.",
            )
        } else {
            Notice::bad(
                CLEARED,
                "That was done from the Console, but not all of the car's computers confirmed it. Those read before \
                 are no longer shown. Leave the ignition ON and click Read to see what is left.",
            )
        });
    }

    /// `keep`: whether the codes read before can stay. They mustn't under a message after which they
    /// could pass for what the car reports now.
    pub fn could_not_read(&mut self, text: &str, keep: bool) {
        self.report.take_if(|_| !keep);
        let text = match self.report {
            Some(_) => format!("{text} Below is what was read before."),
            None => text.to_owned(),
        };
        self.notice = Some(Notice::bad("The codes couldn't be read", text));
    }

    /// The car said no, so nothing has changed.
    pub fn clear_refused(&mut self, error: &ObdError) {
        let text = sentence(&reason(error));
        self.notice = Some(Notice::bad("The fault codes were not cleared", text));
    }
}

/// Reads everything that the page shows.
pub async fn read(client: &ObdClient) -> Result<Report, ObdError> {
    let supported = client.supported_pids();
    Ok(Report {
        codes: client.read_trouble_codes().await?,
        freeze_frame: client.read_freeze_frame(0).await?,
        readiness: client.read_readiness().await?,
        status_reported: supported.is_empty() || supported.contains(&STATUS_PID),
    })
}

/// What to tell the user after `error`, and whether codes read before can stay.
///
/// # Errors
///
/// Only [`ObdError::ConnectionLost`].
pub async fn why_not_read(
    client: &ObdClient,
    error: &ObdError,
) -> Result<(String, bool), ObdError> {
    let why = reason(error);
    // Turning the ignition on, the usual advice for silence, wouldn't help then.
    if car_may_be_asleep(error) && car_answers(client).await? {
        let text = format!("The car answers other requests, but not this one: {why}. Try again.");
        return Ok((text, false));
    }
    Ok(match error {
        ObdError::NoData { .. } => {
            let text =
                "The car didn't answer. Turn the ignition ON (or start the engine) and retry.";
            (text.into(), false)
        }
        error if car_may_be_asleep(error) => {
            let text = format!(
                "The car can't be reached: {why}. The ignition is probably off: turn it ON (or start the engine) and \
                 retry."
            );
            (text, true)
        }
        _ => (sentence(&why), true),
    })
}

/// Whether the car answers the simplest of all requests.
async fn car_answers(client: &ObdClient) -> Result<bool, ObdError> {
    match client.request(&[0x01, 0x00]).await {
        Ok(answers) => Ok(!answers.is_empty()),
        Err(ObdError::NegativeResponse { .. }) => Ok(true),
        Err(error @ ObdError::ConnectionLost { .. }) => Err(error),
        Err(_) => Ok(false),
    }
}

/// What is known about a clear that was sent, before the codes are read again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Clear {
    Confirmed,
    /// Some of the car's computers confirmed it: whose confirmation is missing.
    Partly(String),
    /// Nobody confirmed it, and why. The car may still have done it.
    Unconfirmed {
        reason: String,
        /// Nothing answered: the car may be asleep, or busy clearing.
        was_silent: bool,
    },
}

/// Clears the codes. Sent once: the car may have done it even if no answer came.
///
/// # Errors
///
/// - [`ObdError::ConnectionLost`]: it isn't known whether they were cleared.
/// - Any other: they weren't.
pub async fn clear(client: &ObdClient) -> Result<Clear, ObdError> {
    match client.clear_trouble_codes().await {
        Ok(()) => Ok(Clear::Confirmed),
        Err(ObdError::IncompleteClear { cleared, missing }) => {
            let reason = missing_reasons(&missing);
            Ok(if cleared.is_empty() {
                Clear::Unconfirmed {
                    reason,
                    was_silent: false,
                }
            } else {
                Clear::Partly(reason)
            })
        }
        Err(
            error @ (ObdError::ConnectionLost { .. }
            | ObdError::NegativeResponse { .. }
            | ObdError::WriteNotAllowed { .. }
            | ObdError::InvalidCommand { .. }),
        ) => Err(error),
        Err(error) => Ok(Clear::Unconfirmed {
            reason: reason(&error),
            was_silent: car_may_be_asleep(&error),
        }),
    }
}

/// What the car reports after a clear.
pub enum Afterwards {
    Read(Box<Report>),
    /// It doesn't answer anything any more.
    Silent,
    /// The codes couldn't be read, for another reason.
    Unread,
}

/// Reads the codes again after `clear`: if nobody confirmed it, they tell whether it worked.
///
/// # Errors
///
/// Only [`ObdError::ConnectionLost`].
pub async fn read_after(
    client: &ObdClient,
    clear: &Clear,
    executor: &BackgroundExecutor,
) -> Result<Afterwards, ObdError> {
    let mut result = read(client).await;
    let was_silent = matches!(
        clear,
        Clear::Unconfirmed {
            was_silent: true,
            ..
        }
    );
    if was_silent && result.as_ref().is_err_and(car_may_be_asleep) {
        executor.timer(CLEARING_TIME).await;
        result = read(client).await;
        if result.as_ref().is_err_and(car_may_be_asleep) && !car_answers(client).await? {
            return Ok(Afterwards::Silent);
        }
    }
    match result {
        Ok(report) => Ok(Afterwards::Read(Box::new(report))),
        Err(error @ ObdError::ConnectionLost { .. }) => Err(error),
        Err(_) => Ok(Afterwards::Unread),
    }
}

const CLEARED: &str = "Fault codes cleared";
/// After a lost connection the app connects again by itself, unless the user stops it.
const READ_AGAIN: &str = "Once the app is connected again, with the ignition ON, click Read";
const NOT_KNOWN: &str = "It isn't known whether the codes were cleared";

impl Clear {
    pub fn notice(&self, afterwards: &Afterwards) -> Notice {
        let is_read = match afterwards {
            Afterwards::Read(_) => true,
            Afterwards::Unread => false,
            Afterwards::Silent => {
                return Notice::bad(
                    NOT_KNOWN,
                    "The car answered neither the request to clear them nor the one to read them again. The ignition \
                     may be off: turn it ON and click Read to see.",
                );
            }
        };
        let now = if is_read {
            "Below is what the car reported after that."
        } else {
            "They couldn't be read again: leave the ignition ON and click Read."
        };
        match self {
            Self::Confirmed => {
                let text = format!("The readiness monitors are reset too. {now}");
                Notice {
                    is_good: is_read,
                    ..Notice::good(CLEARED, text)
                }
            }
            Self::Partly(missing) => Notice::bad(CLEARED, format!("{} {now}", not_by_all(missing))),
            Self::Unconfirmed { reason, .. } if is_read => Notice::bad(
                "The car didn't confirm that the codes were cleared",
                format!("{} {now}", sentence(reason)),
            ),
            Self::Unconfirmed { reason, .. } => Notice::bad(
                NOT_KNOWN,
                format!(
                    "{} Leave the ignition ON and click Read to see.",
                    sentence(reason)
                ),
            ),
        }
    }

    /// The connection ended before the codes were read again, or, without a `clear`, before anything
    /// was confirmed.
    fn notice_without_connection(clear: Option<&Self>, how: Ending) -> Notice {
        let how = how.text();
        let read_again = format!(
            "{} before they could be read again. {READ_AGAIN}.",
            capitalised(how)
        );
        match clear {
            Some(Self::Confirmed) => Notice::bad(CLEARED, read_again),
            Some(Self::Partly(missing)) => {
                Notice::bad(CLEARED, format!("{} {read_again}", not_by_all(missing)))
            }
            Some(Self::Unconfirmed { .. }) | None => Notice::bad(
                NOT_KNOWN,
                format!(
                    "{} before the car confirmed it. {READ_AGAIN} to see.",
                    capitalised(how)
                ),
            ),
        }
    }
}

fn not_by_all(missing: &str) -> String {
    format!("Not all of the car's computers confirmed it: {missing}.")
}

fn capitalised(text: &str) -> String {
    let mut text = text.to_owned();
    if let Some(first) = text.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    text
}

/// A reason, which is part of a sentence elsewhere, as a sentence of its own.
fn sentence(reason: &str) -> String {
    format!("{}.", capitalised(reason))
}

/// As part of a sentence.
fn why_missing(reason: MissingReason, ecu: &str) -> String {
    match reason {
        MissingReason::NoAnswer => format!("{ecu} didn't answer"),
        MissingReason::Damaged => format!("the answer of {ecu} was cut short or damaged"),
        MissingReason::CodesNotListed => {
            format!("{ecu} counts more stored codes than it listed")
        }
        // "refused: conditions not correct (22)"
        reason => format!("{ecu} {reason}"),
    }
}

#[cfg(test)]
mod tests;
