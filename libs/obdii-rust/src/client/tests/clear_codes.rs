//! Clearing the codes: sent once, never without permission, and only done once every ECU that
//! keeps fault codes says so.

use super::trouble_codes::{
    BOTH, K_LINE_ECUS, Lines, NO_STORED, NONE_IN_BOTH, car_with, missing, without_headers_with,
};
use super::*;
use crate::MissingReason::{Damaged, NoAnswer, Refused};
use crate::{MissingAnswer, MissingReason};

const ENGINE: &str = "7E8 01 44";
const GEARBOX: &str = "7E9 01 44";

fn clear(client: &ObdClient) -> Result<(), ObdError> {
    block_on(client.clear_trouble_codes())
}

/// Who confirmed it, and who didn't.
fn incomplete(result: Result<(), ObdError>) -> (Vec<String>, Vec<MissingAnswer>) {
    match result {
        Err(ObdError::IncompleteClear { cleared, missing }) => (cleared, missing),
        other => panic!("{other:?}"),
    }
}

/// Engine and gearbox, which both keep fault codes. Writes are allowed.
fn car(replies: &[Lines]) -> (ObdClient, Log) {
    car_with("6", &BOTH, Adapter::new(replies), allowed())
}

#[test]
fn it_is_done_once_every_ecu_confirms_it() {
    let replies: [&[&str]; 3] = [
        &[ENGINE, GEARBOX],
        &[GEARBOX, ENGINE],
        // An error around the answers says nothing.
        &[ENGINE, GEARBOX, "BUFFER FULL"],
    ];
    for lines in replies {
        let (client, log) = car(&[("04", lines)]);
        clear(&client).unwrap();
        assert_eq!(log.sent(), ["04"], "{lines:?}");
    }
}

#[test]
fn it_is_never_sent_without_permission() {
    let adapter = Adapter::new(&[("04", &[ENGINE, GEARBOX])]);
    let (client, log) = car_with("6", &BOTH, adapter, ObdOptions::default());
    let error = clear(&client).unwrap_err();
    assert!(matches!(error, ObdError::WriteNotAllowed { command } if command == "04"));
    assert_eq!(log.sent(), Vec::<String>::new());
}

#[test]
fn one_that_only_some_ecus_confirmed_is_incomplete() {
    let cases: [(&[&str], MissingReason); 5] = [
        (&[ENGINE, "7E9 03 7F 04 22"], Refused { code: 0x22 }),
        // It says that it doesn't have the service, but it keeps codes.
        (&[ENGINE, "7E9 03 7F 04 11"], Refused { code: 0x11 }),
        (&[ENGINE], NoAnswer),
        (&[ENGINE, "7E9 01 <RX ERROR"], Damaged),
        (&[ENGINE, "7E9 03 7F 04 78"], Damaged),
    ];
    for (lines, reason) in cases {
        let (client, log) = car(&[("04", lines)]);
        let (cleared, not_cleared) = incomplete(clear(&client));
        assert_eq!(cleared, ["7E8"]);
        assert_eq!(not_cleared, [missing("7E9", 0x04, reason)]);
        assert_eq!(asked(&log, "04"), 1, "a clear is never repeated");
    }
}

/// The engine refused, but the gearbox may have done it.
#[test]
fn a_refusal_does_not_stand_for_a_lost_answer() {
    let refusal = "7E8 03 7F 04 22";
    let (cleared, not_cleared) = incomplete(clear(&car(&[("04", &[refusal])]).0));
    assert_eq!(cleared, Vec::<String>::new());
    let expected = [
        missing("7E8", 0x04, Refused { code: 0x22 }),
        missing("7E9", 0x04, NoAnswer),
    ];
    assert_eq!(not_cleared, expected);

    let both = car(&[("04", &[refusal, "7E9 03 7F 04 22"])]).0;
    let error = clear(&both).unwrap_err();
    assert!(matches!(
        error,
        ObdError::NegativeResponse {
            service: 0x04,
            code: 0x22
        }
    ));
}

#[test]
fn a_clear_that_may_have_worked_is_an_error_and_not_repeated() {
    let (client, log) = car(&[]);
    assert!(matches!(clear(&client), Err(ObdError::NoData { .. })));
    assert_eq!(log.sent(), ["04"]);
    let (client, log) = car(&[("04", &["CAN ERROR"])]);
    assert!(matches!(clear(&client), Err(ObdError::Adapter { .. })));
    assert_eq!(log.sent(), ["04"]);
    let adapter = Adapter::default().hanging_on(&["04"]);
    let (client, log) = car_with("6", &BOTH, adapter, allowed());
    assert!(matches!(clear(&client), Err(ObdError::Timeout { .. })));
    assert_eq!(asked(&log, "04"), 1);
    client.close();
    assert!(clear(&client).unwrap_err().is_connection_lost());
}

/// The gearbox lists engine speed only.
#[test]
fn an_ecu_without_fault_codes_need_not_confirm_it() {
    let ecus = [BOTH[0], "7E9 06 41 00 00 10 00 00"];
    let (client, _) = car_with("6", &ecus, Adapter::new(&[("04", &[ENGINE])]), allowed());
    assert_eq!(client.ecus_with_fault_codes(), ["7E8"]);
    clear(&client).unwrap();
}

/// One that counts no codes and never lists any needn't confirm it, once that is known.
#[test]
fn an_ecu_that_never_lists_codes_need_not_confirm_it() {
    let (client, _) = car(&[NONE_IN_BOTH, ("03", &["7E8 02 43 00"]), ("04", &[ENGINE])]);
    assert_eq!(client.ecus_with_fault_codes(), ["7E8", "7E9"]);
    incomplete(clear(&client));
    block_on(client.read_trouble_codes()).unwrap();
    assert_eq!(client.ecus_with_fault_codes(), ["7E8"]);
    clear(&client).unwrap();
}

/// But the engine has to, whatever it says about its codes.
#[test]
fn the_engine_always_has_to_confirm_it() {
    let (client, _) = car(&[NONE_IN_BOTH, ("03", &["7E9 02 43 00"]), ("04", &[GEARBOX])]);
    block_on(client.read_trouble_codes()).unwrap();
    let (_, not_cleared) = incomplete(clear(&client));
    assert_eq!(not_cleared, [missing("7E8", 0x04, NoAnswer)]);
}

/// And so does one that did list its codes once.
#[test]
fn an_ecu_that_listed_its_codes_before_has_to_confirm_it() {
    let adapter = Adapter::new(&[NONE_IN_BOTH, ("03", &["7E8 02 43 00"]), ("04", &[ENGINE])])
        .first("03", &[Some(NO_STORED.1)]);
    let (client, _) = car_with("6", &BOTH, adapter, allowed());
    for _ in 0..2 {
        block_on(client.read_trouble_codes()).unwrap();
        assert_eq!(client.ecus_with_fault_codes(), ["7E8", "7E9"]);
    }
    incomplete(clear(&client));
}

/// Its number of codes was unknown, not zero: it may have some.
#[test]
fn an_ecu_that_counts_codes_has_to_confirm_it() {
    let status: Lines = ("0101", &["7E8 06 41 01 00 07 65 04"]);
    let (client, _) = car(&[status, ("03", &["7E8 02 43 00"]), ("04", &[ENGINE])]);
    block_on(client.read_trouble_codes()).unwrap();
    assert_eq!(client.ecus_with_fault_codes(), ["7E8", "7E9"]);
    incomplete(clear(&client));
}

#[test]
fn without_headers_the_number_of_answers_tells() {
    let client = |lines: &[&str]| without_headers_with(Adapter::new(&[("04", lines)]), allowed());
    clear(&client(&["44", "44"])).unwrap();
    let one = client(&["44"]);
    let (cleared, not_cleared) = incomplete(clear(&one));
    assert_eq!(cleared, [""]);
    assert_eq!(not_cleared, [missing("", 0x04, NoAnswer)]);
    assert_eq!(one.ecus_with_fault_codes(), Vec::<String>::new());
}

/// Also after a request to one module, and settings of the user's own.
#[test]
fn it_goes_to_every_ecu() {
    let (client, log) = car(&[("04", &[ENGINE, GEARBOX]), ("3E00", &["768 01 7E"])]);
    let abs = client.module(ModuleAddress::new(0x760, 0x768).unwrap());
    block_on(abs.tester_present()).unwrap();
    clear(&client).unwrap();
    block_on(client.send_raw("ATSH7E1")).unwrap();
    clear(&client).unwrap();
    let sent = log.sent();
    let headers = sent.iter().enumerate().filter(|(_, sent)| *sent == "04");
    for (position, _) in headers {
        let before = sent[..position].iter().rev();
        let header = before.clone().find(|sent| sent.starts_with("ATSH"));
        assert_eq!(header.unwrap(), "ATSH7DF");
        assert!(before.take(2).any(|sent| sent == "ATAR"), "{sent:?}");
    }
    assert_eq!(asked(&log, "04"), 2);
}

// ---- Time ----

/// The ECU needs longer for its answer to 04, on K-line and on CAN.
const PENDING: &str = "83 F1 10 7F 04 78 1F";
const CAN_PENDING: &str = "7E8 03 7F 04 78";
const CLEARED: &str = "81 F1 10 44 C6";

/// A connected car that answers 04 piece by piece, each so many milliseconds after it.
fn slow_car(
    protocol: &'static str,
    ecu: &'static str,
    pieces: Vec<(u64, String)>,
    options: ObdOptions,
) -> (ObdClient, Log) {
    let (transport, log) = ScriptedTransport::new(move |command| {
        let reply = match command {
            "04" => {
                let pieces = pieces.iter();
                return pieces.map(|(at, text)| (ms(*at), text.clone())).collect();
            }
            " " => return vec![],
            "ATDPN" => protocol,
            "0100" => ecu,
            _ if command.starts_with("AT") => "OK",
            _ => "NO DATA",
        };
        vec![(Duration::ZERO, format!("{reply}\r\r>"))]
    });
    let client = ObdClient::with_options(transport, options);
    block_on(client.connect()).unwrap();
    log.clear();
    (client, log)
}

#[test]
fn it_is_waited_for_at_least_ten_seconds() {
    let after = |seconds: u64, command_timeout: u64| {
        let options = ObdOptions {
            command_timeout: Duration::from_secs(command_timeout),
            ..allowed()
        };
        let pieces = vec![(seconds * 1_000, "7E8 01 44\r\r>".to_owned())];
        clear(&slow_car("6", BOTH[0], pieces, options).0)
    };
    after(9, 5).unwrap();
    assert!(matches!(after(11, 5), Err(ObdError::Timeout { .. })));
    after(14, 15).unwrap();
}

#[test]
fn an_ecu_that_needs_longer_is_waited_for() {
    let pending = |at| (at, format!("{PENDING}\r"));
    let k_line = vec![
        pending(100),
        pending(5_000),
        pending(9_900),
        (14_800, format!("{CLEARED}\r")),
        (15_000, "\r>".into()),
    ];
    let can = vec![
        (100, format!("{CAN_PENDING}\r")),
        (14_000, format!("{ENGINE}\r\r>")),
    ];
    for (protocol, ecu, pieces) in [("5", K_LINE_ECUS[0], k_line), ("6", BOTH[0], can)] {
        let (client, log) = slow_car(protocol, ecu, pieces, allowed());
        clear(&client).unwrap();
        // Not interrupted either.
        assert_eq!(log.sent(), ["04"]);
    }
}

#[test]
fn an_announced_answer_that_never_comes() {
    // The adapter gives up after 5 seconds, in its own time.
    let pieces = vec![(8_000, format!("{PENDING}\r")), (13_200, "\r>".into())];
    let (client, log) = slow_car("5", K_LINE_ECUS[0], pieces, allowed());
    assert!(matches!(clear(&client), Err(ObdError::Adapter { .. })));
    assert_eq!(log.sent(), ["04"]);
}

#[test]
fn on_k_line_a_promise_is_not_a_confirmation() {
    let read = |ecus: &[&str], lines: &[&str]| {
        let adapter = Adapter::new(&[("04", lines)]);
        let (client, log) = car_with("5", ecus, adapter, allowed());
        let result = clear(&client);
        assert_eq!(log.sent(), ["04"]);
        result
    };
    let one = &K_LINE_ECUS[..1];
    read(one, &[PENDING, CLEARED]).unwrap();
    assert!(matches!(
        read(one, &[PENDING]),
        Err(ObdError::Adapter { .. })
    ));
    let refused = read(one, &[PENDING, "83 F1 10 7F 04 22 C9"]);
    assert!(matches!(
        refused,
        Err(ObdError::NegativeResponse { code: 0x22, .. })
    ));
    let (cleared, not_cleared) = incomplete(read(&K_LINE_ECUS, &[PENDING, "81 F1 18 44 CE"]));
    assert_eq!(cleared, ["18"]);
    assert_eq!(not_cleared, [missing("10", 0x04, Damaged)]);
}

/// Whatever moment it is dropped at, the clear isn't sent a second time, and the next request gets
/// its own reply.
#[test]
fn a_dropped_clear_is_never_sent_again() {
    let mut times_sent = [0; 2];
    for polls in 0..12 {
        let (transport, log) = ScriptedTransport::new(|command| {
            let reply = if command == "04" { "44" } else { "410D07" };
            vec![
                (ms(100), reply[..1].into()),
                (ms(150), format!("{}\r\r>", &reply[1..])),
            ]
        });
        let client = ObdClient::with_options(transport.strict().slow_writes(), allowed());
        let _ = cancel_after(polls, client.clear_trouble_codes());
        for _ in 0..2 {
            let speed = block_on(client.read_pid(0x0D)).unwrap();
            assert_eq!(speed.text, "7", "{polls}");
        }
        times_sent[asked(&log, "04")] += 1; // panics at 2
    }
    assert!(times_sent.iter().all(|&times| times > 0), "{times_sent:?}");
}

// ---- With the simulator ----

#[test]
fn the_simulated_cars_are_cleared() {
    for (scenario, ecus) in [
        (DemoScenario::IbizaRunning, &["7E8"][..]),
        (DemoScenario::GearboxFault, &["7E8", "7E9"]),
    ] {
        let car = SimulatedElm327::new(scenario)
            .with_seed(42)
            .with_time(SimulatedTime::new());
        let client = ObdClient::with_options(car, allowed());
        block_on(client.connect()).unwrap();
        assert!(
            !block_on(client.read_trouble_codes())
                .unwrap()
                .stored
                .is_empty()
        );
        assert_eq!(client.ecus_with_fault_codes(), ecus);

        clear(&client).unwrap();
        let codes = block_on(client.read_trouble_codes()).unwrap();
        assert!(codes.stored.is_empty() && codes.pending.is_empty());
        assert_eq!(codes.missing, []);
        let readiness = block_on(client.read_readiness()).unwrap().unwrap();
        assert!(!readiness.mil_on);
        assert_eq!(readiness.km_since_clear, Some(0));
        assert_eq!(readiness.incomplete().count(), 7);
        let frame = block_on(client.read_freeze_frame(0)).unwrap().unwrap();
        assert_eq!(frame.dtc, None);
    }
}

#[test]
fn a_simulated_car_keeps_its_codes_without_permission() {
    let client = simulated(DemoScenario::IbizaRunning);
    block_on(client.connect()).unwrap();
    let before = block_on(client.read_trouble_codes()).unwrap();
    assert!(matches!(
        clear(&client),
        Err(ObdError::WriteNotAllowed { .. })
    ));
    assert_eq!(block_on(client.read_trouble_codes()).unwrap(), before);
}
