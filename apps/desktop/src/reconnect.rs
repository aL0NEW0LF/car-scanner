//! When to try again after the connection to the adapter was lost, and what the user is told
//! meanwhile. As in the Android app (`AdapterLink.kt`).

use std::time::Duration;

use crate::adapter::Adapter;
use crate::failure::ConnectError;
use crate::words::Text;
use crate::{t, tn};

/// Before the first attempt: the system or the adapter may still be tearing the old link down.
const FIRST_DELAY: Duration = Duration::from_secs(1);

/// The wait doubles after each failed attempt, up to this.
const LONGEST_DELAY: Duration = Duration::from_secs(8);

/// No new attempt starts once this much time has passed since the connection was lost.
pub const GIVE_UP_AFTER: Duration = Duration::from_secs(120);

/// How long to wait before `attempt`, counted from 1. `None` if it would come too late, `elapsed`
/// after the connection was lost.
pub fn delay_before(attempt: u32, elapsed: Duration) -> Option<Duration> {
    let doubled = FIRST_DELAY.saturating_mul(2_u32.saturating_pow(attempt.saturating_sub(1)));
    let delay = doubled.min(LONGEST_DELAY);
    (elapsed + delay <= GIVE_UP_AFTER).then_some(delay)
}

/// While waiting `delay` for `attempt`. `last_error` is why the one before it failed.
pub fn waiting(attempt: u32, delay: Duration, last_error: Option<&ConnectError>) -> Text {
    let why = match last_error {
        Some(error) => t!(
            "Attempt {attempt} failed: {reason}.",
            attempt = attempt - 1,
            reason = error.short()
        ),
        None => t!("Connection lost."),
    };
    // The space before the unit keeps both on one line.
    why.then(t!(
        "Trying again in {seconds} s…",
        seconds = delay.as_secs()
    ))
}

/// After the last of `attempts`.
pub fn gave_up(adapter: &Adapter, attempts: u32, last_error: Option<&ConnectError>) -> Text {
    let mut text = vec![tn!(
        attempts as usize,
        "The connection to {adapter} was lost and {count} attempt to reconnect failed.",
        "The connection to {adapter} was lost and {count} attempts to reconnect failed.",
        adapter = adapter.name()
    )];
    text.extend(last_error.map(|error| t!("Last error: {reason}.", reason = error.short())));
    text.push(t!(
        "Check that the adapter is plugged in and the ignition is ON, then connect again."
    ));
    Text::joined(text, " ")
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::time::Duration;

    use obdii::simulator::DemoScenario;

    use super::{GIVE_UP_AFTER, delay_before, gave_up, waiting};
    use crate::adapter::Adapter;
    use crate::failure::ConnectError;

    #[test]
    fn the_wait_doubles_up_to_the_longest() {
        let seconds = |attempt| delay_before(attempt, Duration::ZERO).unwrap().as_secs();
        assert_eq!([1, 2, 3, 4, 5, 99].map(seconds), [1, 2, 4, 8, 8, 8]);
    }

    #[test]
    fn no_attempt_starts_too_late() {
        let eight = Duration::from_secs(8);
        assert_eq!(delay_before(9, GIVE_UP_AFTER - eight), Some(eight));
        let later = GIVE_UP_AFTER - eight + Duration::from_millis(1);
        assert_eq!(delay_before(9, later), None);
    }

    #[test]
    fn says_what_it_waits_for_and_what_became_of_it() {
        let wait = Duration::from_secs(1);
        assert_eq!(
            waiting(1, wait, None),
            "Connection lost. Trying again in 1\u{a0}s…"
        );
        let gone = ConnectError::Link(io::ErrorKind::NotFound.into());
        assert_eq!(
            waiting(2, 2 * wait, Some(&gone)),
            "Attempt 1 failed: the adapter can't be reached. Trying again in 2\u{a0}s…"
        );
        let adapter = Adapter::Demo(DemoScenario::IbizaRunning);
        let text = gave_up(&adapter, 17, Some(&gone));
        let expected = "was lost and 17 attempts to reconnect failed. Last error: the adapter can't be \
                        reached. Check";
        assert!(text.contains(expected), "{text}");
        assert!(gave_up(&adapter, 1, Some(&gone)).contains("and 1 attempt to"));
    }
}
