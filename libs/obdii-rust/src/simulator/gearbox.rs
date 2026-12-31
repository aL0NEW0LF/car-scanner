use super::engine::{Engine, codes_reply};
use super::random::Random;
use super::{Dtc, Reply, dtc_bytes, obd_codes, support_mask};

const GEAR_RATIO: &str = "P0730";
const OUTPUT_SPEED_SENSOR: &str = "P0720";
const NRC_SERVICE_NOT_SUPPORTED: u8 = 0x11;

/// Monitor status, engine speed, vehicle speed.
const LIVE_PIDS: [u8; 3] = [0x01, 0x0C, 0x0D];

/// Bits of byte B of PID 01.
const COMPONENTS: u8 = 0x04;
const COMPONENTS_INCOMPLETE: u8 = 0x40;

/// Later than the engine's own test of its components: the car's is only complete with both.
const COMPONENTS_COMPLETE_AFTER_MS: u64 = 45_000;

/// A gearbox ECU that answers standard OBD-II requests beside the engine's, as many automatic
/// gearboxes do: it has a stored fault code and a pending one, a freeze frame, a self-test of
/// its own (components), and it asks for the check-engine light. It has few live values, and
/// no VIN or detailed test results.
#[derive(Debug)]
pub(super) struct Gearbox {
    /// Whether it still has its codes.
    has_codes: bool,
    cleared_at_ms: Option<u64>,
}

impl Gearbox {
    pub fn new() -> Self {
        Self {
            has_codes: true,
            cleared_at_ms: None,
        }
    }

    /// Answers one request. `engine` is for the speeds that both ECUs report, each measured on
    /// its own.
    pub fn handle(
        &mut self,
        request: &[u8],
        now_ms: u64,
        engine: &Engine,
        random: &mut Random,
    ) -> Reply {
        match *request {
            [] => Reply::NoData,
            [0x01, ref pids @ ..] => self.live_data(pids, now_ms, engine, random),
            [0x02, ref parameters @ ..] => self.freeze_frame(parameters),
            [0x03, ..] => codes_reply(0x43, self.codes(GEAR_RATIO).as_slice()),
            [0x07, ..] => codes_reply(0x47, self.codes(OUTPUT_SPEED_SENSOR).as_slice()),
            [0x04, ..] => {
                self.clear(now_ms);
                Reply::Positive(vec![0x44])
            }
            [service, ..] => Reply::Negative {
                service,
                code: NRC_SERVICE_NOT_SUPPORTED,
            },
        }
    }

    fn codes(&self, code: &'static str) -> Vec<&'static str> {
        if self.has_codes { vec![code] } else { vec![] }
    }

    pub fn clear(&mut self, now_ms: u64) {
        self.has_codes = false;
        self.cleared_at_ms = Some(now_ms);
    }

    /// The same codes through UDS, so that both ways to read and clear them agree.
    pub fn uds_codes(&self, now_ms: u64) -> Vec<Dtc> {
        let untested: &[&str] = if self.has_run(now_ms) {
            &[]
        } else {
            &[GEAR_RATIO, OUTPUT_SPEED_SENSOR]
        };
        obd_codes(
            &self.codes(GEAR_RATIO),
            &self.codes(OUTPUT_SPEED_SENSOR),
            untested,
        )
    }

    /// Leaves out the PIDs it doesn't have; no answer if it has none of them.
    fn live_data(&self, pids: &[u8], now_ms: u64, engine: &Engine, random: &mut Random) -> Reply {
        if pids.len() > 6 {
            return Reply::NoData;
        }
        let mut reply = vec![0x41];
        for &pid in pids {
            let data = match pid {
                0x00 => support_mask(0x00, &LIVE_PIDS).to_vec(),
                0x01 => self.monitor_status(now_ms).to_vec(),
                _ if LIVE_PIDS.contains(&pid) => {
                    engine.pid(pid, now_ms, random).unwrap_or_default()
                }
                _ => continue,
            };
            reply.push(pid);
            reply.extend(data);
        }
        if reply.len() == 1 {
            Reply::NoData
        } else {
            Reply::Positive(reply)
        }
    }

    fn has_run(&self, now_ms: u64) -> bool {
        self.cleared_at_ms
            .is_none_or(|cleared| now_ms - cleared >= COMPONENTS_COMPLETE_AFTER_MS)
    }

    fn monitor_status(&self, now_ms: u64) -> [u8; 4] {
        let light_and_count = if self.has_codes { 0x81 } else { 0x00 };
        let incomplete = if self.has_run(now_ms) {
            0
        } else {
            COMPONENTS_INCOMPLETE
        };
        [light_and_count, COMPONENTS | incomplete, 0x00, 0x00]
    }

    /// Frame #0, saved with [`GEAR_RATIO`]: 3150 rpm at 57 km/h, too high for the gear it was in.
    fn freeze_frame(&self, parameters: &[u8]) -> Reply {
        let (pid, frame) = match *parameters {
            [] => return Reply::NoData,
            [pid] => (pid, 0),
            [pid, frame, ..] => (pid, frame),
        };
        let data = match pid {
            _ if frame != 0 => return Reply::NoData,
            0x02 if self.has_codes => dtc_bytes(GEAR_RATIO).to_vec(),
            0x02 => vec![0x00, 0x00],
            _ if !self.has_codes => return Reply::NoData,
            0x00 => support_mask(0x00, &[0x02, 0x0C, 0x0D]).to_vec(),
            0x0C => vec![0x31, 0x38],
            0x0D => vec![57],
            _ => return Reply::NoData,
        };
        Reply::Positive([vec![0x42, pid, 0x00], data].concat())
    }
}
