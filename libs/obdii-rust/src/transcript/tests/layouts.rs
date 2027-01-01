//! Every way to lose a part of a reply with the VIN, in every layout.

use super::super::vin_replies::{crc, sum};
use super::redaction::Step::{self, Lost, Received, Sent};
use super::redaction::{received, session};

const VIN: &str = "TESTVIN0123456789";
const MASKED: &str = "TESXXXXXXXXXXXXXX";

/// A character of a reply, and whether it is part of a character of the VIN that must not stay.
#[derive(Clone, Copy)]
struct Cell {
    char: char,
    /// What it must become.
    masked: Option<char>,
}

type Line = Vec<Cell>;

/// A byte of a reply, and whether it must not stay.
type Byte = (u8, bool);

/// The lines of a reply with this VIN.
type Lines = dyn Fn(&str) -> Vec<Line>;

struct Layout {
    name: String,
    request: &'static str,
    /// Another request and its reply on the same bus, neither to be changed.
    other: (&'static str, String),
    /// Other data in the same reply is masked too.
    hides_more: bool,
    /// The VIN most likely to be taken for something else.
    hard_vin: &'static str,
    /// Commands sent before, with their replies.
    set_up: Vec<(String, &'static str)>,
    lines: Box<Lines>,
}

fn plain(bytes: &[u8]) -> Vec<Byte> {
    bytes.iter().map(|&byte| (byte, false)).collect()
}

fn vin_bytes(vin: &str) -> Vec<Byte> {
    (vin.bytes().enumerate())
        .map(|(i, byte)| (byte, i >= 3))
        .collect()
}

/// `start`, then the VIN.
fn with_vin(start: &[u8], vin: &str) -> Vec<Byte> {
    [plain(start), vin_bytes(vin)].concat()
}

fn line(prefix: &str, bytes: &[Byte], spaces: bool) -> Line {
    let cell = |char| Cell { char, masked: None };
    let mut line: Line = prefix.chars().map(cell).collect();
    for &(value, is_secret) in bytes {
        if spaces && !line.is_empty() {
            line.push(cell(' '));
        }
        for (char, masked) in format!("{value:02X}").chars().zip("58".chars()) {
            let masked = is_secret.then_some(masked);
            line.push(Cell { char, masked });
        }
    }
    line.push(cell('\r'));
    line
}

/// ISO-TP frames, padded with 00; of 7 bytes if `header` ends with an extended address.
fn can(header: &str, payload: &[Byte], spaces: bool, frame_bytes: usize) -> Vec<Line> {
    let (first, rest) = payload.split_at(frame_bytes - 2);
    let length = u8::try_from(payload.len()).unwrap();
    let mut frames = vec![[plain(&[0x10, length]), first.to_vec()].concat()];
    for (i, chunk) in (1..).zip(rest.chunks(frame_bytes - 1)) {
        let mut frame = [plain(&[0x20 | i]), chunk.to_vec()].concat();
        frame.resize(frame_bytes, (0, false));
        frames.push(frame);
    }
    (frames.iter())
        .map(|frame| line(header, frame, spaces))
        .collect()
}

/// The same without headers, as the adapter then numbers them.
fn numbered(payload: &[Byte], spaces: bool) -> Vec<Line> {
    let (first, rest) = payload.split_at(6);
    let mut lines = vec![line(&format!("{:03X}", payload.len()), &[], spaces)];
    for (i, chunk) in [first].into_iter().chain(rest.chunks(7)).enumerate() {
        lines.push(line(&format!("{i:X}:"), chunk, spaces));
    }
    lines
}

type Checksum = Option<fn(&[u8]) -> u8>;

fn message(header: &[u8], data: &[Byte], spaces: bool, checksum: Checksum) -> Line {
    let mut bytes = [plain(header), data.to_vec()].concat();
    if let Some(checksum) = checksum {
        let values: Vec<u8> = bytes.iter().map(|&(value, _)| value).collect();
        bytes.push((checksum(&values), false));
    }
    line("", &bytes, spaces)
}

/// K-line and J1850: messages of four characters, numbered, the first padded in front.
fn k_line(vin: &str, header: &[u8], spaces: bool, checksum: Checksum) -> Vec<Line> {
    let data = with_vin(&[0, 0, 0], vin);
    (1..)
        .zip(data.chunks(4))
        .map(|(i, chunk)| {
            let data = [plain(&[0x49, 0x02, i]), chunk.to_vec()].concat();
            message(header, &data, spaces, checksum)
        })
        .collect()
}

fn in_turns(lines: &[Line]) -> Vec<Line> {
    (lines.iter())
        .flat_map(|line| [line.clone(), line.clone()])
        .collect()
}

const OBD: [u8; 3] = [0x49, 0x02, 0x01];
const UDS: [u8; 3] = [0x62, 0xF1, 0x90];
const PART: &[u8] = b"6J0906301AB";

fn layout(
    name: &str,
    request: &'static str,
    other: &str,
    spaces: bool,
    lines: impl Fn(&str) -> Vec<Line> + 'static,
) -> Layout {
    Layout {
        name: format!("{name}, spaces {}", if spaces { "on" } else { "off" }),
        request,
        other: ("010C", other.to_owned()),
        hides_more: false,
        hard_vin: VIN,
        set_up: vec![],
        lines: Box::new(lines),
    }
}

/// A module that is reached, and answers, with an extended address, as on a BMW.
fn extended(id: &'static str, address: &'static str, setting: &str, spaces: bool) -> Layout {
    let name = format!("UDS from {id} {address} after {setting}");
    let lines = move |vin: &str| {
        let header = format!("{id}{}{address}", if spaces { " " } else { "" });
        can(&header, &with_vin(&UDS, vin), spaces, 7)
    };
    Layout {
        other: ("22F187", format!("{id}{address}0562F1873435")),
        // The reply to 03, stored codes, starts with 43, which is also a C.
        hard_vin: "TESCCCCCCCCCCCCCC",
        set_up: vec![
            ("03\r".into(), "NO DATA\r\r>"),
            (format!("{setting}\r"), "OK\r\r>"),
        ],
        ..layout(&name, "22F190", "", spaces, lines)
    }
}

fn layouts() -> Vec<Layout> {
    [true, false].into_iter().flat_map(layouts_with).collect()
}

fn layouts_with(spaces: bool) -> Vec<Layout> {
    let can11 = "7E804410C150C";
    let can29 = "18 DA F1 10 04 41 0C 15 0C";
    let bare = "41 0C 15 0C";
    let iso = "48 6B 10 41 0C 15 0C 31";
    let header_29 = if spaces { "18 DA F1 10" } else { "18DAF110" };
    let frames = move |header: &'static str, start: Vec<u8>| {
        move |vin: &str| can(header, &with_vin(&start, vin), spaces, 8)
    };
    let uds_after_part = [&[0x62, 0xF1, 0x87], PART, &[0xF1, 0x90]].concat();
    let after_calibration = [&[0x49, 0x04, 0x01], &PART[..10], &[0x02, 0x01]].concat();
    let mut layouts = vec![
        layout("CAN 11", "0902", can11, spaces, frames("7E8", OBD.into())),
        layout(
            "CAN 11, padded in front",
            "0902",
            can11,
            spaces,
            frames("7E8", vec![0x49, 0x02, 0x01, 0, 0, 0]),
        ),
        layout("CAN 11, two ECUs", "0902", can11, spaces, move |vin| {
            let replies = ["7E8", "7E9"].map(|ecu| can(ecu, &with_vin(&OBD, vin), spaces, 8));
            let [engine, gearbox] = replies;
            (engine.into_iter().zip(gearbox))
                .flat_map(|(a, b)| [a, b])
                .collect()
        }),
        layout(
            "CAN 11, the other ECU refuses",
            "0902",
            can11,
            spaces,
            move |vin| {
                let mut lines = can("7E8", &with_vin(&OBD, vin), spaces, 8);
                lines.insert(1, line("7E9", &plain(&[0x03, 0x7F, 0x09, 0x78]), spaces));
                lines
            },
        ),
        Layout {
            hides_more: true,
            ..layout(
                "CAN 11, with the calibration",
                "090204",
                can11,
                spaces,
                move |vin| {
                    let data = [
                        with_vin(&OBD, vin),
                        plain(&[0x04, 0x01]),
                        plain(&PART[..10]),
                    ];
                    can("7E8", &data.concat(), spaces, 8)
                },
            )
        },
        Layout {
            hides_more: true,
            ..layout(
                "CAN 11, after the calibration",
                "090402",
                can11,
                spaces,
                frames("7E8", after_calibration),
            )
        },
        layout(
            "CAN 29",
            "0902",
            can29,
            spaces,
            frames(header_29, OBD.into()),
        ),
        layout("CAN, no headers", "0902", bare, spaces, move |vin| {
            numbered(&with_vin(&OBD, vin), spaces)
        }),
        layout(
            "CAN, no headers, two ECUs",
            "0902",
            bare,
            spaces,
            move |vin| in_turns(&numbered(&with_vin(&OBD, vin), spaces)),
        ),
        layout("UDS", "22F190", can11, spaces, frames("768", UDS.into())),
        layout("UDS, no headers", "22F190", bare, spaces, move |vin| {
            numbered(&with_vin(&UDS, vin), spaces)
        }),
        layout(
            "UDS, OBD identifier",
            "22F802",
            can11,
            spaces,
            frames("7E8", vec![0x62, 0xF8, 0x02]),
        ),
        layout(
            "UDS, after a part number",
            "22F187F190",
            can11,
            spaces,
            frames("7E8", uds_after_part),
        ),
        layout(
            "KWP on CAN",
            "1A90",
            can11,
            spaces,
            frames("7E8", vec![0x5A, 0x90]),
        ),
        layout("one line, no headers", "0902", bare, spaces, move |vin| {
            vec![message(&[], &with_vin(&OBD, vin), spaces, None)]
        }),
        layout("K-line, no headers", "0902", bare, spaces, move |vin| {
            k_line(vin, &[], spaces, None)
        }),
    ];
    let headers: [(&str, &'static [u8]); 2] = [
        ("KWP on K-line", &[0x93, 0xF1, 0x10]),
        ("KWP on K-line, length byte", &[0x80, 0xF1, 0x10, 0x13]),
    ];
    for (name, header) in headers {
        layouts.push(layout(name, "1A90", iso, spaces, move |vin| {
            let data = with_vin(&[0x5A, 0x90], vin);
            vec![message(header, &data, spaces, Some(sum))]
        }));
    }
    let buses: [(&str, [u8; 3], Checksum); 3] = [
        ("ISO 9141", [0x48, 0x6B, 0x10], Some(sum)),
        ("KWP", [0x87, 0xF1, 0x10], Some(sum)),
        ("J1850", [0x41, 0x6B, 0x10], Some(crc)),
    ];
    for (name, header, checksum) in buses {
        layouts.push(layout(name, "0902", iso, spaces, move |vin| {
            k_line(vin, &header, spaces, checksum)
        }));
    }
    for address in ["F1", "00", "07", "10", "1F", "20", "21", "22"] {
        let setting = format!("ATCER{address}");
        layouts.push(extended("612", address, &setting, spaces));
    }
    for (id, setting) in [
        ("612", "ATCEA12"),
        ("612", "ATTA10"),
        ("612", "STCAF1,12"),
        ("18DAF110", "ATCEA12"),
    ] {
        layouts.push(extended(id, "10", setting, spaces));
    }
    layouts
}

fn text(cells: &[Cell]) -> String {
    cells.iter().map(|cell| cell.char).collect()
}

/// The commands sent before, and `steps`.
fn steps_with_set_up<'a>(layout: &'a Layout, steps: &[Step<'a>]) -> Vec<Step<'a>> {
    let set_up = layout.set_up.iter();
    set_up
        .flat_map(|(command, reply)| [Sent(command), Received(reply)])
        .chain(steps.iter().copied())
        .collect()
}

#[test]
fn a_complete_reply_keeps_only_the_manufacturer() {
    for layout in layouts().iter().filter(|layout| !layout.hides_more) {
        let request = format!("{}\r", layout.request);
        for echo in ["", &request] {
            let reply = |vin: &str| format!("{echo}{}\r>", text(&(layout.lines)(vin).concat()));
            let whole = reply(VIN);
            let steps = [Sent(&request), Received(&whole)];
            let once = session(&steps_with_set_up(layout, &steps)).with_vin_redacted();
            assert_eq!(
                received(&once).last(),
                Some(&reply(MASKED)),
                "{}",
                layout.name
            );
            assert_eq!(once.with_vin_redacted(), once, "{}", layout.name);
        }
    }
}

#[test]
fn nothing_of_the_vin_is_left_whatever_is_lost() {
    check_losses(false);
}

#[test]
fn nothing_of_the_vin_is_left_whatever_is_lost_with_spaces() {
    check_losses(true);
}

/// Copies in the replies to other requests, found only because the VIN is known. With few different
/// characters, many of its bytes fit in more than one place.
#[test]
fn nothing_of_a_copy_is_left() {
    for vin in [
        VIN,
        "TESTESTESTESTESTE",
        "VVCV0CVVC0VCCVV0C",
        "VSSZZZ6JZCR012345",
    ] {
        for (spaces, header) in [(true, "18 DA F1 10"), (true, "7E8"), (false, "7E8")] {
            let known = can("7E8", &with_vin(&OBD, vin), spaces, 8).concat();
            let copies = ["7E9", header].map(|ecu| {
                let data = with_vin(&[0x62, 0x12, 0x34], vin);
                can(ecu, &data, spaces, 8)
            });
            let [first, second] = copies;
            let in_turns = (first.into_iter().zip(second)).flat_map(|(a, b)| [a, b]);
            let copies: Line = in_turns.flatten().collect();
            let (known, text) = (text(&known) + "\r>", text(&copies) + "\r>");
            let session = session(&[
                Sent("221234\r"),
                Received(&text),
                Sent("0902\r"),
                Received(&known),
                Sent("221234\r"),
                Received(&text),
            ]);
            let masked = received(&session.with_vin_redacted());
            for reply in [&masked[0], &masked[2]] {
                for (cell, now) in copies.iter().zip(reply.chars()) {
                    let is_gone = cell.masked.is_none_or(|masked| masked == now);
                    assert!(is_gone, "{vin}: {text:?} became {reply:?}");
                }
            }
        }
    }
}

fn check_losses(spaces: bool) {
    for layout in layouts_with(spaces) {
        let lines = (layout.lines)(layout.hard_vin);
        for kept in 1..1_u32 << lines.len() {
            let is_kept = |i: usize| kept >> i & 1 == 1;
            let lines = lines.iter().enumerate().filter(|(i, _)| is_kept(*i));
            let reply: Line = lines.flat_map(|(_, line)| line.clone()).collect();
            check_cuts(&layout, &reply);
        }
    }
}

/// `reply` lost some of its lines. It can also stop, or be interrupted, anywhere.
fn check_cuts(layout: &Layout, reply: &[Cell]) {
    let text = text(reply);
    let request = format!("{}\r", layout.request);
    let other_request = format!("{}\r", layout.other.0);
    let other_reply = format!("{}\r\r>", layout.other.1);
    // Time goes up with the number of lines, and so does the number of ways to lose some.
    let step = if text.len() > 150 { 5 } else { 1 };
    for cut in (0..=text.len()).step_by(step) {
        let (before, after) = text.split_at(cut);
        let after = format!("{after}\r>{other_reply}");
        // The recording stops here.
        check(layout, &reply[..cut], &[Sent(&request), Received(before)]);
        let lost = [
            Sent(&request),
            Received(before),
            Lost,
            Sent("ATZ\r"),
            Received("\r\rELM327 v1.5\r\r>"),
        ];
        check(layout, &reply[..cut], &lost);
        let interrupted = [
            Sent(&request),
            Received(before),
            Sent(" "),
            Sent(&other_request),
            Received(&after),
        ];
        check(layout, reply, &interrupted);
    }
    // The adapter gave up in the middle, and the next reply is that of the next request.
    let whole = format!("{text}\r>");
    let next = [
        Sent(&request),
        Received(&whole),
        Sent("ATRV\r"),
        Received("14.2V\r\r>"),
    ];
    check(layout, reply, &next);
}

/// `reply` is what was received first in `steps`.
fn check(layout: &Layout, reply: &[Cell], steps: &[Step]) {
    let session = session(&steps_with_set_up(layout, steps));
    let copy = session.with_vin_redacted();
    let (before, after) = (received(&session).concat(), received(&copy).concat());
    let failed = || format!("{}: {before:?} became {after:?}", layout.name);
    assert_eq!(before.len(), after.len(), "{}", failed());
    let start: usize = layout.set_up.iter().map(|(_, reply)| reply.len()).sum();
    for (cell, now) in reply.iter().zip(after[start..].chars()) {
        assert!(
            cell.masked.is_none_or(|masked| masked == now),
            "{}",
            failed()
        );
    }
    let other = format!("{}\r\r>", layout.other.1);
    assert!(
        !before.ends_with(&other) || after.ends_with(&other),
        "{}",
        failed()
    );
}
