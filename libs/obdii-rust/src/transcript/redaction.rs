//! Finds and masks VINs and serial numbers in recorded traffic.

use std::collections::BTreeSet;

use super::typed_vin;
use super::vin_replies::VinReplies;
use super::{TranscriptEvent, TranscriptEventKind};

pub(super) const VIN_LENGTH: usize = 17;

/// Characters of the VIN that are kept: they name the manufacturer.
pub(super) const KEPT: usize = 3;

/// What the others become: an `X`, as hex digits.
pub(super) const MASK: u8 = b'X';

/// How many lines may come between two parts of a VIN.
const LINES_AHEAD: usize = 8;

/// As much of a VIN as fits in one CAN frame, less one: a part of it this long is no coincidence.
const MIN_PART: usize = 6;

/// The `events` with the VINs and serial numbers masked, each as long as before.
pub(super) fn redact(events: &[TranscriptEvent]) -> Vec<TranscriptEvent> {
    // Replies can be split into pieces anywhere, so what was received is read as one stream.
    let received = events.iter().filter_map(TranscriptEvent::received_data);
    let mut stream = received.collect::<Vec<_>>().concat();
    let mut vins = VinReplies::new(&mut stream).mask(events);
    let sent = events.iter().filter_map(TranscriptEvent::sent_data);
    vins.extend(sent.filter_map(typed_vin::find));
    // Filler characters instead of a VIN could be found anywhere.
    vins.retain(|vin| {
        let is_text = |byte: &u8| byte.is_ascii_digit() || byte.is_ascii_uppercase();
        is_varied(vin) && vin.iter().all(is_text)
    });
    for vin in &vins {
        mask(&mut stream, vin);
    }

    let mut rest = &stream[..];
    let redacted = events.iter().map(|event| TranscriptEvent {
        at: event.at,
        kind: match &event.kind {
            TranscriptEventKind::Sent(data) => {
                TranscriptEventKind::Sent(typed_vin::mask(data, &vins))
            }
            TranscriptEventKind::Received(data) => {
                let (piece, after) = rest.split_at(data.len());
                rest = after;
                TranscriptEventKind::Received(piece.to_vec())
            }
            TranscriptEventKind::ConnectionLost => TranscriptEventKind::ConnectionLost,
        },
    });
    redacted.collect()
}

fn is_varied(characters: &[u8]) -> bool {
    characters.iter().collect::<BTreeSet<_>>().len() >= KEPT
}

/// The two hex digits of `byte`.
pub(super) fn hex_digits(byte: u8) -> [u8; 2] {
    let digit = |value: u8| b"0123456789ABCDEF"[usize::from(value)];
    [digit(byte >> 4), digit(byte & 0x0F)]
}

/// The byte of two hex digits.
pub(super) fn hex_value(digits: &[u8]) -> Option<u8> {
    let &[high, low] = digits else { return None };
    let digit = |c: u8| {
        char::from(c)
            .to_digit(16)
            .and_then(|d| u8::try_from(d).ok())
    };
    Some(digit(high)? << 4 | digit(low)?)
}

/// Masks `vin` wherever it stands in `stream` as hex digits, whole or in part.
pub(super) fn mask(stream: &mut [u8], vin: &[u8]) {
    let slots = byte_slots(stream);
    mask_whole(stream, &slots, vin);
    mask_parts(stream, &slots, vin);
}

/// The VIN's bytes are spread over several frames, each with its own header and number, and
/// possibly a checksum; spaces may be on or off. So a match is a run of bytes that is contiguous
/// within a line and may skip some only at line breaks. It may also skip a few lines, as frames of
/// several ECUs can come in turns.
///
/// Where a byte is there twice, one of them by chance, nothing says which one belongs to the VIN.
/// So every byte that is part of any match is masked: rather one too many than one of the VIN left.
fn mask_whole(stream: &mut [u8], slots: &[Slot], vin: &[u8]) {
    // Bit n of a slot: it has character n, and the others can follow.
    let mut ends = vec![0_u32; slots.len()];
    for at in (0..slots.len()).rev() {
        let is_here = bits(vin, |byte| byte == slots[at].value);
        if is_here != 0 {
            let next = followers(slots, at).fold(1 << vin.len(), |next, at| next | ends[at]);
            ends[at] = is_here & next >> 1;
        }
    }
    // The same, and the others also come before it.
    let mut matches: Vec<u32> = ends.iter().map(|ends| ends & 1).collect();
    for at in 0..slots.len() {
        if matches[at] == 0 {
            continue;
        }
        for next in followers(slots, at) {
            matches[next] |= matches[at] << 1 & ends[next];
        }
        if matches[at] >> KEPT != 0 {
            slots[at].set(stream, MASK);
        }
    }
}

fn bits(vin: &[u8], is_set: impl Fn(u8) -> bool) -> u32 {
    (vin.iter().rev()).fold(0, |bits, &byte| bits << 1 | u32::from(is_set(byte)))
}

/// What can come after a byte of the VIN: on the same line only the very next one, on those after
/// it any.
fn followers(slots: &[Slot], at: usize) -> impl Iterator<Item = usize> {
    let line = slots[at].line;
    (at + 1..slots.len())
        .take_while(move |&next| slots[next].line <= line + LINES_AHEAD)
        .filter(move |&next| next == at + 1 || slots[next].line > line)
}

/// Masks what is left of `vin` where a frame before or after it was lost: a part within one line.
fn mask_parts(stream: &mut [u8], slots: &[Slot], vin: &[u8]) {
    for start in 0..slots.len() {
        let line = slots[start].line;
        for from in 0..=vin.len() - MIN_PART {
            let length = (slots[start..].iter())
                .zip(&vin[from..])
                .take_while(|(slot, byte)| slot.line == line && slot.value == **byte)
                .count();
            // Not a run of zeros: any serial number may have one.
            if length < MIN_PART || !is_varied(&vin[from..from + length]) {
                continue;
            }
            for i in KEPT.saturating_sub(from)..length {
                slots[start + i].set(stream, MASK);
            }
        }
    }
}

/// Two hex digits in the stream.
struct Slot {
    at: usize,
    line: usize,
    value: u8,
}

impl Slot {
    fn set(&self, stream: &mut [u8], value: u8) {
        stream[self.at..self.at + 2].copy_from_slice(&hex_digits(value));
    }
}

/// The stream joins every reply, so the `>` of the one before directly precedes the first line of
/// the next. Some clones also send NUL bytes.
fn is_line_break(byte: u8) -> bool {
    matches!(byte, b'\r' | b'\n' | b'>' | 0)
}

fn byte_slots(stream: &[u8]) -> Vec<Slot> {
    let mut slots = Vec::new();
    let mut line = 0;
    let mut at = 0;
    while at < stream.len() {
        match stream[at] {
            byte if is_line_break(byte) => {
                line += 1;
                at += 1;
            }
            b' ' => at += 1,
            _ => {
                let length = (stream[at..].iter())
                    .take_while(|&&byte| byte != b' ' && !is_line_break(byte))
                    .count();
                add_word(stream, at, at + length, line, &mut slots);
                at += length;
            }
        }
    }
    slots
}

/// The bytes of one word: `7E8`, `49`, `7E8101449020157` (spaces off), `0:` or `0:490201575657`
/// (headers off). An odd number of digits means that a 3-digit CAN header comes first, or that
/// this is the line with the length, `014`.
fn add_word(stream: &[u8], mut start: usize, end: usize, line: usize, slots: &mut Vec<Slot>) {
    if end - start >= 2 && stream[start].is_ascii_hexdigit() && stream[start + 1] == b':' {
        start += 2;
    }
    if !stream[start..end].iter().all(u8::is_ascii_hexdigit) {
        return;
    }
    if (end - start) % 2 == 1 {
        start = (start + 3).min(end);
    }
    for (i, digits) in stream[start..end].chunks_exact(2).enumerate() {
        if let Some(value) = hex_value(digits) {
            let at = start + 2 * i;
            slots.push(Slot { at, line, value });
        }
    }
}
