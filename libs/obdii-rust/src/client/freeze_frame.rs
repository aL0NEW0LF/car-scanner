//! The values saved with a fault code, by the engine or another ECU.

use std::collections::BTreeSet;

use super::trouble_codes::STATUS;
use super::{ObdClient, optional};
use crate::ecus::tidy;
use crate::pid::supported_pids;
use crate::{Dtc, FreezeFrame, MissingAnswer, MissingReason, ObdError, PidSpec};

const SERVICE: u8 = 0x02;

impl ObdClient {
    /// Reads freeze frame number `frame` (mode 02): the fault code that it was saved for, and
    /// every value in it that can be decoded. Usually there is only number 0. `None` if the car
    /// doesn't have mode 02.
    ///
    /// ```
    /// # use obdii::simulator::{DemoScenario, SimulatedElm327, SimulatedTime};
    /// # use obdii::ObdClient;
    /// # async_io::block_on(async {
    /// # let car = SimulatedElm327::new(DemoScenario::IbizaRunning).with_time(SimulatedTime::new());
    /// # let client = ObdClient::new(car);
    /// # client.connect().await?;
    /// if let Some(frame) = client.read_freeze_frame(0).await? {
    ///     if let Some(code) = frame.dtc {
    ///         println!("When {code} was stored:");
    ///     }
    ///     for value in &frame.values {
    ///         println!("{}: {} {}", value.name, value.text, value.unit);
    ///     }
    /// #   assert_eq!(frame.dtc.unwrap().to_string(), "P0301");
    /// }
    /// # Ok::<(), obdii::ObdError>(())
    /// # }).unwrap();
    /// ```
    ///
    /// With several ECUs, it is the engine's, or if that has none, the one of the next ECU that
    /// does. An ECU whose answer didn't come, even when asked again, may have one: see
    /// [`FreezeFrame::missing`].
    ///
    /// # Errors
    ///
    /// Only [`ObdError::ConnectionLost`]. If the adapter reports an error or doesn't finish its
    /// reply, that is in [`FreezeFrame::missing`]; a single value that can't be read is left out.
    pub async fn read_freeze_frame(&self, frame: u8) -> Result<Option<FreezeFrame>, ObdError> {
        let request = [SERVICE, 0x02, frame];
        let Some(mut answers) = optional(self.ask_every_ecu(&request).await)? else {
            return Ok(Some(FreezeFrame {
                dtc: None,
                values: vec![],
                missing: vec![MissingAnswer::unfinished(SERVICE)],
            }));
        };
        answers.positive.sort_by(|a, b| a.ecu.cmp(&b.ecu));
        let (whole, short): (Vec<_>, Vec<_>) =
            (answers.positive.iter()).partition(|reply| reply.data.len() >= 5);
        // An ECU without a frame answers too, with 00 00 for the code.
        let found = whole.iter().find_map(|reply| {
            let dtc = Dtc::from_bytes([reply.data[3], reply.data[4]])?;
            Some((reply.ecu.as_str(), dtc))
        });
        // Not every ECU has mode 02. One that counts stored codes should have saved a frame with
        // them.
        let may_have_one = found.is_none() && !whole.is_empty() && {
            let ecus = &self.car().ecus;
            let silent = ecus.silent(&request, &answers);
            silent.iter().any(|ecu| ecus.main() != Some(ecu))
        };
        let status = if may_have_one {
            optional(self.ask_every_ecu(&STATUS).await)?
        } else {
            None
        };
        let mut missing = {
            let car = self.car();
            let (counts, _) = car.stored_code_counts(status.as_ref());
            let must_answer = |ecu: &str| {
                car.ecus.answered_before(ecu, &request, answers.count())
                    || (!whole.is_empty() && car.ecus.main() == Some(ecu))
                    || counts.get(ecu).is_some_and(|&count| count > 0)
            };
            let mut missing = car.ecus.missing(&request, &answers, must_answer, |_| false);
            let short = short.iter();
            missing.extend(
                short.map(|reply| MissingAnswer::new(&reply.ecu, SERVICE, MissingReason::Damaged)),
            );
            tidy(missing)
        };
        let Some((ecu, dtc)) = found else {
            let is_supported = !whole.is_empty() || !missing.is_empty();
            return Ok(is_supported.then_some(FreezeFrame {
                dtc: None,
                values: vec![],
                missing,
            }));
        };

        // The frame of an ECU that comes later wouldn't be the one returned.
        missing.retain(|answer| answer.ecu.as_str() < ecu || answer.ecu.is_empty());
        let mut values = Vec::new();
        for spec in self.pids_in_frame(ecu, frame).await? {
            if let Some(data) = self.read_from_frame(ecu, spec.pid, frame).await? {
                values.extend(spec.decode(&data));
            }
        }
        Ok(Some(FreezeFrame {
            dtc: Some(dtc),
            values,
            missing,
        }))
    }

    /// The values in the frame of `ecu` that can be decoded.
    async fn pids_in_frame(
        &self,
        ecu: &str,
        frame: u8,
    ) -> Result<impl Iterator<Item = &'static PidSpec> + use<>, ObdError> {
        let mut stored = BTreeSet::new();
        for base in (0x00..=0xE0).step_by(0x20) {
            if base != 0x00 && !stored.contains(&base) {
                break;
            }
            let Some(mask) = self.read_from_frame(ecu, base, frame).await? else {
                break;
            };
            stored.extend(supported_pids(&mask, base));
        }
        // Some ECUs don't answer "02 00": try the PIDs they support live instead.
        if stored.is_empty() {
            stored = self.supported_pids();
        }
        let is_stored = move |spec: &&PidSpec| stored.contains(&spec.pid);
        Ok(PidSpec::all().iter().filter(is_stored))
    }

    /// The data that `ecu` saved for `pid`; `None` if it doesn't answer.
    async fn read_from_frame(
        &self,
        ecu: &str,
        pid: u8,
        frame: u8,
    ) -> Result<Option<Vec<u8>>, ObdError> {
        let replies = optional(self.request(&[SERVICE, pid, frame]).await)?.unwrap_or_default();
        let reply = replies.into_iter().find(|reply| reply.ecu == ecu);
        // After the service, the PID and the number of the frame.
        Ok(reply.map(|reply| reply.data.get(3..).unwrap_or_default().to_vec()))
    }
}
