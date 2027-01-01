//! Replies of real cars that OBDb contributors recorded, decoded to the values that the OBDb expects.
//! The files are in `tests/obdb`, licensed CC BY-SA 4.0: see the README there. They aren't part of the
//! published package, and neither is this.
#![cfg(feature = "signal-sets")]

use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Instant;

use obdii::signal_sets::{SignalCommand, SignalSet};
use obdii::{ObdClient, ObdError, ObdTransport};

/// A car's reply, and the value of each signal in it; `None` if the car has none.
struct Case {
    frames: Vec<String>,
    expected: Vec<(String, Option<f64>)>,
}

fn folder(car: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/obdb")
        .join(car)
}

fn signal_set(car: &str) -> SignalSet {
    let json = fs::read_to_string(folder(car).join("default-excerpt.json")).unwrap();
    json.parse().unwrap()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02X}")).collect()
}

/// Each command of a car that has recorded replies. A file is named `<year>-<header>.<reply>.<request>`.
fn recorded<'a>(car: &str, set: &'a SignalSet) -> Vec<(&'a SignalCommand, Vec<Case>)> {
    let files = fs::read_dir(folder(car).join("test_cases")).unwrap();
    files
        .map(|file| {
            let path = file.unwrap().path();
            let name = path.file_stem().unwrap().to_str().unwrap();
            let (_, id) = name.split_once('-').unwrap();
            let [header, reply, request] = id.split('.').collect::<Vec<_>>()[..] else {
                panic!("{name}");
            };
            let command = set.commands.iter().find(|it| {
                it.header == header
                    && it.receive_address.as_deref() == Some(reply)
                    && hex(&it.request()) == request
            });
            (
                command.expect(name),
                cases(&fs::read_to_string(&path).unwrap()),
            )
        })
        .collect()
}

/// Just enough of YAML for these files: maps of `expected_values`, each with a `response` of one or more
/// lines.
fn cases(yaml: &str) -> Vec<Case> {
    let lines = |text: &str| -> Vec<String> {
        let lines = text
            .lines()
            .map(|line| line.trim().trim_matches(['\'', '"']).to_owned());
        lines
            .filter(|line| !line.is_empty() && line != "|-")
            .collect()
    };
    let cases = yaml.split("- expected_values:").skip(1);
    cases
        .map(|case| {
            let (values, response) = case.split_once("response:").unwrap();
            let value = |line: &String| {
                let (id, value) = line.split_once(": ").unwrap();
                (
                    id.to_owned(),
                    (value != "null").then(|| value.parse().unwrap()),
                )
            };
            Case {
                frames: lines(response),
                expected: lines(values).iter().map(value).collect(),
            }
        })
        .collect()
}

/// An adapter that takes every setting, connected to a car that answers one request.
struct RecordedCar {
    on_29_bit: bool,
    request: String,
    frames: Vec<String>,
    line: String,
    output: VecDeque<u8>,
    sent: Arc<Mutex<Vec<String>>>,
    /// Made up: nothing here takes time, so a wait is over at once.
    now: Instant,
}

impl RecordedCar {
    fn reply(&self, command: &str) -> String {
        let (protocol, answer) = if self.on_29_bit {
            ("A7", "18DAF11006410080000000")
        } else {
            ("A6", "7E806410080000000")
        };
        match command {
            "0100" => answer.to_owned(),
            "ATDPN" => protocol.to_owned(),
            // Only under automatic detection: with a protocol of its own, it would be 11-bit CAN.
            "ATSP6" | "ATTP6" if self.on_29_bit => "?".to_owned(),
            _ if command == self.request => self.frames.join("\r"),
            _ if command.starts_with("AT") => "OK".to_owned(),
            _ => "NO DATA".to_owned(),
        }
    }
}

impl ObdTransport for RecordedCar {
    fn poll_read(
        &mut self,
        _: &mut Context<'_>,
        buffer: &mut [u8],
    ) -> Poll<Result<usize, ObdError>> {
        if self.output.is_empty() {
            return Poll::Pending;
        }
        let count = buffer.len().min(self.output.len());
        for (slot, byte) in buffer.iter_mut().zip(self.output.drain(..count)) {
            *slot = byte;
        }
        Poll::Ready(Ok(count))
    }

    fn poll_write(&mut self, _: &mut Context<'_>, bytes: &[u8]) -> Poll<Result<usize, ObdError>> {
        for &byte in bytes {
            if byte != b'\r' {
                self.line.push(byte.into());
                continue;
            }
            let command = std::mem::take(&mut self.line);
            self.output
                .extend(format!("{}\r\r>", self.reply(&command)).bytes());
            self.sent.lock().unwrap().push(command);
        }
        Poll::Ready(Ok(bytes.len()))
    }

    fn now(&self) -> Instant {
        self.now
    }

    fn poll_time(&mut self, _: &mut Context<'_>, deadline: Instant) -> Option<Poll<()>> {
        self.now = self.now.max(deadline);
        Some(Poll::Ready(()))
    }
}

/// Reads every recorded reply of a car through a client. `setup` is what points the adapter at the
/// module: it can't be checked against a recording, and follows the ELM327's documentation.
fn replay(car: &str, on_29_bit: bool, replies: usize, setup: &[&str]) {
    let set = signal_set(car);
    let mut checked = 0;
    for (command, cases) in recorded(car, &set) {
        for case in cases {
            let sent = Arc::new(Mutex::new(Vec::new()));
            let request = hex(&command.request());
            let client = ObdClient::new(RecordedCar {
                on_29_bit,
                request: request.clone(),
                frames: case.frames.clone(),
                line: String::new(),
                output: VecDeque::new(),
                sent: sent.clone(),
                now: Instant::now(),
            });
            async_io::block_on(client.connect()).unwrap();
            sent.lock().unwrap().clear();

            let values = async_io::block_on(client.read_signals(command)).unwrap();

            assert_eq!(*sent.lock().unwrap(), [setup, &[&*request]].concat());
            for (id, expected) in &case.expected {
                let value = values.iter().find(|value| value.signal.id == *id).unwrap();
                let close = match (value.value, *expected) {
                    (Some(actual), Some(expected)) => {
                        (actual - expected).abs() <= 1e-4 * expected.abs().max(1.0)
                    }
                    (actual, expected) => actual == expected,
                };
                assert!(
                    close,
                    "{car} {:?} {id}: {:?}, not {expected:?}",
                    case.frames, value.value
                );
            }
            checked += 1;
        }
    }
    assert_eq!(checked, replies);
}

#[test]
fn bmw_modules_behind_extended_addresses() {
    let setup = [
        "ATSH6F1",
        "ATCRA612",
        "ATCEA12",
        "ATFCSH6F1",
        "ATFCSD12300000",
        "ATFCSM1",
    ];
    replay("bmw-x5", false, 8, &setup);
}

#[test]
fn toyota_tyre_pressures() {
    let setup = [
        "ATSH750",
        "ATCRA758",
        "ATCEA2A",
        "ATCER2A",
        "ATFCSH750",
        "ATFCSD2A300000",
        "ATFCSM1",
    ];
    replay("toyota-camry", false, 15, &setup);
}

#[test]
fn honda_modules_at_the_standards_29_bit_addresses() {
    replay("honda-civic", true, 1, &["ATSHDA10F1", "ATCRA18DAF110"]);
}

#[test]
fn volkswagens_own_29_bit_addresses() {
    let setup = [
        "ATCP17",
        "ATSHFC007B",
        "ATCRA17FE007B",
        "ATFCSH17FC007B",
        "ATFCSD300000",
        "ATFCSM1",
    ];
    replay("volkswagen-id4", true, 6, &setup);
}

#[test]
fn general_motors_29_bit_addresses() {
    let setup = [
        "ATCP14",
        "ATSHDA11F1",
        "ATCRA142AF111",
        "ATFCSH14DA11F1",
        "ATFCSD300000",
        "ATFCSM1",
    ];
    replay("chevrolet-silverado-1500", true, 4, &setup);
}

#[test]
fn polestars_29_bit_addresses() {
    let setup = [
        "ATCP1D",
        "ATSHD01602",
        "ATCRA1EC04E80",
        "ATFCSH1DD01602",
        "ATFCSD300000",
        "ATFCSM1",
    ];
    replay("polestar-2", true, 6, &setup);
}

/// The replies of this car are single frames from plain addresses: only the decoding is checked.
#[test]
fn every_value_of_an_ibiza() {
    let set = signal_set("seat-ibiza");
    let mut checked = 0;
    for (command, cases) in recorded("seat-ibiza", &set) {
        assert!(command.address().is_some(), "{command:?}");
        for case in cases {
            // The CAN ID has 3 digits, the length 2. The service and the identifier have 6.
            let length = usize::from_str_radix(&case.frames[0][3..5], 16).unwrap();
            let data: Vec<u8> = (3..length)
                .map(|byte| 5 + 2 * byte)
                .map(|at| u8::from_str_radix(&case.frames[0][at..at + 2], 16).unwrap())
                .collect();
            for (id, expected) in &case.expected {
                let signal = command
                    .signals
                    .iter()
                    .find(|signal| signal.id == *id)
                    .unwrap();
                let close = match (signal.decode(&data).value, *expected) {
                    (Some(actual), Some(expected)) => {
                        (actual - expected).abs() < 1e-6 * expected.abs().max(1.0)
                    }
                    (actual, expected) => actual == expected,
                };
                assert!(close, "{:?} {id}", case.frames);
                checked += 1;
            }
        }
    }
    assert_eq!(checked, 33);

    let at = |header| set.commands.iter().find(|it| it.header == header).unwrap();
    assert_eq!(set.module_type(at("7E0"), Some(2012)), Some("engine"));
    assert_eq!(set.module_type(at("714"), Some(2012)), None);
}
