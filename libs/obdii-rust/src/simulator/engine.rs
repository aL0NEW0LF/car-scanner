use super::monitor_tests;
use super::random::Random;
use super::{Dtc, Reply, dtc_bytes, obd_codes, support_mask};

/// Obviously fake, 17 characters.
pub(super) const VIN: &str = "DEMO0ELM327SIM001";

const MISFIRE: &str = "P0301";
const NRC_SERVICE_NOT_SUPPORTED: u8 = 0x11;
const AMBIENT_CELSIUS: f64 = 12.0;
const DRIVE_CYCLE_S: f64 = 70.0;
const SENSOR_SWING_S: f64 = 1.7;
const AVERAGE_KMH: f64 = 43.0;
const INITIAL_KM_SINCE_CLEAR: u32 = 1873;
const INITIAL_WARM_UPS: u8 = 112;
const MISFIRE_RETURNS_AFTER_MS: u64 = 90_000;
const EVAP: u8 = 0x04;

/// Catalyst, evap system, O2 sensor, O2 sensor heater.
const SUPPORTED_MONITORS: u8 = 0x65;

/// After clearing codes (demo-speed): bit of a continuous monitor in byte B, and the time
/// until it is complete.
const CONTINUOUS_COMPLETE_AFTER_MS: [(u8, u64); 3] =
    [(0x10, 20_000), (0x20, 30_000), (0x40, 5_000)];

/// The same for the monitors in bytes C and D.
const MONITOR_COMPLETE_AFTER_MS: [(u8, u64); 4] = [
    (0x40, 40_000),  // O2 sensor heater
    (0x20, 100_000), // O2 sensor
    (0x01, 150_000), // catalyst
    (EVAP, 240_000),
];

/// Mode 01 PIDs this ECU answers.
const SUPPORTED_PIDS: [u8; 24] = [
    0x01, 0x03, 0x04, 0x05, 0x06, 0x07, 0x0B, 0x0C, 0x0D, 0x0E, 0x0F, 0x11, 0x13, 0x14, 0x15, 0x1C,
    0x1F, 0x21, 0x30, 0x31, 0x33, 0x3C, 0x42, 0x46,
];

/// Simulated engine ECU of a petrol 1.2 3-cylinder (roughly a 2012 SEAT Ibiza 6J), answering
/// standard OBD-II requests (SAE J1979 / ISO 15031-5 encodings). Works on raw bytes.
///
/// The car warms up from cold and repeats a 70 s drive loop: idle, accelerate to 80 km/h,
/// cruise, slow down, idle. It has two stored codes (P0301, P0171), one pending (P0420) and a
/// freeze frame.
#[derive(Debug)]
pub(super) struct Engine {
    start_ms: u64,
    /// False for an engine without anything wrong: no codes, and none that come back.
    faulty: bool,
    stored: Vec<&'static str>,
    pending: Vec<&'static str>,
    cleared_at_ms: Option<u64>,
    /// What the last clears erased.
    cleared: Vec<&'static str>,
    /// Freeze frame #0, saved when the misfire was confirmed. Erased by mode 04.
    has_freeze_frame: bool,
}

impl Engine {
    pub fn new(start_ms: u64, faulty: bool) -> Self {
        Self {
            start_ms,
            faulty,
            stored: if faulty {
                vec![MISFIRE, "P0171"]
            } else {
                vec![]
            },
            pending: if faulty { vec!["P0420"] } else { vec![] },
            cleared_at_ms: None,
            cleared: vec![],
            has_freeze_frame: faulty,
        }
    }

    /// Answers one request: the service byte, then its parameters.
    pub fn handle(&mut self, request: &[u8], now_ms: u64, random: &mut Random) -> Reply {
        match *request {
            [] => Reply::NoData,
            [0x01, ref pids @ ..] => self.live_data(pids, now_ms, random),
            [0x02, pid, ref rest @ ..] => {
                self.freeze_frame(pid, rest.first().copied().unwrap_or(0))
            }
            [0x02] | [0x09] => Reply::NoData,
            [0x03, ..] => codes_reply(0x43, &self.stored),
            [0x07, ..] => codes_reply(0x47, &self.pending_codes(now_ms)),
            [0x04, ..] => {
                self.clear(now_ms);
                Reply::Positive(vec![0x44])
            }
            [0x06, ref parameters @ ..] => {
                let codes = [self.stored.clone(), self.pending_codes(now_ms)].concat();
                monitor_tests::reply(parameters, self.monitor_status(now_ms), &codes)
            }
            [0x09, pid, ..] => vehicle_info(pid),
            // 05, 08, 0A (permanent codes) aren't simulated.
            [service, ..] => Reply::Negative {
                service,
                code: NRC_SERVICE_NOT_SUPPORTED,
            },
        }
    }

    // ---- Mode 01: live data ----

    /// Up to 6 PIDs per request (CAN): the reply holds each supported one, `41 0C 1A F8 0D 39`,
    /// and leaves out the others; NO DATA if none is supported.
    fn live_data(&self, pids: &[u8], now_ms: u64, random: &mut Random) -> Reply {
        if pids.len() > 6 {
            return Reply::NoData;
        }
        let mut reply = vec![0x41];
        for &pid in pids {
            if let Some(data) = self.pid(pid, now_ms, random) {
                reply.push(pid);
                reply.extend(data);
            }
        }
        if reply.len() == 1 {
            Reply::NoData
        } else {
            Reply::Positive(reply)
        }
    }

    /// The data bytes of a mode 01 PID; `None` if the engine doesn't have it.
    pub fn pid(&self, pid: u8, now_ms: u64, random: &mut Random) -> Option<Vec<u8>> {
        if pid % 0x20 == 0 {
            let more = pid == 0 || SUPPORTED_PIDS.iter().any(|&supported| supported > pid);
            return more.then(|| support_mask(pid, &SUPPORTED_PIDS).to_vec());
        }
        let now = Snapshot::at(now_ms.saturating_sub(self.start_ms), self.faulty, random);
        Some(match pid {
            0x01 => self.monitor_status(now_ms).to_vec(),
            0x03 => vec![0x02, 0x00], // fuel system 1: closed loop
            0x04 => vec![percent(now.load)],
            0x05 => vec![temperature(now.coolant)],
            0x06 => vec![fuel_trim(now.short_trim)],
            0x07 => vec![fuel_trim(now.long_trim)],
            0x0B => vec![byte(now.manifold_kpa)],
            0x0C => word(now.rpm * 4.0),
            0x0D => vec![byte(now.speed)],
            0x0E => vec![byte((now.timing + 64.0) * 2.0)],
            0x0F => vec![temperature(now.intake_air)],
            0x11 => vec![percent(now.throttle)],
            0x13 => vec![0x03], // O2 sensors present: bank 1 sensors 1 and 2
            0x14 => vec![byte(now.sensor_before * 200.0), fuel_trim(now.short_trim)],
            0x15 => vec![byte(now.sensor_behind * 200.0), 0xFF], // not used for the fuel trim
            0x1C => vec![0x06],                                  // OBD standard: EOBD (Europe)
            0x1F => word(now.runtime_s.floor()),
            0x21 => word(if self.stored.is_empty() { 0.0 } else { 37.0 }), // km driven with MIL on
            0x30 => vec![self.warm_ups_since_clear(now_ms)],
            0x31 => word(f64::from(self.km_since_clear(now_ms))),
            0x33 => vec![101], // barometric pressure, kPa
            0x3C => word((now.catalyst + 40.0) * 10.0),
            0x42 => word(now.voltage * 1000.0),
            0x46 => vec![temperature(AMBIENT_CELSIUS)],
            _ => return None,
        })
    }

    /// The 4 bytes of PID 01.
    fn monitor_status(&self, now_ms: u64) -> [u8; 4] {
        let count = u8::try_from(self.stored.len()).expect("two codes");
        let light = if self.stored.is_empty() { 0 } else { 0x80 };
        // Spark ignition; misfire, fuel system and components supported.
        let mut continuous = 0x07;
        let Some(cleared) = self.cleared_at_ms else {
            // Never cleared: everything has run except EVAP, which needs a cold start and is
            // often the last one to complete.
            return [light | count, continuous, SUPPORTED_MONITORS, EVAP];
        };
        // After a clear every monitor restarts and completes once its conditions have been met.
        let since_clear = now_ms - cleared;
        for (bit, after) in CONTINUOUS_COMPLETE_AFTER_MS {
            if since_clear < after {
                continuous |= bit;
            }
        }
        let mut others = 0;
        for (bit, after) in MONITOR_COMPLETE_AFTER_MS {
            if since_clear < after {
                others |= bit;
            }
        }
        [light | count, continuous, SUPPORTED_MONITORS, others]
    }

    fn warm_ups_since_clear(&self, now_ms: u64) -> u8 {
        self.cleared_at_ms.map_or(INITIAL_WARM_UPS, |cleared| {
            // Demo: one "warm-up" a minute.
            u8::try_from((now_ms - cleared) / 60_000).unwrap_or(u8::MAX)
        })
    }

    fn km_since_clear(&self, now_ms: u64) -> u32 {
        let since = self.cleared_at_ms.unwrap_or(self.start_ms);
        let driven = seconds(now_ms - since) * AVERAGE_KMH / 3600.0;
        // Every whole kilometre, up to what the PID can hold.
        let driven = (0..=u32::from(u16::MAX))
            .take_while(|&km| f64::from(km) <= driven)
            .last();
        driven.unwrap_or(0)
            + if self.cleared_at_ms.is_none() {
                INITIAL_KM_SINCE_CLEAR
            } else {
                0
            }
    }

    // ---- Mode 02: freeze frame ----

    fn freeze_frame(&self, pid: u8, frame: u8) -> Reply {
        if frame != 0 {
            return Reply::NoData; // only frame #0 is stored
        }
        let stored = if self.has_freeze_frame {
            misfire_freeze_frame()
        } else {
            vec![]
        };
        let data = match pid {
            0x02 if self.has_freeze_frame => dtc_bytes(MISFIRE).to_vec(),
            0x02 => vec![0x00, 0x00],
            _ if stored.is_empty() => return Reply::NoData,
            _ if pid % 0x20 == 0 => {
                let mut pids: Vec<u8> = stored.iter().map(|(pid, _)| *pid).collect();
                pids.push(0x02);
                if pid != 0 && pids.iter().all(|&stored| stored <= pid) {
                    return Reply::NoData;
                }
                support_mask(pid, &pids).to_vec()
            }
            _ => match stored.into_iter().find(|(stored, _)| *stored == pid) {
                Some((_, data)) => data,
                None => return Reply::NoData,
            },
        };
        Reply::Positive([vec![0x42, pid, 0x00], data].concat())
    }

    // ---- Fault codes ----

    fn pending_codes(&self, now_ms: u64) -> Vec<&'static str> {
        // The misfire isn't really fixed: it comes back as pending a while after clearing.
        let misfire_back = self.faulty
            && self
                .cleared_at_ms
                .is_some_and(|cleared| now_ms - cleared > MISFIRE_RETURNS_AFTER_MS);
        let mut codes = self.pending.clone();
        if misfire_back && !codes.contains(&MISFIRE) {
            codes.push(MISFIRE);
        }
        codes
    }

    pub fn clear(&mut self, now_ms: u64) {
        for code in [self.stored.clone(), self.pending_codes(now_ms)].concat() {
            if !self.cleared.contains(&code) {
                self.cleared.push(code);
            }
        }
        self.stored.clear();
        self.pending.clear();
        self.has_freeze_frame = false;
        self.cleared_at_ms = Some(now_ms);
    }

    /// The same fault codes seen through UDS (service 19), so that modes 03/07 and UDS agree.
    pub fn uds_codes(&self, now_ms: u64) -> Vec<Dtc> {
        let [_, continuous, _, others] = self.monitor_status(now_ms);
        // Whether a self-test that a clear started again is still to complete.
        let running = self.cleared_at_ms.is_some() && (continuous & 0x70 != 0 || others != 0);
        let untested: &[&str] = if running { &self.cleared } else { &[] };
        obd_codes(&self.stored, &self.pending_codes(now_ms), untested)
    }
}

pub(super) fn codes_reply(service: u8, codes: &[&str]) -> Reply {
    let count = u8::try_from(codes.len()).expect("a few codes");
    let mut reply = vec![service, count];
    reply.extend(codes.iter().flat_map(|code| dtc_bytes(code)));
    Reply::Positive(reply)
}

/// Mode 09.
fn vehicle_info(pid: u8) -> Reply {
    match pid {
        0x00 => Reply::Positive(vec![0x49, 0x00, 0x40, 0x00, 0x00, 0x00]), // only 02 (VIN)
        0x02 => Reply::Positive([&[0x49, 0x02, 0x01], VIN.as_bytes()].concat()),
        _ => Reply::NoData,
    }
}

/// Engine conditions when the cylinder 1 misfire was confirmed: hot engine, pulling at 2140
/// rpm.
fn misfire_freeze_frame() -> Vec<(u8, Vec<u8>)> {
    vec![
        (0x03, vec![0x02, 0x00]), // closed loop
        (0x04, vec![percent(68.6)]),
        (0x05, vec![temperature(88.0)]),
        (0x06, vec![fuel_trim(3.9)]),
        (0x07, vec![fuel_trim(8.6)]),
        (0x0B, vec![74]),
        (0x0C, word(2140.0 * 4.0)),
        (0x0D, vec![57]),
        (0x0E, vec![byte((12.0 + 64.0) * 2.0)]),
        (0x0F, vec![temperature(24.0)]),
        (0x11, vec![percent(31.4)]),
        (0x1F, word(1312.0)),
    ]
}

/// What the engine measures at one moment.
struct Snapshot {
    speed: f64,
    rpm: f64,
    load: f64,
    throttle: f64,
    manifold_kpa: f64,
    timing: f64,
    coolant: f64,
    intake_air: f64,
    short_trim: f64,
    long_trim: f64,
    voltage: f64,
    runtime_s: f64,
    /// Voltages of the oxygen sensors before and behind the catalyst.
    sensor_before: f64,
    sensor_behind: f64,
    catalyst: f64,
}

impl Snapshot {
    fn at(running_ms: u64, faulty: bool, random: &mut Random) -> Self {
        let t = seconds(running_ms);
        let cycle = t % DRIVE_CYCLE_S;
        // Load %, throttle %, manifold pressure kPa, ignition timing °.
        let idle = [22.0, 15.0, 33.0, 6.0];
        let (speed, levels) = match cycle {
            ..12.0 => (0.0, idle),
            ..27.0 => ((cycle - 12.0) / 15.0 * 80.0, [75.0, 52.0, 88.0, 18.0]),
            ..47.0 => (80.0 + 2.0 * cycle.sin(), [38.0, 24.0, 52.0, 30.0]),
            ..62.0 => (
                80.0 * (1.0 - (cycle - 47.0) / 15.0),
                [8.0, 14.0, 22.0, 10.0],
            ),
            _ => (0.0, idle),
        };

        let coolant = 90.0 - (90.0 - AMBIENT_CELSIUS) * (-t / 90.0).exp();
        let idle_rpm = if coolant < 50.0 { 950.0 } else { 780.0 };
        let rpm = if speed < 4.0 {
            idle_rpm + random.noise(15.0)
        } else {
            // By gear.
            let rpm_per_kmh = match speed {
                ..18.0 => 125.0,
                ..35.0 => 68.0,
                ..55.0 => 45.0,
                ..75.0 => 34.0,
                _ => 28.0,
            };
            (speed * rpm_per_kmh).max(idle_rpm + 50.0) + random.noise(25.0)
        };

        // Around the right mixture, the first sensor swings between lean and rich. A good catalyst
        // evens that out for the second one; behind a worn one (P0420), much of it still arrives.
        let swing = (t * std::f64::consts::TAU / SENSOR_SWING_S).sin();
        let passes_through = if faulty { 0.7 } else { 0.05 };
        let (sensor_before, sensor_behind) = match cycle {
            47.0..62.0 => (0.04, 0.06), // slowing down, without fuel
            _ => (
                0.45 + 0.35 * swing,
                0.65 - 0.3 * passes_through * (1.0 - swing),
            ),
        };

        Self {
            speed: (speed + random.noise(0.4)).max(0.0),
            rpm,
            load: levels[0] + random.noise(2.0),
            throttle: levels[1] + random.noise(0.8),
            manifold_kpa: levels[2] + random.noise(1.5),
            timing: levels[3] + random.noise(1.0),
            coolant: coolant + random.noise(0.3),
            intake_air: 18.0 + 10.0 * (1.0 - (-t / 300.0).exp()) + random.noise(0.3),
            short_trim: random.noise(4.0),
            // Slightly lean, matching the stored P0171; without it, what the detailed tests
            // (mode 06) say.
            long_trim: if faulty { 8.6 } else { 6.1 },
            voltage: 14.15 + random.noise(0.05),
            runtime_s: t,
            sensor_before,
            sensor_behind,
            catalyst: AMBIENT_CELSIUS + 480.0 * (1.0 - (-t / 60.0).exp()),
        }
    }
}

fn seconds(milliseconds: u64) -> f64 {
    std::time::Duration::from_millis(milliseconds).as_secs_f64()
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped before"
)]
fn word(value: f64) -> Vec<u8> {
    (value.round().clamp(0.0, 65535.0) as u16)
        .to_be_bytes()
        .to_vec()
}

fn byte(value: f64) -> u8 {
    word(value.clamp(0.0, 255.0))[1]
}

fn percent(value: f64) -> u8 {
    byte(value * 255.0 / 100.0)
}

fn temperature(celsius: f64) -> u8 {
    byte(celsius + 40.0)
}

fn fuel_trim(percent: f64) -> u8 {
    byte(percent * 128.0 / 100.0 + 128.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PidSpec;

    /// The sensor behind the catalyst swings with the first one only if the catalyst is worn, as
    /// P0420 says.
    #[test]
    fn the_second_oxygen_sensor_agrees_with_the_codes() {
        for faulty in [true, false] {
            let engine = Engine::new(0, faulty);
            let mut random = Random::new(1);
            let mut swing = |pid| {
                let volts = (0..=10_000).step_by(100).map(|now| {
                    let data = engine.pid(pid, now, &mut random).unwrap();
                    PidSpec::find(pid)
                        .unwrap()
                        .decode(&data)
                        .unwrap()
                        .value
                        .unwrap()
                });
                let (min, max) = volts.fold((f64::MAX, f64::MIN), |(min, max), v| {
                    (min.min(v), max.max(v))
                });
                max - min
            };
            assert!(swing(0x14) > 0.6, "faulty: {faulty}");
            assert_eq!(swing(0x15) > 0.3, faulty, "{} V", swing(0x15));
        }
    }
}
