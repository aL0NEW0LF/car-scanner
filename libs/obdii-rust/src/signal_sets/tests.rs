use std::collections::BTreeMap;

use super::signal::bits;
use super::*;

mod harmless_reads;
mod reading;

const SIGNALS: &str =
    r#""signals": [{"id": "X", "name": "X", "fmt": {"len": 8, "max": 255, "unit": "scalar"}}]"#;

fn file(commands: &[&str]) -> String {
    format!(r#"{{ "commands": [{}] }}"#, commands.join(", "))
}

fn set(commands: &[&str]) -> SignalSet {
    file(commands).parse().unwrap()
}

/// The only command in a file with it.
fn command(json: &str) -> SignalCommand {
    let mut commands = set(&[json]).commands;
    assert_eq!(commands.len(), 1, "{json}");
    commands.remove(0)
}

/// Where a command with these fields goes, with a value of 8 bits.
fn address(fields: &str) -> Option<String> {
    address_of(fields, "1234", 8)
}

fn address_of(fields: &str, identifier: &str, bits: u32) -> Option<String> {
    let command = command(&format!(
        r#"{{ {fields}, "cmd": {{"22": "{identifier}"}}, "freq": 1, "signals": [
            {{"id": "X", "name": "X", "fmt": {{"len": {bits}, "max": 0, "unit": "ascii"}}}}] }}"#
    ));
    command.address().map(|address| address.to_string())
}

// ---- Reading a file ----

#[test]
fn a_command_has_all_that_the_file_says() {
    let command = command(
        r#"{ "hdr": "714", "rax": "77E", "fcm1": true, "dbg": true, "cmd": {"22": "2203"}, "freq": 30,
             "din": "03", "filter": {"from": 2010, "to": 2017}, "dbgfilter": {"to": 2018},
             "signals": [{"id": "ODO", "path": "Trips", "name": "Odometer", "suggestedMetric": "odometer",
                          "fmt": {"len": 24, "max": 16777215, "unit": "kilometers"}}] }"#,
    );
    assert_eq!(command.request(), [0x22, 0x22, 0x03]);
    assert_eq!(command.address(), ModuleAddress::new(0x714, 0x77E));
    assert_eq!(command.refresh_seconds, 30.0);
    assert_eq!(command.diagnostic_session, Some(0x03));
    assert_eq!(command.session_after, None);
    assert!(command.debug);
    let years = command.years.unwrap();
    assert_eq!((years.from, years.to), (Some(2010), Some(2017)));
    let signal = &command.signals[0];
    assert_eq!(signal.name, "Odometer");
    assert_eq!(signal.path.as_deref(), Some("Trips"));
    assert_eq!(signal.suggested_metric.as_deref(), Some("odometer"));
    assert_eq!(signal.description, None);
    assert!(!signal.hidden);
    assert_eq!(signal.unit_symbol(), "km");
}

#[test]
fn a_command_has_the_other_fields_too() {
    let command = command(
        r#"{ "hdr": "FC00", "rax": "FE007B", "pri": "17", "tst": "7B", "eax": "12", "proto": "9141-2",
             "cmd": {"21": "1A"}, "freq": 0.5, "dout": "81",
             "signals": [{"id": "A", "name": "A", "description": "About A", "hidden": true,
                 "fmt": {"bix": 9, "len": 10, "blsb": true, "sign": true, "min": -5, "max": 5.5, "add": 1,
                         "mul": 2, "div": 3, "unit": "volts", "nullmin": -4, "nullmax": 4}}] }"#,
    );
    assert_eq!(command.request(), [0x21, 0x1A]);
    assert_eq!(command.receive_address.as_deref(), Some("FE007B"));
    assert_eq!(command.extended_address.as_deref(), Some("12"));
    assert_eq!(command.priority.as_deref(), Some("17"));
    assert_eq!(command.tester_address.as_deref(), Some("7B"));
    assert_eq!(command.protocol.as_deref(), Some("9141-2"));
    assert_eq!(command.refresh_seconds, 0.5);
    assert_eq!(command.session_after, Some(0x81));
    assert_eq!(command.years, None);
    assert!(!command.debug);
    let signal = &command.signals[0];
    assert_eq!(signal.description.as_deref(), Some("About A"));
    assert!(signal.hidden);
    assert_eq!((signal.bit_offset, signal.bit_length), (9, 10));
    let expected = Scaling {
        lsb_first: true,
        signed: true,
        min: -5.0,
        max: 5.5,
        add: 1.0,
        mul: 2.0,
        div: 3.0,
        unit: "volts".into(),
        null_min: Some(-4.0),
        null_max: Some(4.0),
    };
    assert_eq!(signal.format, SignalFormat::Scaled(expected));
}

#[test]
fn what_the_file_leaves_out_has_its_usual_value() {
    let json = format!(r#"{{ "hdr": "7E0", "cmd": {{"01": "0C"}}, "freq": 1, {SIGNALS} }}"#);
    let signal = &command(&json).signals[0];
    assert_eq!(signal.bit_offset, 0);
    let max = 255.0;
    let expected = Scaling { max, ..plain() };
    assert_eq!(signal.format, SignalFormat::Scaled(expected));
}

#[test]
fn states_are_texts_or_objects_with_one() {
    let json = format!(r#"{{ "hdr": "7E0", "cmd": {{"22": "1234"}}, "freq": 1, {SIGNALS} }}"#)
        .replace(
            r#""max": 255, "unit": "scalar""#,
            r#""map": {"0": "PARK", "1": {"description": "Driving", "value": "DRIVE"}, "-2": 7}"#,
        );
    let states = [(0, "PARK"), (1, "DRIVE"), (-2, "7")];
    let states: BTreeMap<_, _> = states.map(|(raw, name)| (raw, name.to_owned())).into();
    let signal = &command(&json).signals[0];
    assert_eq!(signal.format, SignalFormat::Enumerated(states));
    assert_eq!(signal.unit_symbol(), "");
}

#[test]
fn unknown_services_are_left_out_and_broken_files_refused() {
    let good = format!(r#"{{ "hdr": "7E0", "cmd": {{"22": "1234"}}, "freq": 1, {SIGNALS} }}"#);
    let newer = good.replace(r#""22": "1234""#, r#""2C": "12""#);
    assert_eq!(set(&[&newer, &good]).commands.len(), 1);
    assert_eq!(set(&[&newer]).commands.len(), 0);
    assert_eq!(set(&[]).commands.len(), 0);

    let without_freq = good.replace(r#""freq": 1,"#, "");
    for (json, expected) in [
        ("not json", "not a signal set: expected"),
        (
            r#"{ "ecu": [] }"#,
            r#"not a signal set: it has no "commands""#,
        ),
        (
            r#"{ "commands": {} }"#,
            r#"not a signal set: it has no "commands""#,
        ),
        ("[]", r#"not a signal set: it has no "commands""#),
        (
            &file(&[&without_freq]),
            r#"not a signal set: something has no "freq""#,
        ),
    ] {
        let error = json.parse::<SignalSet>().unwrap_err().to_string();
        assert!(error.starts_with(expected), "{json}: {error}");
    }
}

/// The rest of the file still loads, and the command isn't sent in another way than the file says.
#[test]
fn a_malformed_command_is_left_out_alone() {
    let good = format!(
        r#"{{ "hdr": "760", "rax": "768", "cmd": {{"22": "F197"}}, "freq": 60, {SIGNALS} }}"#
    );
    let requests = [
        r#"{"22": "F1"}"#,
        r#"{"22": "0F197"}"#,
        r#"{"22": "-197"}"#,
        r#"{"22": "+197"}"#,
        r#"{"22": "F1G7"}"#,
        r#"{"22": ""}"#,
        r#"{"22": "\u0661\u0662\u0663\u0664"}"#, // 1234 in Arabic digits
        r#"{"22": 1234}"#,
        r#"{"22": ["F197"]}"#,
        r#"{"22": null}"#,
        r#"{"21": "0102"}"#,
        "{}",
        r#"{"22": "F197", "21": "01"}"#,
        r#""22F197""#,
    ];
    let other_changes = [
        (r#""freq": 60"#, r#""freq": 60, "din": "2""#),
        (r#""freq": 60"#, r#""freq": 60, "din": """#),
        (r#""freq": 60"#, r#""freq": 60, "din": 3"#),
        (r#""freq": 60"#, r#""freq": 60, "din": "-3""#),
        (r#""freq": 60"#, r#""freq": 60, "dout": "001""#),
        (r#""freq": 60"#, r#""freq": 60, "filter": [2012]"#),
        (r#""freq": 60"#, r#""freq": 60, "filter": {"from": "new"}"#),
        (
            r#""freq": 60"#,
            r#""freq": 60, "filter": {"from": 99999999999}"#,
        ),
        (
            r#""freq": 60"#,
            r#""freq": 60, "filter": {"years": [2012, "2013"]}"#,
        ),
        (r#""freq": 60"#, r#""freq": 60, "eax": 12"#),
        (r#""freq": 60"#, r#""freq": 60, "dbg": "maybe""#),
        (r#""freq": 60"#, r#""freq": []"#),
        (r#""rax": "768""#, r#""rax": 768"#),
        (r#""hdr": "760""#, r#""hdr": 760"#),
        (r#""hdr": "760", "#, ""),
        (r#""len": 8"#, r#""len": "all""#),
        (r#""len": 8, "#, ""),
        (r#""len": 8"#, r#""len": -8"#),
        (r#""len": 8"#, r#""len": 8, "bix": 99999999999"#),
        (r#""len": 8"#, r#""len": 8, "bix": -1"#),
        (r#""max": 255, "#, ""),
        (r#""max": 255"#, r#""map": {"one": "ON"}"#),
        (r#""max": 255"#, r#""map": {"1": ["ON"]}"#),
        (r#""max": 255"#, r#""map": {"1": {"description": "ON"}}"#),
    ];
    let mut malformed: Vec<String> = ["1", "[]", "{}"].map(String::from).into();
    malformed.extend(requests.map(|request| good.replace(r#"{"22": "F197"}"#, request)));
    malformed.extend(other_changes.map(|(part, bad)| good.replace(part, bad)));
    for json in &malformed {
        assert_ne!(*json, good);
        let set = set(&[&good, json]);
        let identifiers: Vec<_> = set.commands.iter().map(|it| it.identifier).collect();
        assert_eq!(identifiers, [0xF197], "{json}");
    }

    let all: Vec<&str> = malformed.iter().map(String::as_str).collect();
    assert!(
        file(&all).parse::<SignalSet>().is_err(),
        "nothing else in it"
    );
    let json = file(&[&all[..], &[&good]].concat()).replacen(
        '{',
        r#"{ "ecu": [1, {"hdr": 5}, {"hdr": "760"}, {"hdr": "760", "type": "abs"}], "#,
        1,
    );
    let set: SignalSet = json.parse().unwrap();
    assert_eq!(set.modules.len(), 1);
    assert_eq!(set.module_type(&set.commands[0], None), Some("abs"));
}

// ---- Model years and modules ----

#[test]
fn commands_for_a_model_year() {
    let json = |fields: &str| {
        format!(r#"{{ "hdr": "7E0", "cmd": {{"22": "1234"}}, "freq": 1, {fields} {SIGNALS} }}"#)
    };
    let set = set(&[
        &json(r#""filter": {"from": 2012, "to": 2015},"#),
        &json(r#""filter": {"to": 2008, "from": 2017},"#),
        &json(r#""filter": {"years": [2010, 2011]},"#),
        &json(""),
    ]);
    let indexes = |year: Option<i32>| -> Vec<usize> {
        set.commands_for(year)
            .map(|found| set.commands.iter().position(|it| it == found).unwrap())
            .collect()
    };
    assert_eq!(indexes(Some(2012)), [0, 3]);
    assert_eq!(indexes(Some(2008)), [1, 3]);
    assert_eq!(indexes(Some(2020)), [1, 3]);
    assert_eq!(indexes(Some(2010)), [2, 3]);
    assert_eq!(indexes(Some(2011)), [2, 3]);
    assert_eq!(indexes(None), [3], "without a year, only those for all");
}

#[test]
fn year_filters() {
    let matches = |from, to, years: &[i32], year| {
        let years = years.iter().copied().collect();
        YearFilter { from, to, years }.matches(Some(year))
    };
    assert!(matches(Some(2015), Some(2015), &[], 2015));
    assert!(!matches(Some(2015), Some(2015), &[], 2016));
    assert!(!matches(Some(2015), Some(2015), &[], 2014));
    assert!(matches(Some(2017), None, &[], 2030));
    assert!(!matches(Some(2017), None, &[], 2016));
    assert!(matches(None, Some(2008), &[], 1999));
    assert!(!matches(None, Some(2008), &[], 2009));
    assert!(!matches(None, None, &[], 2010));
    assert!(matches(None, None, &[2010], 2010));
    assert!(matches(Some(2015), None, &[2010], 2010));
    // Outside a gap, of which both ends are included.
    for (year, expected) in [(2008, true), (2009, false), (2016, false), (2017, true)] {
        assert_eq!(matches(Some(2017), Some(2008), &[], year), expected);
    }
}

#[test]
fn the_most_specific_entry_names_the_module() {
    let json =
        |fields: &str| format!(r#"{{ {fields}, "cmd": {{"22": "1234"}}, "freq": 1, {SIGNALS} }}"#);
    let commands = [
        json(r#""hdr": "7e0", "rax": "7e8""#),
        json(r#""hdr": "7E1""#),
        json(r#""hdr": "7E0""#),
        json(r#""hdr": "6F1", "eax": "1a""#),
        json(r#""hdr": "6F1", "eax": "13""#),
    ];
    let modules = r#"{ "ecu": [
        {"hdr": "7E0", "type": "engine"},
        {"hdr": "7E0", "type": "second"},
        {"hdr": "7E0", "rax": "7E8", "filter": {"from": 2015}, "type": "hybridControl"},
        {"hdr": "6F1", "eax": "1A", "type": "gateway"},
        {"hdr": "7E1", "type": "transmission"},
        {"hdr": "7E1", "filter": {"from": 2015}, "type": "hybrid"}
    ], "#;
    let commands: Vec<&str> = commands.iter().map(String::as_str).collect();
    let set: SignalSet = file(&commands).replacen('{', modules, 1).parse().unwrap();
    let module_type = |index: usize, year| set.module_type(&set.commands[index], Some(year));
    assert_eq!(module_type(0, 2012), Some("engine"));
    assert_eq!(module_type(0, 2016), Some("hybridControl"));
    assert_eq!(module_type(1, 2012), Some("transmission"));
    assert_eq!(module_type(1, 2016), Some("hybrid"));
    assert_eq!(module_type(2, 2016), Some("engine"));
    assert_eq!(module_type(3, 2016), Some("gateway"));
    assert_eq!(module_type(4, 2016), None);
}

// ---- Where a command goes ----

#[test]
fn where_11_bit_headers_point() {
    let own = |fields| address(fields);
    assert_eq!(own(r#""hdr": "7E0""#).unwrap(), "7E0/7E8");
    assert_eq!(own(r#""hdr": "7E7""#).unwrap(), "7E7/7EF");
    assert_eq!(own(r#""hdr": "7E1", "rax": "7E9""#).unwrap(), "7E1/7E9");
    let with_protocol = r#""hdr": "760", "rax": "768", "proto": "15765-4-11bit""#;
    assert_eq!(own(with_protocol).unwrap(), "760/768");
    assert_eq!(own(r#""hdr": "241", "rax": "641""#).unwrap(), "241/641"); // GM's lowest
    for nowhere in [
        r#""hdr": "760""#, // the reply comes from where?
        r#""hdr": "7E8""#,
        r#""hdr": "7E0", "eax": "40""#,
        r#""hdr": "7DF""#,
        r#""hdr": "FC00""#,
        r#""hdr": "7E0", "proto": "14230""#,
        r#""hdr": "7E0", "proto": "15765-4-29bit""#,
    ] {
        assert_eq!(own(nowhere), None, "{nowhere}");
    }
}

#[test]
fn the_vin_is_never_read() {
    for header in [
        r#""hdr": "7E0""#,
        r#""hdr": "6F1", "eax": "12""#,
        r#""hdr": "DA10""#,
    ] {
        assert!(address_of(header, "F191", 8).is_some());
        assert_eq!(address_of(header, "F190", 8), None, "{header}");
    }
}

#[test]
fn where_extended_addresses_point() {
    for (fields, expected) in [
        // BMW and MINI: the module's address ends the reply ID.
        (
            r#""hdr": "6F1", "rax": "612", "eax": "12""#,
            "6F1:12/612:F1",
        ),
        (r#""hdr": "6F1", "eax": "12""#, "6F1:12/612:F1"),
        // Toyota's modules reply with their own address, whether the file says so or not.
        (
            r#""hdr": "750", "rax": "758", "eax": "2A", "tst": "2A""#,
            "750:2A/758:2A",
        ),
        (
            r#""hdr": "750", "rax": "758", "eax": "2A""#,
            "750:2A/758:2A",
        ),
        (
            r#""hdr": "6C8", "rax": "628", "eax": "F1", "tst": "48""#,
            "6C8:F1/628:48",
        ),
    ] {
        assert_eq!(address(fields).as_deref(), Some(expected), "{fields}");
    }
    assert_eq!(address(r#""hdr": "6F1", "rax": "612", "eax": "xx""#), None);
    assert_eq!(address(r#""hdr": "750", "eax": "2A""#), None);
}

/// They get no flow control, so nothing longer than one frame arrives: 3 bytes of values after
/// `62 12 34`.
#[test]
fn low_extended_addresses_are_for_short_values_only() {
    let of = |module: &str, bits| {
        let fields = format!(r#""hdr": "6F1", "eax": "{module}""#);
        address_of(&fields, "1234", bits)
    };
    assert_eq!(of("07", 24).as_deref(), Some("6F1:07/607:F1"));
    assert_eq!(of("07", 25), None);
    assert_eq!(of("01", 32), None);
    assert_eq!(of("00", 32).as_deref(), Some("6F1:00/600:F1"));
    assert_eq!(of("08", 32).as_deref(), Some("6F1:08/608:F1"));
}

#[test]
fn where_29_bit_headers_point() {
    for (fields, expected) in [
        (r#""hdr": "DA10""#, "18DA10F1/18DAF110"),
        (
            r#""hdr": "DA10", "rax": "10", "proto": "15765-4-29bit""#,
            "18DA10F1/18DAF110",
        ),
        (r#""hdr": "DA10", "rax": "11""#, "18DA10F1/18DAF111"),
        (r#""hdr": "DA10", "rax": "DAF110""#, "18DA10F1/18DAF110"),
        (
            r#""hdr": "DA11", "rax": "2AF111", "pri": "14""#,
            "14DA11F1/142AF111",
        ),
        (
            r#""hdr": "FC00", "rax": "FE007B", "pri": "17", "tst": "7B""#,
            "17FC007B/17FE007B",
        ),
        (
            r#""hdr": "D016", "rax": "1EC04E80", "pri": "1D", "tst": "02""#,
            "1DD01602/1EC04E80",
        ),
    ] {
        assert_eq!(address(fields).as_deref(), Some(expected), "{fields}");
    }
}

/// Where a file leaves something open, a guess could reach something else in the car.
#[test]
fn incomplete_29_bit_headers_point_nowhere() {
    for fields in [
        r#""hdr": "DB33""#, // a group of modules
        r#""hdr": "DBEF", "rax": "10""#,
        r#""hdr": "DBEF", "rax": "18DAF110", "tst": "F1""#,
        r#""hdr": "DA11", "pri": "14""#, // the reply comes from another kind of ID there
        r#""hdr": "FC00", "rax": "FE007B", "pri": "17""#, // which tester?
        r#""hdr": "FC00", "pri": "17", "tst": "7B""#, // the reply from where?
        r#""hdr": "FC00", "rax": "FE007B", "tst": "7B""#, // at which priority?
        r#""hdr": "D016", "rax": "02", "pri": "1D", "tst": "02""#,
        r#""hdr": "DA10", "eax": "10""#,
        r#""hdr": "DA10", "pri": "0C""#, // the car's urgent messages
        r#""hdr": "DA10", "rax": "10", "pri": "0C""#,
        r#""hdr": "DA10", "proto": "15765-4-11bit""#,
        r#""hdr": "18DA10F1""#, // not how the files write it
        r#""hdr": "DAXX""#,
    ] {
        assert_eq!(address(fields), None, "{fields}");
    }
}

#[test]
fn odd_addresses_point_nowhere() {
    for fields in [
        // The car's urgent messages.
        r#""hdr": "0A0", "rax": "0A8""#,
        r#""hdr": "1FF", "rax": "768""#,
        r#""hdr": "000", "rax": "768""#,
        r#""hdr": "7DF", "rax": "7E8""#,
        r#""hdr": "DB33", "rax": "10""#,
        r#""hdr": "760", "rax": "760""#,
        r#""hdr": "+E0""#,
        r#""hdr": "+E0", "rax": "768""#,
        r#""hdr": "-10", "rax": "768""#,
        r#""hdr": "", "rax": "768""#,
        r#""hdr": "80A", "rax": "768""#,
        r#""hdr": "76000", "rax": "768""#,
        r#""hdr": "760", "rax": "FFFFFFFFF""#,
        r#""hdr": "760", "rax": "+68""#,
        r#""hdr": "760", "rax": """#,
        r#""hdr": "6F1", "eax": "112""#,
        r#""hdr": "6F1", "eax": "-1""#,
        r#""hdr": "6F1", "eax": """#,
        r#""hdr": "6F1", "eax": "12", "tst": "1F1""#,
        // Digits too many would run into the rest of the ID.
        r#""hdr": "DA10", "rax": "10", "tst": "FFF1""#,
        r#""hdr": "DA10", "rax": "10", "pri": "F8""#,
        r#""hdr": "DA10", "rax": "10", "pri": "118""#,
        r#""hdr": "DA10", "rax": "98DAF110""#,
        // Zeros in front would make an 11-bit pair of it.
        r#""hdr": "0007", "rax": "000007E8", "pri": "00", "tst": "E0""#,
        r#""hdr": "DA10", "rax": "-1""#,
        r#""hdr": "DA10", "rax": """#,
    ] {
        assert_eq!(address(fields), None, "{fields}");
    }
}

// ---- Values ----

fn signal(offset: u32, length: u32, format: SignalFormat) -> Signal {
    Signal {
        id: "S".into(),
        name: "S".into(),
        description: None,
        path: None,
        hidden: false,
        suggested_metric: None,
        bit_offset: offset,
        bit_length: length,
        format,
    }
}

/// A number without limits worth mentioning.
fn plain() -> Scaling {
    Scaling {
        lsb_first: false,
        signed: false,
        min: 0.0,
        max: 1e9,
        add: 0.0,
        mul: 1.0,
        div: 1.0,
        unit: "scalar".into(),
        null_min: None,
        null_max: None,
    }
}

fn decode(offset: u32, length: u32, scaling: Scaling, data: &[u8]) -> SignalValue {
    signal(offset, length, SignalFormat::Scaled(scaling)).decode(data)
}

#[test]
fn bits_are_counted_from_the_highest_of_the_first_byte() {
    let data = [0b1010_0000, 0xFF, 0x12];
    assert_eq!(bits(&data, 0, 3, false), 0b101);
    // Across the end of a byte: 1 0 0 0 0 0 | 1.
    assert_eq!(bits(&data, 2, 7, false), 0b100_0001);
    assert_eq!(bits(&data, 0, 16, false), 0xA0FF);
    assert_eq!(bits(&data, 0, 16, true), 0xFFA0);
    assert_eq!(bits(&data, 8, 16, true), 0x12FF);
    assert_eq!(bits(&data, 0, 24, true), 0x12_FFA0);
    // Only numbers longer than a byte are in reverse.
    assert_eq!(bits(&data, 0, 8, true), 0xA0);
    // One that doesn't start with a byte goes on behind its reversed bytes.
    assert_eq!(bits(&data, 4, 16, true), 0xFA01);
}

#[test]
fn numbers_are_scaled_signed_and_limited() {
    let half = Scaling {
        div: 2.0,
        add: -50.0,
        min: -50.0,
        max: 77.5,
        ..plain()
    };
    assert_eq!(decode(0, 8, half, &[0x99]).value, Some(26.5));
    let signed = Scaling {
        signed: true,
        min: -128.0,
        max: 127.0,
        ..plain()
    };
    assert_eq!(decode(0, 8, signed.clone(), &[0xFE]).value, Some(-2.0));
    assert_eq!(decode(4, 4, signed, &[0x1F]).value, Some(-1.0));
    // The lowest is 0 unless the file says otherwise.
    let without_min = Scaling {
        add: -40.0,
        max: 215.0,
        ..plain()
    };
    assert_eq!(decode(0, 8, without_min, &[0x10]).value, Some(0.0));
    let percent = Scaling {
        mul: 0.09766,
        max: 100.0,
        ..plain()
    };
    assert_eq!(decode(0, 16, percent, &[0x04, 0x02]).value, Some(100.0));
    // No limits that make sense.
    let without_limits = Scaling {
        min: 0.0,
        max: 0.0,
        ..plain()
    };
    assert_eq!(decode(0, 8, without_limits, &[7]).value, Some(7.0));
    let reversed = Scaling {
        lsb_first: true,
        ..plain()
    };
    assert_eq!(decode(0, 16, reversed, &[0x01, 0x02]).value, Some(513.0));
}

#[test]
fn a_value_at_a_null_bound_is_missing() {
    let oil = Scaling {
        add: -58.0,
        min: -58.0,
        max: 197.0,
        unit: "celsius".into(),
        null_min: Some(-58.0),
        null_max: Some(160.0),
        ..plain()
    };
    let decode = |byte| decode(0, 8, oil.clone(), &[byte]);
    for missing in [0, 218, 255] {
        assert_eq!((decode(missing).value, decode(missing).text), (None, None));
    }
    assert_eq!(decode(1).value, Some(-57.0));
    assert_eq!(decode(217).value, Some(159.0));
    assert_eq!(decode(150).text.as_deref(), Some("92"));
    assert_eq!(decode(150).signal.unit_symbol(), "°C");
}

#[test]
fn a_text_has_the_decimals_for_one_step_and_a_point() {
    let text = |scaling, data: &[u8]| {
        decode(0, 8 * data.len() as u32, scaling, data)
            .text
            .unwrap()
    };
    let half = Scaling {
        div: 2.0,
        add: -50.0,
        min: -50.0,
        ..plain()
    };
    assert_eq!(text(half, &[0x99]), "26.5");
    assert_eq!(
        text(
            Scaling {
                mul: 0.09766,
                ..plain()
            },
            &[0x03, 0xFF]
        ),
        "99.91"
    );
    assert_eq!(
        text(
            Scaling {
                div: 10.0,
                add: 10.6,
                ..plain()
            },
            &[20]
        ),
        "12.6"
    );
    assert_eq!(
        text(
            Scaling {
                add: 0.25,
                ..plain()
            },
            &[20]
        ),
        "20.25"
    );
    assert_eq!(
        text(
            Scaling {
                mul: 0.0001,
                ..plain()
            },
            &[20]
        ),
        "0.002"
    );
    assert_eq!(
        text(
            Scaling {
                mul: 10.0,
                ..plain()
            },
            &[20]
        ),
        "200"
    );
    assert_eq!(text(plain(), &[0x00, 0x3C, 0x8D]), "15501");
}

#[test]
fn the_first_word_of_two_is_for_zero() {
    let text = |unit: &str, byte| {
        let scaling = Scaling {
            max: 1.0,
            unit: unit.into(),
            ..plain()
        };
        let value = decode(7, 1, scaling, &[byte]);
        assert_eq!(value.signal.unit_symbol(), "");
        assert_eq!(value.value, Some(f64::from(byte)));
        value.text.unwrap()
    };
    for (unit, zero, one) in [
        ("offon", "off", "on"),
        ("onoff", "on", "off"),
        ("noyes", "no", "yes"),
        ("yesno", "yes", "no"),
    ] {
        assert_eq!(
            (text(unit, 0).as_str(), text(unit, 1).as_str()),
            (zero, one)
        );
    }
}

#[test]
fn states_texts_and_hex() {
    let states = [(1, "PARK"), (2, "DRIVE")].map(|(raw, name)| (raw, name.to_owned()));
    let gear = signal(4, 4, SignalFormat::Enumerated(states.into()));
    let drive = gear.decode(&[0xF2]);
    assert_eq!(
        (drive.value, drive.text.as_deref()),
        (Some(2.0), Some("DRIVE"))
    );
    let unnamed = gear.decode(&[0x05]);
    assert_eq!((unnamed.value, unnamed.text), (Some(5.0), None));

    let text = |offset, length, unit: &str, data: &[u8]| {
        let value = decode(
            offset,
            length,
            Scaling {
                unit: unit.into(),
                ..plain()
            },
            data,
        );
        assert_eq!(value.value, None);
        value.text.unwrap()
    };
    assert_eq!(text(0, 24, "ascii", b"AB "), "AB");
    assert_eq!(text(8, 32, "ascii", b"x\0A\xE9\0"), "Aé");
    assert_eq!(text(8, 16, "hex", &[0xFF, 0x0A, 0x1B]), "0A1B");
    assert_eq!(text(4, 8, "hex", &[0xFF, 0x0A, 0x1B]), "FF0A");
}

#[test]
fn what_is_not_in_the_reply_has_no_value() {
    let decode = |offset, length| decode(offset, length, plain(), &[1, 2]).value;
    assert_eq!(decode(8, 8), Some(2.0));
    assert_eq!(decode(8, 9), None);
    assert_eq!(decode(16, 1), None);
    assert_eq!(decode(0, 0), None);
    assert_eq!(decode(u32::MAX, 8), None);
    assert_eq!(decode(8, u32::MAX), None);
}

#[test]
fn a_number_that_makes_no_sense_has_no_value() {
    let value = |length, scaling| decode(0, length, scaling, &[0; 8]).value;
    assert_eq!(value(63, plain()), Some(0.0));
    assert_eq!(value(64, plain()), None);
    assert_eq!(
        value(
            8,
            Scaling {
                div: 0.0,
                ..plain()
            }
        ),
        None
    );
    assert_eq!(
        value(
            8,
            Scaling {
                add: f64::INFINITY,
                max: 0.0,
                ..plain()
            }
        ),
        None
    );
}

#[test]
fn unit_symbols() {
    assert_eq!(unit_symbol("kilometersPerHour"), "km/h");
    assert_eq!(unit_symbol("unknown"), "");
    assert_eq!(unit_symbol("furlongs"), "furlongs");
}
