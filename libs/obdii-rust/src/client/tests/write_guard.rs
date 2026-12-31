//! Which commands need [`ObdOptions::allow_writes`].

use super::*;

const WRITES: &[&str] = &[
    "04",
    " 0 4 ",
    "041", // 1: how many replies the adapter waits for
    "08 01",
    "11 01",
    "14 FF FF FF",
    "27 01",
    "28 03 01",
    "2e f1 90 41",
    "2F 01 00 03",
    "31 01 FF 00",
    "34 00 44",
    "35 00 44",
    "36 01",
    "37",
    "38 02",
    "3B 01",
    "3D 14",
    "85 02",
    // A secured request, whatever it carries, and another speed for the bus.
    "84 00 11 01",
    "84",
    "87 01 12",
    "87 03",
    // Rights given or taken, and messages that a module goes on sending by itself.
    "29 00",
    "29 01 00",
    "86 05",
    "86 01 02",
    // Only in KWP2000.
    "30 01 07",
    "32 01",
    "39 01",
    // Only on GM cars: device control and programming mode.
    "AE 01 00",
    "AE",
    "A5 01",
    "A5 03",
    // The programming session, asked to confirm it or not, and KWP2000's.
    "10 02",
    "10 82",
    "10 85",
    // Adapter commands that carry a message of their own: keep-alive, flow control and OBDLink's.
    "AT WM C1 33 F1 04",
    "AT FC SD 01 04",
    "STPX H:7DF, D:04",
    "STPPMA 250, 7DF, 04",
    "STIFI 25, 25, C133F104E9",
    // Flow control data that is a request: to the module at extended address 12, the start of a
    // longer one, and 30 00 00 to modules that use no such addresses.
    "AT FC SD 12 02 11 01",
    "AT FC SD 10 08 2E F1 90",
    "AT FC SD 07 30 00 00",
];

/// Services that no standard describes, or answers sent as a request, and commands of other
/// adapters.
const UNKNOWN: &[&str] = &[
    "00", "0B 01", "0F", "15 00", "26", "3C", "40 01", "7F 22 11", "88", "A0", "B0 01 02", "BA 4",
    "C1 33", "FF", "VT SET", "VTP6", "HELLO",
];

const READS: &[&str] = &[
    "0100",
    "010C",
    "02 0C 00",
    "03",
    "06 00",
    "06 21",
    "07",
    "09 02",
    "0A",
    "10 01",
    "10 03",
    "10 81",
    "10 83",
    "10 89",
    "18 00 FF 00",
    "19 02 FF",
    "1A 90",
    "21 01",
    "22 F1 90",
    "33 01",
    "3A 01",
    "3E 00",
    "A9 81 12",
    "AA 01 01",
    "ATRV",
    "AT SH 7E0",
    "AT FC SD 30 00 00",
    "AT FC SD 12 30 08 00",
    "AT FC SD 00 30 00 00", // with an address
    "AT CEA",
    "AT CEA 12",
    "AT CEA F1",
    "STDI",
    "STPR",
    "STPRS",
    "STPBRR",
    "STCAF 0",
    "STCAF 1, 12",
    "STCAF 2, F1",
    "STCAFCP 7E0, 7E8",
    "STCAFCP 6F1 12, 612 F1",
    "STCAFCP 18DA10F1, 18DAF110",
    "STCCFCP",
    "AT D0",
    "AT DP",
    "at rv",
    "AT CAF1",
    "AT PC",
];

/// The next replies would not be understood, or not come.
const SETTINGS_THAT_END_THE_SESSION: &[&str] = &[
    "AT Z",
    "AT WS",
    "AT D",
    "AT D1",
    "AT H0",
    "AT R0",
    "AT LP",
    "AT BRD 23",
    "STBR 115200",
    "STSBR 115200",
    "STSLEEP",
    "STSLEEP 5",
    // Another protocol, or another speed for it.
    "AT SP 6",
    "AT TP 0",
    "STP 33",
    "STP 34",
    "STP 53",
    "STP 11",
    "STPBR 125000",
    "AT IB 10",
    "AT IB 96",
];

/// After these the guard would misread what follows: `0100|04`, `0104` as a raw frame, or any four
/// bytes behind an extended address of 01 to 07 clear the codes.
const SETTINGS_THAT_HIDE_WRITES: &[&str] = &[
    "AT CAF0",
    "AT SP B",
    "AT SP AC",
    "AT TP A",
    "AT PP 2C SV 81",
    "AT PP FF ON",
    "STBC 1",
    "STP 21",
    "STP 31",
    "STP 41",
    "STP 52",
    "STP 61",
    "STP 031",
    "STCAFCP 7E0 07, 7E8 F1",
    "STCFCPA 7E0 01, 7E8 F1",
    "STCAFCP 18DA10F1 04, 18DAF110 F1",
    "AT CEA 01",
    "AT CEA 04",
    "STCAF 1, 04",
    "STCAF 2, 07",
    "AT CEA 7",
    "AT CEA 004",
    "STCAF 1, 7",
    "STCAF 01 04", // not as documented, in case an adapter takes them
];

fn allowed() -> ObdOptions {
    ObdOptions {
        allow_writes: true,
        ..ObdOptions::default()
    }
}

#[test]
fn commands_that_change_the_car_are_refused_by_default() {
    for command in WRITES {
        let (client, log) = Adapter::default().client();
        assert!(ObdClient::is_write(command), "{command}");
        let result = block_on(client.send_raw(command));
        assert!(
            matches!(result, Err(ObdError::WriteNotAllowed { .. })),
            "{command}: {result:?}"
        );
        assert!(log.sent().is_empty(), "{command}");
    }
}

#[test]
fn commands_that_change_the_car_are_sent_when_allowed() {
    for command in WRITES {
        let (client, log) = Adapter::default().client_with(allowed());
        block_on(client.send_raw(command)).unwrap();
        assert_eq!(log.sent(), [guard::normalise(command)]);
    }
}

#[test]
fn reading_is_always_allowed() {
    for command in READS {
        let (client, log) = Adapter::default().client();
        assert!(!ObdClient::is_write(command), "{command}");
        assert!(!ObdClient::is_unknown(command), "{command}");
        block_on(client.send_raw(command)).unwrap();
        assert_eq!(log.sent(), [guard::normalise(command)]);
    }
}

#[test]
fn what_is_not_known_is_said() {
    for command in UNKNOWN {
        let (client, log) = Adapter::default().client();
        assert!(ObdClient::is_unknown(command), "{command}");
        assert!(ObdClient::is_unknown(&command.to_lowercase()), "{command}");
        assert!(!ObdClient::is_write(command), "{command}");
        block_on(client.send_raw(command)).unwrap();
        assert_eq!(log.sent().len(), 1, "{command}");
    }
    for command in ["", " ", "4"] {
        assert!(!ObdClient::is_unknown(command), "{command:?}");
    }
}

/// So that a program has to ask one question at most, and a service can't be in both lists.
#[test]
fn a_service_is_a_write_or_a_read_or_unknown() {
    for service in 0..=0xFF_u8 {
        let request = format!("{service:02X}");
        assert!(
            !(ObdClient::is_write(&request) && ObdClient::is_unknown(&request)),
            "{request}"
        );
        assert_eq!(
            ObdClient::is_write(&request),
            guard::is_write_request(&[service]),
            "{request}"
        );
    }
    assert!(WRITES.iter().all(|command| !ObdClient::is_unknown(command)));
}

#[test]
fn requests_go_through_the_same_guard() {
    let (client, log) = Adapter::default().client();
    let abs = client.module(ModuleAddress::new(0x760, 0x768).unwrap());
    for request in [
        &[0x04][..],
        &[0x10, 0x82],
        &[0x30, 0x01, 0x07],
        &[0x14, 0xFF, 0xFF, 0xFF],
    ] {
        let to_all = block_on(client.request(request)).map(drop);
        let to_one = block_on(abs.request(request)).map(drop);
        for result in [to_all, to_one] {
            assert!(
                matches!(result, Err(ObdError::WriteNotAllowed { .. })),
                "{request:02X?}: {result:?}"
            );
        }
    }
    let nothing = block_on(client.request(&[]));
    assert!(
        matches!(nothing, Err(ObdError::InvalidCommand { .. })),
        "{nothing:?}"
    );
    assert!(log.sent().is_empty());

    let (client, log) = Adapter::new(&[("04", &["44"])]).client_with(allowed());
    assert_eq!(block_on(client.request(&[0x04])).unwrap()[0].data, [0x44]);
    assert_eq!(log.sent(), ["04"]);
}

#[test]
fn some_settings_are_refused_even_with_writes_allowed() {
    let kinds = [
        (SETTINGS_THAT_END_THE_SESSION, "reconnect instead"),
        (SETTINGS_THAT_HIDE_WRITES, ""),
    ];
    for (commands, why) in kinds {
        for command in commands {
            let (client, log) = Adapter::default().client_with(allowed());
            let result = block_on(client.send_raw(command));
            let is_refused = matches!(result, Err(ObdError::InvalidCommand { reason, .. }) if reason.contains(why));
            assert!(is_refused, "{command}: {result:?}");
            assert!(log.sent().is_empty(), "{command}");
        }
    }
}

/// Adapters skip control characters: with one inside, the guard wouldn't see what they carry out.
#[test]
fn invisible_characters_are_refused() {
    for command in [
        "0\u{0}4",
        "0\u{1}4",
        "AT\u{7}Z",
        "0\u{200B}4",
        "",
        " ",
        "0100\u{7F}",
        "ＡＴＺ",
    ] {
        let (client, log) = Adapter::default().client_with(allowed());
        let result = block_on(client.send_raw(command));
        assert!(
            matches!(result, Err(ObdError::InvalidCommand { .. })),
            "{command:?}: {result:?}"
        );
        assert!(log.sent().is_empty());
    }
}

/// With `ATCEA` or `STCAF` a frame holds an address, the request's length and the request. A module
/// that uses no such addresses reads it from the address on, and may find a service there that the
/// guard hasn't seen.
#[test]
fn exactly_the_extended_addresses_that_hide_a_write_are_refused() {
    /// What such a module finds in a CAN frame (ISO 15765-2): a message or its start.
    fn message_in(frame: &[u8; 8]) -> &[u8] {
        let low = usize::from(frame[0] & 0x0F);
        match frame[0] >> 4 {
            0 if (1..=7).contains(&low) => &frame[1..=low],
            1 if (low << 8) + usize::from(frame[1]) > 7 => &frame[2..], // shorter ones fit in one frame
            _ => &[], // the rest of a longer message (2), flow control (3), or undefined
        }
    }
    for address in 0..=0xFF_u8 {
        // The address and the length leave room for six bytes.
        let hides_a_write = (1..=6).any(|length| {
            (0..=0xFF)
                .filter(|&service| !guard::is_write_request(&[service]))
                .any(|service| {
                    guard::is_write_request(message_in(&[address, length, service, 0, 0, 0, 0, 0]))
                })
        });
        for set_address in ["ATCEA", "STCAF1,", "STCAF2,"] {
            let command = format!("{set_address}{address:02X}");
            let (client, log) = Adapter::default().client_with(allowed());
            let result = block_on(client.send_raw(&command));
            assert_eq!(result.is_err(), hides_a_write, "{command}: {result:?}");
            assert_eq!(log.sent().is_empty(), hides_a_write, "{command}");
        }
    }
}
