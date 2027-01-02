//! Typed commands that clear fault codes, and what the car said to them. A port of the Android app's
//! `ClearingCommand.kt` and `clearFromReply`.

use super::plain;

/// OBD-II: the codes of the emissions computers, which the page with the fault codes shows.
const CLEAR_OBD_CODES: u8 = 0x04;

/// A command that cleared fault codes, or may have: those read before it no longer describe the car.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandClear {
    /// 04, or 14, which clears those of the modules that it is sent to, the engine's maybe among them.
    service: u8,
    pub is_confirmed: bool,
    /// False if some of the car's computers confirmed it, but not all that keep fault codes.
    pub is_everywhere: bool,
}

impl CommandClear {
    fn unconfirmed(service: u8) -> Self {
        Self {
            service,
            is_confirmed: false,
            is_everywhere: true,
        }
    }

    /// Whether the codes of the page with the fault codes are gone, for some computers at least.
    pub fn cleared_obd_codes(&self) -> bool {
        self.is_confirmed && self.service == CLEAR_OBD_CODES
    }
}

/// A command that asks the car to clear fault codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClearingCommand {
    pub service: u8,
    /// Whether the adapter's reply can prove that the car did it.
    pub reply_confirms: bool,
}

impl ClearingCommand {
    /// `None` if `command` carries no clear.
    pub fn of(command: &str) -> Option<Self> {
        let sent = plain(command);
        // The reply is the car's, in the same frames for both. OBDLink's "STPX H:7DF, D:04, R:1" comes in
        // any order. With a length (L:) instead of the data (D:), the adapter asks for the data, which is
        // then typed as a command of its own.
        let answered = clear_at_start(&sent).or_else(|| {
            let options = sent.strip_prefix("STPX")?;
            options
                .match_indices("D:")
                .find_map(|(at, _)| clear_at_start(&options[at + 2..]))
        });
        if let Some(service) = answered {
            return Some(Self {
                service,
                reply_confirms: true,
            });
        }
        let service = for_later(&sent)?;
        Some(Self {
            service,
            reply_confirms: false,
        })
    }

    pub fn unconfirmed(self) -> CommandClear {
        CommandClear::unconfirmed(self.service)
    }
}

/// The clear in a message that the adapter sends later, or to open a connection.
fn for_later(sent: &str) -> Option<u8> {
    // Keep-alive.
    if let Some(message) = sent.strip_prefix("ATWM") {
        return clear_at_start(without_header(message)?);
    }
    // "STIFI 25, 25, C133F18166"
    if let Some(options) = sent.strip_prefix("STIFI") {
        return clear_at_start(without_header(options.splitn(3, ',').nth(2)?)?);
    }
    // "STPPMA 250, 7DF, 3E00", repeated. The manual doesn't say whether the length belongs in the data:
    // 0104 may be a read of PID 04 or a clear.
    if let Some(options) = sent.strip_prefix("STPPMA") {
        return maybe_raw_clear(options.splitn(3, ',').nth(2)?);
    }
    // Flow control, sent as it is during a long reply.
    maybe_raw_clear(sent.strip_prefix("ATFCSD")?)
}

fn clear_at_start(data: &str) -> Option<u8> {
    match data.get(..2)? {
        "04" => Some(CLEAR_OBD_CODES),
        "14" => Some(0x14),
        _ => None,
    }
}

/// Maybe with the length in front that CAN frames have: `0104`, `0414FFFFFF`.
fn maybe_raw_clear(data: &str) -> Option<u8> {
    match data.get(..4) {
        Some("0104") => Some(CLEAR_OBD_CODES),
        Some("0314" | "0414" | "0514") => Some(0x14),
        _ => clear_at_start(data),
    }
}

/// A message for a K-line or J1850 bus without its header: 3 bytes, or 4 if the second digit is 0, as the
/// length then has a byte of its own.
fn without_header(message: &str) -> Option<&str> {
    let digits = if message.get(1..2)? == "0" { 8 } else { 6 };
    message.get(digits..)
}

/// What the adapter's `lines` say about clearing codes with `service`; `None` if none were cleared. The
/// `ecus` keep OBD-II fault codes: each has to confirm a 04 itself.
pub fn clear_from_reply(service: u8, lines: &[String], ecus: &[String]) -> Option<CommandClear> {
    let lines: Vec<String> = lines
        .iter()
        .flat_map(|line| line.lines())
        .map(|line| plain(line).to_ascii_uppercase())
        .filter(|line| !line.is_empty())
        .collect();
    let positive = format!("{:02X}", service + 0x40);
    let refusal = format!("7F{service:02X}");
    let is_confirmation =
        |line: &str| reply_data(line).is_some_and(|data| data.starts_with(&positive));
    // 78 only asks to wait for the real answer.
    let is_refusal = |line: &str| {
        let code = reply_data(line).and_then(|data| data.strip_prefix(&*refusal));
        code.is_some_and(|code| !code.starts_with("78"))
    };
    let all_among = |lines: &[&String]| {
        service != CLEAR_OBD_CODES
            || ecus
                .iter()
                .all(|ecu| lines.iter().any(|line| reply_address(line) == ecu))
    };
    let confirmations: Vec<&String> = lines.iter().filter(|line| is_confirmation(line)).collect();
    if !confirmations.is_empty() {
        // The codes read before are out of date as soon as one ECU cleared its own, but the others' may
        // still be there.
        let is_everywhere = !lines.iter().any(|line| is_refusal(line)) && all_among(&confirmations);
        return Some(CommandClear {
            service,
            is_confirmed: true,
            is_everywhere,
        });
    }
    // The adapter didn't understand the command, so the car never got it.
    if lines == ["?"] {
        return None;
    }
    let all: Vec<&String> = lines.iter().collect();
    // One that said nothing may have done it.
    if !lines.is_empty() && lines.iter().all(|line| is_refusal(line)) && all_among(&all) {
        return None;
    }
    // An error, or NO DATA: the ECU may have done it and answered too late, or not at all.
    Some(CommandClear::unconfirmed(service))
}

/// The bytes that an ECU sent in `line`, without the header, length and checksum that the adapter shows
/// around them; `None` if there are none. Only for replies of one frame, as these all are.
fn reply_data(line: &str) -> Option<&str> {
    if !line.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    if line.len() % 2 == 1 {
        // CAN, 11-bit header, then maybe an address (BMW): F1, which can't be a length.
        let after = |digits| line.get(digits..).and_then(single_frame);
        return after(3).or_else(|| after(5));
    }
    if line.starts_with("18DA") || has_makers_can_header(line) {
        return single_frame(line.get(8..)?); // CAN, 29-bit header
    }
    if line.len() >= 10 {
        return Some(&line[6..line.len() - 2]); // K-line and J1850: 3 bytes of header, a checksum
    }
    Some(line) // an adapter that can't show headers
}

/// Whether `line` starts with a 29-bit CAN header that isn't the standard's: some makers have their own,
/// such as 17FE007B. It looks like the header and data of a K-line reply, but a length follows that fits
/// the rest.
fn has_makers_can_header(line: &str) -> bool {
    let Some(data) = line.get(8..).and_then(single_frame) else {
        return false;
    };
    let length = usize::from_str_radix(&line[8..10], 16).unwrap_or_default();
    let is_unpadded = line.len() == 10 + data.len();
    data.len() == length * 2
        && (is_unpadded || line.len() == 24)
        && ["44", "54", "7F04", "7F14"]
            .iter()
            .any(|answer| data.starts_with(answer))
}

/// The address of the ECU that sent `line`, as the library writes it; empty if it isn't shown.
fn reply_address(line: &str) -> &str {
    let digits = if line.len() % 2 == 1 {
        0..3
    } else if line.starts_with("18DA") || has_makers_can_header(line) {
        0..8
    } else if line.len() >= 10 {
        4..6
    } else {
        0..0
    };
    line.get(digits).unwrap_or_default()
}

/// What follows the length byte of a CAN frame; the rest is padding.
fn single_frame(frame: &str) -> Option<&str> {
    let length = usize::from_str_radix(frame.get(..2)?, 16).ok()?;
    let data = &frame[2..];
    (1..=7)
        .contains(&length)
        .then(|| &data[..data.len().min(length * 2)])
}

#[cfg(test)]
mod tests {
    use super::{ClearingCommand, clear_from_reply};

    #[test]
    fn finds_the_clear_in_every_command_that_can_carry_one() {
        let clears_obd = [
            // The digit after the request is how many replies the adapter waits for.
            "04",
            "041",
            "0 4",
            "STPXD:04",
            "STPXH:7DF,D:04,R:1",
            "STPXD:04,H:7DF",
            "STPXH:686AF1,D:04,T:50,R:0",
            "STPXH:7E0,X:F1,D:04",
            // The last one has the length in a byte of its own.
            "ATWMC133F104",
            "ATWM686AF104",
            "ATWM8033F10104",
            "STIFI25,25,C133F104E9",
            "STPPMA250,7DF,04",
            "STPPMA250,7DF,0104",
            "ATFCSD0104",
        ];
        let clears_modules = [
            "14FFFFFF",
            "14FFFFFF1",
            "14FF00",
            "STPXH:7E0,D:14FFFFFF",
            "STPXD:14FF00,H:8410F1",
            "ATWM8310F114FF00",
            "STIFI25,25,8310F114FF0097",
            "STPPMA2000,7E0,14FFFFFF",
            "STPPMA2000,7E0,0414FFFFFF",
            "ATFCSD0414FFFFFF",
        ];
        let service = |command: &str| ClearingCommand::of(command).map(|clear| clear.service);
        for command in clears_obd {
            assert_eq!(service(command), Some(0x04), "{command}");
        }
        for command in clears_modules {
            assert_eq!(service(command), Some(0x14), "{command}");
        }

        let others = [
            "",
            "0",
            "03",
            "0104",
            "0114",
            "0204001",
            "220414",
            "190214",
            "ATRV",
            "ATST14",
            "ATSH714",
            "ATCRA414",
            "ATCEA14",
            "ATSW04",
            "STI",
            "STP14",
            "STPTO14",
            "STPXH:7E0,D:0104",
            "STPXH:7E0,D:0114",
            "STPXH:714,D:03",
            "STPXH:04,D:03,T:14",
            "STPXD:03,X:04,R:14",
            "STPXH:7E0,D:220414",
            "STPXH:7E0,D:",
            // The adapter then asks for the data, typed as the next command.
            "STPXH:7DF,L:04",
            "STPXL:14,R:1",
            "ATWM686AF10104",
            "ATWM1404F13E",
            "ATWM8014F1013E",
            "ATWM",
            "STIFI25,25,C133F18166",
            "STIFI04,14,C133F18166",
            "STIFI",
            "STPPMA2000,7E0,3E00",
            "STPPMA2000,7E0,023E00",
            "STPPMA14,414,0114",
            "STPPMC",
            "STPPMD14",
            "ATFCSD300000",
            "ATFCSD300104",
            "ATFCSH714",
            "é04",
            "STPXD:é04",
        ];
        for command in others {
            assert_eq!(service(command), None, "{command}");
        }
    }

    /// Whether the codes were cleared for sure; `None` if they weren't.
    fn outcome(service: u8, reply: &str) -> Option<bool> {
        let clear = clear_from_reply(service, &[reply.to_owned()], &[]);
        clear.map(|clear| clear.is_confirmed)
    }

    #[test]
    fn reads_the_reply_on_every_bus() {
        let cleared = [
            "7E80144",
            "7E8 01 44",
            "7E8 01 44 AA AA AA AA AA AA", // CAN, 11-bit
            "18DAF1100144",
            "18 DA F1 10 01 44 00 00 00 00 00 00", // 29-bit
            "17FE007B0144",
            "17 FE 00 7B 01 44 55 55 55 55 55 55", // 29-bit, the maker's own header
            "612F10144",                           // with an address after the header
            "486B10440D",
            "83 F1 11 44 C9",       // J1850 or ISO 9141, KWP2000
            "44",                   // without headers
            "7E8037F0478\n7E80144", // after "response pending"
            "7E80144\n7E9037F0411", // one ECU did, another one didn't
        ];
        for reply in cleared {
            assert_eq!(outcome(0x04, reply), Some(true), "{reply}");
        }
        let refused = [
            "7E8037F0422",
            "7E8 03 7F 04 22 44 44 44 44",
            "18DAF110037F0422",
            "486B107F04220D",
            "7F0422",
            "7E8037F0422\n7E9037F0411",
            "?", // the adapter's: the car never got it
        ];
        for reply in refused {
            assert_eq!(outcome(0x04, reply), None, "{reply}");
        }
        let unknown = [
            "",
            "NO DATA",
            "CAN ERROR",
            "7E8037F0478",
            "7E8037F0422\nBUFFER FULL",
            "7E803410C1A",
            "44A037F0478",
            "7E8",
            "7",
            "18DAF110",
            "é",
        ];
        for reply in unknown {
            assert_eq!(outcome(0x04, reply), Some(false), "{reply}");
        }

        assert_eq!(outcome(0x14, "7E90154"), Some(true));
        // The reply address starts with 54, which isn't the positive answer.
        assert_eq!(outcome(0x14, "54A037F1422"), None);
        for reply in [
            "17FE007B037F1422",
            "17FE0054037F1422AAAAAAAA",
            "612F1037F1422",
        ] {
            assert_eq!(outcome(0x14, reply), None, "{reply}");
        }
        // K-line, though its data could be a length.
        assert_eq!(outcome(0x14, "82F1105401D8"), Some(true));
    }

    #[test]
    fn every_computer_with_codes_has_to_confirm_it() {
        let ecus = ["7E8".to_owned(), "7E9".to_owned()];
        let clear = |reply: &str| clear_from_reply(0x04, &[reply.to_owned()], &ecus);
        assert!(clear("7E80144\n7E90144").unwrap().is_everywhere);
        for reply in ["7E80144", "7E80144\n7E9037F0411"] {
            let clear = clear(reply).unwrap();
            assert!(clear.is_confirmed && !clear.is_everywhere, "{reply}");
        }
        // The one that said nothing may have done it.
        assert!(!clear("7E8037F0422").unwrap().is_confirmed);
        assert_eq!(clear("7E8037F0422\n7E9037F0411"), None);
        // A 14 goes to the modules that it is sent to.
        let module = clear_from_reply(0x14, &["7E90154".to_owned()], &ecus);
        assert!(module.unwrap().is_everywhere);
    }
}
