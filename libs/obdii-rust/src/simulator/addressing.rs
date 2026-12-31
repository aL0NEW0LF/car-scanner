use super::modules::Module;
use crate::hex::{hex_bytes, is_hex};

pub(super) const TESTER: u8 = 0xF1;

/// The adapter's settings of where requests go and which replies come back, and what they mean
/// for the simulated car's modules. New ones are the adapter's defaults.
#[derive(Debug)]
pub(super) struct Addressing {
    on_29_bit: bool,
    header: u32,
    priority: u32,
    /// `AT CRA` pattern, X = any digit; `None` = automatic.
    receive_filter: Option<String>,
    extended_address: Option<u8>,
    extended_receive_address: u8,
    flow_control: bool,
    /// Mode 1 sends the header and data below; the others are automatic.
    user_flow_control: bool,
    flow_control_header: Option<u32>,
    flow_control_data: Option<Vec<u8>>,
}

impl Addressing {
    pub fn new(on_29_bit: bool) -> Self {
        Self {
            on_29_bit,
            header: if on_29_bit { 0xDB_33F1 } else { 0x7DF },
            priority: 0x18,
            receive_filter: None,
            extended_address: None,
            extended_receive_address: TESTER,
            flow_control: true,
            user_flow_control: false,
            flow_control_header: None,
            flow_control_data: None,
        }
    }

    /// The CAN ID of requests. An 11-bit one takes the last 11 bits of the header.
    fn request_id(&self) -> u32 {
        if self.on_29_bit {
            self.priority << 24 | self.header
        } else {
            self.header & 0x7FF
        }
    }

    /// Requests go to every OBD-II ECU, not to one module.
    pub fn is_functional(&self) -> bool {
        self.request_id() == if self.on_29_bit { 0x18DB_33F1 } else { 0x7DF }
    }

    /// Carries out `command`, an AT command without the AT. False if it is another command, or
    /// can't be done now.
    pub fn set(&mut self, command: &str) -> bool {
        // The hex digits after a name, if there are as many as it takes.
        let number = |name: &str, digits: &[usize]| {
            let text = command.strip_prefix(name)?;
            let right = digits.contains(&text.len()) && is_hex(text);
            u32::from_str_radix(text, 16).ok().filter(|_| right)
        };
        let byte = |name: &str| number(name, &[2]).map(|number| number.to_be_bytes()[3]);

        if let Some(header) = number("SH", &[3, 6, 8]) {
            self.header = header & 0xFF_FFFF;
            if command.len() == "SH18DA10F1".len() {
                self.priority = header >> 24 & 0x1F;
            }
        } else if let Some(priority) = byte("CP") {
            self.priority = u32::from(priority) & 0x1F;
        } else if command == "CRA" || command == "AR" {
            self.receive_filter = None;
        } else if let Some(pattern) = command.strip_prefix("CRA").filter(|pattern| {
            [3, 8].contains(&pattern.len())
                && pattern.bytes().all(|b| b == b'X' || b.is_ascii_hexdigit())
        }) {
            self.receive_filter = Some(pattern.to_owned());
        } else if command == "CEA" {
            self.extended_address = None;
            self.extended_receive_address = TESTER;
        } else if let Some(address) = byte("CEA") {
            self.extended_address = Some(address);
        } else if command == "CFC0" || command == "CFC1" {
            self.flow_control = command == "CFC1";
        } else if let Some(address) = byte("TA") {
            // A v2.1 has no command of its own for this one (AT CER).
            self.extended_receive_address = address;
        } else if let Some(header) = number("FCSH", &[3, 8]) {
            self.flow_control_header = Some(header);
        } else if let Some(data) = command
            .strip_prefix("FCSD")
            .and_then(hex_bytes)
            .filter(|data| (1..=5).contains(&data.len()))
        {
            self.flow_control_data = Some(data);
        } else if command == "FCSM1" {
            // It sends a user-defined frame, so it needs its header and data first.
            if self.flow_control_header.is_none() || self.flow_control_data.is_none() {
                return false;
            }
            self.user_flow_control = true;
        } else if command == "FCSM0" || command == "FCSM2" {
            self.user_flow_control = false;
        } else {
            return false;
        }
        true
    }

    /// The message `module` finds in the frame that carries `request`; `None` if none. That is
    /// another one than `request` when only one of them, the adapter or the module, uses an
    /// extended address.
    pub fn received_by(&self, module: &Module, request: &[u8]) -> Option<Vec<u8>> {
        if module.request_id != self.request_id() && !(module.is_obd_ecu() && self.is_functional())
        {
            return None;
        }
        // A longer request doesn't fit in the frame, and its length isn't a valid one.
        let length = u8::try_from(request.len()).unwrap_or(u8::MAX);
        let frame: Vec<u8> = self
            .extended_address
            .into_iter()
            .chain([length])
            .chain(request.iter().copied())
            .collect();
        let message = match module.extended_address {
            Some(address) if frame[0] != address => return None,
            Some(_) => &frame[1..],
            None => &frame[..],
        };
        let (&length, data) = message.split_first()?;
        if !(1..=7).contains(&length) {
            return None;
        }
        let padded = data.iter().copied().chain([0; 8]);
        Some(padded.take(usize::from(length)).collect())
    }

    /// Whether the receive filters let through `module`'s replies.
    pub fn shows(&self, module: &Module) -> bool {
        let passes_extended = self.extended_address.is_none()
            || (module.extended_address.is_some() && self.extended_receive_address == TESTER);
        let id = id_digits(module.response_id);
        let passes = match &self.receive_filter {
            Some(pattern) => matches_pattern(&id, pattern),
            None if self.on_29_bit => matches_pattern(&id, "18DAF1XX"),
            None => (0x7E8..=0x7EF).contains(&module.response_id),
        };
        passes_extended && passes
    }

    /// Whether `module` gets the message that makes it send the rest of a long reply.
    pub fn flow_control_reaches(&self, module: &Module) -> bool {
        if !self.flow_control {
            return false;
        }
        if self.user_flow_control {
            let start: Vec<u8> = module.extended_address.into_iter().chain([0x30]).collect();
            let data = self.flow_control_data.as_deref().unwrap_or_default();
            return self.flow_control_header == Some(module.request_id) && data.starts_with(&start);
        }
        // Automatic: to the ID that belongs to the reply's in the standard, without an address
        // in front.
        let request_id = if self.on_29_bit {
            let ecu = module.response_id & 0xFF;
            0x18DA_0000 | ecu << 8 | u32::from(TESTER)
        } else {
            module.response_id - 8
        };
        module.extended_address.is_none() && module.request_id == request_id
    }
}

/// `7E8`, or `18DAF110`.
pub(super) fn id_digits(id: u32) -> String {
    format!("{id:03X}")
}

fn matches_pattern(id: &str, pattern: &str) -> bool {
    id.len() == pattern.len()
        && id
            .bytes()
            .zip(pattern.bytes())
            .all(|(digit, wanted)| wanted == b'X' || wanted == digit)
}
