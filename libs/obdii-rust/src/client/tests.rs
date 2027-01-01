mod adapter_identity;
mod busy_adapter;
mod clear_codes;
mod freeze_frame;
mod identification;
mod module_codes;
mod module_scan;
mod modules;
mod monitor_tests;
mod readiness;
mod replay;
mod trouble_codes;
mod typed_settings;
mod write_guard;

use std::collections::{HashMap, VecDeque};

use async_io::block_on;

use super::*;
use crate::simulator::{DemoScenario, SimulatedElm327, SimulatedTime};
use crate::test_support::{Log, ScriptedTransport, cancel_after, ms};

const CAN: ObdProtocol = ObdProtocol::Iso15765Can11Bit500;
const VIN: &str = "DEMO0ELM327SIM001";
const NO_DATA: &[&str] = &["NO DATA"];

/// The lines of a reply; `None` is silence: not even a prompt.
type Reply<'a> = Option<&'a [&'a str]>;

/// An ELM327 with headers off (the client's state before connecting) that answers requests from
/// a list, the others with NO DATA, and AT commands with OK.
#[derive(Default)]
struct Adapter {
    replies: HashMap<String, Vec<String>>,
    /// Used up one by one before `replies`.
    first: HashMap<String, VecDeque<Option<Vec<String>>>>,
}

fn owned(lines: &[&str]) -> Vec<String> {
    lines.iter().map(|&line| line.to_owned()).collect()
}

impl Adapter {
    fn new(replies: &[(&str, &[&str])]) -> Self {
        replies
            .iter()
            .fold(Self::default(), |adapter, (command, lines)| {
                adapter.with(command, lines)
            })
    }

    fn with(mut self, command: &str, lines: &[&str]) -> Self {
        self.replies.insert(command.to_owned(), owned(lines));
        self
    }

    fn first(mut self, command: &str, replies: &[Reply]) -> Self {
        let replies = replies.iter().map(|reply| reply.map(owned)).collect();
        self.first.insert(command.to_owned(), replies);
        self
    }

    /// Never finishes its reply to these.
    fn hanging_on(self, commands: &[&str]) -> Self {
        commands
            .iter()
            .fold(self, |adapter, command| adapter.first(command, &[None; 9]))
    }

    fn client(self) -> (ObdClient, Log) {
        self.client_with(ObdOptions::default())
    }

    fn client_with(mut self, options: ObdOptions) -> (ObdClient, Log) {
        let mut header = "7DF".to_owned();
        let (transport, log) = ScriptedTransport::new(move |command| {
            // "760 3E00" only answers while the header is 760.
            let keys = [format!("{header} {command}"), command.to_owned()];
            if let Some(new) = command.strip_prefix("ATSH") {
                header = new.to_owned();
            }
            let first = keys
                .iter()
                .find_map(|key| self.first.get_mut(key)?.pop_front());
            let lines = match first {
                Some(None) => return vec![],
                Some(Some(lines)) => lines,
                None if command == " " => return vec![],
                None => match keys.iter().find_map(|key| self.replies.get(key)) {
                    Some(lines) => lines.clone(),
                    None if command.starts_with("AT") => vec!["OK".into()],
                    None => vec!["NO DATA".into()],
                },
            };
            let text: String = lines.iter().map(|line| format!("{line}\r")).collect();
            vec![(Duration::ZERO, text + "\r>")]
        });
        (ObdClient::with_options(transport, options), log)
    }

    fn connect(self) -> (AdapterInfo, Log) {
        let (client, log) = self.client();
        (block_on(client.connect()).unwrap(), log)
    }

    fn attempts(self) -> Vec<ProtocolAttempt> {
        match block_on(self.client().0.connect()) {
            Err(ObdError::EcuNotResponding { attempts }) => attempts,
            other => panic!("{other:?}"),
        }
    }
}

fn allowed() -> ObdOptions {
    ObdOptions {
        allow_writes: true,
        ..ObdOptions::default()
    }
}

fn asked(log: &Log, command: &str) -> usize {
    log.sent().iter().filter(|sent| *sent == command).count()
}

/// Without the spaces that interrupt the adapter.
fn requests(log: &Log) -> Vec<String> {
    log.sent().into_iter().filter(|sent| sent != " ").collect()
}

fn pids(values: &[PidValue]) -> Vec<u8> {
    values.iter().map(|value| value.pid).collect()
}

fn texts(values: &[PidValue]) -> Vec<&str> {
    values.iter().map(|value| value.text.as_str()).collect()
}

// ---- Connecting ----

#[test]
fn a_silent_car_is_no_data_on_every_attempt() {
    let attempts = Adapter::default().attempts();
    let protocols: Vec<_> = attempts.iter().map(|attempt| attempt.protocol).collect();
    assert_eq!(protocols, [CAN, CAN, ObdProtocol::Auto, ObdProtocol::Auto]);
    assert!(
        attempts
            .iter()
            .all(|attempt| matches!(attempt.error, ObdError::NoData { .. }))
    );
}

#[test]
fn a_failed_bus_init_is_reported_with_the_adapters_words() {
    let error = "BUS INIT: ...ERROR";
    let adapter = Adapter::new(&[("0100", &[error])]).first("0100", &[Some(NO_DATA), None]);
    let attempts = adapter.attempts();
    assert!(matches!(attempts[0].error, ObdError::NoData { .. }));
    assert!(matches!(attempts[1].error, ObdError::Timeout { .. }));
    assert_eq!(attempts.len(), 4);
    for attempt in &attempts[2..] {
        assert_eq!(attempt.protocol, ObdProtocol::Auto);
        assert!(matches!(&attempt.error, ObdError::Adapter { reply, .. } if reply == error));
    }
}

#[test]
fn an_answer_without_pids_is_reported_too() {
    let attempts = Adapter::new(&[("0100", &["7E8 03 7F 01 22"])]).attempts();
    let [
        ProtocolAttempt {
            protocol: CAN,
            error: ObdError::Adapter { reply, .. },
        },
    ] = &attempts[..]
    else {
        panic!("{attempts:?}");
    };
    assert!(reply.contains("7F 01 22"));
}

#[test]
fn the_steps_are_told() {
    let mut steps = vec![];
    let (client, _) = engine().client();
    block_on(client.connect_with(|step| steps.push(step))).unwrap();
    let expected = [
        ConnectStep::ResettingAdapter,
        ConnectStep::ConfiguringAdapter,
        ConnectStep::ContactingCar(CAN),
        ConnectStep::ReadingVehicleInfo,
    ];
    assert_eq!(steps, expected);
}

#[test]
fn only_the_protocols_of_the_options_are_tried() {
    let (transport, log) = ScriptedTransport::new(|_| vec![(Duration::ZERO, "OK\r\r>".into())]);
    let options = ObdOptions {
        protocols: vec![ObdProtocol::KwpFastInit],
        ..ObdOptions::default()
    };
    block_on(ObdClient::with_options(transport, options).connect()).unwrap_err();
    let protocols: Vec<_> = log
        .sent()
        .into_iter()
        .filter(|sent| sent.starts_with("ATSP"))
        .collect();
    assert_eq!(protocols, ["ATSP5"]);
}

// One reply lost while connecting must not hide the car's values or its VIN until the next
// connection.

const VIN_REPLY: [&str; 3] = [
    "7E8 10 14 49 02 01 44 45 4D",
    "7E8 21 4F 30 45 4C 4D 33 32",
    "7E8 22 37 53 49 4D 30 30 31",
];
const ENGINE_PIDS: &str = "7E8 06 41 00 BE 3E B8 11";
const GEARBOX_PIDS: &str = "7E9 06 41 00 98 18 00 01";

fn engine() -> Adapter {
    Adapter::new(&[
        ("0100", &[ENGINE_PIDS]),
        ("0120", &["7E8 06 41 20 80 01 A0 01"]),
        ("0140", &["7E8 06 41 40 44 00 00 00"]),
        ("0902", &VIN_REPLY),
    ])
}

#[test]
fn every_range_of_pids_survives_a_lost_reply() {
    let (whole, log) = engine().connect();
    assert_eq!(
        [
            asked(&log, "0120"),
            asked(&log, "0140"),
            asked(&log, "0902")
        ],
        [1, 1, 1]
    );
    let lost: [Reply; 4] = [
        Some(NO_DATA),
        Some(&["7E8 06 41 20 80"]),
        Some(&["CAN ERROR"]),
        None,
    ];
    for reply in lost {
        for range in ["0120", "0140"] {
            let (info, _) = engine().first(range, &[reply]).connect();
            assert_eq!(
                info.supported_pids, whole.supported_pids,
                "{range} {reply:?}"
            );
        }
    }
}

#[test]
fn another_ecus_list_is_not_the_engines() {
    let gearbox = "7E9 06 41 20 80 00 00 00";
    let both = || {
        engine()
            .with("0100", &[ENGINE_PIDS, GEARBOX_PIDS])
            .with("0120", &["7E8 06 41 20 80 01 A0 01", gearbox])
    };
    let (info, _) = both().first("0120", &[Some(&[gearbox])]).connect();
    assert_eq!(info.supported_pids, both().connect().0.supported_pids);
}

#[test]
fn the_engines_first_answer_is_asked_for_again() {
    let both = || engine().with("0100", &[ENGINE_PIDS, GEARBOX_PIDS]);
    let (whole, log) = both().connect();
    assert_eq!(asked(&log, "0100"), 1);
    assert_eq!(whole.ecus, ["7E8", "7E9"]);
    for reply in [&[GEARBOX_PIDS][..], &["7E8 06 41 00 BE", GEARBOX_PIDS]] {
        let (info, log) = both().first("0100", &[Some(reply)]).connect();
        assert_eq!(info, whole, "{reply:?}");
        assert_eq!(asked(&log, "0100"), 2);
    }
}

#[test]
fn a_car_without_the_engines_address_still_connects() {
    let (info, log) = Adapter::new(&[("0100", &["7EA 06 41 00 98 18 00 00"])]).connect();
    assert_eq!(info.ecus, ["7EA"]);
    assert_eq!(
        info.supported_pids,
        BTreeSet::from([0x01, 0x04, 0x05, 0x0C, 0x0D])
    );
    assert_eq!(asked(&log, "0100"), 2);
}

#[test]
fn the_vin_survives_a_lost_or_cut_reply() {
    let cut = [VIN_REPLY[0], VIN_REPLY[2]];
    for reply in [Some(NO_DATA), Some(&cut), Some(&["7E8 03 7F 09 22"]), None] {
        let (info, log) = engine().first("0902", &[reply]).connect();
        assert_eq!(info.vin.as_deref(), Some(VIN), "{reply:?}");
        assert_eq!(asked(&log, "0902"), 2);
    }
}

/// Without addresses, two answers are two ECUs.
#[test]
fn every_list_counts_if_the_engine_cannot_be_found() {
    let car = Adapter::new(&[("ATH1", &["?"]), ("0100", NO_DATA)]);
    let (info, log) = car
        .first("0100", &[Some(&["41 00 18 00 00 00", "41 00 08 02 00 00"])])
        .connect();
    assert_eq!(asked(&log, "0100"), 2);
    assert_eq!(info.supported_pids, BTreeSet::from([0x04, 0x05, 0x0F]));
}

/// The reset took so long that its banner came in reply to a setting.
#[test]
fn a_late_banner_still_tells_the_version() {
    let banner: &[&str] = &["ELM327 v1.5"];
    let (info, _) = engine().first("ATE0", &[Some(banner)]).connect();
    assert_eq!(info.adapter_version.as_deref(), Some("ELM327 v1.5"));
}

/// Before CAN it comes in five frames, and a clone that refuses ATH1 shows nothing around them.
#[test]
fn the_vin_of_a_k_line_car_without_headers() {
    const FRAMES: [&str; 5] = [
        "49 02 01 00 00 00 44",
        "49 02 02 45 4D 4F 30",
        "49 02 03 45 4C 4D 33",
        "49 02 04 32 37 53 49",
        "49 02 05 4D 30 30 31",
    ];
    let vin = |first: &[&str], then: &[&str]| {
        let car = Adapter::new(&[
            ("0100", &["41 00 BE 3E B8 10"]),
            ("0902", then),
            ("ATH1", &["?"]),
            ("ATDPN", &["3"]),
        ]);
        let (info, log) = car.first("0902", &[Some(first)]).connect();
        (info.vin, asked(&log, "0902"))
    };
    let whole = Some(VIN.to_owned());
    assert_eq!(vin(&FRAMES, NO_DATA), (whole.clone(), 1));
    assert_eq!(
        vin(&[&["7F 09 78"], &FRAMES[..]].concat(), NO_DATA).0,
        whole
    );
    // Not made up from what came, nor from the answers of two ECUs.
    assert_eq!(
        vin(&[&FRAMES[..1], &FRAMES[2..]].concat(), &FRAMES).0,
        whole
    );
    let other = FRAMES.map(|frame| frame.replace("30", "39"));
    let other = other.each_ref().map(String::as_str);
    let mixed: Vec<&str> = FRAMES
        .into_iter()
        .zip(other)
        .flat_map(|(a, b)| [a, b])
        .collect();
    assert_eq!(vin(&mixed, &mixed).0, None);
    let joined = [&FRAMES[..3], &other].concat();
    assert_eq!(vin(&joined, &joined).0, None);
}

#[test]
fn a_car_without_vin_is_not_asked_for_long() {
    let (info, log) = engine().with("0902", NO_DATA).connect();
    assert_eq!((info.vin, asked(&log, "0902")), (None, 2));
    let (info, log) = engine().with("0902", &["7E8 03 7F 09 11"]).connect();
    assert_eq!((info.vin, asked(&log, "0902")), (None, 1));
}

#[test]
fn the_vin_can_be_read_again() {
    let missed = [Some(NO_DATA); 2];
    let (client, log) = engine().first("0902", &missed).client();
    assert_eq!(block_on(client.connect()).unwrap().vin, None);
    assert_eq!(block_on(client.read_vin()).unwrap().as_deref(), Some(VIN));
    assert_eq!(asked(&log, "0902"), 3);

    // The adapter is in another car now: what was read before doesn't count.
    let other = VIN_REPLY.map(|frame| frame.replace("30 30 31", "30 30 32"));
    let other = other.each_ref().map(String::as_str);
    let moved = [Some(&VIN_REPLY[..]), Some(&other)];
    let (client, _) = engine().first("0902", &moved).client();
    let before = block_on(client.connect()).unwrap().vin;
    let after = block_on(client.read_vin()).unwrap();
    assert_eq!(before.as_deref(), Some(VIN));
    assert_eq!(after.as_deref(), Some("DEMO0ELM327SIM002"));
}

/// One that the engine's module didn't send may belong to another car, as in a used gearbox.
#[test]
fn the_engines_vin_counts() {
    let gearbox =
        VIN_REPLY.map(|frame| frame.replace("7E8", "7E9").replace("30 30 31", "30 30 39"));
    let gearbox = gearbox.each_ref().map(String::as_str);
    let read = |then: &[&str]| {
        let car = engine()
            .with("0100", &[ENGINE_PIDS, GEARBOX_PIDS])
            .with("0902", then);
        let (client, _) = car
            .first("0902", &[Some(&VIN_REPLY), Some(&gearbox)])
            .client();
        block_on(client.connect()).unwrap();
        block_on(client.read_vin()).unwrap()
    };
    assert_eq!(read(&VIN_REPLY).as_deref(), Some(VIN));
    let both = [&gearbox[..], &VIN_REPLY].concat();
    assert_eq!(read(&both).as_deref(), Some(VIN));
    // The only one there is.
    assert_eq!(read(&gearbox).as_deref(), Some("DEMO0ELM327SIM009"));
    assert_eq!(read(NO_DATA).as_deref(), Some("DEMO0ELM327SIM009"));
}

#[test]
fn the_vin_is_asked_of_the_car_not_of_the_last_module() {
    let (client, log) = engine().with("3E00", &["77E 02 7E 00"]).client();
    block_on(client.connect()).unwrap();
    let cluster = client.module(ModuleAddress::new(0x714, 0x77E).unwrap());
    block_on(cluster.tester_present()).unwrap();
    assert_eq!(block_on(client.read_vin()).unwrap().as_deref(), Some(VIN));
    let sent = log.sent();
    let header = sent.iter().rfind(|sent| sent.starts_with("ATSH"));
    assert_eq!(header.unwrap(), "ATSH7DF");
}

#[test]
fn a_lost_connection_is_not_a_car_without_vin() {
    let (client, _) = engine().client();
    block_on(client.connect()).unwrap();
    client.close();
    let vin = block_on(client.read_vin());
    assert!(matches!(vin, Err(ObdError::ConnectionLost { .. })));
}

#[test]
fn the_vin_is_not_in_the_debug_output() {
    let info = format!("{:?}", engine().connect().0);
    assert!(
        info.contains(r#"Some("DEMXXXXXXXXXXXXXX")"#) && !info.contains(VIN),
        "{info}"
    );
}

// ---- Battery voltage ----

#[test]
fn the_voltage_is_read_from_the_adapter() {
    let read = |lines: &[&str]| {
        block_on(
            Adapter::new(&[("ATRV", lines)])
                .client()
                .0
                .read_battery_voltage(),
        )
        .unwrap()
    };
    assert_eq!(read(&["ATRV", "12.6V"]), Some(12.6)); // echo still on, as before connecting
    assert_eq!(read(&["14.2V"]), Some(14.2));
    assert_eq!(read(&["OK", "12.6V"]), Some(12.6));
    assert_eq!(read(&["?"]), None);
    assert_eq!(read(&[]), None);
}

#[test]
fn voltages_are_told_from_other_replies() {
    let voltages = [
        ("12.6V", 12.6),
        (" 12.6v ", 12.6),
        ("12.6 V", 12.6),
        ("12V", 12.0),
        ("13.85V", 13.85),
        ("0.0V", 0.0),
    ];
    for (line, volts) in voltages {
        assert_eq!(parse_voltage(line), Some(volts), "{line}");
    }
    for line in [
        "?",
        "OK",
        "12.6",
        "12,6V",
        "ELM327 v1.5",
        "41 0D 39",
        "-12.6V",
        "123.4V",
        "12.6V 12.7V",
        "12.V",
        ".6V",
        "V",
        "",
    ] {
        assert_eq!(parse_voltage(line), None, "{line}");
    }
}

// ---- Live values ----

/// An engine that answers mode 01. `answer` picks which of the PIDs of a request go in the
/// reply; the first request is number 1.
fn ecu(answer: impl Fn(usize, &[u8]) -> Vec<u8> + Send + 'static) -> (ObdClient, Log) {
    fn value(pid: u8) -> &'static [u8] {
        match pid {
            0x04 => &[0x33],       // load 20 %
            0x05 => &[0x7B],       // coolant 83 °C
            0x0B => &[0x21],       // 33 kPa
            0x0C => &[0x0C, 0x80], // 800 rpm
            0x0D => &[0x00],       // 0 km/h
            0x0F => &[0x3C],       // intake 20 °C
            0x11 => &[0x26],       // throttle 14.9 %
            0x42 => &[0x37, 0x6E], // 14.19 V
            _ => &[],
        }
    }
    let mut number = 0;
    let (transport, log) = ScriptedTransport::new(move |command| {
        number += 1;
        let pids = crate::hex::hex_bytes(&command[2..]).unwrap();
        let mut data = vec![0x41];
        for pid in answer(number, &pids)
            .into_iter()
            .filter(|&pid| !value(pid).is_empty())
        {
            data.push(pid);
            data.extend(value(pid));
        }
        // With headers off: one line, or `013`, `0: …`, `1: …` for more than one frame.
        let text = match data.len() {
            1 => "NO DATA\r".to_owned(),
            2..=7 => hex_command(&data) + "\r",
            length => {
                let mut text = format!("{length:03X}\r0: {}\r", hex_command(&data[..6]));
                for (i, frame) in data[6..].chunks(7).enumerate() {
                    text += &format!("{:X}: {}\r", i + 1, hex_command(frame));
                }
                text
            }
        };
        vec![(Duration::ZERO, text + "\r>")]
    });
    (ObdClient::new(transport), log)
}

const SIX: [u8; 6] = [0x0C, 0x0D, 0x05, 0x04, 0x11, 0x0B];

#[test]
fn up_to_six_pids_share_a_request() {
    let (client, log) = ecu(|_, pids| pids.to_vec());
    let wanted = [0x0C, 0x0D, 0x05, 0x04, 0x11, 0x42, 0x0B, 0x0F];
    let values = block_on(client.read_pids(&wanted)).unwrap();
    assert_eq!(log.sent(), ["010C0D05041142", "010B0F"]);
    assert_eq!(pids(&values), wanted);
    assert_eq!(
        texts(&values),
        ["800", "0", "83", "20.0", "14.9", "14.19", "33", "20"]
    );
}

#[test]
fn an_adapter_that_hangs_is_not_asked_for_every_value() {
    let commands = [
        "010C0D0504110B",
        "010C",
        "010D",
        "0105",
        "0104",
        "0111",
        "010B",
    ];
    let (client, log) = Adapter::default().hanging_on(&commands).client();
    let start = log.now();
    assert!(matches!(
        block_on(client.read_pids(&SIX)),
        Err(ObdError::Timeout { .. })
    ));
    assert_eq!(requests(&log), commands[..2]);
    assert!(log.now() - start <= ms(13_000), "{:?}", log.now() - start);

    let (client, _) = Adapter::default().hanging_on(&["010C"]).client();
    assert!(matches!(
        block_on(client.read_pids(&[0x0C])),
        Err(ObdError::Timeout { .. })
    ));
}

#[test]
fn what_came_before_it_hung_is_kept() {
    let adapter = Adapter::new(&[("010C0D0504110B", &["41 0C 0C 80 0D 00"])]);
    let (client, log) = adapter.hanging_on(&["0105", "0104"]).client();
    assert_eq!(
        pids(&block_on(client.read_pids(&SIX)).unwrap()),
        [0x0C, 0x0D]
    );
    assert_eq!(requests(&log), ["010C0D0504110B", "0105", "0104"]);
}

/// One slow reply is no reason to give up, and silence from the car (NO DATA) is another matter.
#[test]
fn one_unfinished_reply_does_not_end_the_read() {
    let slow = Adapter::new(&[("010C", &["41 0C 0C 80"]), ("0105", &["41 05 7B"])]);
    let (client, _) = slow.hanging_on(&["010C0D05", "010D"]).client();
    assert_eq!(
        pids(&block_on(client.read_pids(&[0x0C, 0x0D, 0x05])).unwrap()),
        [0x0C, 0x05]
    );
    let (client, _) = Adapter::default().hanging_on(&["010C0D"]).client();
    assert_eq!(block_on(client.read_pids(&[0x0C, 0x0D])).unwrap(), []);
}

#[test]
fn values_come_in_the_order_asked() {
    let (client, log) = ecu(|_, pids| pids.iter().rev().copied().collect());
    let values = block_on(client.read_pids(&[0x0C, 0x0D, 0x05])).unwrap();
    assert_eq!(log.sent(), ["010C0D05"]);
    assert_eq!(texts(&values), ["800", "0", "83"]);
}

#[test]
fn unanswered_pids_are_left_out() {
    let (client, log) = ecu(|_, pids| pids.to_vec());
    let values = block_on(client.read_pids(&[0x0C, 0x10, 0x05])).unwrap(); // no MAF sensor
    assert_eq!(pids(&values), [0x0C, 0x05]);
    assert_eq!(log.sent(), ["010C1005", "0110"]); // asked once more on its own
}

#[test]
fn grouping_stops_when_the_ecu_only_answers_the_first_pid() {
    let (client, log) = ecu(|_, pids| pids[..1].to_vec());
    for _ in 0..4 {
        assert_eq!(
            texts(&block_on(client.read_pids(&[0x0C, 0x0D])).unwrap()),
            ["800", "0"]
        );
    }
    let grouped = ["010C0D", "010D"].repeat(3);
    assert_eq!(log.sent(), [&grouped[..], &["010C", "010D"]].concat());
}

#[test]
fn dropped_replies_do_not_stop_grouping_once_it_worked() {
    // The first grouped reply is complete; then a flaky adapter loses every grouped reply.
    let (client, log) = ecu(|number, pids| {
        if number == 1 || pids.len() == 1 {
            pids.to_vec()
        } else {
            vec![]
        }
    });
    for _ in 0..6 {
        assert_eq!(block_on(client.read_pids(&[0x0C, 0x0D])).unwrap().len(), 2);
    }
    assert_eq!(asked(&log, "010C0D"), 6);
}

#[test]
fn duplicates_are_read_once() {
    let (client, log) = ecu(|_, pids| pids.to_vec());
    assert_eq!(
        pids(&block_on(client.read_pids(&[0x0C, 0x0D, 0x0C])).unwrap()),
        [0x0C, 0x0D]
    );
    assert_eq!(log.sent(), ["010C0D"]);
}

#[test]
fn unknown_pids_are_refused_before_anything_is_sent() {
    let (client, log) = ecu(|_, pids| pids.to_vec());
    for result in [
        block_on(client.read_pids(&[0x0C, 0x55])).err(),
        block_on(client.read_pid(0x55)).err(),
    ] {
        assert!(matches!(result, Some(ObdError::UnknownPid { pid: 0x55 })));
    }
    assert!(log.sent().is_empty());
}

#[test]
fn the_engines_value_wins() {
    let adapter = engine()
        .with("0100", &[ENGINE_PIDS, GEARBOX_PIDS])
        .with("010C", &["7E9 04 41 0C 00 00", "7E8 04 41 0C 0C 80"])
        .with(
            "010C0D",
            &["7E9 06 41 0C 00 00 0D 09", "7E8 06 41 0C 0C 80 0D 07"],
        )
        // The engine's is lost: the gearbox's doesn't stand in for it.
        .with("0105", &["7E9 03 41 05 7B"])
        .with("01050D", &["7E9 05 41 05 7B 0D 09"]);
    let (client, _) = adapter.client();
    block_on(client.connect()).unwrap();
    assert_eq!(block_on(client.read_pid(0x0C)).unwrap().text, "800");
    assert_eq!(
        texts(&block_on(client.read_pids(&[0x0C, 0x0D])).unwrap()),
        ["800", "7"]
    );
    assert!(matches!(
        block_on(client.read_pid(0x05)),
        Err(ObdError::NoData { .. })
    ));
    assert_eq!(block_on(client.read_pids(&[0x05, 0x0D])).unwrap(), []);
}

/// Whatever moment a read is dropped at, the next one gets its own reply.
#[test]
fn a_dropped_read_does_not_spoil_the_next() {
    for polls in 0..12 {
        let (transport, _) = ScriptedTransport::new(|command| {
            let value = if command == "010C" {
                "410C0C80"
            } else {
                "410D07"
            };
            vec![
                (ms(100), value[..3].into()),
                (ms(150), format!("{}\r\r>", &value[3..])),
            ]
        });
        let client = ObdClient::new(transport.strict().slow_writes());
        let _ = cancel_after(polls, client.read_pid(0x0C));
        assert_eq!(
            block_on(client.read_pid(0x0D)).unwrap().text,
            "7",
            "{polls}"
        );
    }
}

// ---- With the simulator ----

fn simulated(scenario: DemoScenario) -> ObdClient {
    ObdClient::new(
        SimulatedElm327::new(scenario)
            .with_seed(42)
            .with_time(SimulatedTime::new()),
    )
}

#[test]
fn the_simulated_car_is_read_whole() {
    let client = simulated(DemoScenario::IbizaRunning);
    let info = block_on(client.connect()).unwrap();
    assert_eq!(info.adapter_version.as_deref(), Some("ELM327 v2.1"));
    assert_eq!(info.protocol.as_deref(), Some("ISO 15765-4 (CAN 11/500)"));
    assert_eq!(info.vin.as_deref(), Some(VIN));
    assert!((14.0..=14.4).contains(&info.battery_voltage.unwrap()));
    assert_eq!(info.ecus, ["7E8"]);
    // From all three ranges; this engine has no MAF sensor (10).
    for (pid, supported) in [
        (0x0C, true),
        (0x20, true),
        (0x40, true),
        (0x42, true),
        (0x10, false),
    ] {
        assert_eq!(info.supported_pids.contains(&pid), supported, "{pid:02X}");
    }
    assert_eq!(client.supported_pids(), info.supported_pids);

    let speed = block_on(client.read_pid(0x0C)).unwrap();
    assert_eq!(speed.name, "Engine speed");
    assert!(
        (600.0..=6000.0).contains(&speed.value.unwrap()),
        "{speed:?}"
    );

    // Two of them aren't supported; the first reply takes several frames.
    let values =
        block_on(client.read_pids(&[0x0C, 0x0D, 0x05, 0x10, 0x04, 0x11, 0x42, 0x5C])).unwrap();
    assert_eq!(pids(&values), [0x0C, 0x0D, 0x05, 0x04, 0x11, 0x42]);
}

#[test]
fn a_client_can_be_sent_and_shared() {
    fn check<T: Send + Sync>(_: &T) {}
    fn check_send<T: Send>(_: T) {}
    let client = simulated(DemoScenario::IbizaRunning);
    check(&client);
    check_send(client.connect());
    check_send(client.read_pids(&[0x0C]));
    check_send(client.read_trouble_codes());
    check_send(client.clear_trouble_codes());
    check_send(client.read_freeze_frame(0));
    check_send(client.read_readiness());
    check_send(client.read_monitor_tests());
    check_send(client.scan_modules(&ModuleAddress::OBD_ECUS));
    let module = client.module(ModuleAddress::new(0x7E0, 0x7E8).unwrap());
    check_send(module.read_identification());
    check_send(module.read_fault_codes());
    check_send(module.clear_fault_codes());
}

#[test]
fn a_closed_client_says_so() {
    let client = simulated(DemoScenario::IbizaRunning);
    block_on(client.connect()).unwrap();
    client.close();
    assert!(block_on(client.read_pid(0x0C)).unwrap_err().is_fatal());
    assert!(
        block_on(client.read_pids(&[0x0C, 0x0D]))
            .unwrap_err()
            .is_fatal()
    );
    assert!(block_on(client.connect()).unwrap_err().is_fatal());
}
