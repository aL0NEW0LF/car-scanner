use std::ops::RangeInclusive;

use super::engine::{Engine, VIN};
use super::gearbox::Gearbox;
use super::random::Random;
use super::{CONFIRMED, Dtc, NOT_TESTED, Reply, TEST_FAILED_SINCE_LAST_CLEAR, dtc_bytes};

/// The services an OBD-II ECU answers (SAE J1979 modes 01-0A).
const OBD_SERVICES: RangeInclusive<u8> = 0x01..=0x0A;

const DEFAULT_SESSION: u8 = 0x01;
const EXTENDED_SESSION: u8 = 0x03;
const SUPPRESS_POSITIVE_REPLY: u8 = 0x80;
const NUMBER_OF_DTC_BY_STATUS_MASK: u8 = 0x01;
const DTC_BY_STATUS_MASK: u8 = 0x02;
const STATUS_AVAILABILITY_MASK: u8 = 0xFF;

/// DTC format identifier 00: two-byte J2012 / ISO 15031-6 code plus a failure type byte.
const DTC_FORMAT_ISO_15031_6: u8 = 0x00;

const NRC_SERVICE_NOT_SUPPORTED: u8 = 0x11;
const NRC_SUB_FUNCTION_NOT_SUPPORTED: u8 = 0x12;
const NRC_INCORRECT_LENGTH: u8 = 0x13;
const NRC_REQUEST_OUT_OF_RANGE: u8 = 0x31;
const NRC_RESPONSE_PENDING: u8 = 0x78;

const ODOMETER_KM: u32 = 148_213;
const OIL_BEHIND_COOLANT: u8 = 6;
const CLUTCH_CELSIUS: u8 = 64;

/// The computer behind a module, if more than its identification and codes are simulated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Computer {
    Engine,
    Gearbox,
}

/// Where a module keeps its fault codes.
#[derive(Debug)]
enum Memory {
    Of(Computer),
    /// Once cleared, their tests don't run again.
    Fixed(Vec<Dtc>),
}

/// One control module on the simulated car's diagnostic CAN bus. It answers physical requests
/// sent to `request_id` from `response_id`, with the read services of UDS (ISO 14229-1) plus
/// clearing its fault codes.
///
/// Most addresses follow the "request + 8" convention of ISO 15765-4. Outside 7E0-7E7 they are
/// illustrative: real cars use manufacturer-specific layouts.
#[derive(Debug)]
pub(super) struct Module {
    pub request_id: u32,
    pub response_id: u32,
    /// Its address in the first data byte of requests, on a car with extended addresses; its
    /// replies are for F1.
    pub extended_address: Option<u8>,
    /// System name, part number, software version, serial, and the VIN of the engine.
    identifiers: Vec<(u16, Vec<u8>)>,
    memory: Memory,
    /// Also answers standard OBD-II requests, as this computer.
    obd: Option<Computer>,
    /// Identifiers whose data changes with time.
    live: Option<Computer>,
    /// Answers fault code reads with "response pending" first, like a busy module.
    slow_fault_code_read: bool,
}

/// The simulated car.
#[derive(Debug)]
pub(super) struct Car {
    pub modules: Vec<Module>,
    pub engine: Engine,
    gearbox: Gearbox,
}

impl Car {
    /// The engine, and gearbox, ABS, airbag, body and instrument cluster modules. The ABS has a
    /// stored wheel speed sensor code and answers fault code reads slowly; the body module
    /// remembers a lost communication with the engine. One more, a junction box, has an extended
    /// address.
    ///
    /// With `gearbox_fault`, the gearbox is an OBD-II ECU too, and it has the fault codes
    /// instead of the engine.
    pub fn on_11_bit_can(start_ms: u64, gearbox_fault: bool) -> Self {
        let gearbox = if gearbox_fault {
            Memory::Of(Computer::Gearbox)
        } else {
            Memory::Fixed(vec![])
        };
        let body = Memory::Fixed(vec![code("U0100", CONFIRMED)]);
        let mut modules = vec![
            Module {
                live: Some(Computer::Engine),
                ..engine(0x7E0, 0x7E8)
            },
            Module {
                obd: gearbox_fault.then_some(Computer::Gearbox),
                live: Some(Computer::Gearbox),
                ..Module::new(0x7E1, 0x7E9, ["GEARBOX", "SIM0TCU0001", "0102"], gearbox)
            },
            abs(0x760, 0x768),
            Module::new(
                0x770,
                0x778,
                ["AIRBAG", "SIM0ACU0001", "0015"],
                Memory::Fixed(vec![]),
            ),
            Module::new(0x750, 0x758, ["BODY", "SIM0BCM0001", "0344"], body),
            Module::new(
                0x720,
                0x728,
                ["CLUSTER", "SIM0IPC0001", "0121"],
                Memory::Fixed(vec![]),
            ),
        ];
        let junction_box = Memory::Fixed(vec![Dtc {
            failure_type: 0x11,
            ..code("B1234", CONFIRMED)
        }]);
        modules.push(Module {
            extended_address: Some(0x40),
            ..Module::new(
                0x6F1,
                0x640,
                ["JUNCTION BOX", "SIM0JBE0001", "0101"],
                junction_box,
            )
        });
        Self {
            modules,
            engine: Engine::new(start_ms, !gearbox_fault),
            gearbox: Gearbox::new(),
        }
    }

    /// A car on 29-bit CAN: engine, gearbox and ABS with ISO 15765-4's identifiers, and a
    /// battery module with a manufacturer's own.
    pub fn on_29_bit_can(start_ms: u64) -> Self {
        let none = || Memory::Fixed(vec![]);
        let modules = vec![
            engine(0x18DA_10F1, 0x18DA_F110),
            Module::new(
                0x18DA_18F1,
                0x18DA_F118,
                ["GEARBOX", "SIM0TCU0001", "0102"],
                none(),
            ),
            abs(0x18DA_28F1, 0x18DA_F128),
            Module::new(
                0x17FC_007B,
                0x17FE_007B,
                ["BATTERY", "SIM0BMS0001", "0007"],
                none(),
            ),
        ];
        Self {
            modules,
            engine: Engine::new(start_ms, true),
            gearbox: Gearbox::new(),
        }
    }

    /// The replies of a module to one request, in order. More than one when it first answers
    /// "response pending" (`7F xx 78`).
    pub fn handle(
        &mut self,
        module: usize,
        request: &[u8],
        now_ms: u64,
        random: &mut Random,
    ) -> Vec<Reply> {
        let Self {
            modules,
            engine,
            gearbox,
        } = self;
        let module = &mut modules[module];
        let Some(&service) = request.first() else {
            return vec![Reply::NoData];
        };
        match module.obd.filter(|_| OBD_SERVICES.contains(&service)) {
            Some(Computer::Engine) => return vec![engine.handle(request, now_ms, random)],
            Some(Computer::Gearbox) => {
                return vec![gearbox.handle(request, now_ms, engine, random)];
            }
            None => {}
        }
        let refuse = |code| Reply::Negative { service, code };
        let reply = match service {
            0x10 => session_control(request),
            0x3E => tester_present(request),
            0x22 => {
                let live = module.live;
                let read = |id| match module.identifiers.iter().find(|(known, _)| *known == id) {
                    Some((_, data)) => Some(data.clone()),
                    None => live_value(live?, id, now_ms, engine, random),
                };
                read_identifiers(request, read)
            }
            0x19 => {
                let codes = match &module.memory {
                    Memory::Of(Computer::Engine) => engine.uds_codes(now_ms),
                    Memory::Of(Computer::Gearbox) => gearbox.uds_codes(now_ms),
                    Memory::Fixed(codes) => codes.clone(),
                };
                let reply = read_fault_codes(request, &codes);
                if module.slow_fault_code_read && matches!(reply, Reply::Positive(_)) {
                    return vec![refuse(NRC_RESPONSE_PENDING), reply];
                }
                reply
            }
            0x14 => match request[1..] {
                // Only "all groups" is supported, as on most modules.
                [0xFF, 0xFF, 0xFF] => {
                    match &mut module.memory {
                        Memory::Of(Computer::Engine) => engine.clear(now_ms),
                        Memory::Of(Computer::Gearbox) => gearbox.clear(now_ms),
                        Memory::Fixed(codes) => {
                            codes.iter_mut().for_each(|code| code.status = NOT_TESTED);
                        }
                    }
                    Reply::Positive(vec![0x54])
                }
                [_, _, _] => refuse(NRC_REQUEST_OUT_OF_RANGE),
                _ => refuse(NRC_INCORRECT_LENGTH),
            },
            _ => refuse(NRC_SERVICE_NOT_SUPPORTED),
        };
        vec![reply]
    }
}

impl Module {
    fn new(request_id: u32, response_id: u32, identification: [&str; 3], memory: Memory) -> Self {
        let [system, part_number, software] = identification;
        let serial = format!("SIM{}00042", &part_number[part_number.len() - 4..]);
        let identifiers = [
            (0xF197, system),
            (0xF187, part_number),
            (0xF189, software),
            (0xF18C, &serial),
        ];
        Self {
            request_id,
            response_id,
            extended_address: None,
            identifiers: identifiers.map(|(id, text)| (id, text.into())).into(),
            memory,
            obd: None,
            live: None,
            slow_fault_code_read: false,
        }
    }

    /// Whether requests to all OBD-II ECUs reach it.
    pub fn is_obd_ecu(&self) -> bool {
        self.obd.is_some()
    }
}

fn engine(request_id: u32, response_id: u32) -> Module {
    let memory = Memory::Of(Computer::Engine);
    let mut engine = Module::new(
        request_id,
        response_id,
        ["ENGINE", "SIM0ENG0001", "0410"],
        memory,
    );
    engine.identifiers.push((0xF190, VIN.into()));
    engine.obd = Some(Computer::Engine);
    engine
}

fn abs(request_id: u32, response_id: u32) -> Module {
    let codes = vec![code("C0035", CONFIRMED | TEST_FAILED_SINCE_LAST_CLEAR)];
    Module {
        slow_fault_code_read: true,
        ..Module::new(
            request_id,
            response_id,
            ["ABS ESP", "SIM0ABS0001", "0230"],
            Memory::Fixed(codes),
        )
    }
}

fn code(code: &'static str, status: u8) -> Dtc {
    Dtc {
        code,
        failure_type: 0x00,
        status,
    }
}

fn session_control(request: &[u8]) -> Reply {
    let &[service, sub_function] = request else {
        return Reply::Negative {
            service: 0x10,
            code: NRC_INCORRECT_LENGTH,
        };
    };
    let session = sub_function & !SUPPRESS_POSITIVE_REPLY;
    if ![DEFAULT_SESSION, EXTENDED_SESSION].contains(&session) {
        return Reply::Negative {
            service,
            code: NRC_SUB_FUNCTION_NOT_SUPPORTED,
        };
    }
    if sub_function & SUPPRESS_POSITIVE_REPLY != 0 {
        return Reply::NoData;
    }
    // P2 server max 50 ms, P2* server max 5 s (in units of 10 ms).
    Reply::Positive(vec![0x50, session, 0x00, 0x32, 0x01, 0xF4])
}

fn tester_present(request: &[u8]) -> Reply {
    match *request {
        [_, 0x00] => Reply::Positive(vec![0x7E, 0x00]),
        [_, SUPPRESS_POSITIVE_REPLY] => Reply::NoData,
        [service, _] => Reply::Negative {
            service,
            code: NRC_SUB_FUNCTION_NOT_SUPPORTED,
        },
        _ => Reply::Negative {
            service: 0x3E,
            code: NRC_INCORRECT_LENGTH,
        },
    }
}

/// `22 F1 87 F1 89` -> `62 F1 87 <data> F1 89 <data>`, leaving out identifiers it doesn't have.
fn read_identifiers(request: &[u8], mut read: impl FnMut(u16) -> Option<Vec<u8>>) -> Reply {
    if request.len() < 3 || request.len() % 2 == 0 {
        return Reply::Negative {
            service: 0x22,
            code: NRC_INCORRECT_LENGTH,
        };
    }
    let mut reply = vec![0x62];
    for id in request[1..].chunks_exact(2) {
        if let Some(data) = read(u16::from_be_bytes([id[0], id[1]])) {
            reply.extend(id);
            reply.extend(data);
        }
    }
    if reply.len() == 1 {
        return Reply::Negative {
            service: 0x22,
            code: NRC_REQUEST_OUT_OF_RANGE,
        };
    }
    Reply::Positive(reply)
}

fn read_fault_codes(request: &[u8], codes: &[Dtc]) -> Reply {
    let refuse = |code| Reply::Negative {
        service: 0x19,
        code,
    };
    let (sub_function, mask) = match *request {
        [
            _,
            sub @ (NUMBER_OF_DTC_BY_STATUS_MASK | DTC_BY_STATUS_MASK),
            mask,
        ] => (sub, mask),
        [_, NUMBER_OF_DTC_BY_STATUS_MASK | DTC_BY_STATUS_MASK, ..] | [_] | [] => {
            return refuse(NRC_INCORRECT_LENGTH);
        }
        _ => return refuse(NRC_SUB_FUNCTION_NOT_SUPPORTED),
    };
    let matching: Vec<&Dtc> = codes
        .iter()
        .filter(|code| code.status & mask != 0)
        .collect();
    let mut reply = vec![0x59, sub_function, STATUS_AVAILABILITY_MASK];
    if sub_function == NUMBER_OF_DTC_BY_STATUS_MASK {
        let count = u16::try_from(matching.len()).expect("a few codes");
        reply.push(DTC_FORMAT_ISO_15031_6);
        reply.extend(count.to_be_bytes());
    } else {
        for code in matching {
            reply.extend(dtc_bytes(code.code));
            reply.extend([code.failure_type, code.status]);
        }
    }
    Reply::Positive(reply)
}

/// Manufacturer values, following the car's drive loop, so an app can try reading values beyond
/// standard OBD-II.
///
/// They use a few of the identifiers and encodings that the OBDb's Seat-Ibiza definitions
/// describe (<https://github.com/OBDb/Seat-Ibiza>), so those definitions read them.
fn live_value(
    computer: Computer,
    id: u16,
    now_ms: u64,
    engine: &Engine,
    random: &mut Random,
) -> Option<Vec<u8>> {
    let [high, low] = id.to_be_bytes();
    match (computer, id) {
        // SAE J1979-2: identifiers F400-F4FF mirror the mode 01 PIDs.
        (Computer::Engine, _) if high == 0xF4 => engine.pid(low, now_ms, random),
        (Computer::Engine, 0x100D) => Some(vec![gear(now_ms, engine, random)]),
        (Computer::Engine, 0x10E0) => Some(ODOMETER_KM.to_be_bytes().to_vec()),
        // Oil temperature + 40, a little behind the coolant's, encoded the same way.
        (Computer::Engine, 0x20A1) => {
            let coolant = engine.pid(0x05, now_ms, random)?;
            Some(
                coolant
                    .into_iter()
                    .map(|byte| byte.saturating_sub(OIL_BEHIND_COOLANT))
                    .collect(),
            )
        }
        (Computer::Gearbox, 0x102B) => Some(vec![CLUTCH_CELSIUS]),
        // First gear is 3; neutral has no name in the OBDb.
        (Computer::Gearbox, 0x210F) => Some(vec![gear(now_ms, engine, random) + 2]),
        _ => None,
    }
}

fn gear(now_ms: u64, engine: &Engine, random: &mut Random) -> u8 {
    let speed = engine.pid(0x0D, now_ms, random).map_or(0, |bytes| bytes[0]);
    match speed {
        0..=3 => 0,
        4..=17 => 1,
        18..=34 => 2,
        35..=54 => 3,
        55..=74 => 4,
        _ => 5,
    }
}
