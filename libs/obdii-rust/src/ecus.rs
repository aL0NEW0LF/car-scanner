//! Who answers requests for the whole car, and whose answer is missing. One ECU's answer never
//! stands for the car.

use std::collections::{BTreeMap, BTreeSet};

use crate::EcuResponse;
use crate::ObdError;
use crate::pid::supported_pids;

/// The refusal "busy, repeat request".
const BUSY: u8 = 0x21;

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

    fn count(&self) -> usize {
        self.positive.len() + self.refused.len()
    }

    fn all(&self) -> impl Iterator<Item = &EcuResponse> {
        self.positive.iter().chain(&self.refused)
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

    /// Learns from positive `answers` to `request`: who is there, and what they answer.
    pub fn see(&mut self, request: &[u8], answers: &[EcuResponse]) {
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

    /// Whether some answer may be missing that is worth asking for again.
    pub fn may_lack(&self, request: &[u8], answers: &Answers) -> bool {
        !self.is_empty()
            && (!answers.damaged.is_empty()
                || answers.is_busy()
                || self.is_any_silent(request, answers))
    }

    /// Whether nothing came from one of the ECUs, not counting those that needn't answer a PID.
    fn is_any_silent(&self, request: &[u8], answers: &Answers) -> bool {
        let pid = if request[0] == 0x01 {
            request.get(1)
        } else {
            None
        };
        if !self.unnamed.is_empty() {
            let has_it = |pids: &&BTreeSet<u8>| pid.is_none_or(|pid| pids.contains(pid));
            return answers.count() < self.unnamed.iter().filter(has_it).count();
        }
        let before = self.answered.get(key(request));
        self.pids.iter().any(|(ecu, pids)| {
            let is_expected = pid.is_none_or(|pid| pids.contains(pid))
                || before.is_some_and(|ecus| ecus.contains(ecu));
            let is_heard =
                answers.damaged.contains(ecu) || answers.all().any(|reply| reply.ecu == *ecu);
            is_expected && !is_heard
        })
    }
}
