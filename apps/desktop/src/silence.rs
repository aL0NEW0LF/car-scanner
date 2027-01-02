//! Whether the car still answers.

use std::time::{Duration, Instant};

/// Since when the car has given none of the values that it was asked for.
#[derive(Debug, Default)]
pub struct Silence {
    /// When the first round without an answer ended. Not when the car last answered: a time in which
    /// nobody asked says nothing about the car.
    since: Option<Instant>,
}

impl Silence {
    /// Every value was asked for once. Returns how long the car has been silent, `None` if it isn't.
    pub fn after_round(&mut self, car_answered: bool, now: Instant) -> Option<Duration> {
        if car_answered {
            self.since = None;
            return None;
        }
        let since = *self.since.get_or_insert(now);
        Some(now.duration_since(since))
    }

    pub fn is_silent(&self) -> bool {
        self.since.is_some()
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::Silence;

    const SECOND: Duration = Duration::from_secs(1);

    #[test]
    fn counts_from_the_first_round_without_an_answer() {
        let start = Instant::now();
        let mut silence = Silence::default();
        assert_eq!(silence.after_round(true, start), None);
        // Nobody asked for a minute.
        let asleep = start + 60 * SECOND;
        assert_eq!(
            silence.after_round(false, asleep),
            Some(Duration::ZERO),
            "silent, but not for long"
        );
        assert!(silence.is_silent());
        assert_eq!(
            silence.after_round(false, asleep + 5 * SECOND),
            Some(5 * SECOND)
        );
    }

    #[test]
    fn an_answer_starts_it_over() {
        let start = Instant::now();
        let mut silence = Silence::default();
        silence.after_round(false, start);
        assert_eq!(silence.after_round(true, start + SECOND), None);
        assert!(!silence.is_silent());
        let asleep = start + 2 * SECOND;
        assert_eq!(silence.after_round(false, asleep), Some(Duration::ZERO));
    }
}
