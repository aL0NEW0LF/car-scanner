//! Masks the VIN and the serial numbers in the replies to requests for them, by their place in
//! them: a reply that lost a frame, was cut, or came late holds parts of the VIN that can't be
//! recognised as one.
//!
//! The transcript doesn't say which protocol or header setting was in use, so every layout that
//! the frame parser knows is tried on each line, and a line that fits none is masked whole. What
//! isn't part of a reply to such a request stays as it is.

use std::collections::{BTreeSet, HashMap, VecDeque};

use super::redaction::{KEPT, MASK, VIN_LENGTH, hex_digits, hex_value};
use super::{TranscriptEvent, TranscriptEventKind};

/// What a reply with the VIN starts with: mode 09 PID 02, UDS identifier F190, or F802, which is
/// that PID in OBD over UDS, and KWP2000 identification 90.
const VIN_REPLIES: [&[u8]; 4] = [OBD_VIN_REPLY, b"62F190", b"62F802", b"5A90"];
const OBD_VIN_REPLY: &[u8] = b"4902";

/// A module's serial number: UDS identifier F18C, and KWP2000 identification 8C.
const SERIAL_REPLIES: [&[u8]; 2] = [b"62F18C", b"5A8C"];

const UDS_REPLY: &[u8] = b"62";
const REFUSAL: &[u8] = b"7F";

/// OBDLink's serial number, and the identifier an ELM327 can be given.
const ADAPTER_SERIALS: [&[u8]; 2] = [b"STSN", b"AT@2"];

/// Set the extended address of requests or of replies; the last one is OBDLink's.
const EXTENDED_ADDRESS: [&[u8]; 4] = [b"ATCEA", b"ATCER", b"ATTA", b"STCAF"];

/// Bytes of an ISO-TP frame, with its number, and data bytes in the first one.
const FRAME_BYTES: usize = 8;
const FIRST_FRAME_BYTES: usize = 6;

/// In each numbered message on K-line and J1850: `49 02`, the number and four characters.
const NUMBERED_MESSAGE_BYTES: usize = 7;

/// The first character that is text: a lower value in its place is a message's number.
const FIRST_CHARACTER: u8 = 0x21;
const LAST_CHARACTER: u8 = 0x7E;

const UNKNOWN_LENGTH: usize = usize::MAX;

/// Digits in front of an ISO-TP frame: 29-bit CAN, the same with an extended address, 11-bit CAN,
/// the same with an extended address. In this order, as a cut `18DAF11021…` could be taken for the
/// last one.
const FRAMED: [usize; 4] = [HEADER_29, HEADER_29 + 2, 3, 5];
const HEADER_29: usize = 8;

/// Digits in front of the data elsewhere: headers off, K-line and J1850, KWP2000 with a length
/// byte.
const UNFRAMED: [usize; 3] = [0, 6, 8];

/// Commands to remember. The client has one or two without an answer, after timeouts.
const MAX_COMMANDS: usize = 4;

pub(super) struct VinReplies<'a> {
    /// Everything that was received. Changed in place.
    stream: &'a mut [u8],
    /// The complete VINs that were masked: there may be copies of them in other replies.
    vins: BTreeSet<Vec<u8>>,
    /// Commands without a prompt yet, oldest first. A late reply belongs to one of them.
    pending: VecDeque<Command>,
    /// The latest commands, answered or not: some clones repeat an earlier reply.
    recent: VecDeque<Command>,
    /// The latest message of several lines of each sender.
    messages: HashMap<Sender, Message>,
    /// From the ELM327's `014` line, which comes before the first line of a message when headers
    /// are off.
    announced_length: Option<usize>,
    /// The adapter was set to use CAN extended addresses. The one in front of a frame can look
    /// like the frame's type (0x, 1x or 2x), so only what is certain is then told apart from a
    /// part of a VIN.
    uses_extended_addresses: bool,
    /// Where the characters of the current line are in the stream, without spaces.
    line: Vec<usize>,
}

impl<'a> VinReplies<'a> {
    pub fn new(stream: &'a mut [u8]) -> Self {
        Self {
            stream,
            vins: BTreeSet::new(),
            pending: VecDeque::new(),
            recent: VecDeque::new(),
            messages: HashMap::new(),
            announced_length: None,
            uses_extended_addresses: false,
            line: Vec::new(),
        }
    }

    /// Masks the replies in the stream, which is what was received in `events`. Returns the
    /// complete VINs among them.
    pub fn mask(mut self, events: &[TranscriptEvent]) -> BTreeSet<Vec<u8>> {
        let mut at = 0;
        for event in events {
            match &event.kind {
                TranscriptEventKind::Sent(data) => self.sent(data),
                // What was requested before may still arrive first on the new connection.
                TranscriptEventKind::ConnectionLost => self.end_line(true),
                TranscriptEventKind::Received(data) => {
                    for _ in data {
                        self.received(at);
                        at += 1;
                    }
                }
            }
        }
        self.end_line(true);
        self.vins
    }

    fn sent(&mut self, data: &[u8]) {
        // A space alone only interrupts the adapter.
        if data == b" " || data.is_empty() {
            return;
        }
        // An empty line repeats the last command.
        let Some(command) = Command::new(data).or_else(|| self.recent.back().cloned()) else {
            return;
        };
        let text = &command.text;
        if EXTENDED_ADDRESS
            .iter()
            .any(|setting| text.starts_with(setting))
        {
            self.uses_extended_addresses = true;
            self.messages.clear(); // from other addresses
        }
        for commands in [&mut self.pending, &mut self.recent] {
            commands.push_back(command.clone());
            if commands.len() > MAX_COMMANDS {
                commands.pop_front();
            }
        }
    }

    fn received(&mut self, at: usize) {
        match self.stream[at] {
            b'\r' | b'\n' => self.end_line(false),
            b'>' => {
                self.end_line(true);
                self.pending.pop_front();
                self.messages.retain(|_, message| !message.is_complete());
                self.announced_length = None;
            }
            b' ' | b'\t' | 0 => {} // the client skips them too
            _ => self.line.push(at),
        }
    }

    /// `cut`: the line may go on, so its length says nothing about its layout.
    fn end_line(&mut self, cut: bool) {
        let offsets = std::mem::take(&mut self.line);
        if offsets.is_empty() {
            return;
        }
        let text: Vec<u8> = (offsets.iter())
            .map(|&at| self.stream[at].to_ascii_uppercase())
            .collect();
        let asks_for_serial = |command: &Command| ADAPTER_SERIALS.contains(&&command.text[..]);
        if self.pending.iter().any(asks_for_serial)
            && text != b"?"
            && !self.recent.iter().any(|command| command.text == text)
        {
            for at in offsets {
                self.stream[at] = MASK;
            }
            return;
        }

        let mut start = progress_length(&text);
        let number = match text[start..] {
            [digit, b':', ..] => hex_digit(digit),
            _ => None,
        };
        if number.is_some() {
            start += 2;
        }
        let digits = (text[start..].iter())
            .take_while(|byte| byte.is_ascii_hexdigit())
            .count();
        if digits == 0 {
            return;
        }
        let end = start + digits;
        let line = Digits {
            text: text[start..end].to_vec(),
            offsets: offsets[start..end].to_vec(),
        };
        let marker = text.get(end); // the adapter's "<RX ERROR" after what it received
        let cut = cut || marker.is_some();
        if let Some(number) = number {
            self.read_numbered(&line, number, cut);
        } else if !self.read(&line, cut)
            && self.is_private_pending()
            && matches!(marker, None | Some(b'<'))
        {
            self.read_unknown(&line, cut);
        }
    }

    fn is_private_pending(&self) -> bool {
        self.pending.iter().any(|command| command.is_private)
    }

    fn is_serial_pending(&self) -> bool {
        self.pending.iter().any(|command| command.asks_for_serial)
    }

    // ---- Layouts ----

    /// One line of a message with headers off: `0:490201575657`.
    fn read_numbered(&mut self, line: &Digits, number: usize, cut: bool) {
        let going = self.messages.get(&Sender::Numbered);
        if number == 0 && !going.is_some_and(|message| message.expects(0)) {
            let length = self.announced_length.take().unwrap_or(UNKNOWN_LENGTH);
            let whole = cut || line.len() == 2 * FIRST_FRAME_BYTES;
            let message = Message::new(length, FRAME_BYTES);
            self.start_message(Sender::Numbered, message, line, 0, whole, cut);
        } else {
            self.continue_message(Sender::Numbered, line, 0, number, cut);
        }
    }

    /// Whether `line` has a known layout. If so, what it holds of a VIN is masked.
    fn read(&mut self, line: &Digits, cut: bool) -> bool {
        let text = &line.text[..];
        let is_echo =
            |command: &Command| command.text == text || (cut && command.text.starts_with(text));
        if self.recent.iter().any(is_echo) {
            return true;
        }
        if !cut && text.len() == 3 && text[0] == b'0' {
            self.announced_length = Some(number(text));
            return true;
        }

        let framed = FRAMED
            .into_iter()
            .filter(|&header| fits_header(text, header) && (cut || text.len() % 2 == header % 2));
        let framed: Vec<usize> = framed.collect();
        let unframed = (UNFRAMED.into_iter())
            .filter(|&header| text.len() > header && (cut || text.len() % 2 == 0));
        let unframed: Vec<usize> = unframed.collect();
        // The start of a VIN is looked for first: nothing else looks like it.
        for &header in &framed {
            if payload_start(text, header).is_some_and(|at| self.is_private_reply(&text[at..])) {
                return self.read_frame(line, header, cut);
            }
        }
        let is_other = unframed.contains(&0) && self.is_other_reply(text, false);
        if !is_other {
            for &header in &unframed {
                if self.is_private_reply(&text[header..]) {
                    self.read_message(line, header, header, cut, false);
                    return true;
                }
            }
        }

        // A cut line can look like several layouts: rather take it for a part of a VIN.
        let known = (self.messages.iter())
            .filter(|(_, message)| message.is_vin || !self.uses_extended_addresses)
            .filter_map(|(sender, _)| match sender {
                Sender::Framed(header) => Some(header),
                _ => None,
            })
            .filter(|header| text.starts_with(header) && text.get(header.len()) == Some(&b'2'))
            .map(Vec::len)
            .max();
        if self.uses_extended_addresses && self.is_private_pending() && known.is_none() {
            return framed.iter().any(|&header| {
                let data = &text[(header + 2).min(text.len())..];
                text[header] == b'0' && self.is_other_reply(data, false)
            });
        }
        let looks_framed = |header: &usize| matches!(text[*header], b'0'..=b'2');
        let header = known.or_else(|| framed.iter().copied().find(looks_framed));
        if let Some(header) = header {
            if text[header] == b'2' && (known.is_some() || !is_other) {
                return self.read_frame(line, header, cut);
            }
        }
        if is_other || (unframed.iter()).any(|&header| self.is_other_reply(&text[header..], cut)) {
            return true;
        }
        header.is_some_and(|header| self.read_frame(line, header, cut))
    }

    /// An ISO-TP frame behind `header` digits.
    fn read_frame(&mut self, line: &Digits, header: usize, cut: bool) -> bool {
        let text = &line.text[..];
        let sender = Sender::Framed(text[..header].to_vec());
        if text[header] == b'2' {
            if let Some(number) = text.get(header + 1).copied().and_then(hex_digit) {
                self.continue_message(sender, line, header + 2, number, cut);
            }
            return true;
        }
        let Some(payload) = payload_start(text, header) else {
            return true; // cut before any data
        };
        let frame_bytes = frame_bytes(header);
        if text[header] == b'1' {
            let message = Message::new(number(&text[header + 1..payload]), frame_bytes);
            let whole = cut || text.len() == header + 2 * frame_bytes;
            self.start_message(sender, message, line, payload, whole, cut);
            return true;
        }
        if self.is_private_reply(&text[payload..]) {
            self.read_message(line, header, payload, cut, true);
            return true;
        }
        self.messages.remove(&sender);
        !self.is_private_pending() || self.is_other_reply(&text[payload..], cut)
    }

    /// What fits no layout, in a reply that should hold a VIN.
    fn read_unknown(&mut self, line: &Digits, cut: bool) {
        let text = &line.text[..];
        // Where a line can be cut without anything of a VIN in it.
        if cut && (text.len() <= 6 || (text.starts_with(b"18DA") && text.len() <= 8)) {
            return;
        }
        // ATDPN answers "6" or "A6".
        let asks_adapter = |command: &Command| command.text.starts_with(b"AT");
        if text.len() <= 2 && self.pending.iter().any(asks_adapter) {
            return;
        }
        // Behind an 11-bit address, for the bytes to stay whole.
        let is_address = self.uses_extended_addresses && matches!(text[0], b'2'..=b'7');
        line.mask(
            self.stream,
            if is_address { 3 } else { 0 },
            line.len(),
            false,
        );
    }

    // ---- Messages ----

    /// The first line of a message of several.
    fn start_message(
        &mut self,
        sender: Sender,
        mut message: Message,
        line: &Digits,
        payload: usize,
        whole: bool,
        cut: bool,
    ) {
        let text = &line.text[payload..];
        if self.is_private_reply(text)
            || (self.is_private_pending() && !self.is_other_reply(text, false))
        {
            self.read_start(line, payload, line.len(), &mut message, whole);
            if cut {
                message.lose_place();
            }
        } else {
            message.is_vin = false;
        }
        self.messages.insert(sender, message);
    }

    /// Consecutive frame `number` (0..=15) of the sender's message.
    fn continue_message(
        &mut self,
        sender: Sender,
        line: &Digits,
        payload: usize,
        number: usize,
        cut: bool,
    ) {
        let digits = line.len() - payload;
        let going = self.messages.get_mut(&sender);
        let Some(message) = going.filter(|message| message.is_vin || message.expects(number))
        else {
            // Its first frame is missing.
            let is_aligned = digits <= 2 * (FRAME_BYTES - 1) && (cut || digits % 2 == 0);
            if self.is_private_pending() {
                let only_text = is_aligned && !self.is_serial_pending();
                line.mask(self.stream, payload, line.len(), only_text);
            }
            return;
        };
        message.move_to(number);
        if !message.is_vin {
            return;
        }
        let most = message.frame_bytes - 1;
        if digits / 2 > most || (!cut && digits % 2 == 1) {
            // Two lines run together.
            message.lose_place();
            line.mask(self.stream, payload, line.len(), false);
            return;
        }
        let vin = message.mask(line, payload, line.len(), self.stream);
        if cut || (digits / 2 < most && !message.is_complete()) {
            message.lose_place();
        }
        self.vins.extend(vin);
    }

    /// A message in one line: all of the reply, or one of the numbered messages that K-line and
    /// J1850 use, as each of theirs only fits four characters.
    fn read_message(
        &mut self,
        line: &Digits,
        header: usize,
        payload: usize,
        cut: bool,
        is_can: bool,
    ) {
        let text = &line.text[..];
        let sender = Sender::Unframed(text[..header].to_vec());
        // K-line and J1850 messages end with a checksum when headers are on. It must change with
        // the rest: it would say what the masked bytes add up to.
        let has_checksum = header > 0 && !is_can;
        let checksum = has_checksum.then(|| line.checksum(self.stream)).flatten();
        let end = if checksum.is_some() || (has_checksum && !cut) {
            line.len() - 2
        } else {
            line.len()
        };

        let data = &text[payload..];
        let number = (data.starts_with(OBD_VIN_REPLY))
            .then(|| data.get(4..6).and_then(hex_value))
            .flatten();
        let bytes = end.saturating_sub(payload) / 2;
        let whole =
            cut || bytes >= VIN_LENGTH + 2 || (number.is_some() && bytes == NUMBERED_MESSAGE_BYTES);
        let mut message = match number {
            Some(number @ 2..FIRST_CHARACTER) => {
                let number = usize::from(number);
                let going = self.messages.remove(&sender);
                let mut message = going
                    .filter(|message| message.last + 1 == number)
                    .unwrap_or_else(|| {
                        let mut message = Message::new(UNKNOWN_LENGTH, FRAME_BYTES);
                        message.lose_place();
                        message
                    });
                if !whole {
                    message.lose_place();
                }
                message.last = number;
                let vin = message.mask(line, payload + 6, end, self.stream);
                self.vins.extend(vin);
                message
            }
            _ => {
                let mut message = Message::new(UNKNOWN_LENGTH, FRAME_BYTES);
                message.last = 1;
                self.read_start(line, payload, end, &mut message, whole);
                message
            }
        };
        if cut {
            message.lose_place();
        }
        self.messages.insert(sender, message);

        if let Some(checksum) = checksum {
            let value = checksum(&line.bytes(self.stream, end));
            line.set(self.stream, end, value);
        } else if end < line.len() && !whole {
            // Not a checksum, or a damaged line.
            line.mask(self.stream, end, line.len(), false);
        }
    }

    /// The first line of a reply to a VIN request, whose data starts at `payload`.
    fn read_start(
        &mut self,
        line: &Digits,
        payload: usize,
        end: usize,
        message: &mut Message,
        whole: bool,
    ) {
        let text = &line.text[payload..];
        let known = |replies: &[&[u8]]| {
            let reply = replies.iter().find(|reply| text.starts_with(reply));
            reply.map(|reply| reply.len())
        };
        let serial = known(&SERIAL_REPLIES);
        let identifier = known(&VIN_REPLIES).or(serial);
        // "62 F1 87 …", asked for together with the VIN, which follows somewhere.
        message.is_searching = identifier.is_none() && whole && text.starts_with(UDS_REPLY);
        message.is_serial = serial.is_some() || (self.is_serial_pending() && identifier.is_none());
        let start = match identifier {
            Some(length) => length,
            None if message.is_searching => UDS_REPLY.len(),
            None => 0,
        };
        if (identifier.is_none() && !message.is_searching) || !whole {
            message.lose_place();
        }
        let vin = message.mask(line, payload + start, end, self.stream);
        self.vins.extend(vin);
    }

    // ---- What a line is ----

    fn is_private_reply(&self, payload: &[u8]) -> bool {
        is_private(payload)
            || (self.pending.iter())
                .any(|command| command.is_private && payload.starts_with(&command.reply))
    }

    fn is_other_reply(&self, payload: &[u8], cut: bool) -> bool {
        let fits = |reply: &[u8]| payload.starts_with(reply) || (cut && reply.starts_with(payload));
        payload.starts_with(REFUSAL)
            || (self.recent.iter()).any(|command| {
                !command.is_private && !command.reply.is_empty() && fits(&command.reply)
            })
    }
}

/// Whether a reply starts like one with a VIN or a serial number.
fn is_private(reply: &[u8]) -> bool {
    (VIN_REPLIES.iter().chain(&SERIAL_REPLIES)).any(|start| reply.starts_with(start))
}

/// 11-bit CAN addresses go up to 7FF, 29-bit ones to 1FFFFFFF.
fn fits_header(text: &[u8], header: usize) -> bool {
    text.len() > header && text[0] <= if header >= HEADER_29 { b'1' } else { b'7' }
}

/// The extended address takes one of the 8 bytes.
fn frame_bytes(header: usize) -> usize {
    if header == 5 || header == HEADER_29 + 2 {
        FRAME_BYTES - 1
    } else {
        FRAME_BYTES
    }
}

/// Where the data of a single or first ISO-TP frame starts; `None` for other frames, or if it was
/// cut before.
fn payload_start(text: &[u8], header: usize) -> Option<usize> {
    let start = match text.get(header)? {
        b'0' => header + 2,
        b'1' => header + 4,
        _ => return None,
    };
    (start <= text.len()).then_some(start)
}

/// Some clones don't end the line that shows their progress before the reply: `SEARCHING...`,
/// `BUS INIT: ...OK`.
fn progress_length(text: &[u8]) -> usize {
    let dots = |from: usize| {
        text[from..]
            .iter()
            .take_while(|&&byte| byte == b'.')
            .count()
    };
    if text.starts_with(b"SEARCHING") {
        return 9 + dots(9);
    }
    if !text.starts_with(b"BUSINIT") {
        return 0;
    }
    let colon = usize::from(text.get(7) == Some(&b':'));
    let end = 7 + colon + dots(7 + colon);
    if text[end..].starts_with(b"OK") {
        end + 2
    } else {
        end
    }
}

fn hex_digit(byte: u8) -> Option<usize> {
    let digit = char::from(byte).to_digit(16)?;
    usize::try_from(digit).ok()
}

/// The number that a few hex digits stand for.
fn number(digits: &[u8]) -> usize {
    (digits.iter().copied().filter_map(hex_digit)).fold(0, |number, digit| number << 4 | digit)
}

/// A command, and what a reply to it starts with (empty for one to the adapter itself).
#[derive(Clone)]
struct Command {
    text: Vec<u8>,
    reply: Vec<u8>,
    is_private: bool,
    asks_for_serial: bool,
}

impl Command {
    /// `None` for an empty line.
    fn new(sent: &[u8]) -> Option<Self> {
        let text: Vec<u8> = (sent.iter())
            .filter(|&&byte| !byte.is_ascii_whitespace() && byte != 0)
            .map(u8::to_ascii_uppercase)
            .collect();
        if text.is_empty() {
            return None;
        }
        let mut command = Self {
            text,
            reply: Vec::new(),
            is_private: false,
            asks_for_serial: false,
        };
        let text = &command.text[..];
        // OBDLink's "STPX H:7E0, D:22F190".
        let data = text.windows(2).position(|window| window == b"D:");
        let request = &text[data.map_or(0, |at| at + 2)..];
        let digits = request.iter().take_while(|byte| byte.is_ascii_hexdigit());
        let request = &request[..digits.count()];
        if text.starts_with(b"AT") || request.len() < 2 {
            return Some(command);
        }
        let (service, data) = request.split_at(2);
        let (identifier_length, echoed) = match service {
            b"09" => (2, 2),
            b"22" => (4, 4),
            b"1A" => (2, 2),
            b"01" | b"02" => (0, 2),
            _ => (0, 0),
        };
        let reply = hex_digits(hex_value(service)?.wrapping_add(0x40));
        let with = |identifier: &[u8]| [&reply, identifier].concat();
        if identifier_length > 0 {
            for identifier in data.chunks(identifier_length) {
                let reply = with(identifier);
                command.is_private |= VIN_REPLIES.contains(&&reply[..]);
                command.asks_for_serial |= SERIAL_REPLIES.contains(&&reply[..]);
            }
            command.is_private |= command.asks_for_serial;
        }
        command.reply = with(&data[..echoed.min(data.len())]);
        Some(command)
    }
}

/// Who sent a message of several lines, by what its lines start with.
#[derive(PartialEq, Eq, Hash)]
enum Sender {
    /// The header in front of ISO-TP frames.
    Framed(Vec<u8>),
    /// The header in front of anything else.
    Unframed(Vec<u8>),
    /// Headers are off, and the adapter numbers the lines.
    Numbered,
}

/// A reply of several lines, as far as it was received.
struct Message {
    /// In bytes.
    length: usize,
    frame_bytes: usize,
    is_vin: bool,
    /// It is, or it also holds, a serial number: nothing of it is kept.
    is_serial: bool,
    /// The number of the last line, from 0; it doesn't start again after 15 as the frames' own
    /// do.
    last: usize,
    /// Characters that may still be kept.
    kept: usize,
    /// The VIN's identifier hasn't come yet.
    is_searching: bool,
    previous: u8,
    /// The VIN so far; `None` once a part is missing, or it is complete.
    characters: Option<Vec<u8>>,
}

impl Message {
    fn new(length: usize, frame_bytes: usize) -> Self {
        Self {
            length,
            frame_bytes,
            is_vin: true,
            is_serial: false,
            last: 0,
            kept: KEPT,
            is_searching: false,
            previous: 0,
            characters: Some(Vec::new()),
        }
    }

    fn is_complete(&self) -> bool {
        self.frame_bytes - 2 + self.last * (self.frame_bytes - 1) >= self.length
    }

    fn expects(&self, number: usize) -> bool {
        !self.is_complete() && (self.last + 1) % 16 == number
    }

    fn move_to(&mut self, number: usize) {
        if !self.expects(number) {
            self.lose_place();
        }
        self.last += 1;
        while self.last % 16 != number {
            self.last += 1;
        }
    }

    /// From here on, nothing says which characters of the VIN come next.
    fn lose_place(&mut self) {
        self.kept = 0;
        self.is_searching = false;
        self.characters = None;
    }

    fn search(&mut self, value: u8) {
        let identifier = [hex_digits(self.previous), hex_digits(value)].concat();
        if is_private(&[UDS_REPLY, &identifier].concat()) {
            self.is_searching = false;
        }
        self.previous = value;
    }

    /// Masks the text in `line` from digit `from` on, except for the first [`KEPT`] characters of
    /// the VIN if it is certain which they are. Returns the VIN if this completes it.
    fn mask(
        &mut self,
        line: &Digits,
        from: usize,
        end: usize,
        stream: &mut [u8],
    ) -> Option<Vec<u8>> {
        // A serial number may as well be a plain number, or digits two to a byte: nothing of it is
        // text then.
        if self.is_serial && !self.is_searching {
            line.mask(stream, from, end, false);
            return None;
        }
        let mut vin = None;
        let mut at = from;
        while at + 1 < end {
            let value = line.byte(at);
            if self.is_searching {
                self.search(value);
            } else if is_character(value) {
                vin = vin.or(self.add_character(value));
                if self.kept > 0 {
                    self.kept -= 1;
                } else {
                    line.set(stream, at, MASK);
                }
            } // else padding, or the number of values
            at += 2;
        }
        if at < end && !self.is_searching && self.kept == 0 {
            line.set_half(stream, at); // cut in the middle of a byte
        }
        vin
    }

    /// Adds the next character of the VIN. Returns the VIN if it was the last one.
    fn add_character(&mut self, character: u8) -> Option<Vec<u8>> {
        let characters = self.characters.as_mut()?;
        characters.push(character);
        if characters.len() == VIN_LENGTH {
            self.characters.take()
        } else {
            None
        }
    }
}

/// Whether a byte can be a character of a VIN, or of other text.
fn is_character(value: u8) -> bool {
    (FIRST_CHARACTER..=LAST_CHARACTER).contains(&value)
}

/// The hex digits of a line, and where they are in the stream.
struct Digits {
    text: Vec<u8>,
    offsets: Vec<usize>,
}

impl Digits {
    fn len(&self) -> usize {
        self.text.len()
    }

    fn byte(&self, at: usize) -> u8 {
        hex_value(&self.text[at..at + 2]).unwrap_or(0) // they are hex digits
    }

    fn set(&self, stream: &mut [u8], at: usize, value: u8) {
        for (i, digit) in hex_digits(value).into_iter().enumerate() {
            stream[self.offsets[at + i]] = digit;
        }
    }

    /// Masks the first digit of a byte whose second one wasn't received.
    fn set_half(&self, stream: &mut [u8], at: usize) {
        stream[self.offsets[at]] = hex_digits(MASK)[0];
    }

    /// Masks the bytes from digit `from` on.
    fn mask(&self, stream: &mut [u8], from: usize, end: usize, only_text: bool) {
        let mut at = from;
        while at + 1 < end {
            if !only_text || is_character(self.byte(at)) {
                self.set(stream, at, MASK);
            }
            at += 2;
        }
        if at < end {
            self.set_half(stream, at);
        }
    }

    /// The bytes before digit `end`, as they are now.
    fn bytes(&self, stream: &[u8], end: usize) -> Vec<u8> {
        let digits: Vec<u8> = self.offsets[..end].iter().map(|&at| stream[at]).collect();
        digits.chunks(2).filter_map(hex_value).collect()
    }

    /// What made the checksum in the last byte; `None` if that isn't one.
    fn checksum(&self, stream: &[u8]) -> Option<fn(&[u8]) -> u8> {
        if self.len() % 2 == 1 {
            return None;
        }
        let end = self.len() - 2;
        let bytes = self.bytes(stream, end);
        let functions: [fn(&[u8]) -> u8; 2] = [sum, crc];
        (functions.into_iter()).find(|function| function(&bytes) == self.byte(end))
    }
}

/// The checksum of ISO 9141 and KWP2000.
pub(super) fn sum(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0, |sum, &byte| sum.wrapping_add(byte))
}

/// The CRC of SAE J1850.
pub(super) fn crc(bytes: &[u8]) -> u8 {
    let crc = bytes.iter().fold(0xFF, |crc, &byte| {
        (0..8).fold(crc ^ byte, |crc: u8, _| {
            let shifted = crc << 1;
            if crc & 0x80 == 0 {
                shifted
            } else {
                shifted ^ 0x1D
            }
        })
    });
    crc ^ 0xFF
}
