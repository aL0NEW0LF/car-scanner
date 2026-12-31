//! Turns ELM327 reply lines into one [`EcuResponse`] per ECU.
//!
//! - CAN with headers on (`ATH1`): `7E8 03 41 0D 39`. The first byte after the header is
//!   the ISO-TP PCI byte; multi-frame replies (first frame `1x`, consecutive frames `2x`)
//!   are reassembled per ECU, and padding bytes are ignored.
//! - The same with extended addresses: `612 F1 03 62 40 0B`. The frame starts with one more
//!   byte, the address that the reply is for.
//! - K-line / J1850 with headers on: `48 6B 10 41 0D 39 xx`: 3 header bytes (the third is
//!   the ECU address), the data, and a checksum byte.
//! - Headers off (clones that reject `ATH1`): every line is one message, except the numbered
//!   frames of mode 09 on K-line / J1850; CAN multi-frame replies use the ELM327 layout
//!   `014` / `0: …` / `1: …`.
//!
//! Nothing here fails: what can't be read is reported as damaged.

use std::collections::{BTreeMap, BTreeSet};

use crate::hex::{hex_bytes, is_hex};

/// One ECU's answer to a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EcuResponse {
    /// The ECU's address as the adapter shows it: `7E8` (CAN 11-bit), `18DAF110` (CAN
    /// 29-bit), `10` (K-line / J1850), or empty if the adapter can't show headers.
    pub ecu: String,
    /// The payload, starting with the response service byte (request service + 0x40, or
    /// 0x7F). Never empty.
    pub data: Vec<u8>,
}

/// How ECU replies are laid out on the bus the adapter is connected to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Bus {
    Can11,
    Can29,
    /// K-line and J1850.
    Legacy,
}

impl Bus {
    pub(crate) fn is_can(self) -> bool {
        self != Self::Legacy
    }

    /// From the ELM327 protocol number (ATDPN, without the "A" prefix).
    pub(crate) fn from_protocol_number(number: char) -> Self {
        match number.to_ascii_uppercase() {
            '1'..='5' => Self::Legacy,
            '7' | '9' | 'A' => Self::Can29,
            _ => Self::Can11,
        }
    }

    /// Guess from a reply line (headers on, spaces off) when the adapter can't say which
    /// protocol it uses.
    pub(crate) fn guess(line: &str) -> Self {
        if line.len() % 2 == 1 {
            Self::Can11 // 3-digit header + whole bytes
        } else if line.starts_with("18DA") {
            Self::Can29
        } else {
            Self::Legacy
        }
    }

    /// Digits of a CAN ID.
    fn id_length(self) -> usize {
        if self == Self::Can11 { 3 } else { 8 }
    }
}

/// What a reply holds.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Reply {
    pub responses: Vec<EcuResponse>,
    /// The ECUs that sent something else: an answer cut short or garbled, or only the
    /// announcement of one. An empty address stands for one that can't be told, as after
    /// `BUFFER FULL`.
    pub damaged: BTreeSet<String>,
}

struct MultiFrame {
    length: usize,
    data: Vec<u8>,
}

/// Up to 7 bytes fit in a single frame, so a longer length is the only valid one for a
/// multi-frame message.
const MIN_MULTI_FRAME_LENGTH: usize = 8;

const REFUSAL: u8 = 0x7F;

/// The answer to mode 09.
const VEHICLE_INFO: u8 = 0x49;

/// The answers to modes 01, 02, 06 and 09, which repeat the PID that was asked for.
const WITH_PID: [u8; 4] = [0x41, 0x42, 0x46, 0x49];

/// The answers that fit in one frame before CAN: modes 01, 02 and 04 (clear codes).
const ONE_LEGACY_FRAME: [u8; 3] = [0x41, 0x42, 0x44];

/// Reads a reply. `extended` is the address in front of each frame; replies for other
/// addresses are left out.
pub(crate) fn read(lines: &[String], bus: Bus, headers: bool, extended: Option<u8>) -> Reply {
    let compact = compact(lines);
    let mut damaged = BTreeSet::new();
    let mut messages = match (headers, bus) {
        (false, _) => parse_without_headers(&compact, bus, &mut damaged),
        (true, Bus::Legacy) => parse_legacy(&compact, &mut damaged),
        (true, _) => parse_can(&compact, bus, extended, &mut damaged),
    };
    if messages.is_empty() && headers {
        // A clone that said OK to ATH1 but doesn't actually show headers.
        let mut damaged_without_headers = BTreeSet::new();
        messages = parse_without_headers(&compact, bus, &mut damaged_without_headers);
        if !messages.is_empty() {
            damaged = damaged_without_headers;
        }
    }

    let (pending, answered): (Vec<_>, Vec<_>) = messages
        .into_iter()
        .partition(|message| is_response_pending(&message.data));
    // Announced an answer that never came.
    let silent: Vec<String> = pending
        .into_iter()
        .map(|message| message.ecu)
        .filter(|ecu| answered.iter().all(|answer| answer.ecu != *ecu))
        .collect();
    let responses = one_per_ecu(answered, headers);

    // On CAN, a complete message is one, whatever else came. Before, each frame may hold
    // other codes.
    for whole in responses
        .iter()
        .filter(|response| bus.is_can() || ONE_LEGACY_FRAME.contains(&response.data[0]))
        .filter(|response| !response.ecu.is_empty())
    {
        damaged.remove(&whole.ecu);
    }
    damaged.extend(silent);
    if lines.is_empty() {
        damaged.insert(String::new());
    }
    Reply { responses, damaged }
}

/// Whether an ECU said in `lines`, the start of a reply, that its answer may take longer.
pub(crate) fn announces_answer(lines: &[String], bus: Bus, headers: bool) -> bool {
    let compact = compact(lines);
    if headers
        && bus.is_can()
        && compact
            .iter()
            .any(|line| is_can_response_pending(line, bus))
    {
        return true;
    }
    let mut messages = Vec::new();
    if headers && !bus.is_can() {
        messages = parse_legacy(&compact, &mut BTreeSet::new());
    }
    if messages.is_empty() {
        messages = parse_without_headers(&compact, bus, &mut BTreeSet::new());
    }
    messages
        .iter()
        .any(|message| is_response_pending(&message.data))
}

/// Whether `lines` hold the first frame of a longer message.
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "used by requests to one module, which aren't ported yet"
    )
)]
pub(crate) fn has_first_frame(
    lines: &[String],
    bus: Bus,
    headers: bool,
    extended: Option<u8>,
) -> bool {
    compact(lines).iter().any(|line| {
        if headers {
            can_frame(line, bus, extended).is_some_and(|(_, bytes)| bytes[0] >> 4 == 0x1)
        } else {
            is_length_line(line)
        }
    })
}

/// One response per ECU (its last complete one), in the order the ECUs answered.
fn one_per_ecu(answered: Vec<EcuResponse>, headers: bool) -> Vec<EcuResponse> {
    if !headers || answered.iter().all(|message| message.ecu.is_empty()) {
        return answered;
    }
    let mut responses: Vec<EcuResponse> = Vec::new();
    for message in answered {
        match responses
            .iter_mut()
            .find(|earlier| earlier.ecu == message.ecu)
        {
            Some(earlier) => earlier.data = message.data,
            None => responses.push(message),
        }
    }
    responses
}

/// `7F xx 78`: "request received, response pending". The real answer follows.
fn is_response_pending(data: &[u8]) -> bool {
    matches!(data, [REFUSAL, _, 0x78, ..])
}

/// The same in one frame, `7E8 03 7F 22 78`, or with an extended address before the length:
/// `612 F1 03 7F 22 78`.
fn is_can_response_pending(line: &str, bus: Bus) -> bool {
    let Some((_, bytes)) = can_frame(line, bus, None) else {
        return false;
    };
    // Up to 3F, the first byte is a length or a frame number, not an address.
    let frame = if bytes[0] > 0x3F {
        &bytes[1..]
    } else {
        &bytes[..]
    };
    matches!(frame, [0x03, data @ ..] if is_response_pending(data))
}

fn compact(lines: &[String]) -> Vec<String> {
    lines
        .iter()
        .map(|line| line.replace(' ', "").to_ascii_uppercase())
        .collect()
}

/// `014`, without headers: the length of a multi-frame message that follows.
fn is_length_line(line: &str) -> bool {
    line.len() == 3 && is_hex(line)
}

/// `1:4F30…`, without headers: what follows the frame's number.
fn indexed_line(line: &str) -> Option<&str> {
    let (index, bytes) = line.split_once(':')?;
    (index.len() == 1 && is_hex(index)).then_some(bytes)
}

/// Whether `line` holds what adapters print when they lost or gave up a reply. `NO DATA`
/// isn't one: nothing came.
fn is_error_text(line: &str) -> bool {
    const TEXTS: [&str; 7] = [
        "ERROR",
        "BUFFERFULL",
        "STOPPED",
        "LVRESET",
        "ALERT",
        "UNABLETOCONNECT",
        "?",
    ];
    // "ERR94" and the like.
    let numbered = || {
        line.match_indices("ERR").any(|(at, _)| {
            matches!(line.as_bytes()[at + 3..], [a, b, ..] if a.is_ascii_digit() && b.is_ascii_digit())
        })
    };
    TEXTS.iter().any(|text| line.contains(text)) || numbered()
}

/// The CAN ID and the bytes of the ISO-TP frame in `line`, without the `extended` address;
/// `None` if there is none. There is at least one byte.
fn can_frame(line: &str, bus: Bus, extended: Option<u8>) -> Option<(&str, Vec<u8>)> {
    if !is_hex(line) || line.len() <= bus.id_length() {
        return None;
    }
    let (id, data) = line.split_at(bus.id_length());
    let mut bytes = hex_bytes(data)?;
    if let Some(extended) = extended {
        // Several modules can share a reply ID and differ by their address only.
        if bytes[0] != extended {
            return None;
        }
        bytes.remove(0);
    }
    (!bytes.is_empty()).then_some((id, bytes))
}

/// The ECU that sent `line`, which can't be read; `None` if the line isn't a reply, nor says
/// that one was lost.
fn damaged_can_ecu(line: &str, bus: Bus) -> Option<String> {
    // The reply IDs of the ECUs that answer requests for the whole car.
    let id = line.get(..bus.id_length()).filter(|id| match bus {
        Bus::Can11 => matches!(id.as_bytes(), [b'7', b'E', b'8' | b'9' | b'A'..=b'F']),
        _ => id.starts_with("18DAF1") && is_hex(id),
    });
    match id {
        Some(id) => Some(id.to_owned()),
        None => (is_hex(line) || is_error_text(line)).then(String::new),
    }
}

/// The same before CAN, where the third byte is the address: `87F110430133<DATAERROR`.
fn damaged_legacy_ecu(line: &str) -> Option<String> {
    let digits = line.bytes().take_while(u8::is_ascii_hexdigit).count();
    if digits < line.len() && !is_error_text(line) {
        return None;
    }
    Some(if digits >= 8 {
        line[4..6].to_owned()
    } else {
        String::new()
    })
}

fn parse_can(
    lines: &[String],
    bus: Bus,
    extended: Option<u8>,
    damaged: &mut BTreeSet<String>,
) -> Vec<EcuResponse> {
    let mut messages = Vec::new();
    let mut partial: BTreeMap<String, MultiFrame> = BTreeMap::new();
    // The address takes the place of one byte of a single frame.
    let min_length = MIN_MULTI_FRAME_LENGTH - usize::from(extended.is_some());
    for line in lines {
        let Some((ecu, bytes)) = can_frame(line, bus, extended) else {
            damaged.extend(damaged_can_ecu(line, bus));
            continue;
        };
        let ecu = ecu.to_owned();
        let low = usize::from(bytes[0] & 0x0F);
        match bytes[0] >> 4 {
            // Single frame.
            0x0 => {
                if low > 0 && low < bytes.len() {
                    let data = bytes[1..=low].to_vec();
                    messages.push(EcuResponse { ecu, data });
                } else {
                    damaged.insert(ecu);
                }
            }
            // First frame of a multi-frame message.
            0x1 => {
                let length = bytes.get(1).map_or(0, |&byte| low << 8 | usize::from(byte));
                if length < min_length {
                    // A garbled first frame: don't let it swallow the frames that follow it.
                    partial.remove(&ecu);
                    damaged.insert(ecu);
                } else {
                    let data = bytes[2..].to_vec();
                    partial.insert(ecu, MultiFrame { length, data });
                }
            }
            // Consecutive frame.
            0x2 => match partial.get_mut(&ecu) {
                None => {
                    damaged.insert(ecu); // its first frame got lost
                }
                Some(message) => {
                    message.data.extend(&bytes[1..]);
                    if message.data.len() >= message.length {
                        let MultiFrame { length, mut data } =
                            partial.remove(&ecu).expect("just found");
                        data.truncate(length);
                        messages.push(EcuResponse { ecu, data });
                    }
                }
            },
            // 0x3: flow control, sent by the adapter itself.
            _ => {}
        }
    }
    damaged.extend(partial.into_keys());
    messages
}

fn parse_legacy(lines: &[String], damaged: &mut BTreeSet<String>) -> Vec<EcuResponse> {
    // The frames of each message, in the order the messages started.
    let mut messages: Vec<(String, Vec<Vec<u8>>)> = Vec::new();
    for line in lines {
        // 3 header bytes, at least 1 data byte, checksum.
        let Some(bytes) = hex_bytes(line).filter(|bytes| bytes.len() >= 5) else {
            damaged.extend(damaged_legacy_ecu(line));
            continue;
        };
        let ecu = format!("{:02X}", bytes[2]);
        let data = bytes[3..bytes.len() - 1].to_vec();
        let same = |(other, frames): &&mut (String, Vec<Vec<u8>>)| {
            *other == ecu && legacy_message(&frames[0]) == legacy_message(&data)
        };
        match messages.iter_mut().find(same) {
            Some((_, frames)) => frames.push(data),
            None => messages.push((ecu, vec![data])),
        }
    }
    let messages: Vec<EcuResponse> = messages
        .into_iter()
        .map(|(ecu, frames)| EcuResponse {
            ecu,
            data: merge_legacy_frames(&frames),
        })
        .collect();

    // Asked again, an ECU may give the answer to the first request, and say that it is too
    // busy for the second.
    let answered_anyway = |refusal: &EcuResponse| {
        let service = u16::from(refusal.data.get(1).copied().unwrap_or(REFUSAL));
        refusal.data[0] == REFUSAL
            && !is_response_pending(&refusal.data)
            && messages.iter().any(|message| {
                message.ecu == refusal.ecu && u16::from(message.data[0]) == service + 0x40
            })
    };
    messages
        .iter()
        .filter(|message| !answered_anyway(message))
        .cloned()
        .collect()
}

/// What the frames of one message have in common: nothing in them says which belong
/// together. "Response pending" and the answer that follows it are two messages, and so are
/// the late answer to an earlier request and this one's.
fn legacy_message(data: &[u8]) -> &[u8] {
    match data[0] {
        REFUSAL => data,
        service if WITH_PID.contains(&service) => &data[..data.len().min(2)],
        _ => &data[..1],
    }
}

/// Joins the frames of one message. Every frame repeats the service byte (and for mode 09
/// also the PID and a sequence number), which is kept only once.
fn merge_legacy_frames(frames: &[Vec<u8>]) -> Vec<u8> {
    let mut data = frames[0].clone();
    if data[0] != REFUSAL {
        let repeated = if data[0] == VEHICLE_INFO { 3 } else { 1 };
        data.extend(
            frames[1..]
                .iter()
                .flat_map(|frame| frame.iter().skip(repeated)),
        );
    }
    data
}

fn parse_without_headers(
    lines: &[String],
    bus: Bus,
    damaged: &mut BTreeSet<String>,
) -> Vec<EcuResponse> {
    let message = |data| EcuResponse {
        ecu: String::new(),
        data,
    };
    let mut messages = Vec::new();
    let mut partial: Option<MultiFrame> = None;
    let mut lost = false;
    for line in lines {
        lost |= is_error_text(line);
        if is_length_line(line) {
            // "014": a 20-byte multi-frame message follows.
            lost |= partial.is_some();
            partial = usize::from_str_radix(line, 16)
                .ok()
                .filter(|&length| length >= MIN_MULTI_FRAME_LENGTH)
                .map(|length| MultiFrame {
                    length,
                    data: Vec::new(),
                });
            continue;
        }
        if let Some(bytes) = indexed_line(line) {
            let Some(multi) = &mut partial else {
                lost = true; // its length got lost
                continue;
            };
            multi.data.extend(hex_bytes(bytes).unwrap_or_default());
            if multi.data.len() >= multi.length {
                multi.data.truncate(multi.length);
                messages.extend(partial.take().map(|multi| message(multi.data)));
            }
            continue;
        }
        messages.extend(
            hex_bytes(line)
                .filter(|bytes| !bytes.is_empty())
                .map(message),
        );
    }
    if lost || partial.is_some() {
        damaged.insert(String::new());
    }
    if bus == Bus::Legacy {
        join_numbered_frames(messages)
    } else {
        messages
    }
}

/// Before CAN, a long answer to mode 09, such as the VIN, comes in frames numbered from 1:
/// `49 02 01 …`, `49 02 02 …`. Without headers only the numbers tell that they belong
/// together, so they must all be there, once and in order: otherwise frames of two ECUs
/// could be mixed up.
fn join_numbered_frames(messages: Vec<EcuResponse>) -> Vec<EcuResponse> {
    let is_frame =
        |message: &EcuResponse| message.data.len() > 3 && message.data[0] == VEHICLE_INFO;
    let frames: Vec<Vec<u8>> = messages
        .iter()
        .filter(|message| is_frame(message))
        .map(|message| message.data.clone())
        .collect();
    let one_answer = frames.len() > 1
        && frames
            .iter()
            .zip(1..)
            .all(|(frame, number)| frame[1] == frames[0][1] && usize::from(frame[2]) == number);
    if !one_answer {
        return messages;
    }
    let mut whole = Some(merge_legacy_frames(&frames));
    messages
        .into_iter()
        .filter_map(|message| {
            if !is_frame(&message) {
                return Some(message);
            }
            whole.take().map(|data| EcuResponse { data, ..message })
        })
        .collect()
}

#[cfg(test)]
mod tests;
