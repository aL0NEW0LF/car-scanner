//! The check-engine light and the self-tests of every ECU.

use super::trouble_codes::{STATUS, STORED};
use super::{ObdClient, optional};
use crate::ecus::tidy;
use crate::{MissingAnswer, MissingReason, ObdError, Readiness};

const WARM_UPS_SINCE_CLEAR: u8 = 0x30;
const KM_SINCE_CLEAR: u8 = 0x31;

impl ObdClient {
    /// Reads whether the check-engine light is asked for and which self-tests have run (mode 01
    /// PID 01), with the warm-ups (PID 30) and the distance (PID 31) since the codes were cleared.
    /// `None` if no ECU gave its status.
    ///
    /// ```
    /// # use obdii::simulator::{DemoScenario, SimulatedElm327, SimulatedTime};
    /// # use obdii::ObdClient;
    /// # async_io::block_on(async {
    /// # let car = SimulatedElm327::new(DemoScenario::IbizaRunning).with_time(SimulatedTime::new());
    /// # let client = ObdClient::new(car);
    /// # client.connect().await?;
    /// if let Some(readiness) = client.read_readiness().await? {
    ///     println!("Check-engine light: {}", if readiness.mil_on { "on" } else { "off" });
    ///     for monitor in readiness.incomplete() {
    ///         println!("{} hasn't run yet", monitor.name);
    ///     }
    /// #   assert_eq!(readiness.incomplete().count(), 1);
    /// }
    /// # Ok::<(), obdii::ObdError>(())
    /// # }).unwrap();
    /// ```
    ///
    /// With several ECUs, the light is on if one of them asks for it, the stored codes are added
    /// up, and a test is complete if it is in every ECU that has it. The warm-ups and the distance
    /// are the engine's. An ECU whose status didn't come, even when asked again, is in
    /// [`Readiness::missing`].
    ///
    /// # Errors
    ///
    /// Only [`ObdError::ConnectionLost`].
    pub async fn read_readiness(&self) -> Result<Option<Readiness>, ObdError> {
        let Some(mut answers) = optional(self.ask_every_ecu(&STATUS).await)? else {
            return Ok(None);
        };
        answers.positive.sort_by(|a, b| a.ecu.cmp(&b.ecu));
        let mut whole = Vec::new();
        let mut short = Vec::new();
        for reply in &answers.positive {
            match reply.data[..] {
                [_, _, a, b, c, d, ..] => whole.push(Readiness::parse([a, b, c, d])),
                _ => short.push(MissingAnswer::new(
                    &reply.ecu,
                    STATUS[0],
                    MissingReason::Damaged,
                )),
            }
        }
        if whole.is_empty() {
            return Ok(None);
        }
        let mut missing = {
            let ecus = &self.car().ecus;
            let has_codes = |ecu: &str| ecus.has_fault_codes(ecu, &STORED, 0);
            ecus.missing(&STATUS, &answers, |_| true, has_codes)
        };
        missing.extend(short);

        let engine = whole.remove(0);
        let mut car = Readiness::combine(engine, &whole);
        car.missing = tidy(missing);
        if let Some(data) = self.read_from_engine(WARM_UPS_SINCE_CLEAR).await? {
            car.warm_ups_since_clear = data.first().copied();
        }
        if let Some(&[high, low, ..]) = self.read_from_engine(KM_SINCE_CLEAR).await?.as_deref() {
            car.km_since_clear = Some(u16::from_be_bytes([high, low]));
        }
        Ok(Some(car))
    }

    /// The engine's data for a mode 01 PID; `None` if it doesn't support or answer it.
    async fn read_from_engine(&self, pid: u8) -> Result<Option<Vec<u8>>, ObdError> {
        if !self.car().supported_pids.contains(&pid) {
            return Ok(None);
        }
        let Some(answers) = optional(self.ask_every_ecu(&[0x01, pid]).await)? else {
            return Ok(None);
        };
        let reply = self.car().ecus.engines_reply(pid, answers.positive);
        Ok(reply.map(|reply| reply.data[2..].to_vec()))
    }
}
