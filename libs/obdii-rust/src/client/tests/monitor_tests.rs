//! Reading the results of the self-tests (mode 06).

use super::trouble_codes::{Lines, car, car_on};
use super::*;
use crate::MonitorTestStatus::{Failed, NotRun, Passed};
use crate::{MonitorTestStatus, MonitorTests};

const ENGINE: &[&str] = &["7E8 06 41 00 BE 3E B8 10"];
const AWAKE: Lines = ("0100", &["41 00 BE 3E B8 10"]);

/// Lists the catalyst (21), and that there is nothing after 40.
const LIST: Lines = ("0600", &["46 00 00 00 00 01"]);
const CATALYST_LISTED: Lines = ("0620", &["46 20 80 00 00 00"]);
const CATALYST: Lines = (
    "0621",
    &["00A", "0: 46 21 80 05 59 9A", "1: 66 66 FF FF 00 00 00"],
);

/// Both ECUs list monitor 01.
const BOTH_LIST: Lines = (
    "0600",
    &["7E8 06 46 00 80 00 00 00", "7E9 06 46 00 80 00 00 00"],
);

fn try_read(client: &ObdClient) -> Result<Option<MonitorTests>, ObdError> {
    block_on(client.read_monitor_tests())
}

fn read(client: &ObdClient) -> MonitorTests {
    try_read(client).unwrap().unwrap()
}

/// On CAN, before connecting: without addresses.
fn can(replies: &[Lines]) -> ObdClient {
    Adapter::new(replies).client().0
}

fn monitors(tests: &MonitorTests) -> Vec<u8> {
    tests.results.iter().map(|test| test.monitor_id).collect()
}

fn with_status(tests: &MonitorTests, status: MonitorTestStatus) -> Vec<u8> {
    let mut ids: Vec<u8> = (tests.results.iter())
        .filter(|test| test.status() == status)
        .map(|test| test.monitor_id)
        .collect();
    ids.dedup();
    ids
}

#[test]
fn every_monitor_that_the_car_lists_is_read() {
    let two = [
        "013",
        "0: 46 01 05 10 00 30",
        "1: 00 00 00 78 01 06 10",
        "2: 00 7D 00 00 00 78 00",
    ];
    let client = can(&[
        ("0600", &["46 00 80 00 00 01"]),
        ("0601", &two),
        CATALYST_LISTED,
        CATALYST,
    ]);
    let mut progress = vec![];
    let tests = client.read_monitor_tests_with(|done, total| progress.push((done, total)));
    let tests = block_on(tests).unwrap().unwrap();
    assert_eq!(monitors(&tests), [0x01, 0x01, 0x21]);
    let status: Vec<_> = tests.results.iter().map(|test| test.status()).collect();
    assert_eq!(status, [Passed, Failed, Failed]);
    let second = &tests.results[1];
    assert_eq!((second.test_id, second.scaling_id), (0x06, 0x10));
    let numbers = (second.raw_value, second.raw_min, second.raw_max);
    assert_eq!(numbers, (125, 0, 120));
    assert!(tests.unread.is_empty());
    assert_eq!(progress, [(1, 2), (2, 2)]);
}

#[test]
fn every_ecu_is_read() {
    let replies = [
        "7E8 10 0A 46 01 05 10 00 30",
        "7E9 10 0A 46 01 81 24 00 01",
        "7E8 21 00 00 00 78",
        "7E9 21 00 02 00 09",
    ];
    let adapter = Adapter::new(&[BOTH_LIST, ("0601", &replies)]);
    let tests = read(&car_on("6", ENGINE, adapter).0);
    let ecus: Vec<_> = tests.results.iter().map(|test| test.ecu.as_str()).collect();
    assert_eq!(ecus, ["7E8", "7E9"]);
    assert_eq!(tests.results[1].status(), Failed);
    assert!(tests.unread.is_empty());
}

#[test]
fn an_ecu_that_stays_silent_leaves_its_monitor_unread() {
    let engine = ["7E8 10 0A 46 01 05 10 00 30", "7E8 21 00 00 00 78"];
    let adapter = Adapter::new(&[BOTH_LIST, ("0601", &engine)]);
    let tests = read(&car_on("6", ENGINE, adapter).0);
    assert_eq!(monitors(&tests), [0x01]);
    assert_eq!(tests.unread, [0x01]);
}

/// Both ECUs say that they have a second list.
#[test]
fn an_ecu_that_does_not_send_its_next_list_is_noticed() {
    let first = ["7E8 06 46 00 00 00 00 01", "7E9 06 46 00 00 00 00 01"];
    let engine = ["7E8 06 46 20 00 00 00 00"];
    let adapter = Adapter::new(&[("0600", &first), ("0620", &engine)]);
    let tests = read(&car_on("6", ENGINE, adapter).0);
    assert_eq!((monitors(&tests), tests.unread), (vec![], vec![0x20]));
}

/// The gearbox's list doesn't stand for the engine's.
#[test]
fn the_engines_list_is_asked_for_again() {
    const GEARBOX_LIST: Lines = ("0600", &["7E9 06 46 00 80 00 00 00"]);
    const GEARBOX: Lines = (
        "0601",
        &["7E9 10 0A 46 01 80 01 00 05", "7E9 21 00 00 00 0A 00 00 00"],
    );
    let tests = read(&car(&[GEARBOX_LIST, GEARBOX]));
    assert_eq!((monitors(&tests), tests.unread), (vec![0x01], vec![0x00]));

    // The engine then lists 01, but doesn't answer it.
    let adapter = Adapter::new(&[GEARBOX_LIST, GEARBOX, ("0100", ENGINE)]);
    let replies = [Some(GEARBOX_LIST.1), Some(BOTH_LIST.1)];
    let (client, _) = car_on("6", ENGINE, adapter.first("0600", &replies));
    assert_eq!(read(&client).unread, [0x01]);

    // Nothing is missing if it doesn't do this at all.
    let refusal = &["7E8 03 7F 06 11", "7E9 06 46 00 80 00 00 00"];
    let (client, _) = car_on("6", ENGINE, Adapter::new(&[("0600", refusal), GEARBOX]));
    assert!(read(&client).unread.is_empty());
}

/// Before CAN, the answer to 06 has the car maker's own layout: it must not be read as this one.
#[test]
fn before_can_nothing_is_asked() {
    let reply = &["48 6B 10 46 00 FF 00 00 00 01 00"];
    let engine = &["48 6B 10 41 00 BE 3E B8 10 00"];
    let (client, log) = car_on("3", engine, Adapter::new(&[("0600", reply)]));
    assert_eq!(try_read(&client).unwrap(), None);
    assert!(log.sent().is_empty());
}

#[test]
fn a_car_without_them_is_not_an_error() {
    for code in ["10", "11", "12", "13", "31", "7E", "7F"] {
        let refusal = format!("7F 06 {code}");
        let client = can(&[("0600", &[&refusal])]);
        assert_eq!(try_read(&client).unwrap(), None, "{code}");
    }
    // Silent for 06, answers 01.
    assert_eq!(try_read(&can(&[AWAKE])).unwrap(), None);
    let none = can(&[("0600", &["46 00 00 00 00 00"])]);
    assert_eq!(read(&none), MonitorTests::default());
}

#[test]
fn what_is_not_an_answer_is_an_error() {
    let fails = |replies: &[Lines]| try_read(&can(replies)).unwrap_err();
    assert!(matches!(fails(&[]), ObdError::NoData { .. }));
    assert!(matches!(
        fails(&[("0600", &["7F 06 22"])]),
        ObdError::NegativeResponse { code: 0x22, .. }
    ));
    let failure = [("0600", &["CAN ERROR"][..]), AWAKE];
    assert!(matches!(fails(&failure), ObdError::Adapter { .. }));
    let cut_short = [("0600", &["46 00 80"][..]), AWAKE];
    assert!(
        matches!(fails(&cut_short), ObdError::Adapter { reply, .. } if reply.contains("46, 00, 80"))
    );
    // Listed, but then the car goes silent, or the adapter fails.
    let silent = [LIST, CATALYST_LISTED];
    assert!(matches!(fails(&silent), ObdError::NoData { .. }));
    let failure = [LIST, CATALYST_LISTED, ("0621", &["BUFFER FULL"])];
    assert!(matches!(fails(&failure), ObdError::Adapter { .. }));
    // Of several errors, the first.
    let two = [
        ("0600", &["46 00 C0 00 00 00"][..]),
        ("0601", &["CAN ERROR"]),
    ];
    assert!(matches!(fails(&two), ObdError::Adapter { command, .. } if command == "0601"));
}

#[test]
fn a_lost_or_garbled_reply_is_asked_for_again() {
    const LATE: &[&str] = &["46 01 05 10 00 30"];
    for first in [NO_DATA, &["<RX ERROR"], &["7F 06 21"], LATE] {
        let (client, _) = Adapter::new(&[LIST, CATALYST_LISTED, CATALYST])
            .first("0621", &[Some(first)])
            .first("0600", &[Some(NO_DATA)])
            .client();
        let tests = read(&client);
        assert_eq!(monitors(&tests), [0x21], "{first:?}");
        assert!(tests.unread.is_empty(), "{first:?}");
    }
}

#[test]
fn a_busy_ecu_gets_a_moment() {
    let time = |first| {
        let adapter = Adapter::new(&[LIST, CATALYST_LISTED, CATALYST]);
        let (client, log) = adapter.first("0621", &[Some(first)]).client();
        assert_eq!(read(&client).results.len(), 1);
        log.now() - log.start()
    };
    assert_eq!(time(NO_DATA), ms(0));
    assert_eq!(time(&["7F 06 21"]), ms(200));
}

#[test]
fn what_could_not_be_read_is_told() {
    // Cut short: the second record isn't complete.
    let cut_short = [
        "00F",
        "0: 46 02 07 0B 00 5F",
        "1: 00 00 00 FA 02 08 0B",
        "2: 02 E6 00 00 00 00 00",
    ];
    let tests = read(&can(&[
        ("0600", &["46 00 C0 00 00 01"]),
        ("0601", &["CAN ERROR"]),
        ("0602", &cut_short),
    ]));
    assert_eq!(monitors(&tests), [0x02]);
    assert_eq!(tests.results[0].test_id, 0x07);
    assert_eq!(tests.unread, [0x01, 0x02, 0x20]);

    // A list that came, but not whole.
    let tests = read(&can(&[LIST, ("0620", &["46 20 80"])]));
    assert_eq!(tests.unread, [0x20]);
}

#[test]
fn a_timeout_leaves_the_monitor_unread() {
    let adapter = Adapter::new(&[LIST, ("0620", &["46 20 C0 00 00 00"]), CATALYST]);
    let (client, log) = adapter.first("0622", &[None]).client();
    let tests = read(&client);
    assert_eq!((monitors(&tests), tests.unread), (vec![0x21], vec![0x22]));
    assert_eq!(asked(&log, "0622"), 1);
}

#[test]
fn the_last_list_has_none_after_it() {
    let (ranges, last) = (
        ["00", "20", "40", "60", "80", "A0", "C0"],
        "46 E0 00 00 00 03",
    );
    let mut adapter = Adapter::new(&[("06E0", &[last])]);
    for range in ranges {
        adapter = adapter.with(&format!("06{range}"), &[&format!("46 {range} 00 00 00 01")]);
    }
    let ff = ["00A", "0: 46 FF 80 05 59 9A", "1: 66 66 FF FF 00 00 00"];
    let tests = read(&adapter.with("06FF", &ff).client().0);
    assert_eq!(monitors(&tests), [0xFF]);
    assert!(tests.unread.is_empty());
}

#[test]
fn a_lost_connection_is_an_error() {
    for last in ["0600", "0620", "0621", "0622"] {
        let (transport, log) = ScriptedTransport::new(move |command| {
            let reply = match command {
                _ if command == last => "", // The end of the stream.
                "0600" => "46 00 00 00 00 01\r\r>",
                "0620" => "46 20 C0 00 00 00\r\r>",
                "0621" => "00A\r0: 46 21 80 05 59 9A\r1: 66 66 FF FF 00 00 00\r\r>",
                _ => "NO DATA\r\r>",
            };
            vec![(Duration::ZERO, reply.to_owned())]
        });
        let result = try_read(&ObdClient::new(transport));
        assert!(
            matches!(result, Err(ObdError::ConnectionLost { .. })),
            "{last}: {result:?}"
        );
        assert_eq!(log.sent().last().unwrap(), last);
    }
}

/// Allowed without [`ObdOptions::allow_writes`].
#[test]
fn it_is_not_a_write() {
    assert!(!ObdClient::is_write("0600") && !ObdClient::is_write("06 21"));
}

// ---- The simulated car's results agree with its codes and its readiness monitors ----

fn connected(scenario: DemoScenario) -> (ObdClient, SimulatedTime) {
    let time = SimulatedTime::new();
    let car = SimulatedElm327::new(scenario).with_seed(42);
    let client = ObdClient::new(car.with_time(time.clone()));
    block_on(client.connect()).unwrap();
    (client, time)
}

#[test]
fn the_tests_behind_the_codes_have_failed() {
    let (client, _) = connected(DemoScenario::IbizaRunning);
    let tests = read(&client);
    assert!(tests.unread.is_empty());
    // P0420, P0171 and P0301.
    assert_eq!(with_status(&tests, Failed), [0x21, 0x81, 0xA2]);
    // Of the readiness monitors too, only EVAP hasn't run.
    assert_eq!(with_status(&tests, NotRun), [0x3B, 0x3C]);
    assert!(tests.results.iter().all(|test| test.is_scaling_known()));
    assert!(
        tests
            .results
            .iter()
            .all(|test| test.monitor_name().is_some())
    );
}

/// After driving, only the misfire has come back: the rest is within its limits.
#[test]
fn after_a_clear_the_tests_start_over() {
    let (client, time) = connected(DemoScenario::CodesCleared);
    let tests = read(&client);
    assert_eq!(with_status(&tests, NotRun).len(), 12);
    time.advance(Duration::from_secs(600));
    let tests = read(&client);
    assert_eq!(with_status(&tests, Failed), [0xA2]);
}

#[test]
fn a_flaky_clone_and_a_car_with_two_ecus_are_read_too() {
    for scenario in [DemoScenario::FlakyClone, DemoScenario::GearboxFault] {
        let tests = read(&connected(scenario).0);
        assert!(tests.unread.is_empty());
        assert!(tests.results.len() > 10);
        // The gearbox has none.
        assert!(tests.results.iter().all(|test| test.ecu == "7E8"));
    }
}
