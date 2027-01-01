//! Commands of signal sets, sent through a client.

use std::time::Duration;

use async_io::block_on;

use super::*;
use crate::simulator::{DemoScenario, SimulatedElm327, SimulatedTime};
use crate::test_support::{Log, ScriptedTransport};

/// Our own file, written for the simulated car.
const FILE: &str = r#"{ "commands": [
  { "hdr": "7E0", "cmd": {"22": "F187"}, "freq": 60,
    "signals": [{"id": "PART", "name": "Part number", "fmt": {"len": 88, "max": 0, "unit": "ascii"}}]},
  { "hdr": "760", "rax": "768", "cmd": {"22": "F197"}, "freq": 60, "din": "03", "dout": "01",
    "signals": [{"id": "SYSTEM", "name": "System", "fmt": {"len": 56, "max": 0, "unit": "ascii"}},
                {"id": "FIRST", "name": "First letter", "fmt": {"len": 8, "max": 255, "unit": "hex"}}]},
  { "hdr": "7A0", "rax": "7A8", "cmd": {"22": "F187"}, "freq": 60,
    "signals": [{"id": "NOBODY", "name": "Nobody", "fmt": {"len": 8, "max": 255, "unit": "scalar"}}]}
]}"#;

fn connected(scenario: DemoScenario) -> ObdClient {
    let client = ObdClient::new(SimulatedElm327::new(scenario).with_time(SimulatedTime::new()));
    block_on(client.connect()).unwrap();
    client
}

fn read(client: &ObdClient, command: &SignalCommand) -> Result<Vec<String>, ObdError> {
    let values = block_on(client.read_signals(command))?;
    Ok(values
        .into_iter()
        .map(|value| value.text.unwrap())
        .collect())
}

fn part_number_at(address: &str) -> SignalCommand {
    command(&format!(
        r#"{{ {address}, "cmd": {{"22": "F187"}}, "freq": 60, "signals": [
            {{"id": "PART", "name": "Part number", "fmt": {{"len": 88, "max": 0, "unit": "ascii"}}}}]}}"#
    ))
}

#[test]
fn the_values_of_modules_are_read() {
    let set: SignalSet = FILE.parse().unwrap();
    let client = connected(DemoScenario::IbizaRunning);
    assert_eq!(read(&client, &set.commands[0]).unwrap(), ["SIM0ENG0001"]);
    // The ABS answers "response pending" first, too.
    assert_eq!(read(&client, &set.commands[1]).unwrap(), ["ABS ESP", "41"]);
    assert!(matches!(
        read(&client, &set.commands[2]),
        Err(ObdError::NoData { .. })
    ));
    // Behind an extended address, which doesn't stay for the next one.
    let junction_box = part_number_at(r#""hdr": "6F1", "eax": "40""#);
    assert_eq!(read(&client, &junction_box).unwrap(), ["SIM0JBE0001"]);
    assert_eq!(read(&client, &set.commands[0]).unwrap(), ["SIM0ENG0001"]);
}

#[test]
fn the_values_of_modules_on_29_bit_can_are_read() {
    let client = connected(DemoScenario::Can29Bit);
    let gearbox = part_number_at(r#""hdr": "DA18", "rax": "18""#);
    assert_eq!(read(&client, &gearbox).unwrap(), ["SIM0TCU0001"]);
    let battery = part_number_at(r#""hdr": "FC00", "rax": "FE007B", "pri": "17", "tst": "7B""#);
    assert_eq!(read(&client, &battery).unwrap(), ["SIM0BMS0001"]);
    let other_bus = read(&client, &part_number_at(r#""hdr": "7E0""#));
    assert!(
        matches!(other_bus, Err(ObdError::WrongBus { .. })),
        "{other_bus:?}"
    );
}

#[test]
fn a_command_that_is_not_supported_says_which() {
    let client = connected(DemoScenario::IbizaRunning);
    let error = read(&client, &part_number_at(r#""hdr": "18DA10F1""#)).unwrap_err();
    assert!(error.to_string().contains("18DA10F1 22F187"), "{error}");
}

/// The ABS of a car, whose reply to each request is given.
fn abs(replies: &'static [(&str, &str)]) -> (ObdClient, Log) {
    let (transport, log) = ScriptedTransport::new(|command| {
        let scripted = replies.iter().find(|(request, _)| *request == command);
        let reply = match (command, scripted) {
            (_, Some((_, reply))) => reply,
            ("0100", _) => "7E8 06 41 00 80 00 00 00",
            _ if command.starts_with("AT") => "OK",
            _ => "NO DATA",
        };
        vec![(Duration::ZERO, format!("{reply}\r\r>"))]
    });
    let client = ObdClient::new(transport);
    block_on(client.connect()).unwrap();
    log.clear();
    (client, log)
}

fn with_sessions() -> SignalCommand {
    FILE.parse::<SignalSet>().unwrap().commands.remove(1)
}

fn requests(log: &Log) -> Vec<String> {
    let sent = log.sent().into_iter();
    sent.filter(|it| it != " " && !it.starts_with("AT"))
        .collect()
}

#[test]
fn the_session_is_left_after_a_read_that_failed_too() {
    let (client, log) = abs(&[
        ("1003", "768 06 50 03 00 32 01 F4"),
        ("22F197", "768 03 7F 22 31"),
        ("1001", "768 06 50 01 00 32 01 F4"),
    ]);
    let result = read(&client, &with_sessions());
    assert!(
        matches!(result, Err(ObdError::NegativeResponse { .. })),
        "{result:?}"
    );
    assert_eq!(requests(&log), ["1003", "22F197", "1001"]);
}

#[test]
fn without_its_session_a_command_is_not_sent() {
    let (client, log) = abs(&[
        ("1003", "768 03 7F 10 12"),
        ("22F197", "768 04 62 F1 97 41"),
    ]);
    let result = read(&client, &with_sessions());
    assert!(
        matches!(result, Err(ObdError::NegativeResponse { .. })),
        "{result:?}"
    );
    assert_eq!(requests(&log), ["1003"]);
}

#[test]
fn what_was_read_counts_even_if_the_session_cannot_be_left() {
    for left in ["768 03 7F 10 12", "NO DATA", "CAN ERROR", "768 02 51 01"] {
        let replies = [
            ("1003", "768 06 50 03 00 32 01 F4"),
            ("22F197", "768 04 62 F1 97 41"),
            ("1001", left),
        ];
        let (client, log) = abs(Box::leak(Box::new(replies)));
        let values = block_on(client.read_signals(&with_sessions())).unwrap();
        assert_eq!(values[1].text.as_deref(), Some("41"), "{left}");
        assert_eq!(values[0].text, None, "the reply has one byte");
        assert!(requests(&log).ends_with(&["1001".to_owned()]), "{left}");
    }
}

#[test]
fn the_blocking_client_reads_them_too() {
    let adapter = SimulatedElm327::new(DemoScenario::IbizaRunning).with_time(SimulatedTime::new());
    let client = crate::blocking::ObdClient::new(adapter);
    client.connect().unwrap();
    let values = client
        .read_signals(&part_number_at(r#""hdr": "7E0""#))
        .unwrap();
    assert_eq!(values[0].text.as_deref(), Some("SIM0ENG0001"));
}
