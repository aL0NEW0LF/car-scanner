//! Where a command's header and addresses point, as the OBDb's schema defines them.

use super::SignalCommand;
use crate::ModuleAddress;

/// The first two digits of a 29-bit ID if the file has no others.
const PRIORITY: u32 = 0x18;

/// BMW's and MINI's ID for requests to every module, and the start of the IDs that they reply from:
/// 612 for module 12.
const BMW_REQUEST: u32 = 0x6F1;
const BMW_REPLIES: u32 = 0x600;

/// On 11-bit CAN, the car's urgent messages (brakes, airbags, engine torque) have the lowest IDs. No
/// module is known to take requests down there (GM's start at 241), and none of those messages must be
/// imitated.
const FIRST_REQUEST: u32 = 0x200;

/// Toyota's ID for requests to body modules, behind extended addresses.
const TOYOTA_REQUEST: u32 = 0x750;

/// What a reply has room for without flow control, which the extended addresses 01 to 07 don't get.
const SHORT_REPLY: u64 = 6;

/// `None` if they don't name one module.
pub(super) fn of(command: &SignalCommand) -> Option<ModuleAddress> {
    let is_for = |protocol| command.protocol.as_deref().is_none_or(|it| it == protocol);
    let address = match command.header.len() {
        3 if is_for("15765-4-11bit") => address_11_bit(command),
        4 if is_for("15765-4-29bit") => address_29_bit(command),
        _ => None,
    };
    address.filter(|address| address.request() != address.response())
}

fn address_11_bit(command: &SignalCommand) -> Option<ModuleAddress> {
    let request = hex(&command.header)?;
    let extended = optional_byte(command.extended_address.as_deref())?;
    let response = match (command.receive_address.as_deref(), extended) {
        (Some(address), _) => hex(address)?,
        (None, Some(module)) if request == BMW_REQUEST => BMW_REPLIES + u32::from(module),
        // Otherwise only the pairs of ISO 15765-4 are known: 7E0 and 7E8…
        (None, None) if (0x7E0..=0x7E7).contains(&request) => request + 8,
        _ => return None,
    };
    if request < FIRST_REQUEST {
        return None;
    }
    let Some(extended) = extended else {
        return ModuleAddress::new(request, response);
    };
    // The client refuses the short requests of OBD-II here: modules that read them in another way could
    // take some for a write.
    if command.service == 0x01 {
        return None;
    }
    let end = command.signals.iter().map(|signal| signal.end_bit()).max();
    let length = command.request().len() as u64 + end.unwrap_or(0).div_ceil(8);
    if (0x01..=0x07).contains(&extended) && length > SHORT_REPLY {
        return None;
    }
    // Toyota's modules put their own address in front of replies, also where the file doesn't say so: the
    // replies that the OBDb recorded show it.
    let usual = if request == TOYOTA_REQUEST {
        extended
    } else {
        ModuleAddress::TESTER
    };
    let reply = optional_byte(command.tester_address.as_deref())?.unwrap_or(usual);
    ModuleAddress::extended(request, response, extended, reply)
}

/// The ID is the priority, the 4 digits of the header and the address of the tester: `18 DA10 F1`.
fn address_29_bit(command: &SignalCommand) -> Option<ModuleAddress> {
    if command.extended_address.is_some() {
        return None;
    }
    let header = hex(&command.header)?;
    let priority = match &command.priority {
        Some(digits) => Some(hex(digits).filter(|&bits| bits <= 0x1F)?),
        None => None,
    };
    let tester = optional_byte(command.tester_address.as_deref())?;
    let [.., format, ecu] = header.to_be_bytes();
    let is_normal_fixed = format == 0xDA;
    // IDs of other kinds have their own addresses for testers: none can be assumed. Those of groups of
    // modules (DB) aren't a `ModuleAddress`.
    if !is_normal_fixed && tester.is_none() {
        return None;
    }
    let id = |low: u32| priority.unwrap_or(PRIORITY) << 24 | low;
    let normal_fixed_reply = |ecu: u32| id(0xDA_0000 | u32::from(ModuleAddress::TESTER) << 8 | ecu);
    let response = match command.receive_address.as_deref() {
        // The standard swaps the two addresses, at its own priority. GM's modules, at 14, reply in other
        // ways.
        None if is_normal_fixed && priority.unwrap_or(PRIORITY) == PRIORITY => {
            normal_fixed_reply(ecu.into())
        }
        None => return None,
        Some(address) => {
            let end = hex(address)?;
            match address.len() {
                ..=2 if is_normal_fixed => normal_fixed_reply(end),
                3..=6 if is_normal_fixed || priority.is_some() => id(end),
                ..=6 => return None,
                _ => end,
            }
        }
    };
    let request = id(header << 8 | u32::from(tester.unwrap_or(ModuleAddress::TESTER)));
    // An 11-bit pair can't come from here: lower IDs are the car's urgent messages.
    if request < 0x1000_0000 {
        return None;
    }
    ModuleAddress::new(request, response)
}

/// The number that `digits` stand for; `None` if they are anything else. `from_str_radix` takes a sign
/// too.
pub(super) fn hex(digits: &str) -> Option<u32> {
    let is_hex = digits.bytes().all(|byte| byte.is_ascii_hexdigit());
    u32::from_str_radix(digits, 16).ok().filter(|_| is_hex)
}

/// The byte that isn't there is fine; one that can't be read isn't.
#[expect(
    clippy::option_option,
    reason = "missing and unreadable aren't the same"
)]
fn optional_byte(digits: Option<&str>) -> Option<Option<u8>> {
    match digits {
        None => Some(None),
        Some(digits) => Some(Some(u8::try_from(hex(digits)?).ok()?)),
    }
}
