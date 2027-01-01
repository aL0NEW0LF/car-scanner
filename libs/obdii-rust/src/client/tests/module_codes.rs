//! The fault codes of one module: reading and clearing them with UDS.

use super::*;
use crate::{DtcStatus, UdsTroubleCode};

const ABS: ModuleAddress = ModuleAddress::new(0x760, 0x768).unwrap();
const ENGINE: ModuleAddress = ModuleAddress::new(0x7E0, 0x7E8).unwrap();
const GEARBOX: ModuleAddress = ModuleAddress::new(0x7E1, 0x7E9).unwrap();
const BODY: ModuleAddress = ModuleAddress::new(0x750, 0x758).unwrap();

const FAILED: &[&str] = &["00B", "0: 59 02 FF 40 35 00", "1: 28 C1 23 45 09 00 00"];
/// After a clear: C0035 and U0123, both only with "not tested yet".
const UNTESTED: &[&str] = &["00B", "0: 59 02 FF 40 35 00", "1: 50 C1 23 45 40 00 00"];
/// The same, but U0123 has failed again.
const ONE_FAILED: &[&str] = &["00B", "0: 59 02 FF 40 35 00", "1: 50 C1 23 45 58 00 00"];
const OUT_OF_RANGE: &[&str] = &["7F 19 31"];

fn names(codes: &[UdsTroubleCode]) -> Vec<String> {
    codes.iter().map(|fault| fault.code.to_string()).collect()
}

fn read(client: &ObdClient, address: ModuleAddress) -> Vec<String> {
    names(&block_on(client.module(address).read_fault_codes()).unwrap())
}

fn read_with(replies: &[(&str, &[&str])], mask: u8) -> Vec<String> {
    let (client, _) = Adapter::new(replies).client();
    names(&block_on(client.module(ABS).read_fault_codes_with(mask)).unwrap())
}

fn clear(client: &ObdClient, address: ModuleAddress) -> Result<(), ObdError> {
    block_on(client.module(address).clear_fault_codes())
}

// ---- Reading ----

#[test]
fn codes_are_read_with_their_failure_type_and_status() {
    let (client, log) = Adapter::new(&[("760 1902AF", FAILED)]).client();
    let codes = block_on(client.module(ABS).read_fault_codes()).unwrap();
    assert_eq!(names(&codes), ["C0035", "U0123"]);
    assert_eq!(codes[0].failure_type, 0);
    assert_eq!(codes[0].status, DtcStatus::new(0x28));
    assert_eq!(codes[1].failure_type, 0x45);
    assert_eq!(codes[1].status, DtcStatus::new(0x09));
    assert_eq!(log.sent(), ["ATSH760", "ATCRA768", "1902AF"]);
}

#[test]
fn codes_whose_test_has_not_run_are_not_faults() {
    // A module that doesn't look at the mask, and one that only takes FF.
    for (reply, expected) in [(UNTESTED, &[][..]), (ONE_FAILED, &["U0123"])] {
        let mask = DtcStatus::FAILED;
        assert_eq!(read_with(&[("1902AF", reply)], mask), expected);
        let only_all = [("1902AF", OUT_OF_RANGE), ("1902FF", reply)];
        assert_eq!(read_with(&only_all, mask), expected);
    }
}

#[test]
fn a_caller_can_still_ask_for_every_code() {
    let both = ["C0035", "U0123"];
    assert_eq!(read_with(&[("1902FF", UNTESTED)], DtcStatus::ANY), both);
    assert_eq!(read_with(&[("190240", UNTESTED)], 0x40), both);
    assert_eq!(read_with(&[("190210", UNTESTED)], 0x10), ["C0035"]);
}

#[test]
fn only_a_refused_mask_is_asked_again() {
    for refusal in ["7F 19 11", "7F 19 12", "7F 19 22"] {
        let (client, log) = Adapter::new(&[("1902AF", &[refusal]), ("1902FF", UNTESTED)]).client();
        let result = block_on(client.module(ABS).read_fault_codes());
        assert!(matches!(result, Err(ObdError::NegativeResponse { .. })));
        assert!(!log.sent().contains(&"1902FF".to_owned()), "{refusal}");
    }

    let (client, log) = Adapter::new(&[("1902FF", OUT_OF_RANGE)]).client();
    let result = block_on(client.module(ABS).read_fault_codes_with(DtcStatus::ANY));
    assert!(matches!(
        result,
        Err(ObdError::NegativeResponse { code: 0x31, .. })
    ));
    assert_eq!(
        log.sent().iter().filter(|sent| *sent == "1902FF").count(),
        1
    );
}

#[test]
fn a_module_that_does_not_answer_is_not_one_without_codes() {
    let (client, _) = Adapter::default().client();
    let result = block_on(client.module(ABS).read_fault_codes());
    assert!(matches!(result, Err(ObdError::NoData { .. })));

    // Nor is the answer to another question: how many codes there are.
    let (client, _) = Adapter::new(&[("1902AF", &["59 01 FF 00 00 02"])]).client();
    let result = block_on(client.module(ABS).read_fault_codes());
    assert!(matches!(result, Err(ObdError::Adapter { .. })));
}

// ---- Clearing ----

#[test]
fn a_clear_is_never_sent_without_permission() {
    let (client, log) = Adapter::new(&[("14FFFFFF", &["54"])]).client();
    assert!(matches!(
        clear(&client, ABS),
        Err(ObdError::WriteNotAllowed { .. })
    ));
    assert!(log.sent().is_empty());
}

#[test]
fn a_clear_goes_to_this_module_only() {
    let adapter = Adapter::new(&[("760 14FFFFFF", &["54"])]);
    let (client, log) = adapter.client_with(allowed());
    clear(&client, ABS).unwrap();
    assert_eq!(log.sent(), ["ATSH760", "ATCRA768", "14FFFFFF"]);
}

#[test]
fn a_clear_is_sent_once_whatever_comes_back() {
    type Check = fn(&ObdError) -> bool;
    let results: [(&[&str], Check); 4] = [
        (&["7F 14 22"], |e| {
            matches!(e, ObdError::NegativeResponse { code: 0x22, .. })
        }),
        (&["7F 14 31"], |e| {
            matches!(e, ObdError::NegativeResponse { code: 0x31, .. })
        }),
        (NO_DATA, |e| matches!(e, ObdError::NoData { .. })),
        (&["CAN ERROR"], |e| matches!(e, ObdError::Adapter { .. })),
    ];
    for (reply, is_expected) in results {
        let (client, log) = Adapter::new(&[("14FFFFFF", reply)]).client_with(allowed());
        let error = clear(&client, ABS).unwrap_err();
        assert!(is_expected(&error), "{reply:?}: {error:?}");
        assert_eq!(log.sent(), ["ATSH760", "ATCRA768", "14FFFFFF"]);
    }
}

#[test]
fn a_clear_is_waited_for_at_least_ten_seconds() {
    let after = |seconds: u64, command_timeout: u64| {
        let (transport, _) = ScriptedTransport::new(move |command| match command {
            "14FFFFFF" => vec![(Duration::from_secs(seconds), "54\r\r>".into())],
            _ => vec![(Duration::ZERO, "OK\r\r>".into())],
        });
        let options = ObdOptions {
            command_timeout: Duration::from_secs(command_timeout),
            ..allowed()
        };
        clear(&ObdClient::with_options(transport, options), ABS)
    };
    after(9, 5).unwrap();
    assert!(matches!(after(11, 5), Err(ObdError::Timeout { .. })));
    after(14, 15).unwrap();
}

// ---- With the simulator ----

fn connected(scenario: DemoScenario, options: ObdOptions) -> ObdClient {
    let car = SimulatedElm327::new(scenario).with_time(SimulatedTime::new());
    let client = ObdClient::with_options(car, options);
    block_on(client.connect()).unwrap();
    client
}

fn statuses(client: &ObdClient, address: ModuleAddress) -> Vec<(String, u8)> {
    let codes = block_on(client.module(address).read_fault_codes_with(DtcStatus::ANY)).unwrap();
    let status = |fault: &UdsTroubleCode| (fault.code.to_string(), fault.status.bits());
    codes.iter().map(status).collect()
}

#[test]
fn codes_come_after_the_module_asked_for_more_time() {
    let client = connected(DemoScenario::IbizaRunning, ObdOptions::default());
    let codes = block_on(client.module(ABS).read_fault_codes()).unwrap();
    assert_eq!(names(&codes), ["C0035"]);
    assert!(codes[0].status.confirmed() && !codes[0].status.test_failed());
}

#[test]
fn the_engine_says_the_same_in_both_ways() {
    let client = connected(DemoScenario::IbizaRunning, ObdOptions::default());
    let obd = block_on(client.read_trouble_codes()).unwrap();
    let uds = block_on(client.module(ENGINE).read_fault_codes()).unwrap();
    let with = |is: fn(DtcStatus) -> bool| -> Vec<_> {
        let matching = uds.iter().filter(|fault| is(fault.status));
        matching.map(|fault| fault.code).collect()
    };
    assert_eq!(with(DtcStatus::confirmed), obd.stored);
    assert_eq!(with(DtcStatus::pending), obd.pending);
}

#[test]
fn a_clear_leaves_the_other_modules_alone() {
    let client = connected(DemoScenario::IbizaRunning, allowed());
    clear(&client, BODY).unwrap();
    assert_eq!(statuses(&client, BODY), [("U0100".to_owned(), 0x50)]);
    assert!(read(&client, BODY).is_empty());
    assert_eq!(read(&client, ABS), ["C0035"]);
    // Back to all ECUs without any command for it.
    let codes = block_on(client.read_trouble_codes()).unwrap();
    assert!(!codes.stored.is_empty());

    clear(&client, ENGINE).unwrap();
    let codes = block_on(client.read_trouble_codes()).unwrap();
    assert!(codes.stored.is_empty() && codes.stored_known());
}

#[test]
fn clearing_the_gearbox_turns_the_light_off() {
    let client = connected(DemoScenario::GearboxFault, allowed());
    let readiness = || block_on(client.read_readiness()).unwrap().unwrap();
    assert!(readiness().mil_on);
    clear(&client, GEARBOX).unwrap();
    assert!(!readiness().mil_on);
    assert!(
        block_on(client.read_trouble_codes())
            .unwrap()
            .stored
            .is_empty()
    );
}

#[test]
fn a_simulated_module_keeps_its_codes_without_permission() {
    let client = connected(DemoScenario::IbizaRunning, ObdOptions::default());
    assert!(matches!(
        clear(&client, BODY),
        Err(ObdError::WriteNotAllowed { .. })
    ));
    assert_eq!(read(&client, BODY), ["U0100"]);
}

#[test]
fn a_module_behind_an_extended_address_is_read_too() {
    let client = connected(DemoScenario::IbizaRunning, ObdOptions::default());
    let address = ModuleAddress::extended(0x6F1, 0x640, 0x40, ModuleAddress::TESTER).unwrap();
    assert_eq!(read(&client, address), ["B1234"]);
}
