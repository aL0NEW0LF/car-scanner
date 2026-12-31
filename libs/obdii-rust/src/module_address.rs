use std::fmt;

use crate::frame_parser::Bus;
use crate::guard::is_write_request;

const FUNCTIONAL_ID: u32 = 0x7DF;
const LAST_11_BIT: u32 = 0x7FF;
const FIRST_29_BIT: u32 = 0x1000_0000;
const LAST_29_BIT: u32 = 0x1FFF_FFFF;

/// In 29-bit IDs, `xxDBxxxx` goes to a group of ECUs and `xxDAxxxx` to one.
const FUNCTIONAL_FORMAT: u32 = 0xDB;

/// What fits in one frame behind an extended address and the length: adapters don't split
/// requests.
const MAX_EXTENDED_REQUEST: usize = 6;

/// Clear to send, no block limit, no gap.
const CLEAR_TO_SEND: [u8; 3] = [0x30, 0x00, 0x00];

/// Where one control module is: the CAN identifier that requests are sent to, and the one that its
/// replies come from.
///
/// For example, the engine is at `7E0` / `7E8` on an 11-bit CAN bus, and usually at `18DA10F1` /
/// `18DAF110` on a 29-bit one (see [`normal_fixed`](Self::normal_fixed)). Other modules are where
/// the manufacturer put them. A car's OBD connector gives access to one kind of bus: see
/// [`ObdClient::can_reach`](crate::ObdClient::can_reach).
///
/// ```
/// use obdii::ModuleAddress;
///
/// const ABS: ModuleAddress = ModuleAddress::new(0x760, 0x768).unwrap();
/// assert_eq!(ABS.to_string(), "760/768");
/// ```
///
/// Some cars, BMWs for example, put the module's address in the first data byte of each frame
/// instead (ISO 15765-2's extended addressing): every request goes to `6F1`, and the byte says for
/// which module. See [`extended`](Self::extended).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ModuleAddress {
    request: u32,
    response: u32,
    extended: Option<Extended>,
}

/// The first data bytes of requests and of replies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct Extended {
    address: u8,
    reply_address: u8,
}

impl ModuleAddress {
    /// The scan tool's address in the standards.
    pub const TESTER: u8 = 0xF1;

    /// The engine on 11-bit CAN, where the standard for OBD-II (ISO 15765-4) puts it.
    pub const ENGINE: Self = Self::pair(0x7E0, 0x7E8);

    /// The 8 pairs that ISO 15765-4 reserves on 11-bit CAN, 7E0 / 7E8 to 7E7 / 7EF. Which module
    /// is at each one, after the engine, depends on the car.
    pub const OBD_ECUS: [Self; 8] = [
        Self::ENGINE,
        Self::pair(0x7E1, 0x7E9),
        Self::pair(0x7E2, 0x7EA),
        Self::pair(0x7E3, 0x7EB),
        Self::pair(0x7E4, 0x7EC),
        Self::pair(0x7E5, 0x7ED),
        Self::pair(0x7E6, 0x7EE),
        Self::pair(0x7E7, 0x7EF),
    ];

    /// A module at a pair of identifiers.
    ///
    /// `None` if there can't be one: 11-bit identifiers go up to 7FF, 29-bit ones from 10000000 to
    /// 1FFFFFFF (those below are left to the car's urgent messages), a pair has two of the same
    /// kind, and requests to 7DF or `xxDBxxxx` go to several ECUs.
    pub const fn new(request: u32, response: u32) -> Option<Self> {
        let is_possible = if request <= LAST_11_BIT {
            response <= LAST_11_BIT && request != FUNCTIONAL_ID
        } else {
            FIRST_29_BIT <= request
                && request <= LAST_29_BIT
                && FIRST_29_BIT <= response
                && response <= LAST_29_BIT
                && (request >> 16) & 0xFF != FUNCTIONAL_FORMAT
        };
        if is_possible {
            Some(Self::pair(request, response))
        } else {
            None
        }
    }

    /// A module behind an extended `address`, which is the first data byte of its requests.
    /// `reply_address` is that of its replies: whom they are for, usually [`TESTER`](Self::TESTER).
    ///
    /// `None` for the same identifiers as in [`new`](Self::new), and for 29-bit ones.
    pub const fn extended(
        request: u32,
        response: u32,
        address: u8,
        reply_address: u8,
    ) -> Option<Self> {
        match Self::new(request, response) {
            Some(pair) if request <= LAST_11_BIT => Some(Self {
                extended: Some(Extended {
                    address,
                    reply_address,
                }),
                ..pair
            }),
            _ => None,
        }
    }

    /// The module at address `ecu` on a 29-bit CAN bus, with the identifiers that ISO 15765-4
    /// uses there for OBD-II, and many makers for their other modules: `18DA<ecu>F1` and
    /// `18DAF1<ecu>`.
    pub const fn normal_fixed(ecu: u8) -> Self {
        let (ecu, tester) = (ecu as u32, Self::TESTER as u32);
        Self::pair(
            0x18DA_0000 | ecu << 8 | tester,
            0x18DA_0000 | tester << 8 | ecu,
        )
    }

    const fn pair(request: u32, response: u32) -> Self {
        Self {
            request,
            response,
            extended: None,
        }
    }

    /// The CAN identifier of requests to the module.
    pub const fn request(self) -> u32 {
        self.request
    }

    /// The CAN identifier of its replies.
    pub const fn response(self) -> u32 {
        self.response
    }

    /// The first data byte of requests: which of the modules listening to
    /// [`request`](Self::request) is meant.
    pub fn extended_address(self) -> Option<u8> {
        self.extended.map(|extended| extended.address)
    }

    /// The first data byte of replies.
    pub fn extended_reply_address(self) -> Option<u8> {
        self.extended.map(|extended| extended.reply_address)
    }

    pub(crate) fn bus(self) -> Bus {
        if self.request <= LAST_11_BIT {
            Bus::Can11
        } else {
            Bus::Can29
        }
    }

    /// Whether the adapter's automatic flow control finds the module. ISO 15765-4 pairs each 11-bit
    /// reply ID with the request ID 8 below it, and 29-bit ones swap the two addresses in them.
    /// Others need flow control set up by hand.
    pub(crate) fn is_standard_pair(self) -> bool {
        match self.bus() {
            _ if self.extended.is_some() => false,
            Bus::Can11 => self.response == self.request + 8,
            _ => self == Self::normal_fixed(self.request.to_be_bytes()[2]),
        }
    }

    /// Neither the adapter's automatic flow control nor the plain commands for a pair will do.
    pub(crate) fn needs_own_flow_control(self) -> bool {
        !self.is_standard_pair() && (self.extended.is_some() || self.bus() == Bus::Can29)
    }

    pub(crate) fn request_hex(self) -> String {
        self.hex(self.request)
    }

    pub(crate) fn response_hex(self) -> String {
        self.hex(self.response)
    }

    fn hex(self, id: u32) -> String {
        if self.bus() == Bus::Can11 {
            format!("{id:03X}")
        } else {
            format!("{id:08X}")
        }
    }

    /// The digits for `AT SH`. On 29-bit CAN, the two before them are set apart:
    /// [`priority_hex`](Self::priority_hex).
    pub(crate) fn header_hex(self) -> String {
        match self.bus() {
            Bus::Can29 => self.request_hex().split_off(2),
            _ => self.request_hex(),
        }
    }

    pub(crate) fn priority_hex(self) -> String {
        let mut hex = self.request_hex();
        hex.truncate(2);
        hex
    }

    /// Why `request` must not be sent to this module: because of the extended address, another one
    /// could take it for a write. That holds even when writes are allowed, as the user can't know
    /// what they would confirm.
    ///
    /// A frame holds the address, the request's length and the request. A module that uses no such
    /// addresses takes the address for the length, and the length for the service: behind 01 to
    /// 07, any request of four bytes becomes 04, clear codes. The other way round, a clone may
    /// accept `AT CEA` without knowing it: then a module behind an extended address takes the
    /// length for its address, the service for the length and what follows for the request.
    pub(crate) fn refusal(self, request: &[u8]) -> Option<&'static str> {
        let address = self.extended_address()?;
        if request.len() > MAX_EXTENDED_REQUEST {
            return Some("behind an extended address, a request has at most 6 bytes");
        }
        let mut frame = vec![address, request.len() as u8];
        frame.extend(request);
        let is_misread = [&frame[..], request]
            .iter()
            .any(|frame| is_write_request(&single_frame(frame)));
        is_misread.then_some("it could change something in a module that reads it differently")
    }

    /// The flow control message for the module, with its extended address in front. `None` if a
    /// module that uses no such addresses could take it for a write: behind 01 to 07, 30 is a
    /// service (I/O control).
    pub(crate) fn flow_control(self) -> Option<Vec<u8>> {
        let Some(address) = self.extended_address() else {
            return Some(CLEAR_TO_SEND.to_vec());
        };
        let message = [&[address], &CLEAR_TO_SEND[..]].concat();
        (!is_write_request(&single_frame(&message))).then_some(message)
    }
}

/// `760/768`, `18DA10F1/18DAF110`, or with extended addresses `6F1:12/612:F1`.
impl fmt::Display for ModuleAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (request, response) = (self.request_hex(), self.response_hex());
        match self.extended {
            None => write!(f, "{request}/{response}"),
            Some(Extended {
                address,
                reply_address,
            }) => {
                write!(f, "{request}:{address:02X}/{response}:{reply_address:02X}")
            }
        }
    }
}

/// The message in `frame`, padded to 8 bytes, for a module that takes its first byte for the
/// length; empty if that isn't the length of a message in one frame. A longer one (10 to 1F) never
/// gets complete.
fn single_frame(frame: &[u8]) -> Vec<u8> {
    match *frame {
        [length @ 1..=7, ref rest @ ..] => rest
            .iter()
            .copied()
            .chain([0; 8])
            .take(length.into())
            .collect(),
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_written_as_they_are_on_the_bus() {
        let written = |address: Option<ModuleAddress>| address.unwrap().to_string();
        assert_eq!(written(ModuleAddress::new(0x760, 0x768)), "760/768");
        assert_eq!(written(ModuleAddress::new(0x1, 0x9)), "001/009");
        assert_eq!(
            ModuleAddress::normal_fixed(0x18).to_string(),
            "18DA18F1/18DAF118"
        );
        assert_eq!(
            written(ModuleAddress::new(0x17FC_007B, 0x17FE_007B)),
            "17FC007B/17FE007B"
        );
        assert_eq!(
            written(ModuleAddress::extended(0x6F1, 0x640, 0x40, 0xF1)),
            "6F1:40/640:F1"
        );
        assert_eq!(
            written(ModuleAddress::extended(0x750, 0x758, 0x2A, 0x2A)),
            "750:2A/758:2A"
        );
        assert_ne!(
            ModuleAddress::new(0x6F1, 0x640),
            ModuleAddress::extended(0x6F1, 0x640, 0x40, 0xF1)
        );
    }

    #[test]
    fn impossible_addresses_are_refused() {
        let pairs = [
            (0x7E0, 0x18DA_F110), // two kinds
            (0x18DA_10F1, 0x7E8),
            (0x800, 0x808),
            (0x7DF, 0x7E8),             // all ECUs
            (0x0CFF_FFFF, 0x18DA_F110), // the car's urgent messages
            (0x18DA_10F1, 0x2000_0000),
            (0x2000_0000, 0x18DA_F110),
            (0x18DB_33F1, 0x18DA_F110), // all ECUs
            (0x10DB_FEF1, 0x18DA_F110),
        ];
        for (request, response) in pairs {
            assert_eq!(
                ModuleAddress::new(request, response),
                None,
                "{request:X}/{response:X}"
            );
            assert_eq!(ModuleAddress::extended(request, response, 0x40, 0xF1), None);
        }
        assert_eq!(
            ModuleAddress::extended(0x18DA_10F1, 0x18DA_F110, 0x10, 0xF1),
            None
        );
    }

    #[test]
    fn standard_pairs() {
        let is_standard = |request, response| {
            ModuleAddress::new(request, response)
                .unwrap()
                .is_standard_pair()
        };
        assert!(is_standard(0x760, 0x768));
        assert!(!is_standard(0x714, 0x77E));
        assert!(is_standard(0x18DA_10F1, 0x18DA_F110));
        assert!(!is_standard(0x18DA_10F1, 0x18DA_F118));
        assert!(!is_standard(0x17FC_007B, 0x17FE_007B));
        assert!(
            !ModuleAddress::extended(0x7E0, 0x7E8, 0x40, 0xF1)
                .unwrap()
                .is_standard_pair()
        );
        assert!(
            ModuleAddress::OBD_ECUS
                .iter()
                .all(|address| address.is_standard_pair())
        );
    }
}
