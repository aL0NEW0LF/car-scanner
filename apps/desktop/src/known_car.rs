//! Whether the car found after a reconnection is the one from before it: the adapter may have been
//! moved to another one meanwhile. A port of the Android app's `KnownCar.kt`.

use std::collections::BTreeSet;

use obdii::{AdapterInfo, ObdClient, ObdError};

/// How often the VIN is asked for again when the handshake didn't find the one from before.
const VIN_RETRIES: usize = 2;
const VIN_LENGTH: usize = 17;
/// Fewer different characters than this are no VIN, but what a computer has that never got one.
const MIN_DIFFERENT: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SameCar {
    /// Its VIN says so, or nothing says otherwise: many cars don't report a VIN, and a reply can
    /// get lost.
    Yes,
    /// Something is odd, but a lost or garbled reply can explain it.
    Unsure,
    No,
}

/// What is known about a car. It is only taken for another one on proof, as that drops what was read.
///
/// It holds the VIN, which is personal data: keep it in memory only. That is why it has no `Debug`.
#[derive(Clone)]
pub struct KnownCar {
    /// As it was when the user connected.
    first: AdapterInfo,
    /// Every VIN that one of its computers gave: a second-hand one may still have that of its
    /// first car.
    vins: BTreeSet<String>,
    /// What it was seen to have, whichever connection showed it.
    pids: BTreeSet<u8>,
    battery_voltage: Option<f64>,
}

impl KnownCar {
    pub fn new(first: &AdapterInfo) -> Self {
        Self {
            vins: plausible_vin(first).into_iter().collect(),
            pids: first.supported_pids.clone(),
            battery_voltage: first.battery_voltage,
            first: first.clone(),
        }
    }

    /// Compares with what the handshake found, `info`. If it doesn't have the VIN from before,
    /// `read_vins` asks again, once or twice: another VIN only counts when it was read twice.
    ///
    /// `info` gets the VIN if only a later try could read it and, unless this is another car, also
    /// what the car had before: a reply lost while reconnecting must not take its values away.
    ///
    /// # Errors
    ///
    /// Those of `read_vins`.
    pub async fn recognise(
        &mut self,
        info: &mut AdapterInfo,
        read_vins: impl AsyncFnMut() -> Result<Vec<String>, ObdError>,
    ) -> Result<SameCar, ObdError> {
        let same = self.compare(info, read_vins).await?;
        if same != SameCar::No {
            self.pids.extend(&info.supported_pids);
            self.battery_voltage = info.battery_voltage.or(self.battery_voltage);
            info.supported_pids.clone_from(&self.pids);
            info.battery_voltage = self.battery_voltage;
        }
        Ok(same)
    }

    async fn compare(
        &mut self,
        info: &mut AdapterInfo,
        mut read_vins: impl AsyncFnMut() -> Result<Vec<String>, ObdError>,
    ) -> Result<SameCar, ObdError> {
        let vin = plausible_vin(info);
        if vin.as_ref().is_some_and(|vin| self.vins.contains(vin)) {
            return Ok(SameCar::Yes);
        }
        let mut others: BTreeSet<String> = vin.iter().cloned().collect();
        if !self.vins.is_empty() {
            for _ in 0..VIN_RETRIES {
                let mut read = read_vins().await?;
                read.retain(|vin| is_plausible_vin(vin));
                if let Some(vin) = read.iter().find(|vin| self.vins.contains(*vin)) {
                    info.vin = Some(vin.clone());
                    return Ok(SameCar::Yes);
                }
                if let Some(vin) = read.iter().find(|vin| others.contains(*vin)) {
                    info.vin = Some(vin.clone());
                    return Ok(SameCar::No);
                }
                others.extend(read);
            }
        }

        let first = &self.first;
        let (bus_before, bus_now) = (bus_of(first), bus_of(info));
        let other_bus = bus_before.is_some() && bus_now.is_some() && bus_before != bus_now;
        // Lost replies only leave values out, so they rarely explain that each has some the other
        // hasn't.
        let (pids_before, pids_now) = (&first.supported_pids, &info.supported_pids);
        let other_values = !pids_before.is_subset(pids_now) && !pids_now.is_subset(pids_before);
        let other_ecus = !first.ecus.is_empty()
            && !info.ecus.is_empty()
            && !first.ecus.iter().any(|ecu| info.ecus.contains(ecu));
        let vin_gone = !self.vins.is_empty() && (!others.is_empty() || pids_before != pids_now);
        // A few cars answer on two kinds of bus, but with the same values.
        if other_bus && other_values {
            return Ok(SameCar::No);
        }
        if other_bus || other_values || other_ecus || vin_gone {
            return Ok(SameCar::Unsure);
        }
        // The first VIN this car gives: from now on, another one is another car's.
        self.vins.extend(vin);
        Ok(SameCar::Yes)
    }
}

/// The VIN that each of the car's computers reports, the engine's first; empty if none did.
///
/// # Errors
///
/// Only [`ObdError::ConnectionLost`].
pub async fn read_vins(client: &ObdClient) -> Result<Vec<String>, ObdError> {
    let mut replies = match client.request(&[0x09, 0x02]).await {
        Ok(replies) => replies,
        Err(error @ ObdError::ConnectionLost { .. }) => return Err(error),
        Err(_) => return Ok(Vec::new()),
    };
    replies.sort_by(|a, b| a.ecu.cmp(&b.ecu));
    let vin = |data: &[u8]| {
        // 49 02, how many follow, and the VIN, on K-line after some padding.
        let text = data.iter().skip(3).filter(|byte| byte.is_ascii_graphic());
        let text: Vec<char> = text.map(|byte| char::from(*byte)).collect();
        text[text.len().saturating_sub(VIN_LENGTH)..]
            .iter()
            .collect()
    };
    Ok(replies.iter().map(|reply| vin(&reply.data)).collect())
}

fn plausible_vin(info: &AdapterInfo) -> Option<String> {
    info.vin.clone().filter(|vin| is_plausible_vin(vin))
}

/// Not one cut short or garbled, nor what a computer reports that was never given one, such as all
/// zeros.
fn is_plausible_vin(vin: &str) -> bool {
    let is_allowed = |byte: u8| byte.is_ascii_digit() || byte.is_ascii_uppercase();
    vin.len() == VIN_LENGTH
        && vin.bytes().all(is_allowed)
        && vin.bytes().collect::<BTreeSet<_>>().len() >= MIN_DIFFERENT
}

/// The kind of bus, from the protocol as the adapter describes it (`AUTO, ISO 15765-4 (CAN
/// 11/500)`); `None` if it doesn't say.
fn bus_of(info: &AdapterInfo) -> Option<String> {
    let protocol = info.protocol.as_ref()?.to_uppercase();
    for kind in ["CAN 11/", "CAN 29/"] {
        if let Some((_, rest)) = protocol.split_once(kind) {
            let speed: String = rest.chars().take_while(char::is_ascii_digit).collect();
            if !speed.is_empty() {
                return Some(format!("{kind}{speed}"));
            }
        }
    }
    let buses = [
        ("PWM", "PWM"),
        ("VPW", "VPW"),
        // Two protocols on the same wire: which one a search finds may change.
        ("9141", "K-line"),
        ("14230", "K-line"),
        ("KWP", "K-line"),
    ];
    let bus = buses.iter().find(|(name, _)| protocol.contains(name));
    bus.map(|(_, bus)| (*bus).to_owned())
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::collections::BTreeSet;

    use gpui_kit::TestAppContext;
    use obdii::simulator::{DemoScenario, SimulatedElm327, SimulatedTime};
    use obdii::{AdapterInfo, ObdClient, blocking};

    use super::{KnownCar, SameCar, bus_of, is_plausible_vin, read_vins};
    use crate::fake_link::{FakeLink, vin_frames};

    const VIN: &str = "TESTVIN0123456789";
    const OTHER: &str = "TESTVIN0123456780";
    const CAN: &str = "ISO 15765-4 (CAN 11/500)";

    fn info(vin: Option<&str>, pids: &[u8]) -> AdapterInfo {
        let car = SimulatedElm327::new(DemoScenario::IbizaRunning);
        let client = blocking::ObdClient::new(car.with_time(SimulatedTime::new()));
        let mut info = client.connect().unwrap();
        info.vin = vin.map(Into::into);
        info.protocol = Some(CAN.into());
        info.supported_pids = pids.iter().copied().collect();
        info.battery_voltage = None;
        info.ecus = vec!["7E8".into()];
        info
    }

    fn car(vin: Option<&str>) -> AdapterInfo {
        info(vin, &[0x04, 0x0C, 0x0D])
    }

    fn on(protocol: &str, ecu: &str, mut info: AdapterInfo) -> AdapterInfo {
        info.protocol = Some(protocol.into());
        info.ecus = vec![ecu.into()];
        info
    }

    /// `reads`: the VINs that each further request finds. Also returns how often they were asked for.
    async fn recognise(
        known: &mut KnownCar,
        mut found: AdapterInfo,
        reads: &[&[&str]],
    ) -> (SameCar, AdapterInfo, usize) {
        let asked = Cell::new(0);
        let read = async || {
            let vins = reads.get(asked.get()).copied().unwrap_or_default();
            asked.set(asked.get() + 1);
            Ok(vins.iter().map(|vin| (*vin).to_owned()).collect())
        };
        let same = known.recognise(&mut found, read).await.unwrap();
        (same, found, asked.get())
    }

    async fn compare(before: &AdapterInfo, now: AdapterInfo, reads: &[&[&str]]) -> SameCar {
        recognise(&mut KnownCar::new(before), now, reads).await.0
    }

    #[gpui_kit::test]
    async fn the_same_vin_is_the_same_car(_: &mut TestAppContext) {
        // Whatever else changed: it answers on another bus, and part of its replies got lost.
        let now = on("ISO 9141-2", "10", info(Some(VIN), &[0x05]));
        let found = recognise(&mut KnownCar::new(&car(Some(VIN))), now, &[]).await;
        assert_eq!((found.0, found.2), (SameCar::Yes, 0));
    }

    #[gpui_kit::test]
    async fn replies_lost_while_reconnecting_take_nothing_away(_: &mut TestAppContext) {
        let mut before = info(Some(VIN), &[0x0C, 0x33]);
        before.battery_voltage = Some(12.4);
        let mut known = KnownCar::new(&before);
        let (_, found, _) = recognise(&mut known, info(Some(VIN), &[0x0C]), &[]).await;
        assert_eq!(found.supported_pids, BTreeSet::from([0x0C, 0x33]));
        assert_eq!(found.battery_voltage, Some(12.4));
        // Nor does what was lost in the first connection stay lost.
        let (_, found, _) = recognise(&mut known, info(Some(VIN), &[0x0C, 0x46]), &[]).await;
        assert_eq!(found.supported_pids, BTreeSet::from([0x0C, 0x33, 0x46]));
        // Another car has its own.
        let another = info(Some(OTHER), &[0x0C]);
        let (same, found, _) = recognise(&mut known, another, &[&[OTHER]]).await;
        assert_eq!(same, SameCar::No);
        assert_eq!(found.supported_pids, BTreeSet::from([0x0C]));
        assert_eq!(found.battery_voltage, None);
    }

    #[gpui_kit::test]
    async fn another_vin_counts_once_it_was_read_twice(_: &mut TestAppContext) {
        let mut known = KnownCar::new(&car(Some(VIN)));
        let found = recognise(&mut known, car(Some(OTHER)), &[&[OTHER]]).await;
        assert_eq!((found.0, found.2), (SameCar::No, 1));
    }

    #[gpui_kit::test]
    async fn a_vin_lost_in_the_handshake_is_read_again(_: &mut TestAppContext) {
        let known = KnownCar::new(&car(Some(VIN)));
        let (same, found, _) = recognise(&mut known.clone(), car(None), &[&[VIN]]).await;
        assert_eq!((same, found.vin.as_deref()), (SameCar::Yes, Some(VIN)));
        let reads: [&[&str]; 2] = [&[OTHER], &[OTHER]];
        let (same, found, _) = recognise(&mut known.clone(), car(None), &reads).await;
        assert_eq!((same, found.vin.as_deref()), (SameCar::No, Some(OTHER)));
    }

    #[gpui_kit::test]
    async fn a_garbled_vin_is_no_proof(_: &mut TestAppContext) {
        let (before, other) = (car(Some(VIN)), || car(Some(OTHER)));
        assert_eq!(compare(&before, other(), &[&[VIN]]).await, SameCar::Yes);
        // Read once, or never the same twice.
        assert_eq!(compare(&before, other(), &[]).await, SameCar::Unsure);
        let reads: [&[&str]; 2] = [&["TESTVIN0123456781"], &["TESTVIN0123456782"]];
        assert_eq!(compare(&before, other(), &reads).await, SameCar::Unsure);
        // Always the same, but not a VIN.
        let zeros: &str = &"0".repeat(17);
        let reads: [&[&str]; 2] = [&[zeros], &[zeros]];
        assert_eq!(
            compare(&before, car(Some(zeros)), &reads).await,
            SameCar::Yes
        );
    }

    #[gpui_kit::test]
    async fn a_second_hand_gearbox_has_its_own_vin(_: &mut TestAppContext) {
        // The engine's reply was lost in the handshake: the gearbox's VIN stands there.
        let same = compare(&car(Some(VIN)), car(Some(OTHER)), &[&[VIN, OTHER]]).await;
        assert_eq!(same, SameCar::Yes);
    }

    #[gpui_kit::test]
    async fn without_a_vin_the_rest_must_say_it_together(_: &mut TestAppContext) {
        let k_line = on("ISO 14230-4 (KWP FAST)", "10", car(None));
        let can = || info(Some(VIN), &[0x04, 0x0C, 0x5C]);
        let few = |vin| info(vin, &[0x04]);
        let cases = [
            (k_line.clone(), can(), SameCar::No),
            (k_line, car(Some(VIN)), SameCar::Unsure),
            (car(None), can(), SameCar::Unsure),
            // A list of PIDs that didn't come in one of the handshakes.
            (car(None), few(None), SameCar::Yes),
            (few(None), car(None), SameCar::Yes),
            (car(Some(VIN)), few(None), SameCar::Unsure),
            (car(Some(VIN)), car(None), SameCar::Yes),
        ];
        for (i, (before, now, expected)) in cases.into_iter().enumerate() {
            assert_eq!(compare(&before, now, &[]).await, expected, "case {i}");
        }
    }

    #[gpui_kit::test]
    async fn the_first_vin_found_later_is_remembered(_: &mut TestAppContext) {
        let mut known = KnownCar::new(&car(None));
        let found = recognise(&mut known, car(Some(VIN)), &[]).await;
        assert_eq!(found.0, SameCar::Yes);
        let found = recognise(&mut known, car(Some(OTHER)), &[&[OTHER]]).await;
        assert_eq!(found.0, SameCar::No);
    }

    #[test]
    fn the_search_that_found_the_bus_does_not_matter() {
        let bus = |protocol: &str| bus_of(&on(protocol, "7E8", car(None)));
        assert_eq!(bus(CAN), bus("AUTO, ISO 15765-4 (CAN 11/500)"));
        assert_eq!(bus("ISO 14230-4 (KWP FAST)"), bus("AUTO, ISO 9141-2"));
        assert_ne!(bus(CAN), bus("ISO 15765-4 (CAN 29/500)"));
        assert_ne!(bus(CAN), bus("ISO 15765-4 (CAN 11/250)"));
        assert_eq!(bus("Unknown"), None);
    }

    #[test]
    fn what_a_vin_looks_like() {
        assert!(is_plausible_vin(VIN));
        let repeated = "F".repeat(17);
        for text in [
            "",
            "TESTVIN",
            "testvin0123456789",
            "TESTVIN01234567 9",
            &repeated,
        ] {
            assert!(!is_plausible_vin(text), "{text:?}");
        }
    }

    #[gpui_kit::test]
    async fn every_computers_vin_is_read(_: &mut TestAppContext) {
        let (link, faults) = FakeLink::new(DemoScenario::IbizaRunning);
        let client = ObdClient::new(link);
        client.connect().await.unwrap();
        assert_eq!(read_vins(&client).await.unwrap(), ["DEMO0ELM327SIM001"]);
        let both = [vin_frames("7E9", OTHER), vin_frames("7E8", VIN)].join("\r");
        faults.reply("0902", &both);
        assert_eq!(read_vins(&client).await.unwrap(), [VIN, OTHER]);
        faults.reply("0902", "NO DATA");
        assert!(read_vins(&client).await.unwrap().is_empty());
        faults.unplug();
        assert!(read_vins(&client).await.is_err());
    }
}
