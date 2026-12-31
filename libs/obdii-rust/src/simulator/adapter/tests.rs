use std::time::Duration;

use super::*;
use crate::blocking::Elm327;
use crate::frame_parser::{Bus, EcuResponse, read};
use crate::test_support::plain_block_on;

/// A terminal on a simulated adapter, in simulated time.
struct Terminal {
    elm: Elm327,
    time: SimulatedTime,
}

impl Terminal {
    fn new(scenario: DemoScenario) -> Self {
        Self::with_adapter(scenario, SimulatedAdapter::Elm327)
    }

    fn with_adapter(scenario: DemoScenario, adapter: SimulatedAdapter) -> Self {
        let time = SimulatedTime::new();
        let simulator = SimulatedElm327::new(scenario)
            .with_adapter(adapter)
            .with_seed(1)
            .with_time(time.clone());
        Self {
            elm: Elm327::new(simulator),
            time,
        }
    }

    /// Set up for the car's protocol, with headers.
    fn on_the_bus(scenario: DemoScenario) -> Self {
        let terminal = Self::new(scenario);
        let protocol = if scenario == DemoScenario::Can29Bit {
            "ATSP7"
        } else {
            "ATSP6"
        };
        terminal.set(&["ATE0", protocol, "ATH1"]);
        terminal
    }

    fn send(&self, command: &str) -> Vec<String> {
        self.elm.send(command).unwrap()
    }

    fn set(&self, commands: &[&str]) {
        for command in commands {
            assert_eq!(self.send(command), ["OK"], "{command}");
        }
    }

    /// The one ECU's answer to a request, as hex.
    #[track_caller]
    fn ask(&self, request: &str) -> String {
        let lines = self.send(request);
        let reply = read(&lines, Bus::Can11, true, None);
        assert!(reply.damaged.is_empty(), "{lines:?}");
        let [EcuResponse { data, .. }] = &reply.responses[..] else {
            panic!("not one answer to {request}: {lines:?}");
        };
        data.iter().map(|byte| format!("{byte:02X}")).collect()
    }

    /// Points the adapter at a module outside the OBD range.
    fn point_at(&self, request_id: &str, response_id: &str) {
        self.set(&[&format!("ATSH{request_id}"), &format!("ATCRA{response_id}")]);
    }
}

// ---- The adapter ----

#[test]
fn the_raw_output_of_a_reset() {
    let time = SimulatedTime::new();
    let mut simulator = SimulatedElm327::new(DemoScenario::IbizaRunning).with_time(time.clone());
    "ATZ\r".bytes().for_each(|byte| simulator.receive(byte));
    time.advance(Duration::from_millis(599));
    let mut cx = Context::from_waker(std::task::Waker::noop());
    let mut buffer = [0; 64];
    assert!(
        simulator.poll_read(&mut cx, &mut buffer).is_pending(),
        "a reset takes a while"
    );
    time.advance(Duration::from_millis(1));
    let Poll::Ready(Ok(count)) = simulator.poll_read(&mut cx, &mut buffer) else {
        panic!("no output");
    };
    assert_eq!(&buffer[..count], b"ATZ\r\rELM327 v2.1\r\r>");
}

#[test]
fn settings_change_the_layout_until_a_reset() {
    let terminal = Terminal::new(DemoScenario::IbizaRunning);
    assert_eq!(
        terminal.send("0100"),
        ["41 00 BE 3E A0 13"],
        "after a search"
    );
    assert_eq!(terminal.send("ATDP"), ["AUTO, ISO 15765-4 (CAN 11/500)"]);
    terminal.set(&["ATE0", "ATH1"]);
    assert_eq!(terminal.send("0100"), ["7E8 06 41 00 BE 3E A0 13"]);
    terminal.set(&["ATS0"]);
    assert_eq!(terminal.send("0100"), ["7E8064100BE3EA013"]);
    assert_eq!(terminal.send("ATZ"), ["ELM327 v2.1"]);
    assert_eq!(terminal.send("0100"), ["41 00 BE 3E A0 13"]);
}

#[test]
fn a_long_reply_without_headers() {
    let terminal = Terminal::new(DemoScenario::IbizaRunning);
    terminal.set(&["ATS0", "ATSP6"]);
    assert_eq!(
        terminal.send("0902"),
        [
            "014",
            "0:49020144454D",
            "1:4F30454C4D3332",
            "2:3753494D303031"
        ]
    );
}

#[test]
fn what_the_adapter_does_not_know() {
    let terminal = Terminal::new(DemoScenario::IbizaRunning);
    for unknown in ["ATXYZ", "HELLO", "0", "STI", "ATFCSM1", "ATSPD"] {
        assert_eq!(terminal.send(unknown), ["?"], "{unknown}");
    }
    terminal.set(&["ATSP3"]);
    assert_eq!(
        terminal.send("0100"),
        ["NO DATA"],
        "another protocol than the car's"
    );
}

#[test]
fn each_kind_of_adapter() {
    let scenario = DemoScenario::IbizaRunning;
    let stn = Terminal::with_adapter(scenario, SimulatedAdapter::Stn2120);
    assert_eq!(stn.send("ATI"), ["ELM327 v1.4b"]);
    assert_eq!(stn.send("STI"), ["STN2120 v5.6.19"]);
    let clone = Terminal::with_adapter(scenario, SimulatedAdapter::LimitedClone);
    assert_eq!(clone.send("ATCEA40"), ["?"]);

    let silent = Terminal::with_adapter(scenario, SimulatedAdapter::SilentClone);
    assert!(matches!(
        silent.elm.send("ATCEA40"),
        Err(ObdError::Timeout { .. })
    ));
    assert_eq!(
        silent.send("ATI"),
        ["ELM327 v2.1"],
        "and it goes on working"
    );
}

#[test]
fn with_the_ignition_off_only_the_adapter_answers() {
    let terminal = Terminal::new(DemoScenario::IgnitionOff);
    assert_eq!(terminal.send("ATRV"), ["12.4V"]);
    assert_eq!(terminal.send("0100"), ["UNABLE TO CONNECT"]);
    terminal.set(&["ATSP6"]);
    assert_eq!(terminal.send("0100"), ["CAN ERROR"]);
}

#[test]
fn a_flaky_clone_drops_replies_but_never_mixes_them_up() {
    let time = SimulatedTime::new();
    let simulator = SimulatedElm327::new(DemoScenario::FlakyClone)
        .with_seed(7)
        .with_time(time);
    let elm = Elm327::new(simulator);
    elm.send("ATSP6").unwrap();
    let mut lost = 0;
    for _ in 0..300 {
        for (request, answer) in [("010C", "41 0C"), ("0105", "41 05")] {
            let lines = elm.send(request).unwrap();
            assert_eq!(lines.len(), 1);
            if lines[0] == "NO DATA" {
                lost += 1;
            } else {
                assert!(lines[0].starts_with(answer), "{request}: {lines:?}");
            }
        }
    }
    assert!((10..100).contains(&lost), "{lost}");
}

#[test]
fn it_answers_in_real_time_too() {
    let start = Instant::now();
    let reply = plain_block_on(async {
        let elm = crate::Elm327::new(SimulatedElm327::new(DemoScenario::IbizaRunning));
        elm.send("ATWS").await
    });
    assert_eq!(reply.unwrap(), ["ELM327 v2.1"]);
    assert!(
        start.elapsed() >= Duration::from_millis(300),
        "{:?}",
        start.elapsed()
    );
}

// ---- The engine ----

#[test]
fn the_car_warms_up_and_drives() {
    let terminal = Terminal::on_the_bus(DemoScenario::IbizaRunning);
    let value = |request: &str| {
        let answer = terminal.ask(request);
        u32::from_str_radix(&answer[4..], 16).unwrap()
    };
    let idling = value("010C") / 4;
    assert!((900..1_000).contains(&idling), "{idling} rpm, cold");
    assert!(value("010D") <= 1, "standing");
    let coolant = value("0105") - 40;
    assert!((11..=14).contains(&coolant), "{coolant} °C");

    // In the middle of the cruise of the drive loop, many loops later.
    terminal.time.advance(Duration::from_secs(70 * 10 + 35));
    let speed = value("010D");
    assert!((77..=83).contains(&speed), "{speed} km/h");
    let coolant = value("0105") - 40;
    assert!((88..=91).contains(&coolant), "{coolant} °C");
}

#[test]
fn several_values_at_once_leave_out_what_it_lacks() {
    let terminal = Terminal::on_the_bus(DemoScenario::IbizaRunning);
    let answer = terminal.ask("0133995E46");
    assert_eq!(answer, "4133654634");
    assert_eq!(terminal.send("0199"), ["NO DATA"]);
}

#[test]
fn codes_can_be_cleared_and_the_misfire_comes_back() {
    let terminal = Terminal::on_the_bus(DemoScenario::IbizaRunning);
    assert_eq!(terminal.ask("03"), "430203010171");
    assert_eq!(terminal.ask("07"), "47010420");
    assert_eq!(
        terminal.ask("020200"),
        "4202000301",
        "the freeze frame's code"
    );
    assert_eq!(
        terminal.ask("0101"),
        "410182076504",
        "light on, two codes, one test left"
    );
    assert_eq!(terminal.ask("0A"), "7F0A11", "no permanent codes");

    assert_eq!(terminal.ask("04"), "44");
    assert_eq!(terminal.ask("03"), "4300");
    assert_eq!(terminal.ask("07"), "4700");
    assert_eq!(terminal.ask("020200"), "4202000000");
    assert_eq!(
        terminal.ask("0101"),
        "410100776565",
        "every test starts again"
    );

    terminal.time.advance(Duration::from_secs(300));
    assert_eq!(terminal.ask("0101"), "410100076500", "all complete");
    assert_eq!(
        terminal.ask("07"),
        "47010301",
        "the misfire was never fixed"
    );
}

#[test]
fn a_car_whose_codes_were_just_cleared() {
    let terminal = Terminal::on_the_bus(DemoScenario::CodesCleared);
    assert_eq!(terminal.ask("03"), "4300");
    assert_eq!(
        terminal.ask("0131"),
        "41310000",
        "no distance since the clear"
    );
    terminal.point_at("760", "768");
    let lines = terminal.send("1902FF");
    assert_eq!(
        lines.last().unwrap(),
        "768 07 59 02 FF 40 35 00 28",
        "the ABS keeps its code"
    );
}

#[test]
fn a_test_outside_its_limits_goes_with_a_code() {
    let terminal = Terminal::on_the_bus(DemoScenario::IbizaRunning);
    // The catalyst: value 18350, at least 22938.
    assert_eq!(terminal.ask("0621"), "4621800547AE599AFFFF");
    terminal.ask("04");
    assert_eq!(
        terminal.ask("0621"),
        "462180050000000000 00".replace(' ', ""),
        "not run yet"
    );
    terminal.time.advance(Duration::from_secs(300));
    assert_eq!(
        terminal.ask("0621"),
        "462180055D5C599AFFFF",
        "within, but close"
    );
}

#[test]
fn the_gearbox_can_have_the_fault() {
    let terminal = Terminal::on_the_bus(DemoScenario::GearboxFault);
    let codes = read(&terminal.send("03"), Bus::Can11, true, None).responses;
    let codes: Vec<_> = codes
        .iter()
        .map(|r| (r.ecu.as_str(), &r.data[..]))
        .collect();
    assert_eq!(
        codes,
        [
            ("7E8", &[0x43, 0x00][..]),
            ("7E9", &[0x43, 0x01, 0x07, 0x30])
        ]
    );
}

// ---- The other modules ----

#[test]
fn modules_answer_at_their_own_addresses() {
    let terminal = Terminal::on_the_bus(DemoScenario::IbizaRunning);
    terminal.set(&["ATSH760"]);
    assert_eq!(
        terminal.send("3E00"),
        ["NO DATA"],
        "outside what is shown by default"
    );
    for (request, response, name) in [
        ("7E0", "7E8", "ENGINE"),
        ("7E1", "7E9", "GEARBOX"),
        ("760", "768", "ABS ESP"),
        ("770", "778", "AIRBAG"),
        ("750", "758", "BODY"),
        ("720", "728", "CLUSTER"),
    ] {
        terminal.point_at(request, response);
        let name: String = name.bytes().map(|byte| format!("{byte:02X}")).collect();
        assert_eq!(terminal.ask("22F197"), format!("62F197{name}"));
    }
}

#[test]
fn what_modules_refuse() {
    let terminal = Terminal::on_the_bus(DemoScenario::IbizaRunning);
    terminal.point_at("7E1", "7E9");
    assert_eq!(terminal.ask("1003"), "5003003201F4");
    for (request, refusal) in [
        ("1002", "7F1012"),
        ("221234", "7F2231"),
        ("22F1", "7F2213"),
        ("14000000", "7F1431"),
        ("2E123400", "7F2E11"),
        ("03", "7F0311"),
    ] {
        assert_eq!(terminal.ask(request), refusal, "{request}");
    }
    assert_eq!(
        terminal.send("3E80"),
        ["NO DATA"],
        "it was asked not to answer"
    );
}

#[test]
fn both_ways_to_read_and_clear_the_engine_codes_agree() {
    let terminal = Terminal::on_the_bus(DemoScenario::IbizaRunning);
    terminal.set(&["ATSH7E0"]);
    // P0301 and P0171 confirmed, P0420 pending.
    assert_eq!(terminal.ask("1902FF"), "5902FF030100A8017100A804200024");
    assert_eq!(terminal.ask("14FFFFFF"), "54");
    assert_eq!(terminal.ask("03"), "4300");
    assert_eq!(terminal.ask("1901AF"), "5901FF000000", "none left");
    assert_eq!(
        terminal.ask("190150"),
        "5901FF000003",
        "but not tested again yet"
    );
}

#[test]
fn a_slow_module_asks_for_time_first() {
    let terminal = Terminal::on_the_bus(DemoScenario::IbizaRunning);
    terminal.point_at("760", "768");
    let lines = terminal.send("190208");
    assert_eq!(lines, ["768 03 7F 19 78", "768 07 59 02 FF 40 35 00 28"]);
}

#[test]
fn manufacturer_values_follow_the_drive() {
    let terminal = Terminal::on_the_bus(DemoScenario::IbizaRunning);
    terminal.set(&["ATSH7E0"]);
    assert_eq!(terminal.ask("22100D"), "62100D00", "neutral");
    assert_eq!(terminal.ask("2210E0"), "6210E0000242F5", "148213 km");
    terminal.time.advance(Duration::from_secs(35));
    assert_eq!(terminal.ask("22100D"), "62100D05", "fifth gear");
}

#[test]
fn a_car_on_29_bit_can() {
    let terminal = Terminal::on_the_bus(DemoScenario::Can29Bit);
    assert_eq!(terminal.send("0100"), ["18 DA F1 10 06 41 00 BE 3E A0 13"]);
    terminal.point_at("DA18F1", "18DAF118");
    assert_eq!(
        terminal.send("22F197"),
        [
            "18 DA F1 18 10 0A 62 F1 97 47 45 41",
            "18 DA F1 18 21 52 42 4F 58 00 00 00"
        ]
    );
    // A manufacturer's own IDs: the rest needs flow control sent by hand.
    terminal.point_at("17FC007B", "17FE007B");
    assert_eq!(terminal.send("22F187").len(), 1);
    terminal.set(&["ATFCSH17FC007B", "ATFCSD300000", "ATFCSM1"]);
    assert_eq!(terminal.send("22F187").len(), 3);
}

#[test]
fn a_module_behind_an_extended_address_needs_its_own_flow_control() {
    let terminal = Terminal::on_the_bus(DemoScenario::IbizaRunning);
    terminal.point_at("6F1", "640");
    assert_eq!(terminal.send("3E00"), ["NO DATA"], "without its address");

    terminal.set(&["ATCEA40"]);
    assert_eq!(terminal.send("3E00"), ["640 F1 02 7E 00"]);
    assert_eq!(
        terminal.send("22F187"),
        ["640 F1 10 0E 62 F1 87 53 49"],
        "the rest never comes"
    );

    terminal.set(&["ATFCSH6F1", "ATFCSD300000", "ATFCSM1"]);
    assert_eq!(terminal.send("22F187").len(), 1, "flow control for nobody");
    terminal.set(&["ATFCSD40300000"]);
    assert_eq!(
        terminal.send("22F187"),
        [
            "640 F1 10 0E 62 F1 87 53 49",
            "640 F1 21 4D 30 4A 42 45 30",
            "640 F1 22 30 30 31 00 00 00"
        ]
    );
}

/// What a write guard has to know: the engine takes the address for the length.
#[test]
fn an_extended_address_makes_another_request_for_other_modules() {
    let terminal = Terminal::on_the_bus(DemoScenario::IbizaRunning);
    assert_ne!(terminal.ask("03"), "4300");
    terminal.set(&["ATCEA04"]);
    terminal.send("1800FF00");
    terminal.set(&["ATCEA"]);
    assert_eq!(terminal.ask("03"), "4300", "04 has cleared them");
}
