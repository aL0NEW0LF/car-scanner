use std::fmt;

use crate::Dtc;
use crate::error::describe_refusal;

/// The fault codes of every ECU that answered: see
/// [`ObdClient::read_trouble_codes`](crate::ObdClient::read_trouble_codes).
///
/// An empty list only means "no codes" if nothing is [`missing`](Self::missing) from it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct TroubleCodes {
    /// Mode 03: confirmed codes, the ones that light the check-engine lamp. There may be more:
    /// see [`stored_known`](Self::stored_known).
    pub stored: Vec<Dtc>,
    /// Mode 07: detected during the current or the last driving cycle. Many cars list codes here
    /// that are confirmed and [`stored`](Self::stored) too. Also empty if they couldn't be read:
    /// see [`pending_known`](Self::pending_known).
    pub pending: Vec<Dtc>,
    /// Mode 0A: codes that a scan tool can't clear. `None` if they couldn't be read, usually
    /// because the car doesn't have this mode (before about 2010), but also after an error, which
    /// is in [`missing`](Self::missing) then.
    pub permanent: Option<Vec<Dtc>>,
    /// The answers that are missing from the three lists: their
    /// [`service`](MissingAnswer::service) is 03, 07 or 0A.
    pub missing: Vec<MissingAnswer>,
}

impl TroubleCodes {
    /// False if an ECU's answer to mode 03 is missing: there may be more
    /// [`stored`](Self::stored) codes than those in the list.
    pub fn stored_known(&self) -> bool {
        self.is_whole(0x03)
    }

    /// False if an ECU's answer to mode 07 is missing: there may be more
    /// [`pending`](Self::pending) codes than those in the list.
    pub fn pending_known(&self) -> bool {
        self.is_whole(0x07)
    }

    fn is_whole(&self, service: u8) -> bool {
        self.missing.iter().all(|answer| answer.service != service)
    }
}

/// An answer that is missing from what the whole car was asked: one of its computers (ECUs) should
/// have given it.
///
/// What the others said doesn't stand for it, so a result with a missing answer may leave out
/// fault codes, for example.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct MissingAnswer {
    /// The ECU's address, as in [`EcuResponse::ecu`](crate::EcuResponse::ecu); empty if it isn't
    /// known which ECU it was.
    pub ecu: String,
    /// The OBD-II service asked for, such as 03 for stored fault codes.
    pub service: u8,
    /// What became of it.
    pub reason: MissingReason,
}

/// Why an answer [is missing](MissingAnswer).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum MissingReason {
    /// Nothing came from the ECU.
    NoAnswer,
    /// Its answer was cut short or garbled, or the adapter reported an error in its place.
    Damaged,
    /// It refused, for another reason than not having the service.
    Refused {
        /// The code in its refusal, `7F <service> <code>`.
        code: u8,
    },
    /// It counts more stored fault codes (mode 01 PID 01) than it listed.
    CodesNotListed,
}

impl MissingAnswer {
    pub(crate) fn new(ecu: impl Into<String>, service: u8, reason: MissingReason) -> Self {
        Self {
            ecu: ecu.into(),
            service,
            reason,
        }
    }

    /// For a reply that the adapter didn't finish: nobody knows whose it was.
    pub(crate) fn unfinished(service: u8) -> Self {
        Self::new("", service, MissingReason::Damaged)
    }

    /// Whether it is only a damaged line in the reply, of which nobody knows whose it was.
    pub(crate) fn is_anyones(&self) -> bool {
        self.ecu.is_empty() && self.reason == MissingReason::Damaged
    }
}

/// In English, for a log: `no answer`, `refused: conditions not correct (22)`.
impl fmt::Display for MissingReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoAnswer => f.write_str("no answer"),
            Self::Damaged => f.write_str("damaged answer"),
            Self::Refused { code } => {
                write!(f, "refused: {} ({code:02X})", describe_refusal(*code))
            }
            Self::CodesNotListed => f.write_str("not every code listed"),
        }
    }
}
