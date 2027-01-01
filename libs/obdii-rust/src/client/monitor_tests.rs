//! The results of every ECU's self-tests in detail (mode 06).

use std::collections::{BTreeMap, BTreeSet};

use super::{ObdClient, optional};
use crate::ecus::{BUSY, NOT_SUPPORTED};
use crate::monitor_tests::parse;
use crate::pid::supported_pids;
use crate::{EcuResponse, MonitorTests, ObdError};

const SERVICE: u8 = 0x06;

/// Monitor IDs per list: `06 00` lists 01 to 20, `06 20` lists 21 to 40…
const RANGE: u8 = 0x20;

/// The IDs that the car lists, those of further lists included, each with the ECUs that list it.
type Listed = BTreeMap<u8, BTreeSet<String>>;

impl ObdClient {
    /// Reads the results of the ECUs' self-tests (mode 06), from every ECU that answers: more
    /// detail than [`read_readiness`](Self::read_readiness), which only says whether they have run.
    ///
    /// `None` if the car doesn't report them, or not in the standard way: before CAN (K-line and
    /// J1850), each car maker had its own layout, so nothing is asked there. A car that stays silent
    /// counts as not reporting them only if it still answers something else.
    ///
    /// ```
    /// # use obdii::simulator::{DemoScenario, SimulatedElm327, SimulatedTime};
    /// use obdii::{MonitorTestStatus, ObdClient};
    ///
    /// # async_io::block_on(async {
    /// # let car = SimulatedElm327::new(DemoScenario::IbizaRunning).with_time(SimulatedTime::new());
    /// # let client = ObdClient::new(car);
    /// # client.connect().await?;
    /// if let Some(tests) = client.read_monitor_tests().await? {
    ///     let failed = tests.results.iter().filter(|test| test.status() == MonitorTestStatus::Failed);
    ///     for test in failed {
    ///         // Catalyst, bank 1: 0.56000, at least 0.70001
    ///         println!("{}: {test}", test.monitor_name().unwrap_or_default());
    /// #       assert!(test.monitor_id != 0x21 || test.to_string() == "0.56000, at least 0.70001");
    ///     }
    /// }
    /// # Ok::<(), obdii::ObdError>(())
    /// # }).unwrap();
    /// ```
    ///
    /// It takes one request per monitor, often dozens. Once the car has listed its monitors, one
    /// that can't be read is in [`MonitorTests::unread`], unless that goes for all of them: the
    /// first error is then returned.
    ///
    /// # Errors
    ///
    /// - [`ObdError::NoData`] if the car doesn't answer at all, e.g. with the ignition off.
    /// - [`ObdError::NegativeResponse`] if it refuses for the moment.
    /// - [`ObdError::Adapter`] if the adapter reports an error, or the reply makes no sense.
    /// - [`ObdError::Timeout`] if the adapter doesn't finish its reply in time.
    /// - [`ObdError::ConnectionLost`] if the link fails.
    pub async fn read_monitor_tests(&self) -> Result<Option<MonitorTests>, ObdError> {
        self.read_monitor_tests_with(|_, _| {}).await
    }

    /// The same as [`read_monitor_tests`](Self::read_monitor_tests). After each monitor,
    /// `on_progress` is told how many are done, and how many there are.
    ///
    /// # Errors
    ///
    /// Those of [`read_monitor_tests`](Self::read_monitor_tests).
    pub async fn read_monitor_tests_with(
        &self,
        mut on_progress: impl FnMut(usize, usize),
    ) -> Result<Option<MonitorTests>, ObdError> {
        if !self.car().bus.is_can() {
            return Ok(None);
        }
        let mut unread = BTreeSet::new();
        let Some(mut monitors) = self.list_monitors(&mut unread).await? else {
            return Ok(None);
        };
        monitors.retain(|id, _| id % RANGE != 0);

        let mut results = vec![];
        let mut first_error = None;
        for (i, (&id, ecus)) in monitors.iter().enumerate() {
            match self.request_patiently(&[SERVICE, id]).await {
                Ok(replies) => {
                    let mut is_complete = is_from_all(&replies, ecus);
                    for reply in &replies {
                        let (tests, is_whole) = parse(reply);
                        results.extend(tests);
                        is_complete &= is_whole;
                    }
                    if !is_complete {
                        unread.insert(id);
                    }
                }
                Err(error) if error.is_connection_lost() => return Err(error),
                Err(error) => {
                    unread.insert(id);
                    first_error.get_or_insert(error);
                }
            }
            on_progress(i + 1, monitors.len());
        }
        match first_error {
            Some(error) if results.is_empty() => Err(error),
            _ => Ok(Some(MonitorTests {
                results,
                unread: unread.into_iter().collect(),
            })),
        }
    }

    /// The monitors of the car; `None` if it doesn't do mode 06. Lists that couldn't be read are
    /// added to `unread`.
    async fn list_monitors(&self, unread: &mut BTreeSet<u8>) -> Result<Option<Listed>, ObdError> {
        let mut replies = match self.request_patiently(&[SERVICE, 0x00]).await {
            Ok(replies) => replies,
            Err(ObdError::NegativeResponse { code, .. }) if NOT_SUPPORTED.contains(&code) => {
                return Ok(None);
            }
            // To a request for all ECUs, silence is also how one says that it doesn't support it.
            Err(ObdError::NoData { .. }) => {
                self.request_patiently(&[0x01, 0x00]).await?;
                return Ok(None);
            }
            Err(error) => return Err(error),
        };
        if !replies.iter().any(has_list) {
            let data: Vec<_> = (replies.iter())
                .map(|reply| format!("{:02X?}", reply.data))
                .collect();
            return Err(ObdError::Adapter {
                command: "0600".into(),
                reply: format!("unexpected reply: {}", data.join(" / ")),
            });
        }

        // Another ECU's list doesn't stand for the engine's.
        let engine = self.car().ecus.main().map(str::to_owned);
        if let Some(engine) = engine.filter(|engine| !is_from(&replies, engine)) {
            let again = optional(self.ask_every_ecu(&[SERVICE, 0x00]).await)?;
            let refusal = again.as_ref().and_then(|again| again.refusal(&engine));
            let mut positive = again.map_or(vec![], |again| again.positive);
            positive.retain(|reply| reply.ecu == engine);
            if positive.is_empty() && !refusal.is_some_and(|code| NOT_SUPPORTED.contains(&code)) {
                unread.insert(0x00);
            }
            replies.extend(positive);
        }

        let mut listed = Listed::new();
        let mut base = 0x00;
        loop {
            let expected = listed.get(&base).cloned().unwrap_or_default();
            if !replies.iter().all(has_list) || !is_from_all(&replies, &expected) {
                unread.insert(base);
            }
            for EcuResponse { ecu, data } in &replies {
                for id in supported_pids(data.get(2..).unwrap_or_default(), base) {
                    listed.entry(id).or_default().insert(ecu.clone());
                }
            }
            match base.checked_add(RANGE) {
                Some(next) if listed.contains_key(&next) => base = next,
                _ => return Ok(Some(listed)),
            }
            let Some(next) = optional(self.request_patiently(&[SERVICE, base]).await)? else {
                unread.insert(base);
                return Ok(Some(listed));
            };
            replies = next;
        }
    }

    /// Asks once more after a lost or garbled reply, or if the ECU is busy: with dozens of
    /// requests, it happens.
    async fn request_patiently(&self, request: &[u8]) -> Result<Vec<EcuResponse>, ObdError> {
        match self.request(request).await {
            Err(ObdError::NoData { .. } | ObdError::Adapter { .. }) => {}
            Err(ObdError::NegativeResponse { code: BUSY, .. }) => self.wait_after_refusal().await?,
            result => return result,
        }
        self.request(request).await
    }
}

/// `46`, the base and 4 bytes.
fn has_list(reply: &EcuResponse) -> bool {
    reply.data.len() >= 6
}

fn is_from(replies: &[EcuResponse], ecu: &str) -> bool {
    replies.iter().any(|reply| reply.ecu == ecu)
}

fn is_from_all(replies: &[EcuResponse], ecus: &BTreeSet<String>) -> bool {
    ecus.iter().all(|ecu| is_from(replies, ecu))
}
