//! Requests to one module: what is sent to reach it, and to leave it.

use super::*;
use crate::UdsSession;

const SPEED: [u8; 2] = [0x01, 0x0D];
const TO_ALL_ECUS: [&str; 2] = ["ATSH7DF", "ATAR"];
const TO_JUNCTION_BOX: [&str; 6] = [
    "ATSH6F1",
    "ATCRA640",
    "ATCEA40",
    "ATFCSH6F1",
    "ATFCSD40300000",
    "ATFCSM1",
];

const GEARBOX: ModuleAddress = ModuleAddress::normal_fixed(0x18);
const ABS: ModuleAddress = ModuleAddress::new(0x760, 0x768).unwrap();
/// A pair that isn't 8 apart, as some manufacturers use.
const CLUSTER: ModuleAddress = ModuleAddress::new(0x714, 0x77E).unwrap();
/// As on Volkswagen's electric cars.
const BATTERY: ModuleAddress = ModuleAddress::new(0x17FC_007B, 0x17FE_007B).unwrap();
/// As on BMWs.
const JUNCTION_BOX: ModuleAddress = behind(0x640, 0x40);
/// As on Toyotas: replies carry the module's own address.
const BODY: ModuleAddress = ModuleAddress::extended(0x750, 0x758, 0x2A, 0x2A).unwrap();
/// An address that a module which uses no such ones takes for the length of `04 …`.
const RISKY: ModuleAddress = behind(0x607, 0x07);

const fn behind(response: u32, address: u8) -> ModuleAddress {
    ModuleAddress::extended(0x6F1, response, address, ModuleAddress::TESTER).unwrap()
}

/// With headers off.
fn adapter() -> Adapter {
    Adapter::new(&[("3E00", &["7E 00"]), ("010D", &["41 0D 00"])])
}

fn check(client: &ObdClient, address: ModuleAddress) -> Result<(), ObdError> {
    block_on(client.module(address).tester_present())
}

pub(super) fn connected_on_29_bit(car: Adapter) -> (ObdClient, Log) {
    let car = car
        .with("ATZ", &["ELM327 v1.5"])
        .with(
            "0100",
            &["18DAF11006410080000000", "18DAF11806410080000000"],
        )
        .with("010D", &["18DAF11003410D00"])
        .with("DA10F1 3E00", &["18DAF110027E00"])
        .with("DA18F1 3E00", &["18DAF118027E00"])
        .with("FC007B 3E00", &["17FE007B027E00"])
        .with("ATDPN", &["A7"]);
    let options = ObdOptions {
        protocols: vec![ObdProtocol::Auto],
        ..ObdOptions::default()
    };
    let (client, log) = car.client_with(options);
    block_on(client.connect()).unwrap();
    log.clear();
    (client, log)
}

// ---- 11-bit CAN ----

#[test]
fn the_adapter_is_pointed_at_the_module_and_back() {
    let (client, log) = adapter().client();
    check(&client, ABS).unwrap();
    check(&client, ABS).unwrap();
    block_on(client.request(&SPEED)).unwrap();
    assert_eq!(
        log.sent(),
        [
            "ATSH760", "ATCRA768", "3E00", "3E00", "ATSH7DF", "ATAR", "010D"
        ]
    );
}

#[test]
fn pairs_that_are_not_eight_apart_get_their_own_flow_control() {
    let (client, log) = adapter().client();
    check(&client, CLUSTER).unwrap();
    check(&client, ABS).unwrap();
    block_on(client.request(&SPEED)).unwrap();
    let expected = [
        "ATSH714",
        "ATCRA77E",
        "ATFCSH714",
        "ATFCSD300000",
        "ATFCSM1",
        "3E00", //
        "ATSH760",
        "ATCRA768",
        "ATFCSM0",
        "3E00", //
        "ATSH7DF",
        "ATAR",
        "010D",
    ];
    assert_eq!(log.sent(), expected);

    // Adapters without these commands still work.
    let (client, _) = ["ATFCSH714", "ATFCSD300000", "ATFCSM1"]
        .iter()
        .fold(adapter(), |car, command| car.with(command, &["?"]))
        .client();
    check(&client, CLUSTER).unwrap();
}

#[test]
fn a_rejected_set_up_fails_and_is_retried_next_time() {
    let (client, log) = adapter().with("ATCRA768", &["?"]).client();
    let error = check(&client, ABS).unwrap_err();
    assert!(
        matches!(&error, ObdError::Adapter { command, .. } if command == "ATCRA768"),
        "{error:?}"
    );
    // The adapter may still have the module's header: OBD requests set everything back.
    block_on(client.request(&SPEED)).unwrap();
    assert_eq!(
        log.sent(),
        ["ATSH760", "ATCRA768", "ATSH7DF", "ATAR", "ATFCSM0", "010D"]
    );
}

// ---- 29-bit CAN ----

#[test]
fn standard_29_bit_modules_need_no_more_than_their_identifiers() {
    let (client, log) = connected_on_29_bit(Adapter::default());
    check(&client, GEARBOX).unwrap();
    block_on(client.request(&SPEED)).unwrap();
    assert_eq!(
        log.sent(),
        [
            "ATSHDA18F1",
            "ATCRA18DAF118",
            "3E00",
            "ATCP18",
            "ATSHDB33F1",
            "ATAR",
            "010D"
        ]
    );
}

#[test]
fn other_identifiers_get_their_priority_and_flow_control_and_all_ecus_get_theirs_back() {
    let (client, log) = connected_on_29_bit(Adapter::default());
    for address in [BATTERY, GEARBOX, BATTERY] {
        check(&client, address).unwrap();
    }
    block_on(client.request(&SPEED)).unwrap();
    let to_battery = [
        "ATCP17",
        "ATSHFC007B",
        "ATCRA17FE007B",
        "ATFCSH17FC007B",
        "ATFCSD300000",
        "ATFCSM1",
        "3E00",
    ];
    let to_gearbox = ["ATCP18", "ATSHDA18F1", "ATCRA18DAF118", "ATFCSM0", "3E00"];
    let to_all = ["ATCP18", "ATSHDB33F1", "ATAR", "ATFCSM0", "010D"];
    assert_eq!(
        log.sent(),
        [&to_battery[..], &to_gearbox, &to_battery, &to_all].concat()
    );
}

/// With another priority, the request would go to an identifier that may mean anything.
#[test]
fn without_its_priority_a_29_bit_request_is_not_sent() {
    let (client, log) = connected_on_29_bit(Adapter::new(&[("ATCP17", &["?"])]));
    let error = check(&client, BATTERY).unwrap_err();
    assert!(
        matches!(
            error,
            ObdError::UnsupportedAddress {
                address: BATTERY,
                ..
            }
        ),
        "{error:?}"
    );
    assert_eq!(log.sent(), ["ATCP17"]);
    check(&client, GEARBOX).unwrap();
}

#[test]
fn a_typed_priority_does_not_reach_a_module() {
    let (client, log) = connected_on_29_bit(Adapter::default());
    block_on(client.send_raw("ATSH 17 FC 00 7B")).unwrap();
    log.clear();
    check(&client, GEARBOX).unwrap();
    assert_eq!(
        log.sent(),
        ["ATCP18", "ATSHDA18F1", "ATCRA18DAF118", "3E00"]
    );
}

#[test]
fn addresses_for_the_other_kind_of_bus_are_refused_before_sending_anything() {
    let (on_29_bit, log_29) = connected_on_29_bit(Adapter::default());
    let (on_11_bit, log_11) = adapter().client();
    for (address, right, wrong) in [
        (ModuleAddress::ENGINE, &on_11_bit, &on_29_bit),
        (JUNCTION_BOX, &on_11_bit, &on_29_bit),
        (GEARBOX, &on_29_bit, &on_11_bit),
        (BATTERY, &on_29_bit, &on_11_bit),
    ] {
        assert!(
            right.can_reach(address) && !wrong.can_reach(address),
            "{address}"
        );
        assert!(
            matches!(check(wrong, address), Err(ObdError::WrongBus { .. })),
            "{address}"
        );
    }
    assert!(log_29.sent().is_empty() && log_11.sent().is_empty());
}

// ---- Extended addresses ----

#[test]
fn an_extended_address_is_taken_away_before_any_other_request() {
    let (client, log) = adapter().client();
    check(&client, JUNCTION_BOX).unwrap();
    check(&client, JUNCTION_BOX).unwrap();
    block_on(client.request(&SPEED)).unwrap();
    check(&client, JUNCTION_BOX).unwrap();
    check(&client, ModuleAddress::ENGINE).unwrap();
    let expected = [
        &TO_JUNCTION_BOX[..],
        &["3E00", "3E00", "ATCEA"],
        &TO_ALL_ECUS,
        &["ATFCSM0", "010D"], //
        &TO_JUNCTION_BOX,
        &["3E00", "ATCEA", "ATSH7E0", "ATCRA7E8", "ATFCSM0", "3E00"],
    ];
    assert_eq!(log.sent(), expected.concat());
}

#[test]
fn typed_commands_do_not_keep_a_modules_extended_address() {
    let (client, log) = adapter().client_with(allowed());
    check(&client, JUNCTION_BOX).unwrap();
    block_on(client.send_raw("04")).unwrap();
    assert_eq!(
        log.sent(),
        [
            &TO_JUNCTION_BOX[..],
            &["3E00", "ATCEA"],
            &TO_ALL_ECUS,
            &["ATFCSM0", "04"]
        ]
        .concat()
    );
}

#[test]
fn a_typed_extended_address_and_a_modules_do_not_mix() {
    let (client, log) = adapter().with("22F197", &["62 F1 97 41"]).client();
    let address = || {
        log.sent()
            .into_iter()
            .rfind(|sent| sent.starts_with("ATCEA"))
            .unwrap()
    };
    block_on(client.send_raw("ATSH6F1")).unwrap();
    block_on(client.send_raw("ATCEA12")).unwrap();
    check(&client, JUNCTION_BOX).unwrap();
    assert_eq!(address(), "ATCEA40");
    block_on(client.send_raw("22F197")).unwrap();
    assert_eq!(address(), "ATCEA12");
    block_on(client.request(&SPEED)).unwrap();
    assert_eq!(address(), "ATCEA");
}

#[test]
fn a_reply_for_another_address_needs_the_adapter_to_know() {
    let sent = |car: Adapter| {
        let (client, log) = car.client();
        check(&client, BODY).unwrap();
        block_on(client.request(&SPEED)).unwrap();
        log.sent()
    };
    let flow_control = ["ATFCSH750", "ATFCSD2A300000", "ATFCSM1", "3E00"];
    let expected = [
        &["ATSH750", "ATCRA758", "ATCEA2A", "ATCER2A"],
        &flow_control[..],
        &["ATCEA"],
        &TO_ALL_ECUS,
        &["ATFCSM0", "010D"],
    ];
    assert_eq!(sent(adapter()), expected.concat());
    // Before version 2.2, the ELM327 takes the tester address for it.
    let expected = [
        &["ATSH750", "ATCRA758", "ATCEA2A", "ATCER2A", "ATTA2A"],
        &flow_control[..],
        &["ATCEA", "ATTAF1"],
        &TO_ALL_ECUS,
        &["ATFCSM0", "010D"],
    ];
    assert_eq!(sent(adapter().with("ATCER2A", &["?"])), expected.concat());
}

/// The point of the whole exercise: without the address, the request would be for another module.
#[test]
fn an_adapter_without_extended_addresses_never_sends_the_request() {
    let replies: [(Reply, bool); 4] = [
        (Some(&["?"]), true),
        (None, true),
        (Some(&["ERROR"]), false),
        (Some(&[]), false),
    ];
    for (reply, is_unsupported) in replies {
        for address in [JUNCTION_BOX, BODY, RISKY] {
            let command = format!("ATCEA{:02X}", address.extended_address().unwrap());
            // A risky one is asked for in its harmless form first.
            let asked_for = if address == RISKY { "ATCEA" } else { &command };
            let (client, log) = adapter().first(asked_for, &[reply]).client();
            match check(&client, address).unwrap_err() {
                ObdError::UnsupportedAddress { command, .. } if is_unsupported => {
                    assert_eq!(command, asked_for)
                }
                ObdError::Adapter { command, .. } if !is_unsupported => {
                    assert_eq!(command, asked_for)
                }
                error => panic!("{reply:?}: {error:?}"),
            }
            assert_eq!(asked(&log, "3E00"), 0);
            // The rest of the car can still be read, without an address in front.
            block_on(client.request(&SPEED)).unwrap();
            let sent = requests(&log);
            assert_eq!(sent.last().unwrap(), "010D");
            if reply.is_none() && address != RISKY {
                let position = |command: &str| sent.iter().rposition(|sent| sent == command);
                assert!(position("ATCEA") > position(&command), "{sent:?}");
            }
        }
    }
}

/// Clones that show nothing at all for a command they don't know.
#[test]
fn an_adapter_that_is_silent_about_them_still_reads_the_rest() {
    for address in [JUNCTION_BOX, RISKY] {
        let (client, log) = adapter()
            .hanging_on(&["ATCEA", "ATCEA40", "ATCEA07"])
            .client();
        for _ in 0..2 {
            assert!(matches!(
                check(&client, address),
                Err(ObdError::UnsupportedAddress { .. })
            ));
            assert_eq!(
                block_on(client.request(&SPEED)).unwrap()[0].data,
                [0x41, 0x0D, 0x00]
            );
        }
        assert_eq!(asked(&log, "3E00") + asked(&log, "ATCEA07"), 0);
    }
}

/// With an address still in front, a request means something else to the modules that get it.
#[test]
fn nothing_else_is_sent_until_the_address_is_confirmed_gone() {
    let replies: [Reply; 3] = [Some(&["?"]), Some(&["ERROR"]), None];
    for reply in replies {
        let (client, log) = adapter().first("ATCEA", &[reply, reply]).client();
        check(&client, JUNCTION_BOX).unwrap();
        for _ in 0..2 {
            block_on(client.request(&SPEED)).unwrap_err();
        }
        assert_eq!(asked(&log, "010D"), 0);
        block_on(client.request(&SPEED)).unwrap(); // confirmed this time
    }
}

/// A risky address that may have been set is never taken for gone because the adapter is silent.
#[test]
fn a_risky_address_in_doubt_has_to_be_confirmed_gone() {
    let (client, log) = adapter()
        .first("ATCEA07", &[None])
        .first("ATCEA", &[Some(&["OK"]), None])
        .client();
    assert!(matches!(
        check(&client, RISKY),
        Err(ObdError::UnsupportedAddress { .. })
    ));
    assert!(matches!(
        block_on(client.request(&SPEED)),
        Err(ObdError::Timeout { .. })
    ));
    assert_eq!(asked(&log, "010D"), 0);
    block_on(client.request(&SPEED)).unwrap();
}

// ---- Flow control and long replies ----

#[test]
fn no_flow_control_is_sent_where_it_could_be_taken_for_a_write() {
    let (client, log) = adapter().client();
    check(&client, RISKY).unwrap();
    block_on(client.request(&SPEED)).unwrap();
    let to_risky = [
        "ATSH6F1", "ATCRA607", "ATCEA", "ATCEA07", "ATCFC0", "3E00", "ATCEA", "ATCFC1",
    ];
    assert_eq!(
        log.sent(),
        [&to_risky[..], &TO_ALL_ECUS, &["ATFCSM0", "010D"]].concat()
    );
}

#[test]
fn automatic_flow_control_is_turned_off_when_it_cannot_be_replaced() {
    for refused in ["ATFCSH6F1", "ATFCSD40300000", "ATFCSM1"] {
        let (client, log) = adapter().with(refused, &["?"]).client();
        check(&client, JUNCTION_BOX).unwrap();
        assert!(
            log.sent().ends_with(&["ATCFC0".into(), "3E00".into()]),
            "{refused}"
        );
    }
    // Not even that: the adapter would send its own to an address that wasn't asked for.
    let (client, log) = adapter()
        .with("ATFCSM1", &["?"])
        .with("ATCFC0", &["?"])
        .client();
    assert!(matches!(
        check(&client, JUNCTION_BOX),
        Err(ObdError::UnsupportedAddress { .. })
    ));
    assert_eq!(asked(&log, "3E00"), 0);
}

#[test]
fn a_reply_that_stops_after_its_first_frame_is_said_to_be_too_long() {
    let car = Adapter::new(&[
        ("0100", &["7E8 06 41 00 80 00 00 00"]),
        ("3E00", &["607 F1 02 7E 00"]),
        ("22F187", &["607 F1 10 0E 62 F1 87 53 49"]),
    ]);
    let (client, _) = car.client();
    block_on(client.connect()).unwrap();
    check(&client, RISKY).unwrap();
    let result = block_on(client.module(RISKY).read_identifier(0xF187));
    assert!(
        matches!(result, Err(ObdError::LongReply { .. })),
        "{result:?}"
    );
}

// ---- The write guard ----

/// ISO 15765-2: what a module finds in a frame when it takes the first byte for the length, not for
/// an address.
fn misread(frame: &[u8]) -> Vec<u8> {
    let length = usize::from(frame[0]);
    if (1..=7).contains(&length) {
        frame[1..]
            .iter()
            .copied()
            .chain([0; 8])
            .take(length)
            .collect()
    } else {
        vec![]
    }
}

#[test]
fn requests_that_could_be_misread_as_a_write_are_refused_even_with_writes_allowed() {
    let requests: [&[u8]; 7] = [
        &[0x3E],
        &[0x3E, 0x00],
        &[0x22, 0xF1, 0x87],
        &[0x19, 0x02, 0xFF],
        &[0x18, 0x00, 0xFF, 0x00],
        &[0x22, 0xF1, 0x87, 0xF1, 0x89],
        &[0x19, 0x06, 0x01, 0x02, 0x03, 0xFF],
    ];
    let mut refused = 0;
    for extended in 0..=0xFF {
        for request in requests {
            let name = format!("{extended:02X} {request:02X?}");
            let (client, log) = Adapter::default().client_with(allowed());
            let result = block_on(client.module(behind(0x600, extended)).request(request));
            let frame = [&[extended, request.len() as u8], request].concat();
            if guard::is_write_request(&misread(&frame)) {
                refused += 1;
                assert!(
                    matches!(result, Err(ObdError::InvalidCommand { .. })),
                    "{name}: {result:?}"
                );
                assert!(log.sent().is_empty(), "{name}");
                continue;
            }
            assert!(
                matches!(result, Err(ObdError::NoData { .. })),
                "{name}: {result:?}"
            );
            assert_eq!(asked(&log, &hex_command(request)), 1, "{name}");
            // Nor may what the adapter adds by itself be one.
            let sent = log.sent();
            match sent.iter().find_map(|sent| sent.strip_prefix("ATFCSD")) {
                None => assert!(sent.contains(&"ATCFC0".into()), "{name}"),
                Some(message) => {
                    let message = crate::hex::hex_bytes(message).unwrap();
                    assert!(
                        !guard::is_write_request(&misread(&message)),
                        "{name} {message:02X?}"
                    );
                }
            }
        }
    }
    assert_eq!(refused, 7); // the four-byte request, behind 01 to 07
}

/// A clone that says OK to `ATCEA` without knowing it sends the bare request, which starts with its
/// length.
#[test]
fn requests_that_would_be_writes_without_their_address_are_refused() {
    let (client, log) = Adapter::default().client_with(allowed());
    // Behind address 02, the module would read 04. The last one doesn't fit in a frame.
    for request in [
        &[0x01, 0x04][..],
        &[0x02, 0x11, 0x01],
        &[0x22, 1, 2, 3, 4, 5, 6],
    ] {
        let result = block_on(client.module(JUNCTION_BOX).request(request));
        assert!(
            matches!(result, Err(ObdError::InvalidCommand { .. })),
            "{request:02X?}: {result:?}"
        );
    }
    assert!(log.sent().is_empty());
}

#[test]
fn writes_need_permission_whatever_the_address() {
    let (on_29_bit, log_29) = connected_on_29_bit(Adapter::default());
    let (on_11_bit, log_11) = Adapter::default().client();
    for (client, address) in [
        (&on_29_bit, GEARBOX),
        (&on_29_bit, BATTERY),
        (&on_11_bit, JUNCTION_BOX),
        (&on_11_bit, BODY),
    ] {
        for write in [
            &[0x14, 0xFF, 0xFF, 0xFF][..],
            &[0x11, 0x01],
            &[0x2E, 0xF1, 0x90, 0x41],
            &[0x04],
            &[0x10, 0x02],
        ] {
            let result = block_on(client.module(address).request(write));
            assert!(
                matches!(result, Err(ObdError::WriteNotAllowed { .. })),
                "{address} {write:02X?}: {result:?}"
            );
        }
        let result = block_on(client.module(address).clear_fault_codes());
        assert!(matches!(result, Err(ObdError::WriteNotAllowed { .. })));
    }
    assert!(log_29.sent().is_empty() && log_11.sent().is_empty());
}

// ---- Which reply is the answer ----

#[test]
fn a_reply_to_another_request_is_not_taken_for_the_answer() {
    let answers: [(&[u8], &str, bool); 16] = [
        (&[0x21, 0x02], "61 01 AA BB", false),
        (&[0x21, 0x03], "61 03 0C", true),
        (&[0x1A, 0x87], "5A 90 41 42", false),
        (&[0x22, 0xF1, 0x87], "62 F1 89 41", false),
        (&[0x22, 0xF1, 0x87], "62 F1 87 41", true),
        (&[0x19, 0x02, 0xAF], "59 01 FF 00 00 02", false),
        // KWP2000's sessions are repeated whole; UDS leaves out bit 80.
        (&[0x10, 0xC0], "50 C0", true),
        (&[0x10, 0x92], "50 92", true),
        (&[0x10, 0x81], "50 01 00 32 01 F4", true),
        (&[0x10, 0xC0], "50 81", false),
        // KWP2000 answers "tester present" with the service byte alone, UDS repeats the 00.
        (&[0x3E, 0x00], "7E", true),
        (&[0x3E, 0x01], "7E", true),
        (&[0x3E, 0x02], "7E 01", false),
        (&[0x06, 0x01], "46 21 00", false),
        (&[0x01, 0x0C], "41 0D 00", false),
        (&[0xC1, 0x33], "01 33", false), // 101 isn't a byte
    ];
    for (request, reply, is_answer) in answers {
        let (client, _) = Adapter::default()
            .with(&hex_command(request), &[reply])
            .client();
        let result = block_on(client.module(ABS).request(request));
        assert_eq!(
            result.is_ok(),
            is_answer,
            "{request:02X?} {reply}: {result:?}"
        );
        assert!(
            is_answer || matches!(result, Err(ObdError::Adapter { .. })),
            "{result:?}"
        );
    }
}

// ---- With the simulator ----

#[test]
fn the_modules_of_the_simulated_cars_answer() {
    for scenario in [DemoScenario::IbizaRunning, DemoScenario::Can29Bit] {
        let client = simulated(scenario);
        block_on(client.connect()).unwrap();
        let addresses = scenario.module_addresses();
        assert!(addresses.len() >= 4);
        for address in addresses {
            assert!(client.can_reach(address), "{address}");
            let name = block_on(client.module(address).read_identifier(0xF197)).unwrap();
            assert!(!name.is_empty() && name.is_ascii(), "{address} {name:?}");
        }
        assert_eq!(
            block_on(client.read_pid(0x0D)).unwrap().name,
            "Vehicle speed"
        );
    }
}

#[test]
fn a_simulated_module_behind_an_extended_address_answers() {
    let client = simulated(DemoScenario::IbizaRunning);
    block_on(client.connect()).unwrap();
    let codes = block_on(client.request(&[0x03])).unwrap();
    let junction_box = client.module(JUNCTION_BOX);
    block_on(junction_box.start_session(UdsSession::Extended)).unwrap();
    assert_eq!(
        block_on(junction_box.read_identifier(0xF187)).unwrap(),
        b"SIM0JBE0001"
    );
    let refused = block_on(junction_box.read_identifier(0x1234));
    assert!(
        matches!(
            refused,
            Err(ObdError::NegativeResponse {
                service: 0x22,
                code: 0x31
            })
        ),
        "{refused:?}"
    );
    assert_eq!(block_on(client.request(&[0x03])).unwrap(), codes); // nothing was cleared by the way

    let clone = simulated(DemoScenario::FlakyClone);
    block_on(clone.connect()).unwrap();
    let error = block_on(clone.module(JUNCTION_BOX).tester_present()).unwrap_err();
    assert!(
        matches!(error, ObdError::UnsupportedAddress { .. }),
        "{error:?}"
    );
    assert_eq!(
        block_on(clone.read_pid(0x0D)).unwrap().name,
        "Vehicle speed"
    );
}
