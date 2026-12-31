//! The freeze frame: each ECU has its own, or none.

use super::trouble_codes::{
    BOTH, Lines, NONE_IN_BOTH, THREE_IN_THE_ENGINE, car, car_on, missing, without_headers,
};
use super::*;
use crate::MissingReason::{Damaged, NoAnswer, Refused};
use crate::{FreezeFrame, MissingAnswer};

/// That the gearbox has a frame, and what is in it: engine speed and vehicle speed.
const GEARBOX_HAS_ONE: &str = "7E9 05 42 02 00 07 30";
const GEARBOX_FRAME: [Lines; 3] = [
    ("020000", &["7E9 07 42 00 00 40 18 00 00"]),
    ("020C00", &["7E9 05 42 0C 00 31 38"]),
    ("020D00", &["7E9 04 42 0D 00 39"]),
];
const GEARBOX_HAS_NONE: &str = "7E9 05 42 02 00 00 00";
const ENGINE_HAS_NONE: &str = "7E8 05 42 02 00 00 00";

fn read(client: &ObdClient) -> Option<FreezeFrame> {
    block_on(client.read_freeze_frame(0)).unwrap()
}

/// The code, and each value as `PID=text`.
fn content(frame: &FreezeFrame) -> (String, Vec<String>) {
    let values = frame.values.iter();
    let values = values.map(|value| format!("{:02X}={}", value.pid, value.text));
    (frame.dtc.unwrap().to_string(), values.collect())
}

fn none_found(missing: &[MissingAnswer]) -> Option<FreezeFrame> {
    Some(FreezeFrame {
        dtc: None,
        values: vec![],
        missing: missing.to_vec(),
    })
}

#[test]
fn the_gearboxs_is_read_if_the_engine_has_none() {
    let first: Lines = ("020200", &[ENGINE_HAS_NONE, GEARBOX_HAS_ONE]);
    let frame = read(&car(&[&[first][..], &GEARBOX_FRAME].concat())).unwrap();
    let values = ["0C=3150", "0D=57"].map(str::to_owned).to_vec();
    assert_eq!(content(&frame), ("P0730".into(), values));
    assert_eq!(frame.missing, []);
}

#[test]
fn the_engines_comes_first_and_is_not_mixed_with_another() {
    let frame = read(&car(&[
        ("020200", &[GEARBOX_HAS_ONE, "7E8 05 42 02 00 03 01"]),
        (
            "020000",
            &["7E9 07 42 00 00 40 18 00 00", "7E8 07 42 00 00 40 18 00 00"],
        ),
        (
            "020C00",
            &["7E9 05 42 0C 00 31 38", "7E8 05 42 0C 00 21 70"],
        ),
        ("020D00", &["7E9 04 42 0D 00 39"]), // the engine's reply got lost
    ]))
    .unwrap();
    assert_eq!(content(&frame), ("P0301".into(), vec!["0C=2140".into()]));
}

#[test]
fn no_ecu_has_one() {
    let lines = [ENGINE_HAS_NONE, GEARBOX_HAS_NONE];
    assert_eq!(read(&car(&[("020200", &lines)])), none_found(&[]));
}

#[test]
fn a_car_without_mode_02() {
    assert_eq!(read(&car(&[])), None);
    let refusal: Lines = ("020200", &["7E8 03 7F 02 11"]);
    assert_eq!(read(&car(&[refusal])), None);
    // Stored codes don't tell anything then.
    assert_eq!(read(&car(&[THREE_IN_THE_ENGINE])), None);
}

#[test]
fn every_value_of_every_range_is_read() {
    let (client, log) = car_on(
        "6",
        &BOTH[..1],
        Adapter::new(&[
            ("020201", &["7E8 05 42 02 01 03 01"]),
            // 05, 20; 21, 40; 42, which is cut short, 46.
            ("020001", &["7E8 07 42 00 01 08 00 00 01"]),
            ("022001", &["7E8 07 42 20 01 80 00 00 01"]),
            ("024001", &["7E8 07 42 40 01 44 00 00 00"]),
            ("020501", &["7E8 04 42 05 01 80"]),
            ("022101", &["7E8 05 42 21 01 01 00"]),
            ("024201", &["7E8 04 42 42 01 32"]),
            ("024601", &["7E8 04 42 46 01 3C"]),
        ]),
    );
    let frame = block_on(client.read_freeze_frame(1)).unwrap().unwrap();
    let values = ["05=88", "21=256", "46=20"].map(str::to_owned).to_vec();
    assert_eq!(content(&frame), ("P0301".into(), values));
    let sent = [
        "020201", "020001", "022001", "024001", "020501", "022101", "024201", "024601",
    ];
    assert_eq!(log.sent(), sent);
}

/// Some don't answer "02 00": the values that they have live are tried instead.
#[test]
fn a_frame_that_does_not_list_its_values() {
    let (client, _) = car_on(
        "6",
        &BOTH[..1],
        Adapter::new(&[
            ("020200", &["7E8 05 42 02 00 03 01"]),
            ("020C00", &["7E8 05 42 0C 00 21 70"]),
        ]),
    );
    let frame = read(&client).unwrap();
    assert_eq!(content(&frame), ("P0301".into(), vec!["0C=2140".into()]));
}

#[test]
fn the_engines_is_missing() {
    let cases: [(&[&str], MissingAnswer); 4] = [
        (&[GEARBOX_HAS_NONE], missing("7E8", 0x02, NoAnswer)),
        (
            &[GEARBOX_HAS_NONE, "7E8 03 7F 02 22"],
            missing("7E8", 0x02, Refused { code: 0x22 }),
        ),
        (
            &[GEARBOX_HAS_NONE, "7E8 03 42 02 00"],
            missing("7E8", 0x02, Damaged),
        ),
        (&["CAN ERROR"], missing("", 0x02, Damaged)),
    ];
    for (lines, expected) in cases {
        let frame = read(&car(&[("020200", lines)]));
        assert_eq!(frame, none_found(&[expected]), "{lines:?}");
    }
    // The gearbox's is shown, but the engine's would come first.
    let frame = read(&car(&[("020200", &[GEARBOX_HAS_ONE])])).unwrap();
    assert_eq!(content(&frame), ("P0730".into(), vec![]));
    assert_eq!(frame.missing, [missing("7E8", 0x02, NoAnswer)]);
}

/// Its frame wouldn't be the one shown anyway.
#[test]
fn an_ecu_after_the_one_with_the_frame_is_not_missing() {
    let lines = ["7E8 05 42 02 00 03 01", "7E9 03 7F 02 22"];
    let frame = read(&car(&[("020200", &lines)])).unwrap();
    assert_eq!(frame.missing, []);
}

/// The gearbox needn't have mode 02, unless it counts a stored code.
#[test]
fn a_frame_that_another_ecu_should_have_is_missing() {
    let first: Lines = ("020200", &[ENGINE_HAS_NONE]);
    assert_eq!(read(&car(&[first, NONE_IN_BOTH])), none_found(&[]));
    let in_the_gearbox: Lines = (
        "0101",
        &["7E8 06 41 01 00 07 65 04", "7E9 06 41 01 01 00 00 00"],
    );
    let expected = missing("7E9", 0x02, NoAnswer);
    assert_eq!(
        read(&car(&[first, in_the_gearbox])),
        none_found(&[expected])
    );
}

#[test]
fn an_ecu_that_answered_before_is_missing() {
    let adapter = Adapter::new(&[("020200", &[ENGINE_HAS_NONE]), NONE_IN_BOTH]);
    let adapter = adapter.first("020200", &[Some(&[ENGINE_HAS_NONE, GEARBOX_HAS_NONE])]);
    let (client, _) = car_on("6", &BOTH, adapter);
    assert_eq!(read(&client), none_found(&[]));
    let expected = missing("7E9", 0x02, NoAnswer);
    assert_eq!(read(&client), none_found(&[expected]));
}

#[test]
fn an_unfinished_reply_is_not_no_frame() {
    let adapter = Adapter::default().hanging_on(&["020200"]);
    let (client, _) = car_on("6", &BOTH, adapter);
    let expected = missing("", 0x02, Damaged);
    assert_eq!(read(&client), none_found(&[expected]));
}

#[test]
fn without_headers_the_first_one_is_read() {
    let adapter = Adapter::new(&[
        ("020200", &["42 02 00 00 00", "42 02 00 07 30"]),
        ("020000", &["42 00 00 40 18 00 00"]),
        ("020C00", &["42 0C 00 31 38"]),
    ]);
    let frame = read(&without_headers(adapter)).unwrap();
    assert_eq!(content(&frame), ("P0730".into(), vec!["0C=3150".into()]));
}

#[test]
fn the_simulated_cars_frames() {
    for (scenario, code, speed) in [
        (DemoScenario::IbizaRunning, "P0301", "2140"),
        (DemoScenario::GearboxFault, "P0730", "3150"),
    ] {
        let client = simulated(scenario);
        block_on(client.connect()).unwrap();
        let frame = read(&client).unwrap();
        assert_eq!(frame.dtc.unwrap().to_string(), code);
        let value = |pid| frame.values.iter().find(|value| value.pid == pid);
        assert_eq!(value(0x0C).unwrap().text, speed);
        assert_eq!(value(0x0D).unwrap().text, "57");
        assert_eq!(value(0x42), None, "not stored in this frame");
        assert_eq!(frame.missing, []);
    }
    let client = simulated(DemoScenario::CodesCleared);
    block_on(client.connect()).unwrap();
    assert_eq!(read(&client), none_found(&[]));
}
