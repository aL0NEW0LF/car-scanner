//! Reading the car's fault codes and clearing them, as the Android app does it (`DtcActions.kt`):
//! what is told to the user is never more than what the car has confirmed.

pub mod texts;

use std::time::Duration;

use gpui_kit::BackgroundExecutor;
use obdii::{FreezeFrame, MissingReason, ObdClient, ObdError, Readiness, TroubleCodes};

use crate::console::CommandClear;
use crate::failure::{car_may_be_asleep, reason, refusal};
use crate::monitor_tests::DetailedTests;
use crate::t;
use crate::words::Text;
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
    pub title: Text,
    pub text: Text,
}

impl Notice {
    pub fn good(title: Text, text: Text) -> Self {
        Self {
            is_good: true,
            ..Self::bad(title, text)
        }
    }

    pub fn bad(title: Text, text: Text) -> Self {
        Self {
            is_good: false,
            title,
            text,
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
    fn before_reading_again(self) -> Text {
        match self {
            Self::Lost => t!(
                "The connection was lost before they could be read again. Once the app is connected again, with the \
                 ignition ON, click Read."
            ),
            Self::ByUser => t!(
                "You disconnected before they could be read again. Once the app is connected again, with the ignition \
                 ON, click Read."
            ),
        }
    }

    fn before_confirmed(self) -> Text {
        match self {
            Self::Lost => t!(
                "The connection was lost before the car confirmed it. Once the app is connected again, with the \
                 ignition ON, click Read to see."
            ),
            Self::ByUser => t!(
                "You disconnected before the car confirmed it. Once the app is connected again, with the ignition ON, \
                 click Read to see."
            ),
        }
    }
}

impl FaultCodes {
    /// The connection is gone, and with it the question and whatever was going on.
    pub fn connection_ended(&mut self, how: Ending) {
        self.cleared_meanwhile = None;
        let asked = std::mem::take(&mut self.asking);
        self.tests.ended(match how {
            Ending::Lost => t!("The connection was lost before all results were read."),
            Ending::ByUser => t!("Reading stopped."),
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
                let text = t!("The connection was lost before the car had reported everything.");
                self.could_not_read(text, true);
            }
            _ if asked && how == Ending::Lost => {
                self.notice = Some(Notice::bad(
                    t!("The fault codes were not cleared"),
                    t!(
                        "The connection was lost before you confirmed. To clear them, click Clear codes once the app \
                         is connected again."
                    ),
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
                t!("The fault codes may have been cleared"),
                t!(
                    "A command sent from the Console may have done it, so those read before are no longer shown. Leave \
                     the ignition ON and click Read to see."
                ),
            )
        } else if clear.is_everywhere {
            Notice::bad(
                cleared(),
                t!(
                    "That was done from the Console, so those read before are no longer shown. Leave the ignition ON \
                     and click Read to see what the car reports now."
                ),
            )
        } else {
            Notice::bad(
                cleared(),
                t!(
                    "That was done from the Console, but not all of the car's computers confirmed it. Those read \
                     before are no longer shown. Leave the ignition ON and click Read to see what is left."
                ),
            )
        });
    }

    /// `keep`: whether the codes read before can stay. They mustn't under a message after which they
    /// could pass for what the car reports now.
    pub fn could_not_read(&mut self, text: Text, keep: bool) {
        self.report.take_if(|_| !keep);
        let text = match self.report {
            Some(_) => text.then(t!("Below is what was read before.")),
            None => text,
        };
        self.notice = Some(Notice::bad(t!("The codes couldn't be read"), text));
    }

    /// The car said no, so nothing has changed.
    pub fn clear_refused(&mut self, error: &ObdError) {
        let text = reason(error).sentence();
        self.notice = Some(Notice::bad(t!("The fault codes were not cleared"), text));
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
pub async fn why_not_read(client: &ObdClient, error: &ObdError) -> Result<(Text, bool), ObdError> {
    let why = reason(error);
    // Turning the ignition on, the usual advice for silence, wouldn't help then.
    if car_may_be_asleep(error) && car_answers(client).await? {
        let text = t!(
            "The car answers other requests, but not this one: {why}. Try again.",
            why
        );
        return Ok((text, false));
    }
    Ok(match error {
        ObdError::NoData { .. } => {
            let text =
                t!("The car didn't answer. Turn the ignition ON (or start the engine) and retry.");
            (text, false)
        }
        error if car_may_be_asleep(error) => {
            let text = t!(
                "The car can't be reached: {why}. The ignition is probably off: turn it ON (or start the engine) and \
                 retry.",
                why
            );
            (text, true)
        }
        _ => (why.sentence(), true),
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
    Partly(Text),
    /// Nobody confirmed it, and why. The car may still have done it.
    Unconfirmed {
        reason: Text,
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

fn cleared() -> Text {
    t!("Fault codes cleared")
}

fn not_known() -> Text {
    t!("It isn't known whether the codes were cleared")
}

impl Clear {
    pub fn notice(&self, afterwards: &Afterwards) -> Notice {
        let is_read = match afterwards {
            Afterwards::Read(_) => true,
            Afterwards::Unread => false,
            Afterwards::Silent => {
                return Notice::bad(
                    not_known(),
                    t!(
                        "The car answered neither the request to clear them nor the one to read them again. The \
                         ignition may be off: turn it ON and click Read to see."
                    ),
                );
            }
        };
        let now = if is_read {
            t!("Below is what the car reported after that.")
        } else {
            t!("They couldn't be read again: leave the ignition ON and click Read.")
        };
        match self {
            Self::Confirmed => {
                let text = t!("The readiness monitors are reset too.").then(now);
                Notice {
                    is_good: is_read,
                    ..Notice::good(cleared(), text)
                }
            }
            Self::Partly(missing) => Notice::bad(cleared(), not_by_all(missing).then(now)),
            Self::Unconfirmed { reason, .. } if is_read => Notice::bad(
                t!("The car didn't confirm that the codes were cleared"),
                reason.clone().sentence().then(now),
            ),
            Self::Unconfirmed { reason, .. } => Notice::bad(
                not_known(),
                reason
                    .clone()
                    .sentence()
                    .then(t!("Leave the ignition ON and click Read to see.")),
            ),
        }
    }

    /// The connection ended before the codes were read again, or, without a `clear`, before anything
    /// was confirmed.
    fn notice_without_connection(clear: Option<&Self>, how: Ending) -> Notice {
        match clear {
            Some(Self::Confirmed) => Notice::bad(cleared(), how.before_reading_again()),
            Some(Self::Partly(missing)) => {
                let text = not_by_all(missing).then(how.before_reading_again());
                Notice::bad(cleared(), text)
            }
            Some(Self::Unconfirmed { .. }) | None => {
                Notice::bad(not_known(), how.before_confirmed())
            }
        }
    }
}

fn not_by_all(missing: &Text) -> Text {
    t!(
        "Not all of the car's computers confirmed it: {missing}.",
        missing
    )
}

/// As part of a sentence.
fn why_missing(reason: MissingReason, ecu: Text) -> Text {
    match reason {
        MissingReason::NoAnswer => t!("{ecu} didn't answer", ecu),
        MissingReason::Damaged => t!("the answer of {ecu} was cut short or damaged", ecu),
        MissingReason::CodesNotListed => {
            t!("{ecu} counts more stored codes than it listed", ecu)
        }
        reason => match refusal(reason) {
            Some((reason, code)) => t!("{ecu} refused: {reason} ({code})", ecu, reason, code),
            None => Text::raw(reason.to_string()),
        },
    }
}

#[cfg(test)]
mod tests;
