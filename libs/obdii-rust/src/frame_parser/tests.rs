use super::*;

fn lines(lines: &[&str]) -> Vec<String> {
    lines.iter().map(|line| (*line).to_owned()).collect()
}

fn hex(text: &str) -> Vec<u8> {
    hex_bytes(&text.replace(' ', "")).unwrap()
}

/// `answers`: an ECU and its data for each response, as in `[("7E8", "41 0D 39")]`.
#[track_caller]
fn assert_read(reply: &Reply, answers: &[(&str, &str)], damaged: &[&str]) {
    let expected: Vec<EcuResponse> = answers
        .iter()
        .map(|(ecu, data)| EcuResponse {
            ecu: (*ecu).to_owned(),
            data: hex(data),
        })
        .collect();
    assert_eq!(reply.responses, expected);
    assert_eq!(
        reply.damaged.iter().map(String::as_str).collect::<Vec<_>>(),
        damaged
    );
}

fn can(text: &[&str]) -> Reply {
    read(&lines(text), Bus::Can11, true, None)
}

fn extended(address: u8, text: &[&str]) -> Reply {
    read(&lines(text), Bus::Can11, true, Some(address))
}

fn legacy(text: &[&str]) -> Reply {
    read(&lines(text), Bus::Legacy, true, None)
}

fn without_headers(bus: Bus, text: &[&str]) -> Reply {
    read(&lines(text), bus, false, None)
}

// ---- CAN ----

#[test]
fn single_frame_with_and_without_spaces() {
    assert_read(&can(&["7E8 03 41 0D 39"]), &[("7E8", "41 0D 39")], &[]);
    assert_read(&can(&["7E803410D39"]), &[("7E8", "41 0D 39")], &[]);
    assert_read(&can(&["7e8 03 41 0d 39"]), &[("7E8", "41 0D 39")], &[]);
}

#[test]
fn padding_bytes_are_ignored() {
    // Real ECUs pad CAN frames to 8 bytes (0x00, 0x55 or 0xAA); the PCI byte gives the length.
    assert_read(
        &can(&["7E8 03 41 0D 39 AA AA AA AA"]),
        &[("7E8", "41 0D 39")],
        &[],
    );
}

#[test]
fn two_ecus_answer_separately() {
    // Engine and automatic gearbox both answer "PIDs supported".
    assert_read(
        &can(&["7E8 06 41 00 BE 3F A8 13", "7E9 06 41 00 98 18 00 01"]),
        &[("7E8", "41 00 BE 3F A8 13"), ("7E9", "41 00 98 18 00 01")],
        &[],
    );
}

#[test]
fn a_multi_frame_reply_is_reassembled() {
    let reply = can(&[
        "7E8 10 14 49 02 01 44 45 4D",
        "7E8 21 4F 30 45 4C 4D 33 32",
        "7E8 22 37 53 49 4D 30 30 31",
    ]);
    assert_eq!(reply.responses.len(), 1);
    assert_eq!(&reply.responses[0].data[3..], b"DEMO0ELM327SIM001");
}

#[test]
fn interleaved_multi_frames_of_two_ecus() {
    assert_read(
        &can(&[
            "7E8 10 0A 43 04 03 01 01 71",
            "7E9 03 43 01 07 00",
            "7E8 21 04 20 01 33 00 00 00",
        ]),
        &[
            ("7E9", "43 01 07"),
            ("7E8", "43 04 03 01 01 71 04 20 01 33"),
        ],
        &[],
    );
}

#[test]
fn a_garbled_first_frame_does_not_replace_an_earlier_answer() {
    let answer = [("7E8", "41 0D 39")];
    assert_read(
        &can(&["7E8 03 41 0D 39", "7E8 10 00 41 00", "7E8 21 01 02"]),
        &answer,
        &[],
    );
    assert_read(
        &can(&["7E8 03 41 0D 39", "7E8 10 05 41 00 BE 3F A8", "7E8 21 13"]),
        &answer,
        &[],
    );
}

#[test]
fn response_pending_is_skipped() {
    assert_read(
        &can(&["7E8 03 7F 22 78", "7E8 05 62 F1 90 41 42"]),
        &[("7E8", "62 F1 90 41 42")],
        &[],
    );
    assert_read(&can(&["7E8 03 7F 22 78"]), &[], &["7E8"]);
}

#[test]
fn headers_of_29_bits() {
    let reply = read(&lines(&["18 DA F1 10 03 41 0D 39"]), Bus::Can29, true, None);
    assert_read(&reply, &[("18DAF110", "41 0D 39")], &[]);
}

#[test]
fn what_was_lost_is_reported() {
    assert_read(&can(&["7E8 10 14 49 02 01 44 45 4D"]), &[], &["7E8"]);
    assert_read(&can(&["7E8 21 4F 30 45 4C 4D 33 32"]), &[], &["7E8"]);
    assert_read(&can(&["7E8 03 41 0D"]), &[], &["7E8"]);
    assert_read(&can(&["7E8 03 41 0D 39 <DATA ERROR"]), &[], &["7E8"]);
    assert_read(
        &can(&["7E8 03 41 0D 39", "BUFFER FULL"]),
        &[("7E8", "41 0D 39")],
        &[""],
    );
    assert_read(&can(&["ERR94"]), &[], &[""]);
    assert_read(&can(&[]), &[], &[""]);
    // One frame of the gearbox got through, the engine's didn't.
    assert_read(
        &can(&["7E8 10 0A 43 04 03 01 01 71", "7E9 02 43 00"]),
        &[("7E9", "43 00")],
        &["7E8"],
    );
}

#[test]
fn adapter_messages_give_no_responses() {
    assert_read(&can(&["NO DATA"]), &[], &[]);
    assert_read(&can(&["CAN ERROR"]), &[], &[""]);
}

#[test]
fn a_clone_that_ignores_ath1_is_still_parsed() {
    assert_read(&can(&["410D39"]), &[("", "41 0D 39")], &[]);
}

#[test]
fn an_extended_address_comes_before_the_length() {
    assert_read(
        &extended(0xF1, &["612 F1 04 62 40 0B 05 FF FF"]),
        &[("612", "62 40 0B 05")],
        &[],
    );
    // The same reply ID, for another scan tool.
    assert!(
        extended(0xF1, &["612 F2 04 62 40 0B 05"])
            .responses
            .is_empty()
    );
    assert!(extended(0xF1, &["612 F1", "612"]).responses.is_empty());
}

#[test]
fn long_replies_with_an_extended_address_have_one_byte_less_per_frame() {
    assert_read(
        &extended(
            0xF1,
            &[
                "612 F1 10 0D 62 F1 87 01 02",
                "612 F1 21 03 04 05 06 07 08",
                "612 F1 22 09 0A FF FF FF FF",
            ],
        ),
        &[("612", "62 F1 87 01 02 03 04 05 06 07 08 09 0A")],
        &[],
    );
    // 7 bytes don't fit in one frame any more.
    assert_read(
        &extended(
            0x2A,
            &["758 2A 10 07 61 16 00 00 00", "758 2A 21 00 00 00 00 00 00"],
        ),
        &[("758", "61 16 00 00 00 00 00")],
        &[],
    );
    assert_read(
        &extended(0xF1, &["612 F1 03 7F 3E 78", "612 F1 02 7E 00"]),
        &[("612", "7E 00")],
        &[],
    );
}

#[test]
fn a_first_frame_is_recognised() {
    let first = |text: &str, headers, extended| {
        has_first_frame(&lines(&[text]), Bus::Can11, headers, extended)
    };
    assert!(first("7E8 10 14 49 02 01 44 45 4D", true, None));
    assert!(first("612 F1 10 0D 62 F1 87 01 02", true, Some(0xF1)));
    assert!(first("014", false, None));
    assert!(!first("7E8 03 41 0D 39", true, None));
    assert!(!first("410D39", false, None));
}

// ---- Without headers ----

#[test]
fn the_elm_multi_frame_layout() {
    let reply = without_headers(
        Bus::Can11,
        &[
            "014",
            "0: 49 02 01 44 45 4D",
            "1: 4F 30 45 4C 4D 33 32",
            "2: 37 53 49 4D 30 30 31",
        ],
    );
    assert_eq!(reply.responses.len(), 1);
    assert_eq!(&reply.responses[0].data[3..], b"DEMO0ELM327SIM001");
    assert_read(
        &without_headers(Bus::Can11, &["000", "0: 41 00"]),
        &[],
        &[""],
    );
    assert_read(
        &without_headers(Bus::Can11, &["014", "0: 49 02 01 44 45 4D"]),
        &[],
        &[""],
    );
}

#[test]
fn every_line_is_kept() {
    let reply = without_headers(Bus::Can11, &["410080000000", "410040000000"]);
    assert_eq!(reply.responses.len(), 2);
}

#[test]
fn numbered_frames_are_joined_before_can_only_if_all_are_there() {
    let frames = [
        "49 02 01 00 00 00 31",
        "49 02 02 44 34 47 50",
        "49 02 03 30 30 52 35",
    ];
    assert_read(
        &without_headers(Bus::Legacy, &frames),
        &[("", "49 02 01 00 00 00 31 44 34 47 50 30 30 52 35")],
        &[],
    );
    for incomplete in [
        &["49 02 01 00 00 00 31", "49 02 03 30 30 52 35"],
        &["49 02 01 00 00 00 31", "49 02 01 30 30 52 35"],
    ] {
        assert_eq!(without_headers(Bus::Legacy, incomplete).responses.len(), 2);
    }
}

// ---- K-line and J1850 ----

const PENDING: &str = "83 F1 10 7F 03 78 1E";
const ONE_CODE: &str = "87 F1 10 43 03 01 00 00 00 00 CF";
const CODE: [(&str, &str); 1] = [("10", "43 03 01 00 00 00 00")];

#[test]
fn legacy_headers_and_checksum_are_removed() {
    assert_read(
        &legacy(&["48 6B 10 41 0D 39 F2"]),
        &[("10", "41 0D 39")],
        &[],
    );
}

#[test]
fn legacy_frames_are_joined() {
    let codes = [("10", "43 03 01 01 71 04 20 01 33 00 00 00 00")];
    let first = "87 F1 10 43 03 01 01 71 04 20 AA";
    let second = "87 F1 10 43 01 33 00 00 00 00 BB";
    assert_read(&legacy(&[first, second]), &codes, &[]);
    assert_read(&legacy(&[PENDING, first, second]), &codes, &[]);
    assert_read(&legacy(&[first, PENDING, second]), &codes, &[]);

    let vin = legacy(&[
        "83 F1 10 7F 09 78 24",
        "87 F1 10 49 02 01 00 00 00 54 00",
        "87 F1 10 49 02 02 45 53 54 56 00",
        "87 F1 10 49 02 03 49 4E 30 31 00",
        "87 F1 10 49 02 04 32 33 34 35 00",
        "87 F1 10 49 02 05 36 37 38 39 00",
    ]);
    assert_eq!(&vin.responses[0].data[6..], b"TESTVIN0123456789");
}

#[test]
fn the_answer_after_response_pending() {
    assert_read(&legacy(&[PENDING, ONE_CODE]), &CODE, &[]);
    assert_read(&legacy(&[PENDING, PENDING, PENDING, ONE_CODE]), &CODE, &[]);
    assert_read(
        &legacy(&[PENDING, "83 F1 10 7F 03 22 C8"]),
        &[("10", "7F 03 22")],
        &[],
    );
    assert_read(&legacy(&[PENDING, PENDING]), &[], &["10"]);
    assert_read(&legacy(&[PENDING, "NO DATA"]), &[], &["10"]);
}

#[test]
fn another_ecus_answer_does_not_stand_for_it() {
    let gearbox = "87 F1 18 43 07 30 00 00 00 00 0A";
    let answer = ("18", "43 07 30 00 00 00 00");
    assert_read(&legacy(&[PENDING, gearbox]), &[answer], &["10"]);
    assert_read(
        &legacy(&[PENDING, gearbox, ONE_CODE]),
        &[answer, CODE[0]],
        &[],
    );
}

#[test]
fn a_damaged_frame_before_can_may_have_held_codes() {
    assert_read(
        &legacy(&[ONE_CODE, "87 F1 10 43 01 33 <DATA ERROR"]),
        &CODE,
        &["10"],
    );
    assert_read(
        &legacy(&[PENDING, "87 F1 10 43 03 01 <DATA ERROR"]),
        &[],
        &["10"],
    );
    // These answers have one frame only, and it came.
    assert_read(
        &legacy(&["83 F1 10 7F 04 <DATA ERROR", "81 F1 10 44 C6"]),
        &[("10", "44")],
        &[],
    );
    assert_read(
        &legacy(&[
            "83 F1 10 7F 01 <DATA ERROR",
            "86 F1 10 41 01 81 07 65 04 BA",
        ]),
        &[("10", "41 01 81 07 65 04")],
        &[],
    );
}

#[test]
fn the_late_answer_to_an_earlier_request_is_not_part_of_this_one() {
    assert_read(&legacy(&["84 F1 10 41 0C 1A F8 E4", ONE_CODE]), &CODE, &[]);
    assert_read(&legacy(&["81 F1 10 44 C6", ONE_CODE]), &CODE, &[]);
    // Asked again while it was still busy with the first one.
    assert_read(&legacy(&[ONE_CODE, "83 F1 10 7F 03 21 C7"]), &CODE, &[]);
    assert_read(&legacy(&["83 F1 10 7F 03 21 C7", ONE_CODE]), &CODE, &[]);
}

#[test]
fn response_pending_without_headers() {
    for bus in [Bus::Can11, Bus::Can29, Bus::Legacy] {
        let read = |text: &[&str]| without_headers(bus, text);
        assert_read(
            &read(&["7F 03 78", "7F 03 78", "43 03 01"]),
            &[("", "43 03 01")],
            &[],
        );
        assert_read(&read(&["7F 03 78", "7F 03 22"]), &[("", "7F 03 22")], &[]);
        assert_read(&read(&["7F 03 78"]), &[], &[""]);
    }
}

#[test]
fn response_pending_is_recognised_in_every_layout() {
    let announced = |bus, text: &[&str], headers| announces_answer(&lines(text), bus, headers);
    assert!(announced(
        Bus::Can11,
        &["7E9 06 41 00 98 18 00 01", "7E8 03 7F 22 78 AA AA AA AA"],
        true
    ));
    assert!(announced(Bus::Can29, &["18 DA F1 10 03 7F 22 78"], true));
    assert!(
        announced(Bus::Can11, &["612 F1 03 7F 22 78"], true),
        "extended address"
    );
    assert!(announced(Bus::Can11, &["7F 22 78"], false));
    assert!(
        announced(Bus::Can11, &["7F 22 78"], true),
        "a clone without the headers it promised"
    );
    assert!(announced(Bus::Legacy, &[PENDING], true));
    for other in [
        "7E8 03 7F 22 31",
        "7E8 07 62 F1 03 7F 22 78 01",
        "7E8 21 03 7F 22 78 00 00 00",
        "NO DATA",
    ] {
        assert!(!announced(Bus::Can11, &[other], true), "{other}");
    }
}

#[test]
fn bus_from_the_protocol_number_or_a_line() {
    assert_eq!(Bus::from_protocol_number('6'), Bus::Can11);
    assert_eq!(Bus::from_protocol_number('7'), Bus::Can29);
    assert_eq!(Bus::from_protocol_number('a'), Bus::Can29);
    assert_eq!(Bus::from_protocol_number('3'), Bus::Legacy);
    assert_eq!(Bus::guess("7E803410D39"), Bus::Can11);
    assert_eq!(Bus::guess("18DAF11003410D39"), Bus::Can29);
    assert_eq!(Bus::guess("486B10410D39F2"), Bus::Legacy);
}

// ---- Random replies: clones send truncated, garbled and interleaved ones ----

/// Always the same numbers, so a failure can be reproduced (xorshift64*).
struct Random(u64);

impl Random {
    /// 0 up to, not including, `end`.
    fn below(&mut self, end: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        let number = self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33;
        usize::try_from(number).unwrap() % end
    }

    fn pick<'a, T>(&mut self, from: &'a [T]) -> &'a T {
        &from[self.below(from.len())]
    }

    fn bytes(&mut self, count: usize) -> Vec<u8> {
        (0..count)
            .map(|_| self.below(256).to_le_bytes()[0])
            .collect()
    }
}

fn spaced(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|byte| format!("{byte:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// One message as ISO-TP frames, after the CAN ID. `room`: the bytes in a single frame.
fn iso_tp(ecu: &str, extended: Option<u8>, payload: &[u8], room: usize) -> Vec<String> {
    let line = |frame: Vec<u8>| {
        let bytes: Vec<u8> = extended.into_iter().chain(frame).collect();
        format!("{ecu} {}", spaced(&bytes))
    };
    let length = payload.len().to_le_bytes();
    if payload.len() <= room {
        let mut frame = vec![length[0]];
        frame.extend(payload);
        frame.resize(room + 1, 0xAA);
        return vec![line(frame)];
    }
    let (start, rest) = payload.split_at(room - 1);
    let mut frames = vec![line([&[0x10 | length[1], length[0]], start].concat())];
    for (chunk, number) in rest.chunks(room).zip((1..=0x0F).chain(0..=0x0F).cycle()) {
        // The numbers go on with 0 after F.
        frames.push(line([&[0x20 | number], chunk].concat()));
    }
    frames
}

#[test]
fn whole_replies_of_several_ecus_come_back_intact() {
    let mut random = Random(0x0BD2);
    for _ in 0..3_000 {
        let (bus, extended) = *random.pick(&[
            (Bus::Can11, None),
            (Bus::Can29, None),
            (Bus::Can11, Some(0x2A)),
        ]);
        let room = if extended.is_some() { 6 } else { 7 };
        let mut sent = BTreeMap::new();
        let mut queues = Vec::new();
        for i in 0..=random.below(4) {
            let ecu = if bus == Bus::Can11 {
                format!("7E{:X}", 8 + i)
            } else {
                format!("18DAF1{:02X}", 16 + i)
            };
            let count = random.below(119);
            let payload = [vec![0x41], random.bytes(count)].concat();
            let mut frames = iso_tp(&ecu, extended, &payload, room);
            if random.below(4) == 0 {
                frames.splice(0..0, iso_tp(&ecu, extended, &[0x7F, 0x01, 0x78], room));
            }
            frames.reverse();
            queues.push(frames);
            sent.insert(ecu, payload);
        }
        // Interleaved, as the adapter prints them.
        let mut text = Vec::new();
        while !queues.is_empty() {
            let i = random.below(queues.len());
            text.extend(queues[i].pop());
            queues.retain(|queue| !queue.is_empty());
        }
        let reply = read(&text, bus, true, extended);
        let received: BTreeMap<_, _> = reply
            .responses
            .into_iter()
            .map(|r| (r.ecu, r.data))
            .collect();
        assert_eq!(received, sent, "{text:?}");
        assert!(reply.damaged.is_empty(), "{text:?}");
    }
}

#[test]
fn garbage_gives_only_well_formed_responses() {
    const SEEDS: [&str; 24] = [
        "7E8 06 41 00 BE 3F A8 13",
        "7E8 10 14 49 02 01 44 45 4D",
        "7E8 21 4F 30 45 4C 4D 33 32",
        "7E8 03 7F 22 78",
        "612 F1 03 62 40 0B",
        "18 DA F1 10 03 41 0D 39",
        "18DAF110101449020144454D",
        "48 6B 10 41 0D 39 F2",
        "48 6B 10 43 03 01 01 71 04 20 AA",
        "83 F1 10 7F 03 78 1E",
        "014",
        "0: 49 02 01 44 45 4D",
        "1: 4F 30 45 4C 4D 33 32",
        "410D39",
        "NO DATA",
        "BUFFER FULL",
        "?",
        "OK",
        "BUS INIT: ...ERROR",
        "7E8 03 41 0D 39 <DATA ERROR",
        "ELM327 v2.1",
        "ERR9",
        "",
        "Ω",
    ];
    const CHARACTERS: [char; 24] = [
        '0', '1', '2', '3', '4', '7', '8', '9', 'A', 'B', 'E', 'F', 'a', 'f', ' ', ' ', ':', '.',
        '?', '<', '>', '\0', 'ß', 'Ω',
    ];
    let mut random = Random(0x0BD2);
    for _ in 0..10_000 {
        let text: Vec<String> = (0..random.below(6))
            .map(|_| {
                let mut line: Vec<char> = random.pick(&SEEDS).chars().collect();
                for _ in 0..random.below(4) {
                    let at = random.below(line.len() + 1);
                    let c = *random.pick(&CHARACTERS);
                    match random.below(3) {
                        0 => line.insert(at, c),
                        1 if at < line.len() => line[at] = c,
                        _ => line.truncate(at),
                    }
                }
                line.into_iter().collect()
            })
            .collect();
        for bus in [Bus::Can11, Bus::Can29, Bus::Legacy] {
            for headers in [true, false] {
                for extended in [None, Some(0xF1)] {
                    announces_answer(&text, bus, headers);
                    has_first_frame(&text, bus, headers, extended);
                    check(
                        &read(&text, bus, headers, extended).responses,
                        bus,
                        headers,
                        &text,
                    );
                }
            }
        }
    }
}

fn check(responses: &[EcuResponse], bus: Bus, headers: bool, text: &[String]) {
    let mut ecus = BTreeSet::new();
    for EcuResponse { ecu, data } in responses {
        assert!(!data.is_empty(), "no data: {text:?}");
        assert!(
            !is_response_pending(data),
            "response pending as an answer: {text:?}"
        );
        if !ecu.is_empty() {
            let length = if bus == Bus::Legacy {
                2
            } else {
                bus.id_length()
            };
            assert!(
                headers && is_hex(ecu) && ecu.len() == length,
                "address {ecu}: {text:?}"
            );
            assert!(ecus.insert(ecu), "{ecu} answered twice: {text:?}");
        }
    }
}
