//! Who answers requests for the whole car, and whose answer is missing. One ECU's answer never
//! stands for the car.

use std::collections::{BTreeMap, BTreeSet};

use crate::pid::supported_pids;
use crate::{EcuResponse, MissingAnswer, MissingReason, ObdError};

/// The refusals that mean "I don't have that", as opposed to "not now".
pub(crate) const NO_SUCH_SERVICE: [u8; 4] = [0x11, 0x12, 0x7E, 0x7F];

/// Refusals that asking again doesn't change, because the ECU doesn't know the request, or not in
/// this session: general reject, service or sub-function not supported (also in the active session;
/// 80 is KWP 2000's code for that), wrong format, out of range.
pub(crate) const NOT_SUPPORTED: [u8; 8] = [0x10, 0x11, 0x12, 0x13, 0x31, 0x7E, 0x7F, 0x80];

/// The refusal "busy, repeat request".
pub(crate) const BUSY: u8 = 0x21;

/// What came back to a request for every ECU, by ECU.
#[derive(Debug)]
pub(crate) struct Answers {
    pub positive: Vec<EcuResponse>,
    /// `7F <service> <code>`.
    pub refused: Vec<EcuResponse>,
    /// ECUs whose answer was cut short or garbled; empty for one that can't be told.
    pub damaged: BTreeSet<String>,
    /// `None` if there is a positive answer.
    pub failure: Option<ObdError>,
}

impl Answers {
    /// The positive answers, or why there is none.
    pub fn into_positive(self) -> Result<Vec<EcuResponse>, ObdError> {
        self.failure.map_or(Ok(self.positive), Err)
    }

    pub fn count(&self) -> usize {
        self.positive.len() + self.refused.len()
    }

    fn all(&self) -> impl Iterator<Item = &EcuResponse> {
        self.positive.iter().chain(&self.refused)
    }

    /// The code with which `ecu` refused.
    pub fn refusal(&self, ecu: &str) -> Option<u8> {
        let refusal = self.refused.iter().find(|reply| reply.ecu == ecu)?;
        Some(refusal.data[2])
    }

    fn is_busy(&self) -> bool {
        self.refused.iter().any(|reply| reply.data[2] == BUSY)
    }

    /// With the answers to the same request, `again`, in place of those missing here.
    pub fn healed_by(self, again: Self) -> Self {
        if self
            .all()
            .chain(again.all())
            .all(|reply| reply.ecu.is_empty())
        {
            // Nobody knows whose answers these are: the better of the two.
            let is_better = if again.damaged.len() == self.damaged.len() {
                again.count() > self.count()
            } else {
                again.damaged.len() < self.damaged.len()
            };
            return if is_better { again } else { self };
        }
        // By ECU, the first whole answer, or else the first there is.
        let is_whole = |answers: &Self, reply: &EcuResponse| !answers.damaged.contains(&reply.ecu);
        let (mut positive, mut partial) = (Vec::new(), Vec::new());
        for answers in [&self, &again] {
            for reply in &answers.positive {
                if is_whole(answers, reply) {
                    &mut positive
                } else {
                    &mut partial
                }
                .push(reply.clone());
            }
        }
        keep_first_of_each_ecu(&mut positive);
        let mut settled: BTreeSet<String> =
            positive.iter().map(|reply| reply.ecu.clone()).collect();
        positive.extend(
            partial
                .into_iter()
                .filter(|reply| !settled.contains(&reply.ecu)),
        );
        keep_first_of_each_ecu(&mut positive);

        let mut refused = [again.refused, self.refused].concat();
        keep_first_of_each_ecu(&mut refused);
        refused.retain(|reply| positive.iter().all(|answer| answer.ecu != reply.ecu));
        settled.extend(refused.iter().map(|reply| reply.ecu.clone()));

        let mut damaged = self.damaged;
        damaged.remove("");
        damaged.extend(again.damaged);
        damaged.retain(|ecu| !settled.contains(ecu));

        let failure = if !positive.is_empty() {
            None
        } else if again
            .failure
            .as_ref()
            .is_some_and(|error| !matches!(error, ObdError::NoData { .. }))
        {
            again.failure
        } else {
            self.failure
        };
        Self {
            positive,
            refused,
            damaged,
            failure,
        }
    }
}

fn keep_first_of_each_ecu(replies: &mut Vec<EcuResponse>) {
    let mut seen = BTreeSet::new();
    replies.retain(|reply| seen.insert(reply.ecu.clone()));
}

/// The ECUs that answer requests for the whole car: those that did when connecting, and any seen
/// since.
#[derive(Debug, Default)]
pub(crate) struct KnownEcus {
    /// By address, the mode 01 PIDs that each says it has.
    pids: BTreeMap<String, BTreeSet<u8>>,
    /// The same without addresses, for adapters that can't show them.
    unnamed: Vec<BTreeSet<u8>>,
    /// Who gave a positive answer, by request (see [`key`]).
    answered: BTreeMap<Vec<u8>, BTreeSet<String>>,
    /// The most positive answers there were to a request, also without addresses.
    most_answers: BTreeMap<Vec<u8>, usize>,
    /// Those that count no stored codes and don't answer when asked to list them.
    without_lists: BTreeSet<String>,
}

/// Requests are told apart by service and, if there is one, PID.
fn key(request: &[u8]) -> &[u8] {
    &request[..request.len().min(2)]
}

impl KnownEcus {
    /// The ECUs that answered the first "PIDs supported" request, 01 00.
    pub fn connected(first: &[EcuResponse]) -> Self {
        let mut known = Self::default();
        let lists = first
            .iter()
            .map(|reply| (&reply.ecu, supported_pids(&reply.data[2..], 0x00)));
        if first.iter().all(|reply| reply.ecu.is_empty()) {
            known.unnamed = lists.map(|(_, pids)| pids).collect();
        } else {
            known.pids = lists
                .filter(|(ecu, _)| !ecu.is_empty())
                .map(|(ecu, pids)| (ecu.clone(), pids))
                .collect();
        }
        known
    }

    fn is_empty(&self) -> bool {
        self.pids.is_empty() && self.unnamed.is_empty()
    }

    /// The engine's address, which is the lowest; `None` if addresses aren't known.
    pub fn main(&self) -> Option<&str> {
        self.pids.keys().next().map(String::as_str)
    }

    /// Of all those known; none if addresses aren't shown.
    pub fn addresses(&self) -> impl Iterator<Item = &str> {
        self.pids.keys().map(String::as_str)
    }

    /// Learns from positive `answers` to `request`: who is there, and what they answer.
    pub fn see(&mut self, request: &[u8], answers: &[EcuResponse]) {
        let most = self.most_answers.entry(key(request).to_vec()).or_default();
        *most = answers.len().max(*most);
        for EcuResponse { ecu, data } in answers.iter().filter(|answer| !answer.ecu.is_empty()) {
            let pids = self.pids.entry(ecu.clone()).or_default();
            if let [0x01, base] = *request {
                if base % 0x20 == 0 {
                    pids.extend(supported_pids(data.get(2..).unwrap_or_default(), base));
                }
            }
            self.answered
                .entry(key(request).to_vec())
                .or_default()
                .insert(ecu.clone());
        }
    }

    /// The first ECU that says it has this mode 01 PID; `None` if that isn't known.
    fn owner_of(&self, pid: u8) -> Option<&str> {
        self.pids
            .iter()
            .find(|(_, pids)| pids.contains(&pid))
            .map(|(ecu, _)| ecu.as_str())
    }

    /// Whether `reply` is from the first ECU that has `pid`, usually the engine, or no other is
    /// known to have it.
    pub fn is_engines(&self, pid: u8, reply: &EcuResponse) -> bool {
        self.owner_of(pid)
            .is_none_or(|owner| reply.ecu.as_str() <= owner)
    }

    /// Of `replies` to a request for `pid`, the engine's; another ECU's doesn't stand in for it.
    pub fn engines_reply(&self, pid: u8, replies: Vec<EcuResponse>) -> Option<EcuResponse> {
        let first = replies.into_iter().min_by(|a, b| a.ecu.cmp(&b.ecu));
        first.filter(|reply| self.is_engines(pid, reply))
    }

    /// Whether some answer may be missing that is worth asking for again.
    pub fn may_lack(&self, request: &[u8], answers: &Answers) -> bool {
        !self.is_empty()
            && (!answers.damaged.is_empty()
                || answers.is_busy()
                || !self.silent(request, answers).is_empty())
    }

    /// The ECUs from which nothing came, or one empty address if it can't be told which. Not those
    /// that needn't answer a PID.
    pub fn silent(&self, request: &[u8], answers: &Answers) -> Vec<String> {
        let pid = if request[0] == 0x01 {
            request.get(1)
        } else {
            None
        };
        if !self.unnamed.is_empty() {
            let has_it = |pids: &&BTreeSet<u8>| pid.is_none_or(|pid| pids.contains(pid));
            let expected = self.unnamed.iter().filter(has_it).count();
            return if answers.count() < expected {
                vec![String::new()]
            } else {
                vec![]
            };
        }
        let is_silent = |(ecu, pids): &(&String, &BTreeSet<u8>)| {
            let is_expected =
                pid.is_none_or(|pid| pids.contains(pid)) || self.answered_before(ecu, request, 0);
            let is_heard =
                answers.damaged.contains(*ecu) || answers.all().any(|reply| reply.ecu == **ecu);
            is_expected && !is_heard
        };
        let silent = self.pids.iter().filter(is_silent);
        silent.map(|(ecu, _)| ecu.clone()).collect()
    }

    /// Whether `ecu` once answered `request`. Without its address, whether more ECUs did than now,
    /// `count`.
    pub fn answered_before(&self, ecu: &str, request: &[u8], count: usize) -> bool {
        let request = key(request);
        if ecu.is_empty() {
            self.most_answers
                .get(request)
                .is_some_and(|&most| most > count)
        } else {
            self.answered
                .get(request)
                .is_some_and(|ecus| ecus.contains(ecu))
        }
    }

    /// Whether `ecu` keeps fault codes: it says that it has the number of them (PID 01), or listed
    /// some when asked with `stored`, the request for them. For `count`, see
    /// [`answered_before`](Self::answered_before).
    pub fn has_fault_codes(&self, ecu: &str, stored: &[u8], count: usize) -> bool {
        const STATUS: u8 = 0x01;
        let has_status = || {
            if ecu.is_empty() {
                let unnamed = self.unnamed.iter();
                unnamed.filter(|pids| pids.contains(&STATUS)).count() > count
            } else {
                self.pids
                    .get(ecu)
                    .is_some_and(|pids| pids.contains(&STATUS))
            }
        };
        self.answered_before(ecu, stored, count) || has_status()
    }

    /// Learns that `ecu` counts no stored codes, and didn't answer when asked to list them.
    pub fn see_without_list(&mut self, ecu: String) {
        self.without_lists.insert(ecu);
    }

    /// Whether `ecu` has to confirm a clear: it keeps fault codes, and isn't one that never says a
    /// word about them. For `stored` and `count`, see [`has_fault_codes`](Self::has_fault_codes).
    pub fn must_clear(&self, ecu: &str, stored: &[u8], count: usize) -> bool {
        self.has_fault_codes(ecu, stored, count)
            && (!self.without_lists.contains(ecu)
                || self.main() == Some(ecu)
                || self.answered_before(ecu, stored, 0))
    }

    /// The ECUs that have to confirm a clear, as far as is known.
    pub fn to_clear(&self, stored: &[u8]) -> Vec<String> {
        let ecus = self.pids.keys();
        ecus.filter(|ecu| self.must_clear(ecu, stored, 0))
            .cloned()
            .collect()
    }

    /// What is missing from `answers`. Silence is also how an ECU says that it doesn't have the
    /// service, so it only counts from one that `must_answer`. The same goes for a refusal that
    /// says so, and `must_have`.
    pub fn missing(
        &self,
        request: &[u8],
        answers: &Answers,
        must_answer: impl Fn(&str) -> bool,
        must_have: impl Fn(&str) -> bool,
    ) -> Vec<MissingAnswer> {
        let missing = |ecu: &str, reason| MissingAnswer::new(ecu, request[0], reason);
        let silent = self.silent(request, answers);
        let silent = (silent.iter())
            .filter(|ecu| must_answer(ecu))
            .map(|ecu| missing(ecu, MissingReason::NoAnswer));
        let refused = answers.refused.iter().filter_map(|reply| {
            let code = reply.data[2];
            (!NO_SUCH_SERVICE.contains(&code) || must_have(&reply.ecu))
                .then(|| missing(&reply.ecu, MissingReason::Refused { code }))
        });
        let damaged = (answers.damaged.iter()).map(|ecu| missing(ecu, MissingReason::Damaged));
        tidy(silent.chain(refused).chain(damaged).collect())
    }
}

/// By address, each ECU once. One that can't be told is probably among the others, if there are
/// any.
pub(crate) fn tidy(mut missing: Vec<MissingAnswer>) -> Vec<MissingAnswer> {
    let mut seen = BTreeSet::new();
    missing.retain(|answer| seen.insert(answer.ecu.clone()));
    missing.sort_by(|a, b| a.ecu.cmp(&b.ecu));
    if missing.iter().any(|answer| !answer.ecu.is_empty()) {
        missing.retain(|answer| !answer.ecu.is_empty());
    }
    missing
}
