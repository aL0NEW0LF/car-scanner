//! Fault codes of every ECU, and whose are missing: reading and clearing them.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use super::target::Target;
use super::{Car, ObdClient, optional};
use crate::ecus::{Answers, NO_SUCH_SERVICE, tidy};
use crate::{Dtc, EcuResponse, MissingAnswer, MissingReason, ObdError, TroubleCodes};

pub(super) const STORED: [u8; 1] = [0x03];
const PENDING: [u8; 1] = [0x07];
const PERMANENT: [u8; 1] = [0x0A];
const CLEAR: [u8; 1] = [0x04];

/// Some ECUs take long to clear their codes, and it must not be sent again.
pub(crate) const CLEAR_TIMEOUT: Duration = Duration::from_secs(10);

/// The status since the codes were cleared, which has the number of stored codes.
pub(super) const STATUS: [u8; 2] = [0x01, 0x01];

/// How many stored codes each ECU counts, by address.
pub(super) type Counts = BTreeMap<String, usize>;

impl ObdClient {
    /// Reads the stored, pending and permanent fault codes from every ECU that answers.
    ///
    /// ```
    /// # use obdii::simulator::{DemoScenario, SimulatedElm327, SimulatedTime};
    /// # use obdii::ObdClient;
    /// # async_io::block_on(async {
    /// # let car = SimulatedElm327::new(DemoScenario::IbizaRunning).with_time(SimulatedTime::new());
    /// # let client = ObdClient::new(car);
    /// # client.connect().await?;
    /// let codes = client.read_trouble_codes().await?;
    /// for code in &codes.stored {
    ///     let meaning = code.description();
    ///     println!("{code}: {}", meaning.as_deref().unwrap_or(code.system()));
    /// }
    /// if codes.stored.is_empty() && codes.stored_known() {
    ///     println!("No stored codes");
    /// }
    /// # assert_eq!(codes.stored.len(), 2);
    /// # Ok::<(), obdii::ObdError>(())
    /// # }).unwrap();
    /// ```
    ///
    /// With several ECUs, one that should have answered and didn't, even when asked again, is in
    /// [`TroubleCodes::missing`]: the others' "no codes" doesn't stand for it. The number of codes
    /// that each ECU counts in PID 01 tells whether one that stays silent has any, and whether one
    /// listed them all.
    ///
    /// No answer at all isn't taken for "no codes" either. Without one, the stored codes are only
    /// reported as none if every ECU counts none.
    ///
    /// # Errors
    ///
    /// - [`ObdError::NoData`] if the car doesn't answer, for example with the ignition off.
    /// - [`ObdError::NegativeResponse`] if it refuses to report its stored codes.
    /// - [`ObdError::Adapter`] or [`ObdError::Timeout`] if the adapter reports an error instead of
    ///   the stored codes, or doesn't finish its reply.
    /// - [`ObdError::ConnectionLost`] if the link is gone.
    ///
    /// Once the stored codes are read, only a lost connection is an error. What else goes wrong
    /// with the pending or permanent codes is in [`TroubleCodes::missing`].
    pub async fn read_trouble_codes(&self) -> Result<TroubleCodes, ObdError> {
        let (stored, mut missing) = self.read_stored_codes().await?;
        let (pending, missing_pending) = self.read_pending_codes().await?;
        let (permanent, missing_permanent) = self.read_permanent_codes().await?;
        missing.extend(missing_pending);
        missing.extend(missing_permanent);
        Ok(TroubleCodes {
            stored,
            pending,
            permanent,
            missing,
        })
    }

    /// Clears the fault codes, freeze frames and self-tests of every ECU (mode 04).
    ///
    /// **This changes something in the car**: ask the user first. The self-tests that an inspection
    /// looks at start over, and can take days of driving to complete. It needs
    /// [`ObdOptions::allow_writes`](crate::ObdOptions::allow_writes).
    ///
    /// ```
    /// # use obdii::simulator::{DemoScenario, SimulatedElm327, SimulatedTime};
    /// use obdii::{ObdClient, ObdOptions};
    ///
    /// # async_io::block_on(async {
    /// # let car = SimulatedElm327::new(DemoScenario::IbizaRunning).with_time(SimulatedTime::new());
    /// let mut options = ObdOptions::default();
    /// options.allow_writes = true;
    /// let client = ObdClient::with_options(car, options);
    /// client.connect().await?;
    /// client.clear_trouble_codes().await?;
    /// // See what is left: a fault that is still there comes back.
    /// let codes = client.read_trouble_codes().await?;
    /// # assert!(codes.stored.is_empty() && codes.stored_known());
    /// # Ok::<(), obdii::ObdError>(())
    /// # }).unwrap();
    /// ```
    ///
    /// It is sent once: an ECU that didn't confirm it isn't asked again.
    ///
    /// # Errors
    ///
    /// Nothing was cleared after
    ///
    /// - [`ObdError::WriteNotAllowed`]: it isn't allowed by the options, so it wasn't sent.
    /// - [`ObdError::NegativeResponse`]: the car refused, for example because the engine is
    ///   running.
    ///
    /// Only some of the ECUs that keep fault codes confirmed it after
    ///
    /// - [`ObdError::IncompleteClear`]. Or none did: one refused, and another's answer got lost.
    ///
    /// The codes may have been cleared all the same after the others, so
    /// [read them](Self::read_trouble_codes) again:
    ///
    /// - [`ObdError::NoData`] if no ECU answered in time.
    /// - [`ObdError::Adapter`], [`ObdError::Timeout`] or [`ObdError::ConnectionLost`] if the
    ///   adapter or the link has a problem.
    ///
    /// The same goes for a future that is dropped before it is done.
    pub async fn clear_trouble_codes(&self) -> Result<(), ObdError> {
        let timeout = self.options.command_timeout.max(CLEAR_TIMEOUT);
        let answers = self.exchange_with(Target::AllEcus, &CLEAR, timeout).await?;
        let missing = {
            let ecus = &self.car().ecus;
            let must_clear = |ecu: &str| ecus.must_clear(ecu, &STORED, answers.count());
            ecus.missing(&CLEAR, &answers, must_clear, must_clear)
        };
        let is_refused =
            |answer: &MissingAnswer| matches!(answer.reason, MissingReason::Refused { .. });
        match answers.failure {
            // An error around the answers of all who had to confirm says nothing.
            None if missing.iter().all(MissingAnswer::is_anyones) => return Ok(()),
            None => {}
            // One refused, but whoever didn't answer may have done it.
            Some(ObdError::NegativeResponse { .. }) if !missing.iter().all(is_refused) => {}
            Some(failure) => return Err(failure),
        }
        Err(ObdError::IncompleteClear {
            cleared: (answers.positive.into_iter())
                .map(|reply| reply.ecu)
                .collect(),
            missing,
        })
    }

    /// The addresses of the ECUs that keep fault codes, as far as they have shown it since
    /// connecting: each has to confirm a [clear](Self::clear_trouble_codes). Empty if the adapter
    /// can't show addresses.
    pub fn ecus_with_fault_codes(&self) -> Vec<String> {
        self.car().ecus.to_clear(&STORED)
    }

    async fn read_stored_codes(&self) -> Result<(Vec<Dtc>, Vec<MissingAnswer>), ObdError> {
        let mut answers = self.ask_every_ecu(&STORED).await?;
        let failure = answers.failure.take();
        match failure {
            None => {
                let car = self.car();
                if car.is_listed_by_all(&answers) {
                    return Ok((car.codes_in(&answers), vec![]));
                }
            }
            // A car without codes may stay silent or refuse: the number of codes tells.
            Some(ObdError::NoData { .. } | ObdError::NegativeResponse { .. }) => {}
            Some(failure) => return Err(failure),
        }

        let status = optional(self.ask_every_ecu(&STATUS).await)?;
        let (counts, do_all_count) = self.car().stored_code_counts(status.as_ref());
        if let Some(failure) = failure {
            let is_none_stored = do_all_count
                && answers.damaged.is_empty()
                && !counts.is_empty()
                && counts.values().all(|&count| count == 0);
            return if is_none_stored {
                Ok((vec![], vec![]))
            } else {
                Err(failure)
            };
        }
        // A frame got lost, or the answer of an ECU that wasn't known before.
        if self.car().is_any_code_unlisted(&answers, &counts) {
            if let Some(again) = optional(self.exchange(&STORED).await)? {
                answers = self.car().with_more_codes(answers, again);
            }
        }

        let mut car = self.car();
        for ecu in car.ecus.silent(&STORED, &answers) {
            if !ecu.is_empty() && counts.get(&ecu) == Some(&0) {
                car.ecus.see_without_list(ecu);
            }
        }
        let missing = car.missing_stored_codes(&answers, &counts);
        // An error in the reply doesn't matter if every ECU that is known listed all it counts.
        let is_harmless =
            do_all_count && !counts.is_empty() && missing.iter().all(MissingAnswer::is_anyones);
        let missing = if is_harmless { vec![] } else { missing };
        Ok((car.codes_in(&answers), missing))
    }

    async fn read_pending_codes(&self) -> Result<(Vec<Dtc>, Vec<MissingAnswer>), ObdError> {
        let [service] = PENDING;
        let Some(answers) = optional(self.ask_every_ecu(&PENDING).await)? else {
            return Ok((vec![], vec![MissingAnswer::unfinished(service)]));
        };
        let car = self.car();
        let is_main = |ecu: &str| car.ecus.main() == Some(ecu);
        let count = answers.count();
        // Before CAN, a car without codes may stay silent. On CAN it has to answer.
        let must_answer = |ecu: &str| {
            car.bus.is_can()
                && (is_main(ecu)
                    || car.ecus.answered_before(ecu, &STORED, count)
                    || car.ecus.answered_before(ecu, &PENDING, count))
        };
        let missing = car.ecus.missing(&PENDING, &answers, must_answer, is_main);
        let is_silence_fine =
            !car.bus.is_can() && matches!(answers.failure, Some(ObdError::NoData { .. }));
        if !missing.is_empty() || answers.failure.is_none() || is_silence_fine {
            return Ok((car.codes_in(&answers), missing));
        }
        let missing = match answers.refused.first() {
            Some(refusal) => {
                let code = refusal.data[2];
                MissingAnswer::new(&refusal.ecu, service, MissingReason::Refused { code })
            }
            None => MissingAnswer::new("", service, MissingReason::NoAnswer),
        };
        Ok((vec![], vec![missing]))
    }

    /// No list if they aren't known, or if the engine doesn't report any, which is usual in cars
    /// from before about 2010.
    async fn read_permanent_codes(
        &self,
    ) -> Result<(Option<Vec<Dtc>>, Vec<MissingAnswer>), ObdError> {
        let [service] = PERMANENT;
        let Some(answers) = optional(self.ask_every_ecu(&PERMANENT).await)? else {
            return Ok((None, vec![MissingAnswer::unfinished(service)]));
        };
        let car = self.car();
        let count = answers.count();
        let must_answer = |ecu: &str| car.ecus.answered_before(ecu, &PERMANENT, count);
        let missing = car
            .ecus
            .missing(&PERMANENT, &answers, must_answer, |_| false);
        let codes = car.codes_in(&answers);
        let has_engine_answered = car
            .ecus
            .main()
            .is_none_or(|main| answers.positive.iter().any(|reply| reply.ecu == main));
        let are_none = answers.failure.is_none() && missing.is_empty() && has_engine_answered;
        Ok(((are_none || !codes.is_empty()).then_some(codes), missing))
    }
}

impl Car {
    /// The codes in a reply to mode 03, 07 or 0A. On CAN, their number follows the service byte.
    fn decode_codes(&self, data: &[u8]) -> Vec<Dtc> {
        let (start, count) = if self.bus.is_can() {
            (2, data.get(1).copied().unwrap_or_default().into())
        } else {
            (1, usize::MAX)
        };
        data.get(start..)
            .unwrap_or_default()
            .chunks_exact(2)
            .filter_map(|pair| Dtc::from_bytes([pair[0], pair[1]]))
            .take(count)
            .collect()
    }

    /// Those of all ECUs, each once.
    fn codes_in(&self, answers: &Answers) -> Vec<Dtc> {
        let mut seen = BTreeSet::new();
        answers
            .positive
            .iter()
            .flat_map(|reply| self.decode_codes(&reply.data))
            .filter(|&code| seen.insert(code))
            .collect()
    }

    /// How many codes `ecu` listed.
    fn listed(&self, answers: &Answers, ecu: &str) -> usize {
        answers
            .positive
            .iter()
            .filter(|reply| reply.ecu == ecu)
            .map(|reply| self.decode_codes(&reply.data).len())
            .sum()
    }

    /// Whether every ECU listed stored codes, so that there is no need to ask for their number.
    /// Before CAN, each frame holds three codes, and nothing says how many frames there should be.
    fn is_listed_by_all(&self, answers: &Answers) -> bool {
        self.bus.is_can()
            && answers.refused.is_empty()
            && answers.damaged.is_empty()
            && answers
                .positive
                .iter()
                .all(|reply| !self.decode_codes(&reply.data).is_empty())
            && self.ecus.silent(&STORED, answers).is_empty()
    }

    /// The number of stored codes that each ECU counts in `status`, the answers to PID 01, and
    /// whether every ECU that should has counted. Without addresses, the sum of all, or nothing if
    /// one is missing.
    pub(super) fn stored_code_counts(&self, status: Option<&Answers>) -> (Counts, bool) {
        let mut counts = Counts::new();
        let Some(status) = status else {
            return (counts, false);
        };
        for EcuResponse { ecu, data } in &status.positive {
            if data.len() >= 3 && (ecu.is_empty() || !status.damaged.contains(ecu)) {
                *counts.entry(ecu.clone()).or_default() += usize::from(data[2] & 0x7F);
            }
        }
        let is_nobody_silent = self.ecus.silent(&STATUS, status).is_empty();
        if !is_nobody_silent || !status.damaged.is_empty() {
            counts.remove("");
        }
        (counts, is_nobody_silent)
    }

    /// Whether an ECU counts more codes than it listed, without a damaged answer or a refusal that
    /// would explain it.
    fn is_any_code_unlisted(&self, answers: &Answers, counts: &Counts) -> bool {
        counts.iter().any(|(ecu, &count)| {
            count > self.listed(answers, ecu)
                && !answers.damaged.contains(ecu)
                && answers.refusal(ecu).is_none()
        })
    }

    /// Of each ECU, the answer to mode 03 with more codes.
    fn with_more_codes(&self, first: Answers, again: Answers) -> Answers {
        let mut ecus: Vec<&str> = Vec::new();
        for reply in first.positive.iter().chain(&again.positive) {
            if !ecus.contains(&reply.ecu.as_str()) {
                ecus.push(&reply.ecu);
            }
        }
        let of = |answers: &Answers, ecu: &str| -> Vec<EcuResponse> {
            let replies = answers.positive.iter().filter(|reply| reply.ecu == ecu);
            replies.cloned().collect()
        };
        let positive = ecus
            .iter()
            .flat_map(|ecu| {
                let known = of(&first, ecu);
                if known.is_empty() || self.listed(&again, ecu) > self.listed(&first, ecu) {
                    of(&again, ecu)
                } else {
                    known
                }
            })
            .collect();
        let is_heard = |ecu: &str| {
            !again.damaged.contains(ecu)
                && (again.positive.iter().chain(&again.refused)).any(|reply| reply.ecu == ecu)
        };
        Answers {
            positive,
            refused: (first.refused.iter())
                .filter(|reply| !ecus.contains(&reply.ecu.as_str()))
                .cloned()
                .collect(),
            damaged: (first.damaged.iter())
                .filter(|ecu| !is_heard(ecu))
                .cloned()
                .collect(),
            failure: None,
        }
    }

    /// The ECUs whose stored codes may not all be in `answers`, by what each of them counts.
    fn missing_stored_codes(&self, answers: &Answers, counts: &Counts) -> Vec<MissingAnswer> {
        let silent = self.ecus.silent(&STORED, answers);
        let ecus: BTreeSet<&str> = (answers.damaged.iter())
            .chain(&silent)
            .chain(answers.refused.iter().map(|reply| &reply.ecu))
            .chain(counts.keys())
            .map(String::as_str)
            .collect();
        let missing = ecus.into_iter().filter_map(|ecu| {
            let count = counts.get(ecu);
            let refusal = answers.refusal(ecu);
            let is_damaged = answers.damaged.contains(ecu);
            let has_codes =
                count.is_some() || self.ecus.has_fault_codes(ecu, &STORED, answers.count());
            let has_answered = answers.positive.iter().any(|reply| reply.ecu == ecu);

            let reason = if is_damaged && !ecu.is_empty() {
                MissingReason::Damaged
            } else if count.is_some_and(|&count| count <= self.listed(answers, ecu)) {
                return None;
            } else if is_damaged {
                MissingReason::Damaged
            } else if let Some(code) = refusal {
                if !has_codes && NO_SUCH_SERVICE.contains(&code) {
                    return None;
                }
                MissingReason::Refused { code }
            } else if silent.iter().any(|silent| silent == ecu) || !has_answered {
                if !has_codes {
                    return None;
                }
                MissingReason::NoAnswer
            } else {
                MissingReason::CodesNotListed
            };
            Some(MissingAnswer::new(ecu, STORED[0], reason))
        });
        tidy(missing.collect())
    }
}
