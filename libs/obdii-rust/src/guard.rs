//! The write guard: which requests and commands can change something in the car, and which
//! adapter settings would hide that from it.
//!
//! A mistake here is a security issue (see `SECURITY.md`). The same rules are in Kotlin, in
//! `ObdClient.kt`: when one side changes, change the other.

use crate::hex::{hex_bytes, is_hex};

/// Services that change the car's state.
///
/// OBD's clear codes (04) and on-board tests (08). In UDS and KWP2000: ECU reset (11), clear
/// codes (14), security access (27), communication control (28), write data (2E, 3B), I/O control
/// (2F, 30), routines (31, 32, 38, 39), downloads, uploads and file transfer (34 to 38), write
/// memory (3D), code settings (85), the speed of the bus (87). Authentication (29) gives and
/// takes rights, as security access does. After response on event (86), a module sends messages
/// on its own. A secured request (84) carries another one, encrypted: nobody can tell what it
/// does. In GM's own set, which shares most of these numbers: programming mode (A5) and device
/// control (AE), which moves actuators.
const WRITE_SERVICES: [u8; 26] = [
    0x04, 0x08, 0x11, 0x14, 0x27, 0x28, 0x29, 0x2E, 0x2F, 0x30, 0x31, 0x32, 0x34, 0x35, 0x36, 0x37,
    0x38, 0x39, 0x3B, 0x3D, 0x84, 0x85, 0x86, 0x87, 0xA5, 0xAE,
];

/// The other services with a known meaning, which don't change the car's state.
///
/// OBD's (01 to 0A), diagnostic sessions (10, but for the programming one), fault codes (12, 13,
/// 17 to 19), reads by identifier or address (1A, 21 to 24, 2A, and 2C, which makes an identifier
/// for others), results of routines (33, 3A), and starting, keeping, timing and ending a
/// connection (20, 3E, 81 to 83). GM's own: programming state (A2), fault codes (A9) and data by
/// packet (AA).
const READ_SERVICES: [u8; 31] = [
    0x01, 0x02, 0x03, 0x05, 0x06, 0x07, 0x09, 0x0A, 0x10, 0x12, 0x13, 0x17, 0x18, 0x19, 0x1A, 0x20,
    0x21, 0x22, 0x23, 0x24, 0x2A, 0x2C, 0x33, 0x3A, 0x3E, 0x81, 0x82, 0x83, 0xA2, 0xA9, 0xAA,
];

/// Adapter commands that carry a message for the car: the keep-alive message, flow control data,
/// and OBDLink's commands to send any message once, repeatedly, or to open a K-line connection.
/// They count as writes whatever the message, unless it is [flow control](is_flow_control).
const TRANSMIT_COMMANDS: [&str; 5] = ["ATWM", "ATFCSD", "STPX", "STPPMA", "STIFI"];

/// A typed command the way adapters read it: spaces and case don't matter.
pub(crate) fn normalise(text: &str) -> String {
    let text: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    text.to_ascii_uppercase()
}

/// Whether `request`, as bytes, changes the car's state.
pub(crate) fn is_write_request(request: &[u8]) -> bool {
    match *request {
        [] => false,
        // The programming session is 02 in UDS, where bit 80 only asks the ECU not to confirm it,
        // and 85 in KWP2000.
        [0x10, 0x02 | 0x82 | 0x85, ..] => true,
        [service, ..] => WRITE_SERVICES.contains(&service),
    }
}

/// Whether `command`, [normalised](normalise), changes the car's state.
pub(crate) fn is_write(command: &str) -> bool {
    if starts_with_any(command, &TRANSMIT_COMMANDS) {
        return !is_flow_control(command);
    }
    is_write_request(&typed_request(command))
}

/// Whether nobody can tell if `command`, [normalised](normalise), changes the car's state.
pub(crate) fn is_unknown(command: &str) -> bool {
    if command.is_empty() || is_write(command) {
        return false;
    }
    if !is_hex(command) {
        return !starts_with_any(command, &["AT", "ST"]);
    }
    // The adapter doesn't send a single digit.
    typed_request(command)
        .first()
        .is_some_and(|service| !READ_SERVICES.contains(service))
}

/// Why `command`, [normalised](normalise), must not be sent even if writes are allowed.
pub(crate) fn refusal(command: &str) -> Option<&'static str> {
    if command.is_empty() {
        Some("it is empty")
    } else if !command.bytes().all(|byte| byte.is_ascii_graphic()) {
        // Adapters skip control characters, so one inside a command would hide it from the guard.
        Some("commands only have plain ASCII characters")
    } else if ends_the_session(command) {
        Some("it changes adapter settings that this client relies on; reconnect instead")
    } else if hides_writes(command) {
        Some("after it, a harmless request could change something in the car")
    } else {
        None
    }
}

/// The bytes that the adapter sends for a typed command, none if it isn't a request. A last
/// single digit is how many replies the adapter waits for.
fn typed_request(command: &str) -> Vec<u8> {
    if !is_hex(command) {
        return vec![];
    }
    hex_bytes(&command[..command.len() / 2 * 2]).unwrap_or_default()
}

/// Whether the data of `ATFCSD` really is flow control (it starts with 3), alone or behind an
/// extended address. Not behind 01 to 07, for the same reason as in [`hides_writes`].
fn is_flow_control(command: &str) -> bool {
    let Some(data) = command.strip_prefix("ATFCSD") else {
        return false;
    };
    let behind_an_address = || {
        let (address, data) = data.split_at_checked(2)?;
        let address = u8::from_str_radix(address, 16)
            .ok()
            .filter(|_| is_hex(address))?;
        Some(!(0x01..=0x07).contains(&address) && data.starts_with('3'))
    };
    data.starts_with('3') || behind_an_address().unwrap_or(false)
}

/// Adapter commands that would break the client's assumptions about the adapter.
///
/// After `ATD1`, a CAN frame's length comes before its data. `ATLP` and `STSLEEP` switch the
/// adapter off. `ATBRD`, `STBR` and `STSBR` change the speed at which it talks to its own
/// Bluetooth or Wi-Fi chip. The rest is another protocol, or another speed for it: replies are
/// read as those of the one that was found when connecting. OBDLink's `STPR`, `STPRS` and
/// `STPBRR` only report it.
fn ends_the_session(command: &str) -> bool {
    const COMMANDS: [&str; 7] = ["ATZ", "ATWS", "ATD", "ATD1", "ATH0", "ATR0", "ATLP"];
    const PREFIXES: [&str; 8] = [
        "ATSP", "ATTP", "ATPP", "ATBRD", "STBR", "STSBR", "STSLEEP", "ATIB",
    ];
    let sets_protocol = |rest: &str| rest.starts_with(|c: char| c.is_ascii_digit());
    let sets_speed = |rest: &str| !rest.is_empty() && !rest.starts_with('R');
    COMMANDS.contains(&command)
        || starts_with_any(command, &PREFIXES)
        || command.strip_prefix("STP").is_some_and(sets_protocol)
        || command.strip_prefix("STPBR").is_some_and(sets_speed)
}

/// Adapter settings after which the guard would misread requests.
///
/// Several commands on one line (`STBC`), raw frames or J1939 (`ATCAF0`, the protocols A to C,
/// OBDLink's presets for them), new defaults, which can turn those on (`ATPP` and a number), and
/// the CAN extended addresses 01 to 07.
///
/// The adapter sends such an address in front of the request's length. A module that uses none
/// takes it for the length, and the length for the service: any request of four bytes becomes 04,
/// clear codes. To such a module, the other addresses are no length, or (10 to 1F) that of a long
/// message, which never gets complete. The same goes for an address in OBDLink's pairs for flow
/// control: behind 01 to 07, the flow control becomes 30, I/O control.
fn hides_writes(command: &str) -> bool {
    /// OBDLink's presets without the zeros in front: raw frames, J1939, single-wire CAN.
    const RAW_PRESETS: [&str; 8] = ["21", "31", "32", "4", "51", "52", "61", "62"];

    if command == "ATCAF0" || command.starts_with("STBC") {
        return true;
    }
    if let Some(protocol) = strip_any(command, &["ATSP", "ATTP"]) {
        // A in front, or behind, stands for an automatic search.
        let is_raw = |protocol: &str| matches!(protocol, "A" | "B" | "C");
        let without_suffix = protocol.strip_suffix('A').unwrap_or(protocol);
        return [protocol, without_suffix]
            .iter()
            .any(|protocol| is_raw(protocol) || protocol.strip_prefix('A').is_some_and(is_raw));
    }
    if let Some(number) = command.strip_prefix("ATPP") {
        return number.starts_with(|c: char| c.is_ascii_hexdigit());
    }
    if let Some(pair) = strip_any(command, &["STCAFCP", "STCFCPA"]) {
        // The ID has 3 or 8 digits, then comes the address, then perhaps more behind a comma.
        let id_and_address = pair.split(',').next().unwrap_or_default();
        return [3, 8].iter().any(|&digits| {
            id_and_address
                .split_at_checked(digits)
                .is_some_and(|(id, address)| is_hex(id) && is_length(address))
        });
    }
    if let Some(address) = command.strip_prefix("ATCEA") {
        return is_length(address);
    }
    if let Some(format) = command.strip_prefix("STCAF") {
        let address = strip_any(format.trim_start_matches('0'), &["1", "2"]);
        return address
            .is_some_and(|address| is_length(address.strip_prefix(',').unwrap_or(address)));
    }
    command
        .strip_prefix("STP")
        .is_some_and(|preset| starts_with_any(preset.trim_start_matches('0'), &RAW_PRESETS))
}

/// Whether a module that uses no extended addresses takes `address` for the length of a message in
/// one frame: 01 to 07, however many zeros it is written with.
fn is_length(address: &str) -> bool {
    matches!(address.trim_start_matches('0').as_bytes(), [b'1'..=b'7'])
}

fn starts_with_any(text: &str, prefixes: &[&str]) -> bool {
    prefixes.iter().any(|prefix| text.starts_with(prefix))
}

fn strip_any<'a>(text: &'a str, prefixes: &[&str]) -> Option<&'a str> {
    prefixes.iter().find_map(|prefix| text.strip_prefix(prefix))
}
