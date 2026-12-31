//! Fault codes: no answer must not read as "no codes", and one ECU's answer not as another's.

use std::io;
use std::task::{Context, Poll};

use super::*;
use crate::MissingReason::{CodesNotListed, Damaged, NoAnswer, Refused};
use crate::{Dtc, MissingAnswer, MissingReason, TroubleCodes};

pub(super) type Lines<'a> = (&'a str, &'a [&'a str]);

fn codes(codes: &[&str]) -> Vec<Dtc> {
    codes.iter().map(|code| code.parse().unwrap()).collect()
}

fn read(client: &ObdClient) -> TroubleCodes {
    block_on(client.read_trouble_codes()).unwrap()
}

fn fails(client: &ObdClient) -> ObdError {
    block_on(client.read_trouble_codes()).unwrap_err()
}

pub(super) fn missing(ecu: &str, service: u8, reason: MissingReason) -> MissingAnswer {
    MissingAnswer::new(ecu, service, reason)
}

/// Nothing is missing.
fn whole(stored: &[&str], pending: &[&str], permanent: Option<&[&str]>) -> TroubleCodes {
    TroubleCodes {
        stored: codes(stored),
        pending: codes(pending),
        permanent: permanent.map(codes),
        missing: vec![],
    }
}

// ---- One ECU ----

/// Two codes, light on; and the same car without any.
const TWO_COUNTED: Lines = ("0101", &["41 01 82 07 65 04"]);
const NONE_COUNTED: Lines = ("0101", &["41 01 00 07 65 04"]);

const STORED_CODE: Lines = ("03", &["43 01 03 01"]);
const PENDING_CODE: Lines = ("07", &["47 01 01 71"]);
const PERMANENT_CODE: Lines = ("0A", &["4A 01 04 20"]);

const ADAPTER_FAILURES: [Reply; 3] = [Some(&["CAN ERROR"]), Some(&["STOPPED"]), None];

/// Not connected: on CAN, without addresses.
fn can(replies: &[Lines]) -> ObdClient {
    Adapter::new(replies).client().0
}

/// Connected over K-line (ISO 9141-2).
fn k_line(replies: &[Lines]) -> ObdClient {
    let (client, _) = Adapter::new(replies)
        .with("0100", &["41 00 BE 3E B8 10"])
        .with("ATH1", &["?"])
        .first("ATDPN", &[Some(&["3"])])
        .client();
    block_on(client.connect()).unwrap();
    client
}

#[test]
fn an_answer_is_taken_as_it_is() {
    let client = can(&[
        ("03", &["43 02 03 01 01 71"]),
        ("07", &["47 00"]),
        ("0A", &["4A 00"]),
    ]);
    assert_eq!(read(&client), whole(&["P0301", "P0171"], &[], Some(&[])));
}

/// The bytes after the codes that the reply counts are none, whatever they are.
#[test]
fn padding_is_not_a_code() {
    let client = can(&[("03", &["43 01 03 01 55 55 55"]), ("07", &["47 00 AA AA"])]);
    assert_eq!(read(&client), whole(&["P0301"], &[], None));
}

#[test]
fn a_silent_car_is_an_error() {
    assert!(matches!(fails(&can(&[])), ObdError::NoData { command } if command == "03"));
    assert!(matches!(fails(&k_line(&[])), ObdError::NoData { .. }));
}

#[test]
fn a_lost_reply_is_an_error_if_the_car_counts_codes() {
    let client = can(&[TWO_COUNTED, ("07", &["47 00"])]);
    assert!(matches!(fails(&client), ObdError::NoData { .. }));
    assert!(matches!(
        fails(&k_line(&[TWO_COUNTED])),
        ObdError::NoData { .. }
    ));
}

#[test]
fn a_refusal_is_an_error_if_the_car_counts_codes() {
    let refusal: Lines = ("03", &["7F 03 22"]);
    for client in [can(&[refusal, TWO_COUNTED]), can(&[refusal])] {
        let error = fails(&client);
        assert!(matches!(
            error,
            ObdError::NegativeResponse { code: 0x22, .. }
        ));
    }
    let client = can(&[refusal, NONE_COUNTED, ("07", &["47 00"])]);
    assert_eq!(read(&client).stored, []);
}

#[test]
fn every_ecu_must_count_no_codes() {
    let client = can(&[("0101", &["41 01 00 07 65 04", "41 01 01 00 00 00"])]);
    assert!(matches!(fails(&client), ObdError::NoData { .. }));
}

/// Before CAN, a car without codes doesn't have to answer.
#[test]
fn on_k_line_silence_means_no_codes_if_the_car_confirms_it() {
    assert_eq!(read(&k_line(&[NONE_COUNTED])), whole(&[], &[], None));
}

#[test]
fn pending_codes_that_could_not_be_read_are_unknown() {
    let refusal: Lines = ("07", &["7F 07 11"]);
    for (client, reason) in [
        (can(&[STORED_CODE]), NoAnswer),
        (can(&[STORED_CODE, refusal]), Refused { code: 0x11 }),
    ] {
        let read = read(&client);
        assert_eq!(read.stored, codes(&["P0301"]));
        assert_eq!(read.pending, []);
        assert_eq!(read.missing, [missing("", 0x07, reason)]);
        assert!(read.stored_known() && !read.pending_known());
    }
    assert!(!read(&k_line(&[NONE_COUNTED, refusal])).pending_known());
}

fn failing(command: &str, reply: Reply) -> ObdClient {
    Adapter::new(&[STORED_CODE, PENDING_CODE, PERMANENT_CODE, NONE_COUNTED])
        .first(command, &[reply])
        .client()
        .0
}

#[test]
fn a_failure_of_the_pending_codes_keeps_the_others() {
    for reply in ADAPTER_FAILURES {
        let expected = TroubleCodes {
            missing: vec![missing("", 0x07, Damaged)],
            ..whole(&["P0301"], &[], Some(&["P0420"]))
        };
        assert_eq!(read(&failing("07", reply)), expected, "{reply:?}");
    }
}

#[test]
fn a_failure_of_the_permanent_codes_keeps_the_others() {
    for reply in ADAPTER_FAILURES {
        let expected = TroubleCodes {
            missing: vec![missing("", 0x0A, Damaged)],
            ..whole(&["P0301"], &["P0171"], None)
        };
        assert_eq!(read(&failing("0A", reply)), expected, "{reply:?}");
    }
}

/// Silence means "no codes" on K-line; an error doesn't.
#[test]
fn on_k_line_an_adapter_error_is_not_silence() {
    let client = k_line(&[NONE_COUNTED, ("07", &["BUS ERROR"])]);
    assert!(!read(&client).pending_known());
}

/// Even if the car counts no codes: that only stands in for a car that stays silent or refuses.
#[test]
fn a_failure_of_the_stored_codes_is_an_error() {
    let error = fails(&failing("03", Some(&["CAN ERROR"])));
    assert!(matches!(error, ObdError::Adapter { .. }));
    assert!(matches!(
        fails(&failing("03", None)),
        ObdError::Timeout { .. }
    ));
}

/// The link fails when a command is written.
struct Dropping {
    inner: ScriptedTransport,
    at: &'static str,
}

impl ObdTransport for Dropping {
    fn poll_read(
        &mut self,
        cx: &mut Context<'_>,
        buffer: &mut [u8],
    ) -> Poll<Result<usize, ObdError>> {
        self.inner.poll_read(cx, buffer)
    }

    fn poll_write(&mut self, cx: &mut Context<'_>, bytes: &[u8]) -> Poll<Result<usize, ObdError>> {
        if bytes.starts_with(self.at.as_bytes()) {
            let cause = Some(io::ErrorKind::BrokenPipe.into());
            return Poll::Ready(Err(ObdError::ConnectionLost { cause }));
        }
        self.inner.poll_write(cx, bytes)
    }
}

#[test]
fn a_connection_lost_half_way_is_an_error() {
    for at in ["03", "07", "0A"] {
        let (inner, log) = ScriptedTransport::new(|command| {
            let known = [STORED_CODE, PENDING_CODE, PERMANENT_CODE];
            let (_, lines) = known.iter().find(|(known, _)| *known == command).unwrap();
            vec![(Duration::ZERO, format!("{}\r\r>", lines[0]))]
        });
        let client = ObdClient::new(Dropping { inner, at });
        assert!(fails(&client).is_connection_lost(), "{at}");
        assert_eq!(asked(&log, at), 0);
    }
}

/// The reply to 07 comes after its timeout: it must not be read as the permanent codes.
#[test]
fn a_late_reply_is_not_taken_for_the_next_one() {
    let late = ObdOptions::default().command_timeout + ms(500);
    let (transport, log) = ScriptedTransport::new(move |command| {
        let known = [STORED_CODE, PENDING_CODE, PERMANENT_CODE];
        let lines = known.iter().find(|(known, _)| *known == command);
        let line = lines.map_or("OK", |(_, lines)| lines[0]);
        let delay = if command == "07" { late } else { ms(50) };
        vec![(delay, format!("{line}\r\r>"))]
    });
    let read = read(&ObdClient::new(transport));
    assert_eq!(read.stored, codes(&["P0301"]));
    assert!(!read.pending_known());
    assert_eq!(read.permanent, Some(codes(&["P0420"])));
    let mut sent = requests(&log);
    sent.retain(|command| !command.starts_with("AT"));
    assert_eq!(sent, ["03", "07", "0A"]);
}

// ---- Several ECUs ----

/// Engine and gearbox both say that they have a status (PID 01).
pub(super) const BOTH: [&str; 2] = ["7E8 06 41 00 BE 3E B8 10", "7E9 06 41 00 98 18 00 00"];

pub(super) const THREE_IN_THE_ENGINE: Lines = (
    "0101",
    &["7E8 06 41 01 83 07 65 04", "7E9 06 41 01 00 00 00 00"],
);
pub(super) const NONE_IN_BOTH: Lines = (
    "0101",
    &["7E8 06 41 01 00 07 65 04", "7E9 06 41 01 00 00 00 00"],
);
pub(super) const NO_STORED: Lines = ("03", &["7E8 02 43 00", "7E9 02 43 00"]);
const NO_PENDING: Lines = ("07", &["7E8 02 47 00", "7E9 02 47 00"]);
const NO_PERMANENT: Lines = ("0A", &["7E8 02 4A 00", "7E9 02 4A 00"]);
const THREE_CODES: Lines = (
    "03",
    &[
        "7E8 10 08 43 03 03 01 01 71",
        "7E9 02 43 00",
        "7E8 21 04 20 00 00 00 00 00",
    ],
);

pub(super) const K_LINE_ECUS: [&str; 2] = [
    "86 F1 10 41 00 BE 3E B8 10 00",
    "86 F1 18 41 00 98 18 00 00 00",
];

/// A connected car whose ECUs answer 0100 with `ecus`, on the adapter's protocol number.
pub(super) fn car_on(protocol: &str, ecus: &[&str], adapter: Adapter) -> (ObdClient, Log) {
    car_with(protocol, ecus, adapter, ObdOptions::default())
}

pub(super) fn car_with(
    protocol: &str,
    ecus: &[&str],
    adapter: Adapter,
    options: ObdOptions,
) -> (ObdClient, Log) {
    let (client, log) = adapter
        .with("0100", ecus)
        .first("ATDPN", &[Some(&[protocol])])
        .client_with(options);
    block_on(client.connect()).unwrap();
    log.clear();
    (client, log)
}

pub(super) fn car(replies: &[Lines]) -> ObdClient {
    car_on("6", &BOTH, Adapter::new(replies)).0
}

#[test]
fn a_healthy_car_lacks_nothing() {
    let replies = [NONE_IN_BOTH, NO_STORED, NO_PENDING, NO_PERMANENT];
    let (client, log) = car_on("6", &BOTH, Adapter::new(&replies));
    assert_eq!(read(&client), whole(&[], &[], Some(&[])));
    assert_eq!(log.sent(), ["03", "0101", "07", "0A"]);
}

#[test]
fn the_engines_stored_codes_are_missing() {
    let cases: [(&[&str], MissingReason); 8] = [
        (&["7E8 10 08 43 03 03 01 01 71", "7E9 02 43 00"], Damaged),
        (
            &["7E9 02 43 00", "7E8 10 08 43 03 03 01 01 71", "BUFFER FULL"],
            Damaged,
        ),
        (&["7E8 21 04 20 00 00 00 00 00", "7E9 02 43 00"], Damaged),
        (&["7E8 02 43 <RX ERROR", "7E9 02 43 00"], Damaged),
        (&["7E8 03 7F 03 78", "7E9 02 43 00"], Damaged),
        (&["7E8 03 7F 03 22", "7E9 02 43 00"], Refused { code: 0x22 }),
        (&["7E9 02 43 00"], NoAnswer),
        (&["7E8 02 43 00", "7E9 02 43 00"], CodesNotListed),
    ];
    for (lines, reason) in cases {
        let replies = [THREE_IN_THE_ENGINE, ("03", lines), NO_PENDING, NO_PERMANENT];
        let read = read(&car(&replies));
        assert_eq!(read.missing, [missing("7E8", 0x03, reason)], "{lines:?}");
        assert!(!read.stored_known() && read.pending_known());
    }
}

#[test]
fn asking_again_heals_it() {
    let replies = [THREE_IN_THE_ENGINE, THREE_CODES, NO_PENDING, NO_PERMANENT];
    let lost: [&[&str]; 4] = [
        &["7E9 02 43 00"],
        &["7E8 10 08 43 03 03 01 01 71", "7E9 02 43 00"],
        &["CAN ERROR"],
        NO_DATA,
    ];
    for lost in lost {
        let adapter = Adapter::new(&replies).first("03", &[Some(lost)]);
        let expected = whole(&["P0301", "P0171", "P0420"], &[], Some(&[]));
        assert_eq!(read(&car_on("6", &BOTH, adapter).0), expected, "{lost:?}");
    }
    // Each time, another one's got lost.
    let adapter = Adapter::new(&replies)
        .with("03", &[THREE_CODES.1[0], THREE_CODES.1[2]])
        .first("03", &[Some(&["7E9 04 43 01 07 30"])]);
    let (client, _) = car_on("6", &BOTH, adapter);
    let stored = codes(&["P0730", "P0301", "P0171", "P0420"]);
    assert_eq!(read(&client).stored, stored);
    assert!(read(&client).stored_known());
}

/// Nobody listed anything: only the counts of all could tell that there is nothing.
#[test]
fn a_refusal_stands_for_no_codes_only_if_every_ecu_counts_none() {
    let refusal: Lines = ("03", &["7E8 03 7F 03 22"]);
    assert_eq!(read(&car(&[refusal, NONE_IN_BOTH])).stored, []);
    let engine_only: Lines = ("0101", &["7E8 06 41 01 00 07 65 04"]);
    let error = fails(&car(&[refusal, engine_only]));
    assert!(matches!(error, ObdError::NegativeResponse { .. }));
}

/// The gearbox may have codes: its list came, but can't be read.
#[test]
fn a_damaged_list_is_not_no_codes() {
    let stored: Lines = ("03", &["7E8 03 7F 03 22", "7E9 02 43 <RX ERROR"]);
    let error = fails(&car(&[stored, NONE_IN_BOTH]));
    assert!(matches!(error, ObdError::NegativeResponse { .. }));
}

/// It says that it doesn't have the service, but counts codes.
#[test]
fn an_engine_with_codes_must_list_them() {
    let stored: Lines = ("03", &["7E8 03 7F 03 11", "7E9 02 43 00"]);
    let read = read(&car(&[THREE_IN_THE_ENGINE, stored, NO_PENDING]));
    let refused = missing("7E8", 0x03, Refused { code: 0x11 });
    assert_eq!(read.missing, [refused]);
}

/// Every ECU listed all that it counts, so nothing can have been lost.
#[test]
fn an_error_beside_whole_answers_does_not_matter() {
    let stored: Lines = ("03", &["7E8 02 43 00", "7E9 02 43 00", "CAN ERROR"]);
    let read = read(&car(&[NONE_IN_BOTH, stored, NO_PENDING]));
    assert_eq!(read, whole(&[], &[], None));
}

/// Another ECU's codes are worth showing, whatever became of the engine's.
#[test]
fn the_codes_that_came_are_kept() {
    let gearbox: Lines = ("03", &["7E9 04 43 01 07 30"]);
    let read = read(&car(&[THREE_IN_THE_ENGINE, gearbox, NO_PENDING]));
    assert_eq!(read.stored, codes(&["P0730"]));
    assert!(!read.stored_known());
}

#[test]
fn a_code_that_several_ecus_have_is_listed_once() {
    let stored: Lines = ("03", &["7E8 04 43 01 01 00", "7E9 06 43 02 01 00 07 30"]);
    let read = read(&car(&[stored, NO_PENDING]));
    assert_eq!(read.stored, codes(&["P0100", "P0730"]));
}

/// Seen for the first time when it counts a code: its answer to 0100 got lost.
#[test]
fn an_ecu_that_connecting_did_not_see() {
    let adapter = Adapter::new(&[
        (
            "0101",
            &["7E8 06 41 01 00 07 65 04", "7E9 06 41 01 01 00 00 00"],
        ),
        ("03", &["7E8 02 43 00"]),
        ("07", &["7E8 02 47 00"]),
    ]);
    let read = read(&car_on("6", &BOTH[..1], adapter).0);
    assert_eq!(read.missing, [missing("7E9", 0x03, NoAnswer)]);
}

/// Some ECUs answer live values only, or have no codes and stay silent: nothing is wrong with that.
#[test]
fn an_ecu_without_fault_codes_is_not_missing() {
    let adapter = Adapter::new(&[
        ("0101", &["7E8 06 41 01 00 07 65 04"]),
        ("03", &["7E8 02 43 00"]),
        ("07", &["7E8 02 47 00"]),
        ("0A", &["7E8 02 4A 00"]),
    ]);
    // The gearbox lists engine speed only.
    let (client, _) = car_on("6", &[BOTH[0], "7E9 06 41 00 00 10 00 00"], adapter);
    for _ in 0..2 {
        assert_eq!(read(&client), whole(&[], &[], Some(&[])));
    }

    // It counts none, and doesn't answer 03 or refuses it.
    let stored: [&[&str]; 3] = [
        &["7E8 02 43 00"],
        &["7E8 02 43 00", "7E9 03 7F 03 11"],
        &["7E8 02 43 00", "7E9 03 7F 03 22"],
    ];
    for lines in stored {
        let client = car(&[NONE_IN_BOTH, ("03", lines), ("07", &["7E8 02 47 00"])]);
        assert_eq!(read(&client).missing, [], "{lines:?}");
    }
}

#[test]
fn pending_and_permanent_codes_that_the_engine_refuses() {
    let read = read(&car(&[
        NONE_IN_BOTH,
        NO_STORED,
        ("07", &["7E8 03 7F 07 22", "7E9 02 47 00"]),
        ("0A", &["7E8 03 7F 0A 11", "7E9 02 4A 00"]),
    ]));
    assert!(!read.pending_known());
    assert_eq!(read.permanent, None);
    // Not having permanent codes is usual.
    let refused = missing("7E8", 0x07, Refused { code: 0x22 });
    assert_eq!(read.missing, [refused]);
}

#[test]
fn permanent_codes_that_should_be_there_are_missing() {
    let rest = [NONE_IN_BOTH, NO_STORED, NO_PENDING];
    let cases: [(&[&str], MissingAnswer); 2] = [
        (&["CAN ERROR"], missing("", 0x0A, Damaged)),
        (
            &["7E8 03 7F 0A 22", "7E9 02 4A 00"],
            missing("7E8", 0x0A, Refused { code: 0x22 }),
        ),
    ];
    for (lines, expected) in cases {
        let read = read(&car(&[&rest[..], &[("0A", lines)]].concat()));
        assert_eq!(read.permanent, None);
        assert_eq!(read.missing, [expected]);
    }
    // An older car stays silent.
    assert_eq!(read(&car(&rest)), whole(&[], &[], None));
    // It answered before.
    let adapter = Adapter::new(&rest).first("0A", &[Some(NO_PERMANENT.1)]);
    let (client, _) = car_on("6", &BOTH, adapter);
    assert_eq!(read(&client).permanent, Some(vec![]));
    let later = read(&client);
    assert_eq!(later.permanent, None);
    let both = ["7E8", "7E9"].map(|ecu| missing(ecu, 0x0A, NoAnswer));
    assert_eq!(later.missing, both);
}

#[test]
fn on_k_line_silence_is_fine_if_the_ecu_counts_no_codes() {
    let stored: Lines = ("03", &["87 F1 10 43 03 01 00 00 00 00 CF"]);
    let read_with = |gearbox: &str| {
        let status: Lines = ("0101", &["86 F1 10 41 01 81 07 65 04 00", gearbox]);
        read(&car_on("5", &K_LINE_ECUS, Adapter::new(&[status, stored])).0)
    };
    let fine = read_with("86 F1 18 41 01 00 00 00 00 00");
    assert_eq!(fine, whole(&["P0301"], &[], None));
    let lost = read_with("86 F1 18 41 01 01 00 00 00 00");
    assert_eq!(lost.missing, [missing("18", 0x03, NoAnswer)]);
}

/// Three codes fit in a K-line frame; the second one is damaged, or never shows.
#[test]
fn a_k_line_frame_that_got_lost_is_noticed() {
    let first = "87 F1 10 43 03 01 01 71 04 20 AA";
    let cases: [(&[&str], MissingReason); 2] = [
        (
            &[first, "87 F1 10 43 01 33 00 00 00 00 BB <DATA ERROR"],
            Damaged,
        ),
        (&[first], CodesNotListed),
    ];
    for (lines, reason) in cases {
        let status: Lines = ("0101", &["86 F1 10 41 01 84 07 65 04 00"]);
        let adapter = Adapter::new(&[status, ("03", lines)]);
        let read = read(&car_on("5", &K_LINE_ECUS[..1], adapter).0);
        assert_eq!(read.stored, codes(&["P0301", "P0171", "P0420"]));
        assert_eq!(read.missing, [missing("10", 0x03, reason)]);
    }
}

/// Nothing in the reply tells, only the number of codes.
#[test]
fn a_k_line_frame_that_got_lost_is_asked_for_again() {
    let frames = [
        "87 F1 10 43 03 01 01 71 04 20 AA",
        "87 F1 10 43 01 33 00 00 00 00 BB",
    ];
    let status: Lines = ("0101", &["86 F1 10 41 01 84 07 65 04 00"]);
    // Whichever of the two replies was whole.
    for (first, then) in [(&frames[..1], &frames[..]), (&frames[..], &frames[..1])] {
        let adapter = Adapter::new(&[status, ("03", then)]).first("03", &[Some(first)]);
        let (client, _) = car_on("5", &K_LINE_ECUS[..1], adapter);
        let all = ["P0301", "P0171", "P0420", "P0133"];
        assert_eq!(read(&client), whole(&all, &[], None));
    }
}

#[test]
fn on_29_bit_can_too() {
    let adapter = Adapter::new(&[
        (
            "0101",
            &[
                "18 DA F1 10 06 41 01 81 07 65 04",
                "18 DA F1 18 06 41 01 00 00 00 00",
            ],
        ),
        ("03", &["18 DA F1 18 02 43 00"]),
        ("07", &["18 DA F1 10 02 47 00", "18 DA F1 18 02 47 00"]),
    ]);
    let ecus = [
        "18 DA F1 10 06 41 00 BE 3E B8 10",
        "18 DA F1 18 06 41 00 98 18 00 00",
    ];
    let read = read(&car_on("7", &ecus, adapter).0);
    assert_eq!(read.missing, [missing("18DAF110", 0x03, NoAnswer)]);
}

/// An adapter that can't show who answers, with two ECUs.
pub(super) fn without_headers(adapter: Adapter) -> ObdClient {
    without_headers_with(adapter, ObdOptions::default())
}

pub(super) fn without_headers_with(adapter: Adapter, options: ObdOptions) -> ObdClient {
    let ecus = ["41 00 BE 3E B8 10", "41 00 98 18 00 00"];
    car_with("6", &ecus, adapter.with("ATH1", &["?"]), options).0
}

/// The number of answers and of codes still tell.
#[test]
fn without_headers_a_missing_answer_is_noticed_too() {
    let read_with = |status: &[&str], stored: &[&str]| {
        read(&without_headers(Adapter::new(&[
            ("0101", status),
            ("03", stored),
            ("07", &["47 00", "47 00"]),
            ("0A", &["4A 00", "4A 00"]),
        ])))
    };
    let one_counted = ["41 01 81 07 65 04", "41 01 00 00 00 00"];
    let lost = [missing("", 0x03, NoAnswer)];
    assert_eq!(read_with(&one_counted, &["43 00"]).missing, lost);
    let whole = whole(&["P0301"], &[], Some(&[]));
    assert_eq!(read_with(&one_counted, &["43 01 03 01", "43 00"]), whole);
    // One counts none, but the other's number is missing as well.
    assert_eq!(read_with(&one_counted[1..], &["43 00"]).missing, lost);
}

#[test]
fn without_headers_too_what_was_answered_before_is_missing() {
    let adapter = Adapter::new(&[
        ("0101", &["41 01 00 07 65 04", "41 01 00 00 00 00"]),
        ("03", &["43 00", "43 00"]),
        ("07", &["47 00", "47 00"]),
    ]);
    let client = without_headers(adapter.first("0A", &[Some(&["4A 00", "4A 00"])]));
    assert_eq!(read(&client), whole(&[], &[], Some(&[])));
    let later = read(&client);
    assert_eq!(later.permanent, None);
    assert_eq!(later.missing, [missing("", 0x0A, NoAnswer)]);
}

// ---- With the simulator ----

#[test]
fn the_simulated_cars_codes() {
    for (scenario, stored, pending) in [
        (
            DemoScenario::IbizaRunning,
            &["P0301", "P0171"][..],
            &["P0420"][..],
        ),
        (DemoScenario::GearboxFault, &["P0730"], &["P0720"]),
        (DemoScenario::CodesCleared, &[], &[]),
    ] {
        let client = simulated(scenario);
        block_on(client.connect()).unwrap();
        let read = read(&client);
        assert_eq!(read, whole(stored, pending, None), "{scenario:?}");
        for code in read.stored.iter().chain(&read.pending) {
            assert!(code.description().is_some(), "{code}");
        }
    }
}
