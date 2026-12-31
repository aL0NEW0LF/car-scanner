//! The engine's detailed self-test results (mode 06), which agree with its fault codes and
//! readiness monitors: the test behind a code is outside its limits, and one that hasn't run
//! since the codes were cleared reports zeros. The catalyst is weak: with its code cleared, it
//! ends up close to its limit, without a code. So is the heater of the second oxygen sensor,
//! from the start.

use super::{Reply, support_mask};

/// Unit and scaling IDs.
const COUNT: u8 = 0x24;
const MILLISECONDS: u8 = 0x10;
const VOLTS: u8 = 0x0B;
const OHMS: u8 = 0x14;
const RATIO: u8 = 0x05; // 1/32768 a step
const PASCALS: u8 = 0xFE; // signed, 0.25 a step
const PERCENT: u8 = 0xAF; // signed, 0.01 a step

const NO_MIN: i32 = 0;
const NO_MAX: i32 = 0xFFFF;
const NO_MIN_SIGNED: i32 = -0x8000;

const MONITORS: [u8; 12] = [
    0x01, 0x02, 0x21, 0x3B, 0x3C, 0x41, 0x42, 0x81, 0xA1, 0xA2, 0xA3, 0xA4,
];

struct Test {
    id: u8,
    scaling: u8,
    value: i32,
    min: i32,
    max: i32,
}

/// `parameters` of the request: one monitor ID. `status`: the 4 bytes of PID 01. `codes`:
/// stored or pending.
pub(super) fn reply(parameters: &[u8], status: [u8; 4], codes: &[&str]) -> Reply {
    let &[id] = parameters else {
        return Reply::NoData;
    };
    if id % 0x20 == 0 {
        if id != 0 && MONITORS.iter().all(|&monitor| monitor <= id) {
            return Reply::NoData;
        }
        return Reply::Positive([&[0x46, id], &support_mask(id, &MONITORS)[..]].concat());
    }
    if !MONITORS.contains(&id) {
        return Reply::NoData;
    }
    let has_run = has_run(id, status);
    let mut reply = vec![0x46];
    for test in tests(id, codes) {
        reply.extend([id, test.id, test.scaling]);
        for number in [test.value, test.min, test.max] {
            let [_, _, high, low] = if has_run { number } else { 0 }.to_be_bytes();
            reply.extend([high, low]);
        }
    }
    Reply::Positive(reply)
}

/// By the readiness monitors' bits: continuous ones in byte B, the others in byte D.
fn has_run(id: u8, [_, continuous, _, others]: [u8; 4]) -> bool {
    let incomplete = match id {
        0x01 | 0x02 => others & 0x20, // oxygen sensors
        0x21 => others & 0x01,        // catalyst
        0x3B | 0x3C => others & 0x04, // fuel vapour
        0x41 | 0x42 => others & 0x40, // heaters
        0x81 => continuous & 0x20,    // fuel system
        _ => continuous & 0x10,       // misfires
    };
    incomplete == 0
}

fn tests(id: u8, codes: &[&str]) -> Vec<Test> {
    let test = |id, scaling, value, min, max| Test {
        id,
        scaling,
        value,
        min,
        max,
    };
    // Over the last ten trips, and in this one.
    let misfires = |average, trip, max| {
        vec![
            test(0x0B, COUNT, average, NO_MIN, max),
            test(0x0C, COUNT, trip, NO_MIN, max),
        ]
    };
    let with = |code: &str, value, otherwise| {
        if codes.contains(&code) {
            value
        } else {
            otherwise
        }
    };
    match id {
        0x01 => vec![
            test(0x05, MILLISECONDS, 48, NO_MIN, 120),
            test(0x06, MILLISECONDS, 55, NO_MIN, 120),
        ],
        0x02 => vec![
            test(0x07, VOLTS, 95, NO_MIN, 250),
            test(0x08, VOLTS, 742, 600, NO_MAX),
        ],
        // How well the catalyst stores oxygen, from 0 to 1.
        0x21 => vec![test(
            0x80,
            RATIO,
            with("P0420", 18_350, 23_900),
            22_938,
            NO_MAX,
        )],
        0x3B => vec![test(0x81, PASCALS, -312, NO_MIN_SIGNED, -200)],
        0x3C => vec![test(0x82, PASCALS, -284, NO_MIN_SIGNED, -240)],
        0x41 => vec![test(0x81, OHMS, 9, 2, 30)],
        0x42 => vec![test(0x81, OHMS, 28, 2, 30)],
        // The long-term correction, in %: the engine runs lean.
        0x81 => vec![test(0x82, PERCENT, with("P0171", 860, 610), -800, 800)],
        0xA1 => misfires(with("P0301", 67, 13), with("P0301", 74, 15), NO_MAX),
        0xA2 => misfires(with("P0301", 66, 12), with("P0301", 71, 14), 50),
        0xA3 => misfires(1, 0, 50),
        _ => misfires(0, 3, 50),
    }
}
