//! Adapter settings typed for [`ObdClient::send_raw`] apply to its requests, not to the client's
//! others.

use super::*;

const SPEED: [u8; 2] = [0x01, 0x0D];

fn adapter() -> Adapter {
    Adapter::new(&[
        ("010D", &["41 0D 00"]),
        ("3E00", &["7E 00"]),
        ("STCAF1,12", &["OK"]), // an OBDLink adapter
        ("STCAF0", &["OK"]),
    ])
}

fn abs() -> ModuleAddress {
    ModuleAddress::new(0x760, 0x768).unwrap()
}

/// What the adapter gets for an OBD request after `typed`.
fn sent_after(typed: &[&str]) -> Vec<String> {
    let (client, log) = adapter().client();
    for command in typed {
        block_on(client.send_raw(command)).unwrap();
    }
    log.clear();
    block_on(client.request(&SPEED)).unwrap();
    log.sent()
}

#[test]
fn obd_requests_undo_what_was_typed() {
    let undo = [
        ("ATSH7E1", None),
        ("ATCRA7E9", None),
        ("ATAR", None),
        ("ATSRF1", None),
        ("ATRAF1", None),
        ("ATCEA12", Some("ATCEA")),
        ("STCAF1,12", Some("STCAF0")),
        ("ATCFC0", Some("ATCFC1")),
        ("ATCF7E8", Some("ATCRA")),
        ("ATCM7F8", Some("ATCRA")),
        ("ATCP10", Some("ATCP18")),
        ("ATTAF9", Some("ATTAF1")),
        ("ATFCSH7E1", Some("ATFCSM0")),
        ("ATFCSD300000", Some("ATFCSM0")),
        ("ATFCSM1", Some("ATFCSM0")),
    ];
    for (typed, undone) in undo {
        let expected: Vec<&str> = undone
            .into_iter()
            .chain(["ATSH7DF", "ATAR", "010D"])
            .collect();
        assert_eq!(sent_after(&[typed]), expected, "{typed}");
    }
    assert_eq!(
        sent_after(&["ATCEA12", "ATCF7E8", "ATCM7F8"]),
        ["ATCEA", "ATCRA", "ATSH7DF", "ATAR", "010D"]
    );
}

#[test]
fn other_adapter_commands_undo_nothing() {
    assert_eq!(sent_after(&["ATRV", "ATST32", "ATDP", "0100"]), ["010D"]);
}

#[test]
fn module_requests_undo_it_too_and_the_console_gets_it_back() {
    let (client, log) = adapter().client();
    block_on(client.send_raw("ATCEA 12")).unwrap();
    block_on(client.send_raw("ATSH 7E1")).unwrap();
    block_on(client.module(abs()).tester_present()).unwrap();
    block_on(client.send_raw("010D")).unwrap();
    let expected = [
        "ATCEA12", "ATSH7E1", //
        "ATCEA", "ATSH760", "ATCRA768", "3E00", //
        "ATSH7DF", "ATAR", "ATCEA12", "ATSH7E1", "010D",
    ];
    assert_eq!(log.sent(), expected);
}

/// The user confirmed it for one module: it must never go to all of them.
#[test]
fn a_write_typed_for_a_module_is_not_sent_to_the_others() {
    let options = ObdOptions {
        allow_writes: true,
        ..ObdOptions::default()
    };
    let (client, _) = adapter()
        .with("7E1 2F010003", &["6F 01 00 03"])
        .client_with(options);
    block_on(client.send_raw("ATSH7E1")).unwrap();
    block_on(client.request(&SPEED)).unwrap(); // a trip being recorded, for example
    assert_eq!(
        block_on(client.send_raw("2F 01 00 03")).unwrap(),
        ["6F 01 00 03"]
    );
}

/// The worst case: codes cleared on the module contacted last instead of the engine.
#[test]
fn typed_requests_go_to_all_ecus_after_a_module() {
    let options = ObdOptions {
        allow_writes: true,
        ..ObdOptions::default()
    };
    let (client, log) = adapter().with("7DF 04", &["44"]).client_with(options);
    block_on(client.module(abs()).tester_present()).unwrap();
    block_on(client.send_raw("ATRV")).unwrap(); // about the adapter itself: nothing to set back for it
    assert_eq!(block_on(client.send_raw("04")).unwrap(), ["44"]);
    assert_eq!(
        log.sent(),
        [
            "ATSH760", "ATCRA768", "3E00", "ATRV", "ATSH7DF", "ATAR", "04"
        ]
    );
}

#[test]
fn a_typed_header_does_not_keep_a_modules_filter() {
    let (client, log) = adapter().client();
    block_on(client.module(abs()).tester_present()).unwrap();
    block_on(client.send_raw("ATSH7E0")).unwrap();
    block_on(client.send_raw("010D")).unwrap();
    // Without ATAR, the adapter would still only show replies from 768.
    assert_eq!(
        log.sent(),
        [
            "ATSH760", "ATCRA768", "3E00", "ATSH7DF", "ATAR", "ATSH7E0", "010D"
        ]
    );
}

#[test]
fn a_typed_header_only_applies_to_typed_requests() {
    let car = Adapter::new(&[("7DF 010D", &["41 0D 00"]), ("7E1 010D", &["41 0D 01"])]);
    let (client, log) = car.client();
    block_on(client.send_raw("AT SH 7E1")).unwrap();
    assert_eq!(
        block_on(client.request(&SPEED)).unwrap()[0].data,
        [0x41, 0x0D, 0x00]
    );
    assert_eq!(block_on(client.send_raw("010D")).unwrap(), ["41 0D 01"]);
    block_on(client.send_raw("010D")).unwrap();
    assert_eq!(
        log.sent(),
        [
            "ATSH7E1", "ATSH7DF", "ATAR", "010D", "ATSH7E1", "010D", "010D"
        ]
    );
}

#[test]
fn of_each_setting_the_latest_is_set_again_in_the_order_typed() {
    let (client, log) = adapter().client();
    for command in ["ATCRA7E8", "ATSH7E1", "ATAR", "ATCRA7E9", "ATSH7E2"] {
        block_on(client.send_raw(command)).unwrap();
    }
    block_on(client.request(&SPEED)).unwrap();
    log.clear();
    block_on(client.send_raw("010D")).unwrap();
    assert_eq!(log.sent(), ["ATAR", "ATCRA7E9", "ATSH7E2", "010D"]);
}

#[test]
fn a_rejected_setting_is_not_set_again() {
    let (client, log) = adapter()
        .with("ATCEA12", &["?"])
        .with("ATCEA", &["?"])
        .client();
    assert_eq!(block_on(client.send_raw("ATCEA12")).unwrap(), ["?"]);
    // The adapter doesn't know ATCEA at all: no reason to fail.
    block_on(client.request(&SPEED)).unwrap();
    block_on(client.send_raw("010D")).unwrap();
    assert_eq!(
        log.sent(),
        [
            "ATCEA12", "ATCEA", "ATSH7DF", "ATAR", "ATFCSM0", "010D", "010D"
        ]
    );
}

#[test]
fn a_request_is_not_sent_until_the_settings_are_undone() {
    let (client, log) = adapter().first("ATCEA", &[None]).client();
    block_on(client.send_raw("ATCEA12")).unwrap();
    assert!(matches!(
        block_on(client.request(&SPEED)),
        Err(ObdError::Timeout { .. })
    ));
    assert_eq!(asked(&log, "010D"), 0);
    log.clear();
    block_on(client.request(&SPEED)).unwrap();
    assert_eq!(
        requests(&log),
        ["ATCEA", "ATSH7DF", "ATAR", "ATFCSM0", "010D"]
    );
}

#[test]
fn a_setting_without_an_answer_is_undone() {
    let (client, log) = adapter().first("ATCEA12", &[None]).client();
    let result = block_on(client.send_raw_timeout("ATCEA12", ms(1_000)));
    assert!(matches!(result, Err(ObdError::Timeout { .. })));
    block_on(client.request(&SPEED)).unwrap();
    assert_eq!(asked(&log, "ATCEA"), 1);
}

#[test]
fn connecting_forgets_what_was_typed() {
    let car = adapter()
        .with("0100", &["41 00 80 00 00 00"])
        .with("ATH1", &["?"]);
    let (client, log) = car.with("ATZ", &["ELM327 v1.5"]).client();
    block_on(client.send_raw("ATCEA12")).unwrap();
    block_on(client.connect()).unwrap();
    log.clear();
    block_on(client.request(&SPEED)).unwrap();
    block_on(client.send_raw("010D")).unwrap();
    assert_eq!(log.sent(), ["010D", "010D"]);
}

/// What an OBD request sends after `ATSH123456`, on the protocol that the adapter reports as
/// `number`.
fn sent_on(number: &str, headers: bool) -> Vec<String> {
    let with_headers = |reply: &str| {
        if headers {
            format!("48 6B 10 {reply} 00")
        } else {
            reply.to_owned()
        }
    };
    let car = Adapter::default()
        .with("0100", &[&with_headers("41 00 80 00 00 00")])
        .with("010D", &[&with_headers("41 0D 00")])
        .with("ATZ", &["ELM327 v1.5"])
        .with("ATH1", &[if headers { "OK" } else { "?" }])
        .with("ATDPN", &[number]);
    let options = ObdOptions {
        protocols: vec![ObdProtocol::Auto],
        ..ObdOptions::default()
    };
    let (client, log) = car.client_with(options);
    block_on(client.connect()).unwrap();
    block_on(client.send_raw("ATSH 12 34 56")).unwrap();
    log.clear();
    block_on(client.request(&SPEED)).unwrap();
    log.sent()
}

#[test]
fn the_default_header_is_the_one_of_the_protocol() {
    let headers: [(&str, &[&str]); 9] = [
        ("A1", &["ATSH616AF1"]),
        ("A2", &["ATSH686AF1"]),
        ("3", &["ATSH686AF1"]),
        ("A4", &["ATSHC133F1"]),
        ("5", &["ATSHC133F1"]),
        ("A6", &["ATSH7DF"]),
        ("A7", &["ATCP18", "ATSHDB33F1"]),
        ("8", &["ATSH7DF"]),
        ("A9", &["ATCP18", "ATSHDB33F1"]),
    ];
    for (protocol, header) in headers {
        assert_eq!(
            sent_on(protocol, false),
            [header, &["ATAR", "010D"]].concat(),
            "{protocol}"
        );
    }
    // A guessed header might reach no ECU at all: the typed one stays.
    assert_eq!(sent_on("?", true), ["ATAR", "010D"]);
}

/// Wherever a switch is interrupted, the next request is only sent once the adapter points at its
/// target.
#[test]
fn a_dropped_switch_is_done_again() {
    /// Answers with the header and the extended address that the adapter has.
    fn car() -> (ObdClient, Log) {
        let (mut header, mut extended) = ("7DF".to_owned(), String::new());
        let (transport, log) = ScriptedTransport::new(move |command| {
            let reply = if let Some(new) = command.strip_prefix("ATSH") {
                new.clone_into(&mut header);
                "OK"
            } else if let Some(new) = command.strip_prefix("ATCEA") {
                new.clone_into(&mut extended);
                "OK"
            } else {
                match (command, &header[..], &extended[..]) {
                    (" ", ..) => return vec![],
                    ("010D", "7DF", "") => "410D07",
                    ("22F197", "6F1", "40") => "62F19741",
                    ("22F197", "760", "") => "62F19742",
                    ("010D", ..) | ("22F197", ..) => "NO DATA",
                    _ => "OK",
                }
            };
            vec![(ms(20), format!("{reply}\r\r>"))]
        });
        (ObdClient::new(transport.slow_writes()), log)
    }
    let junction_box = ModuleAddress::extended(0x6F1, 0x640, 0x40, 0xF1).unwrap();
    let mut finished = 0;
    for polls in 0..150 {
        let (client, _) = car();
        let _ = cancel_after(polls, client.module(junction_box).read_identifier(0xF197));
        finished += usize::from(cancel_after(polls, client.read_pid(0x0D)).is_some());
        assert_eq!(
            block_on(client.module(abs()).read_identifier(0xF197)).unwrap(),
            b"B",
            "{polls}"
        );
        let _ = cancel_after(polls, client.module(junction_box).read_identifier(0xF197));
        assert_eq!(
            block_on(client.read_pid(0x0D)).unwrap().text,
            "7",
            "{polls}"
        );
        assert_eq!(
            block_on(client.module(junction_box).read_identifier(0xF197)).unwrap(),
            b"A",
            "{polls}"
        );
    }
    assert!(
        (50..140).contains(&finished),
        "{finished}: not dropped at every point"
    );
}
