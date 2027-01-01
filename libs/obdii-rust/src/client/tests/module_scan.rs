//! Which modules a scan finds, and what it says of the others.

use super::modules::connected_on_29_bit;
use super::*;
use crate::{ModuleScan, ScannedModule};

const GEARBOX: ModuleAddress = ModuleAddress::new(0x7E1, 0x7E9).unwrap();
const ABSENT: ModuleAddress = ModuleAddress::new(0x7E2, 0x7EA).unwrap();
const BODY: ModuleAddress = ModuleAddress::new(0x740, 0x748).unwrap();
const ABS: ModuleAddress = ModuleAddress::new(0x760, 0x768).unwrap();
const JUNCTION_BOX: ModuleAddress =
    ModuleAddress::extended(0x6F1, 0x640, 0x40, ModuleAddress::TESTER).unwrap();

/// Engine: refuses UDS. Gearbox: has all of it. ABS: answers, but not with fault codes for now.
fn car() -> Adapter {
    Adapter::new(&[
        ("7E0 3E00", &["7F 3E 11"]),
        ("7E0 22F197", &["7F 22 11"]),
        ("7E0 22F187", &["7F 22 11"]),
        ("7E0 22F189", &["7F 22 11"]),
        ("7E0 22F191", &["7F 22 11"]),
        ("7E0 22F18C", &["7F 22 11"]),
        ("7E0 1902AF", &["7F 19 11"]),
        ("7E1 3E00", &["7E 00"]),
        ("7E1 22F197", &["62 F1 97 54 43 55"]),
        ("7E1 1902AF", &["59 02 FF"]),
        ("760 3E00", &["7E 00"]),
        ("760 22F197", &["62 F1 97 41 42 53"]),
        ("760 1902AF", &["7F 19 22"]),
        ("7DF 010D", &["41 0D 39"]),
    ])
}

fn scan(client: &ObdClient, addresses: &[ModuleAddress]) -> ModuleScan {
    block_on(client.scan_modules(addresses)).unwrap()
}

fn found(scan: &ModuleScan) -> Vec<ModuleAddress> {
    scan.found.iter().map(|module| module.address).collect()
}

fn names(scan: &ModuleScan) -> Vec<&str> {
    fn name(module: &ScannedModule) -> Option<&str> {
        module.identification.as_ref()?.system_name.as_deref()
    }
    let names = scan.found.iter().map(name);
    names.map(|name| name.unwrap_or("?")).collect()
}

fn codes(module: &ScannedModule) -> Vec<String> {
    let codes = module.fault_codes.as_ref().unwrap();
    codes.iter().map(|fault| fault.code.to_string()).collect()
}

fn headers(log: &Log) -> Vec<String> {
    let mut sent = log.sent();
    sent.retain(|command| command.starts_with("ATSH"));
    sent
}

// ---- Who is there ----

#[test]
fn modules_that_answer_are_found_even_with_a_refusal() {
    let mut progress = vec![];
    let (client, _) = car().client();
    let addresses = [&ModuleAddress::OBD_ECUS[..], &[ABS]].concat();
    let scan = client.scan_modules_with(&addresses, |checked, total| {
        progress.push((checked, total));
    });
    let scan = block_on(scan).unwrap();
    assert_eq!(found(&scan), [ModuleAddress::ENGINE, GEARBOX, ABS]);
    assert_eq!(scan.unanswered.len(), 6);
    assert_eq!(progress, (1..=9).map(|i| (i, 9)).collect::<Vec<_>>());
}

#[test]
fn what_each_module_tells_is_read() {
    let (client, _) = car().client();
    let scan = scan(&client, &[ModuleAddress::ENGINE, GEARBOX, ABS]);
    let [engine, gearbox, abs] = &scan.found[..] else {
        panic!("{scan:?}");
    };
    assert_eq!(names(&scan), ["?", "TCU", "ABS"]);
    assert_eq!(engine.identification, None);
    assert!(engine.fault_codes.is_err() && !engine.fault_codes_read_failed());
    assert!(codes(gearbox).is_empty() && !gearbox.fault_codes_read_failed());
    assert!(abs.fault_codes.is_err() && abs.fault_codes_read_failed());
}

#[test]
fn only_the_given_addresses_are_asked_and_only_to_read() {
    let (client, log) = car().client_with(allowed());
    scan(&client, &[ABS, ABS]);
    assert_eq!(headers(&log), ["ATSH760"]);
    assert_eq!(asked(&log, "3E00"), 1);
    let mut requests = requests(&log);
    requests.retain(|sent| !sent.starts_with("AT"));
    let is_read = |sent: &String| ["3E00", "22", "1902"].iter().any(|s| sent.starts_with(s));
    assert!(requests.iter().all(is_read), "{requests:?}");
}

#[test]
fn no_data_is_told_from_an_adapter_that_does_not_reply() {
    let adapter = car().first("740 3E00", &[None, Some(&["CAN ERROR"])]);
    let (client, log) = adapter.client();
    let start = log.now();
    let scan = scan(&client, &[ABSENT, BODY, ABS]);
    assert_eq!(found(&scan), [ABS]);
    let [absent, unclear] = &scan.unanswered[..] else {
        panic!("{scan:?}");
    };
    assert_eq!((absent.address, unclear.address), (ABSENT, BODY));
    assert!(matches!(
        absent.attempts[..],
        [ObdError::NoData { .. }, ObdError::NoData { .. }]
    ));
    assert!(
        matches!(&unclear.attempts[..], [ObdError::Timeout { .. }, ObdError::Adapter { reply, .. }]
            if reply == "CAN ERROR")
    );
    // Less than for other requests: 2 seconds, and what it takes to get back in step.
    assert!(log.now() - start < ms(4_000));
}

#[test]
fn a_module_that_misses_the_first_probe_is_found() {
    for miss in [None, Some(NO_DATA)] {
        let (client, _) = car().first("760 3E00", &[miss]).client();
        let scan = scan(&client, &[ABS]);
        assert_eq!(found(&scan), [ABS], "{miss:?}");
        assert!(scan.unanswered.is_empty());
    }
}

// ---- The adapter, the bus and the link ----

#[test]
fn an_adapter_that_refuses_the_settings_is_an_error_not_an_empty_car() {
    let (client, _) = car().with("ATCRA7E8", &["?"]).client();
    let error = block_on(client.scan_modules(&client.obd_modules())).unwrap_err();
    assert!(
        matches!(&error, ObdError::Adapter { command, .. } if command == "ATCRA7E8"),
        "{error:?}"
    );
}

#[test]
fn addresses_that_the_adapter_cannot_use_do_not_stop_the_scan() {
    let (client, log) = car().with("ATCEA40", &["?"]).client();
    let scan = scan(&client, &[JUNCTION_BOX, ModuleAddress::ENGINE]);
    assert_eq!(found(&scan), [ModuleAddress::ENGINE]);
    assert_eq!(scan.unanswered[0].address, JUNCTION_BOX);
    // Trying again wouldn't change that.
    assert!(matches!(
        scan.unanswered[0].attempts[..],
        [ObdError::UnsupportedAddress { .. }]
    ));
    assert_eq!(asked(&log, "ATCEA40"), 1);
}

#[test]
fn an_address_for_the_other_kind_of_bus_is_noticed_before_anything_is_sent() {
    let (client, log) = car().client();
    let other = ModuleAddress::normal_fixed(0x10);
    let result = block_on(client.scan_modules(&[ABS, other]));
    assert!(matches!(result, Err(ObdError::WrongBus { address }) if address == other));
    assert!(log.sent().is_empty());
}

#[test]
fn a_connection_lost_during_any_request_ends_the_scan() {
    for last in ["3E00", "22F197", "1902AF"] {
        let (transport, log) = ScriptedTransport::new(move |command| {
            let reply = match command {
                _ if command == last => "", // The end of the stream.
                "3E00" => "7E 00\r\r>",
                "22F197" => "62 F1 97 41\r\r>",
                _ if command.starts_with("AT") => "OK\r\r>",
                _ => "NO DATA\r\r>",
            };
            vec![(Duration::ZERO, reply.to_owned())]
        });
        let result = block_on(ObdClient::new(transport).scan_modules(&[ABS, BODY]));
        assert!(
            matches!(result, Err(ObdError::ConnectionLost { .. })),
            "{last}: {result:?}"
        );
        assert_eq!(log.sent().last().unwrap(), last);
    }
}

#[test]
fn a_dropped_scan_leaves_the_client_usable() {
    let addresses = [GEARBOX, ABS];
    let codes = block_on(connected(DemoScenario::IbizaRunning).read_trouble_codes()).unwrap();
    let mut dropped = 0;
    // Each time a little later, until it gets to its end.
    for polls in 1.. {
        let client = connected(DemoScenario::IbizaRunning);
        let scan = cancel_after(polls, client.scan_modules(&addresses));
        let read = block_on(client.read_trouble_codes()).unwrap();
        assert_eq!(read, codes, "after {polls} polls");
        if scan.is_some() {
            break;
        }
        dropped += 1;
    }
    assert!(dropped > 10, "{dropped}");
}

// ---- Fault codes that don't arrive: has the module none to give, or did the read fail? ----

const ONE_CODE: &[&str] = &["59 02 FF 02 34 00 89"];
/// The start of a reply with three codes, as an adapter without headers shows it.
const CUT_SHORT: &[&str] = &["00F", "0:5902FF023400", "1:89030100080420"];
const CAN_ERROR: &[&str] = &["CAN ERROR"];
const BUSY: &[&str] = &["7F 19 21"];
const NOT_NOW: &[&str] = &["7F 19 22"];
const NOT_SUPPORTED: &[&str] = &["7F 19 11"];
const STILL_WAITING: &[&str] = &["7F 19 78"];

/// Scans an engine that gives these replies for its fault codes, one after the other.
fn scan_engine(replies: &[Reply]) -> (ScannedModule, Log) {
    let adapter = Adapter::new(&[("3E00", &["7E 00"])])
        .first("1902AF", replies)
        // In case it is asked for all of them instead.
        .first("1902FF", replies);
    let (client, log) = adapter.client();
    let mut scan = scan(&client, &[ModuleAddress::ENGINE]);
    (scan.found.remove(0), log)
}

fn times_asked(log: &Log) -> usize {
    asked(log, "1902AF") + asked(log, "1902FF")
}

#[test]
fn fault_codes_lost_once_are_asked_for_again() {
    for lost in [
        Some(NO_DATA),
        None,
        Some(CUT_SHORT),
        Some(CAN_ERROR),
        Some(BUSY),
        Some(STILL_WAITING),
    ] {
        let (engine, log) = scan_engine(&[lost, Some(ONE_CODE)]);
        assert_eq!(codes(&engine), ["P0234"], "{lost:?}");
        assert!(!engine.fault_codes_read_failed());
        assert_eq!(times_asked(&log), 2);
    }
}

#[test]
fn fault_codes_lost_twice_are_a_failure() {
    let lost = [
        None,
        Some(CUT_SHORT),
        Some(CAN_ERROR),
        Some(BUSY),
        Some(NOT_NOW),
        Some(STILL_WAITING),
    ];
    for lost in lost {
        let (engine, log) = scan_engine(&[lost, lost]);
        assert!(engine.fault_codes.is_err(), "{lost:?}");
        assert!(engine.fault_codes_read_failed(), "{lost:?}");
        assert_eq!(times_asked(&log), 2, "{lost:?}");
    }
    let error = |reply| scan_engine(&[reply, reply]).0.fault_codes.unwrap_err();
    assert!(matches!(error(None), ObdError::Timeout { .. }));
    assert!(matches!(
        error(Some(NOT_NOW)),
        ObdError::NegativeResponse { code: 0x22, .. }
    ));
}

#[test]
fn a_module_that_does_not_know_the_service_has_not_failed() {
    for code in ["10", "11", "12", "13", "7E", "7F", "80", "31"] {
        let refusal = format!("7F 19 {code}");
        let refusal = &[refusal.as_str()][..];
        let (engine, log) = scan_engine(&[Some(refusal), Some(refusal)]);
        assert!(
            matches!(engine.fault_codes, Err(ObdError::NegativeResponse { .. })),
            "{code}"
        );
        assert!(!engine.fault_codes_read_failed(), "{code}");
        assert_eq!(asked(&log, "1902AF"), 1, "{code}");
    }
}

/// Some engines answer 3E and never 19.
#[test]
fn a_module_that_ignores_the_service_has_not_failed() {
    let (engine, log) = scan_engine(&[Some(NO_DATA), Some(NO_DATA)]);
    assert!(matches!(engine.fault_codes, Err(ObdError::NoData { .. })));
    assert!(!engine.fault_codes_read_failed());
    assert_eq!(times_asked(&log), 2);
}

/// Half a reply shows that there is one: the silence after it doesn't take that back. A refusal
/// does.
#[test]
fn of_two_failures_the_one_that_says_more_counts() {
    let failed = |first, second| {
        let (engine, _) = scan_engine(&[Some(first), Some(second)]);
        engine.fault_codes_read_failed()
    };
    assert!(failed(CUT_SHORT, NO_DATA));
    assert!(failed(NO_DATA, CUT_SHORT));
    assert!(!failed(CUT_SHORT, NOT_SUPPORTED));

    // Of two that say as much, the first.
    let (engine, _) = scan_engine(&[Some(NOT_NOW), Some(CAN_ERROR)]);
    assert!(matches!(
        engine.fault_codes,
        Err(ObdError::NegativeResponse { code: 0x22, .. })
    ));
}

#[test]
fn a_busy_module_gets_a_moment() {
    let time = |first| {
        let (_, log) = scan_engine(&[Some(first), Some(ONE_CODE)]);
        log.now() - log.start()
    };
    assert_eq!(time(NO_DATA), ms(0));
    assert_eq!(time(BUSY), ms(200));
    assert_eq!(time(NOT_NOW), ms(200));
}

#[test]
fn a_list_that_is_too_long_is_not_asked_for_again() {
    // Nothing asks for the rest of a long reply from an address as low as this.
    let address = ModuleAddress::extended(0x6F1, 0x607, 0x07, ModuleAddress::TESTER).unwrap();
    let (client, log) = Adapter::new(&[
        ("0100", &["7E8 06 41 00 80 00 00 00"]),
        ("3E00", &["607 F1 02 7E 00"]),
        ("1902AF", &["607 F1 10 0B 59 02 FF 02 34"]),
    ])
    .client();
    block_on(client.connect()).unwrap();
    let scan = scan(&client, &[address]);
    let module = &scan.found[0];
    assert!(matches!(
        module.fault_codes,
        Err(ObdError::LongReply { .. })
    ));
    assert!(module.fault_codes_read_failed());
    assert_eq!(asked(&log, "1902AF"), 1);
}

// ---- The standard addresses ----

#[test]
fn on_29_bit_can_the_standard_ecus_are_those_that_answered() {
    assert_eq!(
        car().client().0.obd_modules(),
        ModuleAddress::OBD_ECUS,
        "before connecting"
    );
    let (client, log) = connected_on_29_bit(Adapter::default());
    let engine = ModuleAddress::normal_fixed(0x10);
    let gearbox = ModuleAddress::normal_fixed(0x18);
    assert_eq!(client.obd_modules(), [engine, gearbox]);
    assert_eq!(
        found(&scan(&client, &client.obd_modules())),
        [engine, gearbox]
    );
    assert_eq!(headers(&log), ["ATSHDA10F1", "ATSHDA18F1"]);
}

/// Its answer to the first request can get lost.
#[test]
fn on_29_bit_can_an_ecu_that_answers_later_is_one_of_them() {
    let codes = ["18DAF110024300", "18DAF118024300", "18DAF128024300"];
    let (client, _) = connected_on_29_bit(Adapter::new(&[("03", &codes)]));
    assert_eq!(client.obd_modules().len(), 2);
    block_on(client.read_trouble_codes()).unwrap();
    assert_eq!(client.obd_modules()[2], ModuleAddress::normal_fixed(0x28));
}

// ---- Simulated cars ----

fn connected(scenario: DemoScenario) -> ObdClient {
    let client = simulated(scenario);
    block_on(client.connect()).unwrap();
    client
}

#[test]
fn the_simulated_cars_have_the_modules_they_list() {
    for scenario in [DemoScenario::IbizaRunning, DemoScenario::Can29Bit] {
        let addresses = scenario.module_addresses();
        let client = connected(scenario);
        assert_eq!(found(&scan(&client, &addresses)), addresses);
    }
}

#[test]
fn a_simulated_car_is_scanned_at_the_standard_addresses() {
    let client = connected(DemoScenario::IbizaRunning);
    let scan = scan(&client, &client.obd_modules());
    assert_eq!(names(&scan), ["ENGINE", "GEARBOX"]);
    assert_eq!(codes(&scan.found[0]), ["P0301", "P0171", "P0420"]);
    assert!(codes(&scan.found[1]).is_empty());

    let client = connected(DemoScenario::Can29Bit);
    assert_eq!(client.obd_modules(), [ModuleAddress::normal_fixed(0x10)]);
}

#[test]
fn a_simulated_car_is_scanned_at_its_own_addresses() {
    let client = connected(DemoScenario::GearboxFault);
    let before = block_on(client.read_trouble_codes()).unwrap();
    let scan = scan(&client, &DemoScenario::GearboxFault.module_addresses());
    assert_eq!(
        names(&scan),
        ["ENGINE", "GEARBOX", "ABS ESP", "AIRBAG", "BODY", "CLUSTER"]
    );
    let mut gearbox = codes(&scan.found[1]);
    gearbox.sort();
    assert_eq!(gearbox, ["P0720", "P0730"]);
    // And back to every ECU.
    assert_eq!(block_on(client.read_trouble_codes()).unwrap(), before);
}

#[test]
fn a_simulated_module_behind_an_extended_address_is_found_if_the_adapter_can_send_it() {
    let client = connected(DemoScenario::IbizaRunning);
    let found = scan(&client, &[JUNCTION_BOX, ModuleAddress::ENGINE]);
    assert_eq!(names(&found), ["JUNCTION BOX", "ENGINE"]);

    let client = connected(DemoScenario::FlakyClone);
    let scan = scan(&client, &[JUNCTION_BOX]);
    assert!(matches!(
        scan.unanswered[0].attempts[..],
        [ObdError::UnsupportedAddress { .. }]
    ));
}
