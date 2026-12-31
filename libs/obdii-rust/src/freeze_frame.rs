use crate::{Dtc, MissingAnswer, PidValue};

/// Values that an ECU saved at the moment it stored a fault code: see
/// [`ObdClient::read_freeze_frame`](crate::ObdClient::read_freeze_frame).
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct FreezeFrame {
    /// The fault code that it was saved for. `None` if no ECU that answered has a frame: there is
    /// none, unless an answer is [`missing`](Self::missing).
    pub dtc: Option<Dtc>,
    /// What was saved, as far as this library can decode it, by PID.
    pub values: Vec<PidValue>,
    /// ECUs whose answer didn't come, so that they may have a frame that should be here instead.
    pub missing: Vec<MissingAnswer>,
}
