//! What is masked, and what isn't.

use super::super::vin_replies::{crc, sum};
use super::*;

/// What happened, without the time.
#[derive(Clone, Copy)]
pub(super) enum Step<'a> {
    Sent(&'a str),
    Received(&'a str),
    Lost,
}

use Step::{Lost, Received, Sent};

pub(super) fn session(steps: &[Step]) -> Transcript {
    let events = steps.iter().enumerate().map(|(i, step)| {
        let at = ms(10 * i as u64);
        match *step {
            Sent(data) => TranscriptEvent::sent(at, data),
            Received(data) => TranscriptEvent::received(at, data),
            Lost => TranscriptEvent::connection_lost(at),
        }
    });
    Transcript::new(events.collect())
}

fn text(data: &[u8]) -> String {
    String::from_utf8(data.to_vec()).unwrap()
}

/// What was received, piece by piece.
pub(super) fn received(transcript: &Transcript) -> Vec<String> {
    let pieces = transcript.events.iter();
    pieces
        .filter_map(TranscriptEvent::received_data)
        .map(text)
        .collect()
}

/// What becomes of the reply to one request.
fn redacted(request: &str, reply: &str) -> String {
    let session = session(&[
        Sent("ATRV\r"),
        Received("14.2V\r\r>"),
        Sent(request),
        Received(reply),
    ]);
    received(&session.with_vin_redacted()).remove(1)
}

#[track_caller]
fn assert_unchanged(steps: &[Step]) {
    let session = session(steps);
    assert_eq!(session.with_vin_redacted(), session);
}

const VIN_REPLY: &str = "7E81014490201544553\r7E8215456494E303132\r7E82233343536373839\r\r>";
const MASKED_REPLY: &str = "7E81014490201544553\r7E82158585858585858\r7E82258585858585858\r\r>";

#[test]
fn only_the_manufacturer_is_left_of_the_vin() {
    assert_eq!(redacted("0902\r", VIN_REPLY), MASKED_REPLY);
    assert_eq!(redacted("09 02\r", VIN_REPLY), MASKED_REPLY);

    // Split over two pieces. Times and lengths are the same.
    let (start, end) = VIN_REPLY.split_at(25);
    let session = session(&[Sent("0902\r"), Received(start), Received(end)]);
    let copy = session.with_vin_redacted();
    assert_eq!(received(&copy).concat(), MASKED_REPLY);
    for (event, old) in copy.events.iter().zip(&session.events) {
        let length = |event: &TranscriptEvent| event.received_data().map(<[u8]>::len);
        assert_eq!((event.at, length(event)), (old.at, length(old)));
    }
}

#[test]
fn metadata_is_kept() {
    let transcript = sample().with_vin_redacted();
    assert_eq!(transcript, sample());
}

#[test]
fn what_is_left_when_a_frame_is_lost_is_masked() {
    let first = "7E81014490201544553\r";
    let end = "7E82258585858585858\r\r>";
    assert_eq!(
        redacted("0902\r", &format!("{first}7E82233343536373839\r\r>")),
        format!("{first}{end}")
    );
    assert_eq!(
        redacted("0902\r", &format!("{first}7E8215456494E303132\r\r>")),
        format!("{first}7E82158585858585858\r\r>")
    );
    // Without the first frame, nothing says which characters are the manufacturer's.
    assert_eq!(
        redacted("0902\r", "7E8215456494E303132\r7E82233343536373839\r\r>"),
        format!("7E82158585858585858\r{end}")
    );
}

#[test]
fn a_reply_cut_by_a_lost_connection_is_masked() {
    let session = session(&[
        Sent("0902\r"),
        Received("7E8101449020154"),
        Received("4553\r7E82154564"),
        Lost,
        Sent("ATZ\r"),
        Received("\r\rELM327 v1.5\r\r>"),
    ]);
    assert_eq!(
        received(&session.with_vin_redacted()),
        [
            "7E8101449020154",
            "4553\r7E82158585",
            "\r\rELM327 v1.5\r\r>"
        ]
    );
}

#[test]
fn a_k_line_reply_without_headers_is_masked() {
    let reply = "49 02 01 00 00 00 54\r49 02 02 45 53 54 56\r49 02 03 49 4E 30 31\r\
                 49 02 04 32 33 34 35\r49 02 05 36 37 38 39\r\r>";
    let masked = "49 02 01 00 00 00 54\r49 02 02 45 53 58 58\r49 02 03 58 58 58 58\r\
                  49 02 04 58 58 58 58\r49 02 05 58 58 58 58\r\r>";
    assert_eq!(redacted("0902\r", reply), masked);
}

#[test]
fn copies_are_masked_once_the_vin_is_known() {
    // A part of it, which came before, in the answer to something else.
    let part = session(&[
        Sent("221234\r"),
        Received("7E81014621234544553\r7E82233343536373839\r\r>"),
        Sent("0902\r"),
        Received(VIN_REPLY),
    ]);
    assert_eq!(
        received(&part.with_vin_redacted()),
        [
            "7E81014621234544553\r7E82258585858585858\r\r>",
            MASKED_REPLY
        ]
    );

    // The whole of it, in turns with another ECU's frames.
    let whole = session(&[
        Sent("0902\r"),
        Received(VIN_REPLY),
        Sent("221234\r"),
        Received(
            "7E8 10 14 62 12 34 54 45 53\r7E9 03 7F 22 31\r7E8 21 54 56 49 4E 30 31 32\r\
             7E9 03 7F 22 31\r7E8 22 33 34 35 36 37 38 39\r\r>",
        ),
    ]);
    assert_eq!(
        received(&whole.with_vin_redacted())[1],
        // The T of TES is also the fourth character, and the start fits that of the first reply.
        "7E8 10 14 62 12 34 58 45 53\r7E9 03 7F 22 31\r7E8 21 58 58 58 58 58 58 58\r\
         7E9 03 7F 22 31\r7E8 22 58 58 58 58 58 58 58\r\r>"
    );
}

/// A byte between two frames of the VIN that is its next character by chance. It can't be told
/// apart, so it is masked too.
#[test]
fn nothing_of_a_copy_is_left_if_a_part_is_ambiguous() {
    let session = session(&[
        Sent("0902\r"),
        Received(VIN_REPLY),
        Sent("221234\r"),
        Received(
            "7E81014621234544553\r7E904620254335433\r7E8215456494E303132\r7E904620254335433\r\
             7E82233343536373839\r\r>",
        ),
    ]);
    assert_eq!(
        received(&session.with_vin_redacted())[1],
        // The start that is kept of the first reply also fits the rest of the second.
        "7E81014621234584553\r7E904620258335833\r7E82158585858585858\r7E904620254585458\r\
         7E82258585858585858\r\r>"
    );
}

/// Zeros instead of a VIN, or a few of them in it, are also in other answers.
#[test]
fn filler_is_not_looked_for_elsewhere() {
    let zeros = "7E81014490201303030\r7E82130303030303030\r7E82230303030303030\r\r>";
    let other = "7E81017621234303030\r7E82130303030303030\r7E82230303030303030\r\
                 7E82330303000000000\r\r>";
    let with_zeros = session(&[
        Sent("0902\r"),
        Received(zeros),
        Sent("221234\r"),
        Received(other),
    ]);
    assert_eq!(received(&with_zeros.with_vin_redacted())[1], other);

    let vin = "7E81014490201544553\r7E82130303030303030\r7E82230303030303039\r\r>";
    let with_vin = session(&[
        Sent("0902\r"),
        Received(vin),
        Sent("221234\r"),
        Received(other),
    ]);
    assert_eq!(received(&with_vin.with_vin_redacted())[1], other);
}

/// Its frames would otherwise be told apart only by the first one, which may be lost.
#[test]
fn a_late_reply_to_an_earlier_request_is_masked() {
    let late = session(&[
        Sent("0902\r"),
        Received("SEARCHING..."),
        Sent(" "),
        Sent("010C\r"),
        Received("\r7E8215456494E303132\r\r>7E804410C150C\r\r>"),
    ]);
    assert_eq!(
        received(&late.with_vin_redacted())[1],
        "\r7E82158585858585858\r\r>7E804410C150C\r\r>"
    );

    // The other way round: the request before it is answered first.
    let shifted = session(&[
        Sent("0105\r"),
        Sent("0902\r"),
        Received("7E803410580\r\r>"),
        Sent("010C\r"),
        Received("7E82233343536373839\r\r>7E804410C150C\r\r>"),
    ]);
    assert_eq!(
        received(&shifted.with_vin_redacted()),
        [
            "7E803410580\r\r>",
            "7E82258585858585858\r\r>7E804410C150C\r\r>"
        ]
    );
}

/// The first line can follow what shows the adapter's progress.
#[test]
fn a_reply_after_the_progress_is_masked() {
    let vin = "49 02 01 54 45 53 54 56 49 4E 30 31 32 33 34 35 36 37 38 39\r\r>";
    let masked = "49 02 01 54 45 53 58 58 58 58 58 58 58 58 58 58 58 58 58 58\r\r>";
    for progress in ["SEARCHING...", "SEARCHING", "BUS INIT: ...OK", "BUS INIT: "] {
        assert_eq!(
            redacted("0902\r", &format!("{progress}{vin}")),
            format!("{progress}{masked}")
        );
    }
}

/// The reply to the next request isn't taken for the rest of it, even without its first frame.
#[test]
fn what_follows_a_complete_reply_is_unchanged() {
    let next = "7E82139303633303147\r\r>";
    for interrupt in [&[][..], &[Sent(" ")]] {
        let steps = [
            &[Sent("0902\r")],
            interrupt,
            &[Received(VIN_REPLY), Sent("22F187\r"), Received(next)],
        ];
        let copy = session(&steps.concat()).with_vin_redacted();
        assert_eq!(received(&copy), [MASKED_REPLY, next]);
    }
}

/// An empty line makes the adapter repeat the last command.
#[test]
fn a_repeated_request_is_masked() {
    let session = session(&[
        Sent("0902\r"),
        Received("NO DATA\r\r>"),
        Sent("\r"),
        Received("7E8215456494E303132\r\r>"),
    ]);
    assert_eq!(
        received(&session.with_vin_redacted())[1],
        "7E82158585858585858\r\r>"
    );
}

/// The checksum of the real bytes would say what the masked ones add up to.
#[test]
fn a_valid_checksum_is_adapted_to_the_masked_bytes() {
    let vin = [0x48, 0x6B, 0x10, 0x49, 0x02, 0x03, 0x49, 0x4E, 0x30, 0x31];
    let masked = [0x48, 0x6B, 0x10, 0x49, 0x02, 0x03, 0x58, 0x58, 0x58, 0x58];
    let line = |bytes: &[u8], checksum: fn(&[u8]) -> u8| {
        let bytes = bytes.iter().copied().chain([checksum(bytes)]);
        let bytes: Vec<String> = bytes.map(|byte| format!("{byte:02X}")).collect();
        bytes.join(" ")
    };
    for checksum in [sum, crc] {
        for end in ["\r\r>", ""] {
            let reply = line(&vin, checksum) + end;
            assert_eq!(
                redacted("0902\r", &reply),
                line(&masked, checksum) + end,
                "{reply}"
            );
        }
    }
}

// ---- Serial numbers and typed VINs ----

#[test]
fn serial_numbers_are_masked_whole() {
    // As text over several frames, and as digits two to a byte.
    for (request, reply, expected) in [
        (
            "22F18C\r",
            "768100E62F18C53494D\r7682130303030343241\r7682242\r\r>",
            "768100E62F18C585858\r7682158585858585858\r7682258\r\r>",
        ),
        (
            "22F18C\r",
            "7680762F18C20123456\r\r>",
            "7680762F18C58585858\r\r>",
        ),
        ("1A8C\r", "768065A8C20123456\r\r>", "768065A8C58585858\r\r>"),
        (
            "22F18C\r",
            "7682120123456789012\r\r>",
            "7682158585858585858\r\r>",
        ),
        ("STSN\r", "110010112345\r\r>", "XXXXXXXXXXXX\r\r>"),
        ("AT@2\r", "MY ADAPTER 1\r\r>", "XX XXXXXXX X\r\r>"),
        ("STSN\r", "STSN\r?\r\r>", "STSN\r?\r\r>"),
        ("22F18C\r", "7E8037F2231\r\r>", "7E8037F2231\r\r>"),
    ] {
        assert_eq!(redacted(request, reply), expected, "{request}");
    }
}

#[test]
fn a_typed_vin_is_masked() {
    let hex = |text: &str, separator: &str| {
        let bytes: Vec<String> = text.bytes().map(|byte| format!("{byte:02X}")).collect();
        bytes.join(separator)
    };
    let vin = "TESTVIN0123456789";
    let masked = "TESXXXXXXXXXXXXXX";
    let sent = |command: String| {
        let session = session(&[Sent(&command), Received("?\r\r>")]).with_vin_redacted();
        text(session.events[0].sent_data().unwrap())
    };
    for write in [
        |vin: String| format!("2EF190{vin}\r"),
        |vin: String| format!("3B90{vin}\r"),
        |vin: String| format!("STPX H:7E0, D:2EF190{vin}, R:1\r"),
    ] {
        assert_eq!(sent(write(hex(vin, ""))), write(hex(masked, "")));
        // A character short.
        assert_eq!(
            sent(write(hex(&vin[..16], ""))),
            write(hex(&masked[..16], ""))
        );
    }
    assert_eq!(
        sent(format!("2e f1 90 {}\r", hex(vin, " "))),
        format!("2e f1 90 {}\r", hex(masked, " "))
    );
    assert_eq!(sent("TESTVAN0123456789\r".into()), format!("{masked}\r"));
    assert_eq!(sent("2EF18C2012\r".into()), "2EF18C5858\r");

    // By hand in frames, once the car said it; and where the adapter repeats what it is sent.
    let write = format!("2EF190{}\r", hex(vin, ""));
    let echo = format!("{write}?\r\r>");
    let known = session(&[
        Sent("0902\r"),
        Received(VIN_REPLY),
        Sent("2154 56 49 4E 30 31 32\r"),
        Sent(&write),
        Received(&echo),
        Sent("testvin0123456789\r"),
    ])
    .with_vin_redacted();
    let data = |i: usize| text(known.events[i].sent_data().unwrap_or_default());
    assert_eq!(data(2), "2158 58 58 58 58 58 58\r");
    assert_eq!(data(5), "tesXXXXXXXXXXXXXX\r");
    assert_eq!(
        received(&known)[1],
        format!("2EF190{}\r?\r\r>", hex(masked, ""))
    );
}

#[test]
fn a_vin_that_was_only_typed_is_masked_in_replies_too() {
    let session = session(&[
        Sent("TESTVAN0123456789\r"),
        Received("?\r\r>"),
        Sent("221234\r"),
        Received("7E81014621234544553\r7E8215456414E303132\r7E82233343536373839\r\r>"),
    ]);
    assert_eq!(
        received(&session.with_vin_redacted())[1],
        "7E81014621234544553\r7E82158585858585858\r7E82258585858585858\r\r>"
    );
}

// ---- What must stay ----

#[test]
fn other_commands_are_unchanged() {
    for command in [
        "010C\r",
        "22F187F18A\r",
        "2EF1871234\r",
        "STPX H:7E0, D:010C, R:1\r",
        "0123456789ABCDEF0\r",
        "ATSH7E0\r",
        " ",
    ] {
        assert_unchanged(&[Sent(command), Received("OK\r\r>")]);
    }
}

#[test]
fn replies_to_other_requests_are_unchanged() {
    let others = [
        ("010C\r", "7E804410C150C\r7E904410C1504\r\r>"),
        (
            "22F187\r",
            "7E8100E62F187364A30\r7E82139303633303147\r7E822410000000000\r\r>",
        ),
        // The same reply without its first frame, and cut.
        ("22F187\r", "7E82139303633303147\r7E822410000000000\r\r>"),
        (
            "0904\r",
            "7E81013490401364A30\r7E82139303633303147\r7E822414141414141\r\r>",
        ),
        ("03\r", "NO DATA\r\r>"),
        ("ATDPN\r", "A6\r\r>"),
        // A module whose address, 490, makes the start look like a mode 09 reply.
        ("22F187\r", "4902154565749303132\r\r>"),
        ("ATRV\r", "14.2V\r\r>"),
        ("0105\r", "7E803410"),
    ];
    let mut steps = vec![Sent("0902\r"), Received(VIN_REPLY)];
    for (request, reply) in others {
        steps.extend([Sent(request), Received(reply)]);
    }
    let replies = received(&session(&steps).with_vin_redacted());
    assert_eq!(replies[1..], others.map(|(_, reply)| reply));
}

#[test]
fn what_is_not_a_vin_is_unchanged() {
    for reply in [
        "NO DATA",
        "STOPPED",
        "?",
        "CAN ERROR",
        "BUFFER FULL",
        "SEARCHING...\rUNABLE TO CONNECT",
        "BUS INIT: ...ERROR",
        "7E8037F0912",
        "7E8037F0978\r7E8037F0912",
        "7F 09 12",
        "48 6B 10 7F 09 02 00 00 00 12 2F",
        "88240999 V2", // what an adapter may call itself
        "7E803410580", // the reply to the request before it
        // A capture whose owner masked the VIN by hand.
        "7E81014490201000000\r7E82100000000000000\r7E82200000000000000",
        "0902\r7E8037F0912", // echo on
    ] {
        for end in ["\r\r>", ""] {
            assert_unchanged(&[
                Sent("0105\r"),
                Received("7E803410580\r\r>"),
                Sent("0902\r"),
                Received(&format!("{reply}{end}")),
            ]);
        }
    }
}

/// 17 characters like those of a VIN, but it is a part number that was asked for.
#[test]
fn another_identifier_is_not_taken_for_a_vin() {
    assert_unchanged(&[
        Sent("22F187\r"),
        Received("7E8101462F187544553\r7E8215456494E303132\r7E82233343536373839\r\r>"),
    ]);
}

/// Nothing that an adapter sends may end the program, and every event keeps its length.
#[test]
fn any_noise_can_be_redacted() {
    let mut seed = 1_u32;
    let mut random = move |below: usize| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (seed >> 8) as usize % below
    };
    let words: [&[u8]; 24] = [
        b"0902",
        b"22F190",
        b"22F18C",
        b"STSN",
        b"ATCEA10",
        b"2EF190",
        b"D:",
        b"7E8",
        b"10",
        b"14",
        b"21",
        b"490201",
        b"62F190",
        b"5A90",
        b"54455354",
        b"0:",
        b"\r",
        b"\r",
        b">",
        b" ",
        b"SEARCHING...",
        b"BUS INIT: OK",
        b"4",
        b"\xFF\0",
    ];
    for _ in 0..20_000 {
        let events = (0..random(8)).map(|_| {
            let data: Vec<u8> = (0..random(8))
                .flat_map(|_| words[random(words.len())].to_vec())
                .collect();
            match random(5) {
                0 | 1 => TranscriptEvent::sent(ms(0), data),
                2 | 3 => TranscriptEvent::received(ms(0), data),
                _ => TranscriptEvent::connection_lost(ms(0)),
            }
        });
        let transcript = Transcript::new(events.collect());
        let copy = transcript.with_vin_redacted();
        let lengths = |transcript: &Transcript| -> Vec<(Option<usize>, Option<usize>)> {
            (transcript.events.iter())
                .map(|event| {
                    let length = |data: Option<&[u8]>| data.map(<[u8]>::len);
                    (length(event.sent_data()), length(event.received_data()))
                })
                .collect()
        };
        assert_eq!(lengths(&copy), lengths(&transcript));
    }
}
