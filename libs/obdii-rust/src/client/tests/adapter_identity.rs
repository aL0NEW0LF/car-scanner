use std::collections::BTreeMap;
use std::task::{Context, Poll};
use std::time::Instant;

use super::*;
use crate::simulator::SimulatedAdapter;
use crate::{AdapterCapability, AdapterFamily, AdapterIdentity, ObdTransport};
use AdapterCapability::{BatteryVoltage, CustomFlowControl, ExtendedAddressing, Headers};

/// An ELM327 v2.1, except for the replies in `changes`; `None` is silence: not even a prompt.
fn adapter(changes: &[(&str, Option<&str>)]) -> Adapter {
    let answers = [
        ("ATI", Some("ELM327 v2.1")),
        ("ATRV", Some("12.6V")),
        ("ATFCSM0", Some("OK")),
        ("ATCEA", Some("OK")),
        ("AT@1", Some("OBDII to RS232 Interpreter")),
        ("STI", Some("?")),
    ];
    let car = Adapter::new(&[("010D", &["41 0D 39"]), ("3E00", &["7E 00"])]);
    (answers.iter().chain(changes)).fold(car, |car, &(command, reply)| {
        let lines = reply.as_ref().map(std::slice::from_ref);
        car.first(command, &[lines])
    })
}

fn identity_of(changes: &[(&str, Option<&str>)]) -> AdapterIdentity {
    block_on(adapter(changes).client().0.identify_adapter()).unwrap()
}

fn speed(client: &ObdClient) -> Vec<u8> {
    block_on(client.request(&[0x01, 0x0D])).unwrap()[0]
        .data
        .clone()
}

#[test]
fn an_elm327_is_asked_six_harmless_commands() {
    let (client, log) = adapter(&[]).client();
    let identity = block_on(client.identify_adapter()).unwrap();

    assert_eq!(identity.family, AdapterFamily::Elm327);
    assert_eq!(identity.firmware, None);
    assert_eq!(
        identity.description.as_deref(),
        Some("OBDII to RS232 Interpreter")
    );
    for capability in [ExtendedAddressing, CustomFlowControl, BatteryVoltage] {
        assert_eq!(identity.supports(capability), Some(true), "{capability:?}");
    }
    assert_eq!(
        identity.supports(Headers),
        None,
        "only known once connected"
    );
    assert_eq!(
        log.sent(),
        ["ATI", "ATRV", "ATFCSM0", "ATCEA", "AT@1", "STI"]
    );
}

#[test]
fn an_stn_chip_gives_its_firmware_and_device() {
    // The replies in the examples of its manual. It claims an old ELM327 version, which must not
    // count against it.
    let (client, log) = adapter(&[
        ("ATI", Some("ELM327 v1.4b")),
        ("STI", Some("STN2232 v5.10.3")),
        ("STDI", Some("OBDLink MX+ r3.2.1")),
    ])
    .client();
    let identity = block_on(client.identify_adapter()).unwrap();

    assert_eq!(identity.family, AdapterFamily::Stn);
    assert_eq!(identity.firmware.as_deref(), Some("STN2232 v5.10.3"));
    assert_eq!(identity.description.as_deref(), Some("OBDLink MX+ r3.2.1"));
    assert!(log.sent().ends_with(&["STI".into(), "STDI".into()]));
    // Those hold serial numbers.
    assert_eq!(asked(&log, "STSN") + asked(&log, "AT@2"), 0);

    // One that doesn't name its device: what it said before counts.
    let nameless = identity_of(&[("STI", Some("STN1110 v4.0.1")), ("STDI", Some("?"))]);
    assert_eq!(
        nameless.description.as_deref(),
        Some("OBDII to RS232 Interpreter")
    );
}

#[test]
fn serial_numbers_are_not_kept() {
    let identity = identity_of(&[
        ("STI", Some("STN1110 v4.0.1")),
        ("STDI", Some("OBD Gizmo 111012345678 r1.0")),
    ]);
    assert_eq!(identity.description.as_deref(), Some("OBD Gizmo r1.0"));
    let only_serial_number = identity_of(&[("AT@1", Some("SN:000123456789"))]);
    assert_eq!(only_serial_number.description, None);
}

#[test]
fn a_clone_is_known_by_what_its_version_should_have() {
    let refuses = identity_of(&[("ATCEA", Some("?")), ("ATFCSM0", Some("?"))]);
    assert_eq!(refuses.family, AdapterFamily::Clone);
    assert_eq!(refuses.supports(ExtendedAddressing), Some(false));
    assert_eq!(refuses.supports(CustomFlowControl), Some(false));

    // Elm Electronics never made a 1.5, even if this one can do everything.
    let never_made = identity_of(&[("ATI", Some("ELM327 v1.5"))]);
    assert_eq!(never_made.family, AdapterFamily::Clone);
    assert_eq!(never_made.supports(ExtendedAddressing), Some(true));

    // Each command came with a version: an older one is right to refuse it.
    for (version, command, capability, family) in [
        ("1.3a", "ATCEA", ExtendedAddressing, AdapterFamily::Elm327),
        ("1.4", "ATCEA", ExtendedAddressing, AdapterFamily::Clone),
        ("1.0a", "ATFCSM0", CustomFlowControl, AdapterFamily::Elm327),
        ("1.1", "ATFCSM0", CustomFlowControl, AdapterFamily::Clone),
    ] {
        let name = format!("ELM327 v{version}");
        let old = identity_of(&[("ATI", Some(&name)), (command, Some("?"))]);
        assert_eq!(old.family, family, "{version}");
        assert_eq!(old.supports(capability), Some(false));
    }

    // Without a version there is nothing to compare with.
    let nameless = identity_of(&[("ATI", Some("OBDII")), ("ATCEA", Some("?"))]);
    assert_eq!(nameless.family, AdapterFamily::Unknown);
}

#[test]
fn an_ok_to_everything_proves_nothing() {
    for version in ["ELM327 v2.1", "OBDII"] {
        let identity = identity_of(&[
            ("ATI", Some(version)),
            ("STI", Some("OK")),
            ("ATFCSM0", Some("?")),
        ]);
        assert_eq!(identity.family, AdapterFamily::Clone);
        assert_eq!(identity.supports(ExtendedAddressing), None);
        assert_eq!(identity.supports(CustomFlowControl), Some(false));
    }
    assert_eq!(identity_of(&[("AT@1", Some("OK"))]).description, None);
}

#[test]
fn silence_ends_the_questions_and_the_next_request_still_works() {
    let (client, log) = adapter(&[("ATCEA", None)]).client();
    let identity = block_on(client.identify_adapter()).unwrap();

    assert_eq!(log.now() - log.start(), ms(1_000));
    assert_eq!(identity.family, AdapterFamily::Unknown);
    let known = [(BatteryVoltage, true), (CustomFlowControl, true)];
    assert_eq!(identity.capabilities, BTreeMap::from(known));
    assert_eq!(log.sent().last().unwrap(), "ATCEA");
    assert_eq!(speed(&client), [0x41, 0x0D, 0x39]);
    assert!(log.now() - log.start() <= ms(2_600));
}

#[test]
fn garbage_ends_the_questions_without_a_verdict() {
    let (client, log) = adapter(&[("ATFCSM0", Some("41 0C 1A F8"))]).client();
    let identity = block_on(client.identify_adapter()).unwrap();

    assert_eq!(identity.family, AdapterFamily::Unknown);
    assert_eq!(
        identity.capabilities,
        BTreeMap::from([(BatteryVoltage, true)])
    );
    assert_eq!(log.sent(), ["ATI", "ATRV", "ATFCSM0"]);
    // It may have been a late reply: another one could follow.
    let start = log.now();
    assert_eq!(speed(&client), [0x41, 0x0D, 0x39]);
    assert!(log.now() > start);
}

#[test]
fn a_module_gets_its_flow_control_back() {
    let (client, log) = adapter(&[]).client();
    let cluster = client.module(ModuleAddress::new(0x714, 0x77E).unwrap());
    block_on(cluster.tester_present()).unwrap();
    block_on(client.identify_adapter()).unwrap();
    block_on(cluster.tester_present()).unwrap();

    // Without pointing at all ECUs first, the client would still count on the module's settings.
    let sent = log.sent();
    let position = |command| sent.iter().position(|sent| sent == command).unwrap();
    assert!(position("ATSH7DF") < position("ATI"), "{sent:?}");
    let again = [
        "ATSH714",
        "ATCRA77E",
        "ATFCSH714",
        "ATFCSD300000",
        "ATFCSM1",
        "3E00",
    ];
    assert_eq!(sent[sent.len() - again.len()..], again);
}

#[test]
fn typed_settings_are_set_again() {
    let (client, log) = adapter(&[]).client();
    block_on(client.send_raw("ATCEA12")).unwrap();
    block_on(client.identify_adapter()).unwrap();
    block_on(client.send_raw("010D")).unwrap();
    assert!(log.sent().ends_with(&["ATCEA12".into(), "010D".into()]));
}

#[test]
fn the_write_guard_stays_on() {
    let (client, _) = adapter(&[]).client();
    block_on(client.identify_adapter()).unwrap();
    let typed = block_on(client.send_raw("STPX H:7E0,D:04"));
    assert!(matches!(typed, Err(ObdError::WriteNotAllowed { .. })));
    let request = block_on(client.request(&[0x04]));
    assert!(matches!(request, Err(ObdError::WriteNotAllowed { .. })));
}

#[test]
fn a_lost_connection_is_reported() {
    struct Gone;
    impl ObdTransport for Gone {
        fn poll_read(
            &mut self,
            _: &mut Context<'_>,
            _: &mut [u8],
        ) -> Poll<Result<usize, ObdError>> {
            Poll::Ready(Ok(0))
        }
        fn poll_write(
            &mut self,
            _: &mut Context<'_>,
            bytes: &[u8],
        ) -> Poll<Result<usize, ObdError>> {
            Poll::Ready(Ok(bytes.len()))
        }
        fn now(&self) -> Instant {
            Instant::now()
        }
    }
    let result = block_on(ObdClient::new(Gone).identify_adapter());
    assert!(matches!(result, Err(ObdError::ConnectionLost { .. })));
}

/// A caller may give up at any point: the adapter stays usable, and the questions can be asked
/// again.
#[test]
fn it_can_be_cancelled_anywhere() {
    for polls in 1..60 {
        let car = || SimulatedElm327::new(DemoScenario::IbizaRunning);
        let client = ObdClient::new(car().with_time(SimulatedTime::new()));
        block_on(client.connect()).unwrap();
        let module = client.module(ModuleAddress::new(0x760, 0x768).unwrap());
        block_on(module.tester_present()).unwrap();
        cancel_after(polls, client.identify_adapter());

        assert!(block_on(client.read_pid(0x0C)).is_ok(), "{polls}");
        let identity = block_on(client.identify_adapter()).unwrap();
        assert_eq!(identity.family, AdapterFamily::Elm327, "{polls}");
        assert!(block_on(module.tester_present()).is_ok(), "{polls}");
    }
}

// ---- The simulated adapters ----

/// What the client makes of `adapter`, and that it goes on working after asking.
fn identify(adapter: SimulatedAdapter) -> AdapterIdentity {
    let car = SimulatedElm327::new(DemoScenario::IbizaRunning).with_adapter(adapter);
    let client = ObdClient::new(car.with_time(SimulatedTime::new()));
    block_on(client.connect()).unwrap();
    let identity = block_on(client.identify_adapter()).unwrap();
    block_on(client.read_pid(0x0C)).unwrap();
    let abs = client.module(ModuleAddress::new(0x760, 0x768).unwrap());
    let name = block_on(abs.read_identification()).unwrap().system_name;
    assert!(name.is_some());
    identity
}

fn everything() -> BTreeMap<AdapterCapability, bool> {
    [
        BatteryVoltage,
        CustomFlowControl,
        ExtendedAddressing,
        Headers,
    ]
    .map(|capability| (capability, true))
    .into()
}

#[test]
fn the_simulated_elm327_can_do_everything() {
    let identity = identify(SimulatedAdapter::Elm327);
    assert_eq!(identity.family, AdapterFamily::Elm327);
    assert_eq!(identity.capabilities, everything());
}

#[test]
fn the_simulated_stn_chip_is_recognised() {
    let identity = identify(SimulatedAdapter::Stn2120);
    assert_eq!(identity.family, AdapterFamily::Stn);
    assert_eq!(identity.firmware.as_deref(), Some("STN2120 v5.6.19"));
    assert_eq!(
        identity.description.as_deref(),
        Some("Simulated OBDLink r1.0")
    );
    assert_eq!(identity.capabilities, everything());
}

#[test]
fn the_simulated_limited_clone_refuses_what_it_lacks() {
    let identity = identify(SimulatedAdapter::LimitedClone);
    assert_eq!(identity.family, AdapterFamily::Clone);
    assert_eq!(identity.supports(ExtendedAddressing), Some(false));
    assert_eq!(identity.supports(CustomFlowControl), Some(false));
    assert_eq!(identity.supports(Headers), Some(true));
}

#[test]
fn the_simulated_silent_clone_keeps_working() {
    let identity = identify(SimulatedAdapter::SilentClone);
    assert_eq!(identity.family, AdapterFamily::Unknown);
    assert_eq!(identity.supports(CustomFlowControl), None);
    assert_eq!(identity.supports(BatteryVoltage), Some(true));
}

#[test]
fn an_adapter_without_headers_is_told() {
    let car = Adapter::new(&[("0100", &["41 00 BE 3E B8 10"]), ("ATH1", &["?"])]);
    let (client, _) = car.client();
    block_on(client.connect()).unwrap();
    let identity = block_on(client.identify_adapter()).unwrap();
    assert_eq!(identity.supports(Headers), Some(false));
}
