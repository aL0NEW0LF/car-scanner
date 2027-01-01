//! The VIN in a command that was sent, as someone who tries out commands may type it.

use std::collections::BTreeSet;

use super::redaction::{self, KEPT, MASK, VIN_LENGTH, hex_digits, hex_value};

/// Writes of the VIN: UDS identifier F190, and KWP2000 identifier 90. The VIN follows.
const VIN_WRITES: [&[u8]; 2] = [b"2EF190", b"3B90"];

/// Writes of a serial number.
const SERIAL_WRITES: [&[u8]; 2] = [b"2EF18C", b"3B8C"];

/// The complete VIN in `sent`, if there is one.
pub(super) fn find(sent: &[u8]) -> Option<Vec<u8>> {
    let text = Compact::new(sent).text;
    // A command of hex digits only is a request.
    if is_vin(&text) && !text.iter().all(u8::is_ascii_hexdigit) {
        return Some(text);
    }
    let data = &text[write_in(&text, &VIN_WRITES)?..];
    let vin: Vec<u8> = (data.chunks(2).map_while(hex_value))
        .take(VIN_LENGTH)
        .collect();
    is_vin(&vin).then_some(vin)
}

/// There is no I, O or Q in a VIN (ISO 3779).
fn is_vin(text: &[u8]) -> bool {
    let is_allowed =
        |byte: &u8| byte.is_ascii_digit() || (byte.is_ascii_uppercase() && !b"IOQ".contains(byte));
    text.len() == VIN_LENGTH && text.iter().all(is_allowed)
}

/// `sent` with `vins` masked, and whatever a write puts in the place of a VIN or a serial number.
pub(super) fn mask(sent: &[u8], vins: &BTreeSet<Vec<u8>>) -> Vec<u8> {
    let mut stream = sent.to_vec();
    let compact = Compact::new(sent);
    if let Some(at) = write_in(&compact.text, &VIN_WRITES) {
        compact.mask_hex(&mut stream, at + 2 * KEPT);
    }
    if let Some(at) = write_in(&compact.text, &SERIAL_WRITES) {
        compact.mask_hex(&mut stream, at);
    }
    for vin in vins {
        let mut from = 0;
        while let Some(found) = find_in(&compact.text[from..], vin) {
            let at = from + found;
            for &offset in &compact.offsets[at + KEPT..at + VIN_LENGTH] {
                stream[offset] = MASK;
            }
            from = at + VIN_LENGTH;
        }
        redaction::mask(&mut stream, vin);
    }
    stream
}

fn find_in(text: &[u8], part: &[u8]) -> Option<usize> {
    text.windows(part.len()).position(|window| window == part)
}

/// Where the data of one of `writes` starts in `text`; also in OBDLink's
/// "STPX H:7E0, D:2EF190…".
fn write_in(text: &[u8], writes: &[&[u8]]) -> Option<usize> {
    let data = text.windows(2).rposition(|window| window == b"D:");
    let request = data.map_or(0, |at| at + 2);
    let write = (writes.iter()).find(|write| text[request..].starts_with(write))?;
    Some(request + write.len())
}

/// A command in capitals without its spaces, and where its characters are.
struct Compact {
    text: Vec<u8>,
    offsets: Vec<usize>,
}

impl Compact {
    fn new(sent: &[u8]) -> Self {
        let (offsets, text) = (sent.iter().enumerate())
            .filter(|(_, byte)| !byte.is_ascii_whitespace())
            .map(|(at, byte)| (at, byte.to_ascii_uppercase()))
            .unzip();
        Self { text, offsets }
    }

    /// Masks the hex digits from `from` on.
    fn mask_hex(&self, stream: &mut [u8], from: usize) {
        let digits = hex_digits(MASK);
        let text = self.text.iter().zip(&self.offsets).skip(from);
        for (i, (_, &offset)) in text
            .take_while(|(byte, _)| byte.is_ascii_hexdigit())
            .enumerate()
        {
            stream[offset] = digits[i % 2];
        }
    }
}
