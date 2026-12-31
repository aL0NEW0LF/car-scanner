//! The check-engine light and the self-tests, of one ECU or several.

use super::trouble_codes::{
    BOTH, Lines, NONE_IN_BOTH, THREE_IN_THE_ENGINE, car, car_on, missing, without_headers,
};
use super::*;
use crate::MissingReason::{Damaged, NoAnswer, Refused};
use crate::{MonitorStatus, Readiness};

fn read(client: &ObdClient) -> Option<Readiness> {
    block_on(client.read_readiness()).unwrap()
}

/// What is read if the ECUs answer PID 01 with `lines`. Nobody is known to have to answer.
fn read_from(lines: &[&str]) -> Option<Readiness> {
    let adapter = Adapter::new(&[("0101", lines)]);
    read(&car_on("6", &["7E8 06 41 00 00 00 00 01"], adapter).0)
}

fn incomplete(readiness: &Readiness) -> Vec<&str> {
    readiness.incomplete().map(|monitor| monitor.name).collect()
}

#[test]
fn the_light_is_on_if_any_ecu_asks_for_it() {
    let engine = "7E8 06 41 01 00 07 65 00";
    let gearbox = "7E9 06 41 01 81 00 00 00";
    for lines in [[engine, gearbox], [gearbox, engine]] {
        let readiness = read_from(&lines).unwrap();
        assert!(readiness.mil_on);
        assert_eq!(readiness.stored_code_count, 1);
        // The self-tests are the engine's.
        assert_eq!(readiness.supported().count(), 7);
        assert!(readiness.all_complete());
    }
    let off = read_from(&[engine, "7E9 06 41 01 00 00 00 00"]).unwrap();
    assert!(!off.mil_on);
}

#[test]
fn stored_codes_are_added_up() {
    let readiness = read_from(&["7E8 06 41 01 82 07 65 00", "7E9 06 41 01 01 00 00 00"]).unwrap();
    assert!(readiness.mil_on);
    assert_eq!(readiness.stored_code_count, 3);
}

/// Both have "Components": incomplete in the gearbox. EVAP is only in the engine.
#[test]
fn a_test_is_complete_once_every_ecu_has_run_it() {
    let readiness = read_from(&["7E8 06 41 01 00 07 65 04", "7E9 06 41 01 00 44 00 00"]).unwrap();
    let expected = ["Components", "Evaporative system (EVAP)"];
    assert_eq!(incomplete(&readiness), expected);
    assert_eq!(readiness.supported().count(), 7);
    assert_eq!(readiness.monitors.len(), 11);
}

/// Incomplete in the engine stays so, and a test that only the gearbox has counts too.
#[test]
fn the_gearboxs_tests_are_added_to_the_engines() {
    let readiness = read_from(&["7E8 06 41 01 00 44 00 00", "7E9 06 41 01 00 06 00 00"]).unwrap();
    assert_eq!(incomplete(&readiness), ["Components"]);
    let supported: Vec<_> = readiness.supported().map(|monitor| monitor.name).collect();
    assert_eq!(supported, ["Fuel system", "Components"]);
}

#[test]
fn a_diesels_gearbox_need_not_say_that_it_is_a_diesel() {
    let engine = "7E8 06 41 01 00 0F C2 40";
    let gearbox = "7E9 06 41 01 00 04 00 00";
    for lines in [[engine, gearbox], [gearbox, engine]] {
        let readiness = read_from(&lines).unwrap();
        assert!(readiness.compression_ignition);
        assert_eq!(incomplete(&readiness), ["Particulate filter (DPF)"]);
        // No tests of a petrol engine, not even as missing.
        assert_eq!(readiness.monitors.len(), 9);
    }
}

/// It has a test that no diesel engine has.
#[test]
fn a_test_that_the_engine_does_not_know_is_added() {
    let readiness = read_from(&["7E8 06 41 01 00 0F C2 00", "7E9 06 41 01 00 04 01 01"]).unwrap();
    assert_eq!(incomplete(&readiness), ["Catalyst"]);
    assert_eq!(readiness.monitors.len(), 10);
    assert_eq!(readiness.monitors[9].status, MonitorStatus::Incomplete);
}

#[test]
fn unusable_replies_are_left_out() {
    assert_eq!(read_from(NO_DATA), None);
    assert_eq!(read_from(&["7E8 03 41 01 00"]), None);
    let gearbox_only = ["7E8 03 7F 01 22", "7E9 06 41 01 81 00 00 00"];
    assert!(read_from(&gearbox_only).unwrap().mil_on);
    let (client, _) = car_on("6", &BOTH, Adapter::default().hanging_on(&["0101"]));
    assert_eq!(read(&client), None);
}

#[test]
fn the_status_of_a_silent_engine_is_missing() {
    let gearbox = "7E9 06 41 01 00 04 00 00";
    let cases: [(&[&str], _); 4] = [
        (&[gearbox], NoAnswer),
        (&["7E8 03 7F 01 22", gearbox], Refused { code: 0x22 }),
        // It said that it has one.
        (&["7E8 03 7F 01 11", gearbox], Refused { code: 0x11 }),
        (&["7E8 03 41 01 00", gearbox], Damaged),
    ];
    for (lines, reason) in cases {
        let readiness = read(&car(&[("0101", lines)])).unwrap();
        assert_eq!(readiness.missing, [missing("7E8", 0x01, reason)]);
        assert_eq!(incomplete(&readiness), Vec::<&str>::new());
        assert!(!readiness.all_complete());
    }
    let adapter = Adapter::new(&[THREE_IN_THE_ENGINE]).first("0101", &[Some(&[gearbox])]);
    let healed = read(&car_on("6", &BOTH, adapter).0).unwrap();
    assert_eq!(healed.stored_code_count, 3);
    assert_eq!(healed.missing, []);
}

/// The gearbox lists engine speed only, so its refusal is no surprise.
#[test]
fn an_ecu_without_a_status_is_not_missing() {
    for gearbox in ["7E9 03 7F 01 12", "7E9 03 7F 01 11"] {
        let adapter = Adapter::new(&[("0101", &["7E8 06 41 01 00 07 65 00", gearbox])]);
        let ecus = [BOTH[0], "7E9 06 41 00 00 10 00 00"];
        let readiness = read(&car_on("6", &ecus, adapter).0).unwrap();
        assert!(readiness.all_complete());
    }
}

/// Both ECUs also have the PIDs after 20: 30 and 31.
const BOTH_WITH_MORE: [&str; 2] = ["7E8 06 41 00 BE 3E B8 11", "7E9 06 41 00 98 18 00 01"];
const MORE: Lines = (
    "0120",
    &["7E8 06 41 20 00 01 80 00", "7E9 06 41 20 00 01 80 00"],
);

/// The gearbox's distance since a clear must not vouch for the engine's.
#[test]
fn warm_ups_and_distance_are_the_engines_or_nothing() {
    let read_with = |warm_ups: &[&str], km: &[&str]| {
        let adapter = Adapter::new(&[NONE_IN_BOTH, MORE, ("0130", warm_ups), ("0131", km)]);
        let readiness = read(&car_on("6", &BOTH_WITH_MORE, adapter).0).unwrap();
        (readiness.warm_ups_since_clear, readiness.km_since_clear)
    };
    let (gearbox_warm_ups, gearbox_km) = ("7E9 03 41 30 C8", "7E9 04 41 31 13 88");
    let km = [gearbox_km, "7E8 04 41 31 01 02"];
    assert_eq!(read_with(&[gearbox_warm_ups], &km), (None, Some(258)));
    let warm_ups = [gearbox_warm_ups, "7E8 03 41 30 07"];
    assert_eq!(read_with(&warm_ups, &[gearbox_km]), (Some(7), None));
    // Cut short.
    let short = read_with(&["7E8 02 41 30"], &["7E8 03 41 31 01"]);
    assert_eq!(short, (None, None));
}

/// Values that the car doesn't have aren't asked for; a lost one is asked for again.
#[test]
fn what_is_asked() {
    let (client, log) = car_on("6", &BOTH, Adapter::new(&[NONE_IN_BOTH]));
    assert!(read(&client).is_some());
    assert_eq!(log.sent(), ["0101"]);

    let warm_ups = ["7E8 03 41 30 07", "7E9 03 41 30 C8"];
    let adapter = Adapter::new(&[NONE_IN_BOTH, MORE, ("0130", &warm_ups)])
        .first("0130", &[Some(&warm_ups[1..])]);
    let (client, log) = car_on("6", &BOTH_WITH_MORE, adapter);
    assert_eq!(read(&client).unwrap().warm_ups_since_clear, Some(7));
    assert_eq!(log.sent(), ["0101", "0130", "0130", "0131", "0131"]);
}

#[test]
fn without_headers_a_missing_status_is_noticed_too() {
    let read_with =
        |status: &[&str]| read(&without_headers(Adapter::new(&[("0101", status)]))).unwrap();
    let one = read_with(&["41 01 00 00 00 00"]);
    assert_eq!(one.missing, [missing("", 0x01, NoAnswer)]);
    let both = read_with(&["41 01 00 07 65 00", "41 01 81 00 00 00"]);
    assert!(both.mil_on && both.all_complete());
}

#[test]
fn the_simulated_cars_readiness() {
    for (scenario, mil_on, codes, km, tests) in [
        (DemoScenario::IbizaRunning, true, 2, 1873, 1),
        (DemoScenario::GearboxFault, true, 1, 1873, 1),
        (DemoScenario::CodesCleared, false, 0, 0, 7),
    ] {
        let client = simulated(scenario);
        block_on(client.connect()).unwrap();
        let readiness = read(&client).unwrap();
        assert_eq!(readiness.mil_on, mil_on, "{scenario:?}");
        assert_eq!(readiness.stored_code_count, codes);
        assert_eq!(readiness.km_since_clear, Some(km));
        assert_eq!(readiness.warm_ups_since_clear.unwrap() == 0, km == 0);
        assert_eq!(readiness.supported().count(), 7);
        assert_eq!(readiness.incomplete().count(), tests);
        assert_eq!(readiness.missing, []);
    }
}
