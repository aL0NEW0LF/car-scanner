//! What a module says about itself.

use super::*;
use crate::ModuleIdentification;

const ABS: ModuleAddress = ModuleAddress::new(0x760, 0x768).unwrap();
const ENGINE: ModuleAddress = ModuleAddress::new(0x7E0, 0x7E8).unwrap();
const IDENTIFIERS: [&str; 5] = ["22F197", "22F187", "22F189", "22F191", "22F18C"];
const CAN_ERROR: &[&str] = &["CAN ERROR"];

fn read(client: &ObdClient) -> Result<ModuleIdentification, ObdError> {
    block_on(client.module(ABS).read_identification())
}

fn module() -> Adapter {
    Adapter::new(&[
        ("22F197", &["7F 22 31"]),
        (
            "22F187",
            &[
                "00E",
                "0: 62 F1 87 53 49 4D",
                "1: 30 41 42 53 30 30 30",
                "2: 31 00 00 00 00 00 00",
            ],
        ),
        ("22F189", &["62 F1 89 01 02 0A"]),
        ("22F191", &["62 F1 91 20 20"]),
        ("22F18C", &["62 F1 8C 34 32"]),
    ])
}

/// The module's requests, without the commands for the adapter.
fn asked(log: &Log) -> Vec<String> {
    let mut sent = log.sent();
    sent.retain(|command| command.starts_with("22"));
    sent
}

#[test]
fn each_identifier_is_asked_for_on_its_own() {
    let (client, log) = module().client();
    let id = read(&client).unwrap();
    assert_eq!(id.system_name, None); // refused
    assert_eq!(id.part_number.unwrap(), "SIM0ABS0001");
    assert_eq!(id.software_version.unwrap(), "01020A"); // not text
    assert_eq!(id.hardware_number, None); // only padding
    assert_eq!(id.serial_number.unwrap(), "42");
    assert_eq!(asked(&log), IDENTIFIERS);
}

#[test]
fn one_error_loses_one_value_only() {
    for failure in [Some(CAN_ERROR), Some(NO_DATA), None] {
        let (client, _) = module().first("22F187", &[failure]).client();
        let id = read(&client).unwrap();
        assert_eq!(id.part_number, None);
        assert_eq!(id.software_version.unwrap(), "01020A");
        assert_eq!(id.serial_number.unwrap(), "42");
    }
}

#[test]
fn a_bus_that_keeps_failing_is_not_asked_for_every_value() {
    let failing = |identifiers: &[&str]| {
        let adapter = identifiers.iter().fold(module(), |adapter, identifier| {
            adapter.with(identifier, CAN_ERROR)
        });
        adapter.client()
    };
    let (client, log) = failing(&IDENTIFIERS);
    let error = read(&client).unwrap_err();
    // The first error is the one that is told.
    assert!(
        matches!(&error, ObdError::Adapter { command, .. } if command == "22F197"),
        "{error:?}"
    );
    assert_eq!(asked(&log), IDENTIFIERS[..2]);

    // What was read before is kept.
    let (client, log) = failing(&IDENTIFIERS[2..]);
    let id = read(&client).unwrap();
    assert_eq!(id.part_number.unwrap(), "SIM0ABS0001");
    assert_eq!(id.serial_number, None);
    assert_eq!(asked(&log), IDENTIFIERS[..4]);
}

#[test]
fn a_module_that_does_not_answer_is_an_error() {
    let (client, log) = Adapter::default().client();
    assert!(matches!(read(&client), Err(ObdError::NoData { .. })));
    assert_eq!(asked(&log), IDENTIFIERS);

    // Refusing everything is an answer.
    let refusing = IDENTIFIERS.iter().fold(Adapter::default(), |adapter, id| {
        adapter.with(id, &["7F 22 31"])
    });
    let id = read(&refusing.client().0).unwrap();
    assert_eq!(id, ModuleIdentification::default());
}

#[test]
fn an_adapter_that_cannot_be_pointed_at_the_module_is_not_tried_again() {
    let (client, log) = module().with("ATCRA768", &["?"]).client();
    let error = read(&client).unwrap_err();
    assert!(
        matches!(&error, ObdError::Adapter { command, .. } if command == "ATCRA768"),
        "{error:?}"
    );
    assert_eq!(log.sent(), ["ATSH760", "ATCRA768"]);

    let (client, log) = module().with("ATCEA40", &["?"]).client();
    let extended = ModuleAddress::extended(0x6F1, 0x640, 0x40, ModuleAddress::TESTER).unwrap();
    let result = block_on(client.module(extended).read_identification());
    assert!(matches!(result, Err(ObdError::UnsupportedAddress { .. })));
    let tries = log.sent().iter().filter(|sent| *sent == "ATCEA40").count();
    assert_eq!((tries, asked(&log).len()), (1, 0));
}

#[test]
fn the_other_kind_of_bus_is_an_error() {
    let client = simulated(DemoScenario::Can29Bit);
    block_on(client.connect()).unwrap();
    assert!(matches!(read(&client), Err(ObdError::WrongBus { .. })));
}

#[test]
fn a_connection_lost_half_way_is_an_error() {
    let (transport, log) = ScriptedTransport::new(|command| {
        let reply = match command {
            "22F197" => "62 F1 97 41\r\r>",
            "22F187" => "", // The end of the stream.
            _ => "OK\r\r>",
        };
        vec![(Duration::ZERO, reply.to_owned())]
    });
    let result = read(&ObdClient::new(transport));
    assert!(matches!(result, Err(ObdError::ConnectionLost { .. })));
    assert_eq!(asked(&log), IDENTIFIERS[..2]);
}

#[test]
fn a_reply_that_is_too_long_is_an_answer() {
    // Nothing asks for the rest of a long reply from an address as low as this.
    let address = ModuleAddress::extended(0x6F1, 0x607, 0x07, ModuleAddress::TESTER).unwrap();
    let read = |replies: &[(&str, &[&str])]| {
        let (client, _) = Adapter::new(replies)
            .with("0100", &["7E8 06 41 00 80 00 00 00"])
            .client();
        block_on(client.connect()).unwrap();
        block_on(client.module(address).read_identification()).unwrap()
    };
    let too_long: (&str, &[&str]) = ("22F187", &["607 F1 10 0E 62 F1 87 53 49"]);
    assert_eq!(read(&[too_long]), ModuleIdentification::default());
    let id = read(&[too_long, ("22F189", &["607 F1 05 62 F1 89 31 32"])]);
    assert_eq!(
        (id.part_number, id.software_version),
        (None, Some("12".into()))
    );
}

#[test]
fn a_simulated_engine_says_what_it_is() {
    let client = simulated(DemoScenario::IbizaRunning);
    block_on(client.connect()).unwrap();
    let id = block_on(client.module(ENGINE).read_identification()).unwrap();
    let text = |text: &str| Some(text.to_owned());
    assert_eq!(id.system_name, text("ENGINE"));
    assert_eq!(id.part_number, text("SIM0ENG0001"));
    assert_eq!(id.software_version, text("0410"));
    assert_eq!(id.hardware_number, None);
    assert_eq!(id.serial_number, text("SIM000100042"));
}
