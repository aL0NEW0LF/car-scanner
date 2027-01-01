//! Whole sessions, recorded and replayed.

use super::*;
use crate::{RecordingTransport, ReplayTransport, Transcript, TranscriptEvent};

/// A log with these exchanges, 100 ms each. `None` is a command without a reply.
fn log(exchanges: &[(&str, Option<&str>)]) -> Transcript {
    let mut events = vec![];
    for (i, (command, reply)) in (0..).zip(exchanges) {
        let end = if *command == " " { "" } else { "\r" };
        events.push(TranscriptEvent::sent(
            ms(i * 100),
            format!("{command}{end}"),
        ));
        if let Some(reply) = reply {
            let reply = format!("{reply}\r\r>");
            events.push(TranscriptEvent::received(ms(i * 100 + 99), reply));
        }
    }
    Transcript::new(events)
}

fn both_timings(log: &Transcript) -> [ReplayTransport; 2] {
    [
        ReplayTransport::new(log.clone()),
        ReplayTransport::new(log.clone()).with_recorded_delays(),
    ]
}

// ---- Recorded with the simulated car ----

/// What an app does in a short session, to compare.
async fn short_session(client: &ObdClient) -> Result<(AdapterInfo, String), ObdError> {
    let info = client.connect().await?;
    let results = (
        client.read_pid(0x0C).await?,
        client.read_pids(&[0x05, 0x0D, 0x42]).await?,
        client.read_trouble_codes().await?,
        client.read_readiness().await?,
        client.read_freeze_frame(0).await?,
        client.read_monitor_tests().await?,
        client.scan_modules(&client.obd_modules()).await?,
        client.send_raw("ATRV").await?,
        client.clear_trouble_codes().await,
    );
    Ok((info, format!("{results:?}")))
}

fn recorded(scenario: DemoScenario) -> ((AdapterInfo, String), Transcript) {
    let car = SimulatedElm327::new(scenario)
        .with_time(SimulatedTime::new())
        .with_seed(7);
    let recorder = RecordingTransport::new(car);
    let recording = recorder.recording();
    let client = ObdClient::with_options(recorder, allowed());
    let results = block_on(short_session(&client)).unwrap();
    (results, recording.transcript())
}

#[test]
fn a_recorded_session_replays_with_the_same_results() {
    for scenario in [
        DemoScenario::IbizaRunning,
        DemoScenario::Can29Bit,
        DemoScenario::GearboxFault,
    ] {
        let (results, transcript) = recorded(scenario);
        let loaded: Transcript = transcript.to_string().parse().unwrap();
        assert_eq!(loaded, transcript);
        for replay in both_timings(&loaded) {
            let progress = replay.progress();
            let client = ObdClient::with_options(replay, allowed());
            assert_eq!(block_on(short_session(&client)).unwrap(), results);
            assert!(progress.is_complete());
        }
    }
}

#[test]
fn a_redacted_session_replays_with_the_vin_masked() {
    let ((info, results), transcript) = recorded(DemoScenario::IbizaRunning);
    let text = transcript.with_vin_redacted().to_string();
    // "SIM001", the end of the VIN, without the headers of the frames.
    let has_vin = |text: &str| {
        let data = text.replace("\\r7E821", "").replace("\\r7E822", "");
        data.contains("53494D303031")
    };
    assert!(has_vin(&transcript.to_string()));
    assert!(!has_vin(&text));

    let replay = ReplayTransport::new(text.parse().unwrap());
    let client = ObdClient::with_options(replay, allowed());
    let (masked, replayed) = block_on(short_session(&client)).unwrap();
    assert_eq!(masked.vin.as_deref(), Some("DEMXXXXXXXXXXXXXX"));
    assert_eq!(
        AdapterInfo {
            vin: info.vin.clone(),
            ..masked
        },
        info
    );
    assert_eq!(replayed, results);
}

/// Wherever the client does without an answer, this is no reason to.
#[test]
fn no_fallback_hides_that_a_request_has_changed() {
    let (_, transcript) = recorded(DemoScenario::IbizaRunning);
    let is_request = |event: &TranscriptEvent| event.sent_data().is_some_and(|data| data != b" ");
    let requests = transcript.events.iter().filter(|event| is_request(event));
    for changed in 0..requests.count() {
        let mut transcript = transcript.clone();
        let mut requests = transcript
            .events
            .iter_mut()
            .filter(|event| is_request(event));
        let event = requests.nth(changed).unwrap();
        *event = TranscriptEvent::sent(event.at, "ATI0\r");
        let replay = ReplayTransport::new(transcript);
        let progress = replay.progress();
        let client = ObdClient::with_options(replay, allowed());
        match block_on(short_session(&client)) {
            Err(ObdError::ReplayMismatch { .. }) => {}
            // The result of the clear is compared, not passed on.
            Ok((_, results)) => assert!(results.contains("ReplayMismatch"), "{changed}"),
            Err(error) => panic!("{changed}: {error}"),
        }
        assert!(!progress.is_complete());
    }
}

// ---- Logs of other versions ----

const AFTER_ATL0: [(&str, Option<&str>); 9] = [
    ("ATS0", Some("OK")),
    ("ATAT1", Some("OK")),
    ("ATH1", Some("OK")),
    ("ATSP6", Some("OK")),
    ("0100", Some("7E806410000180000")),
    ("ATDPN", Some("6")),
    ("ATDP", Some("ISO 15765-4 (CAN 11/500)")),
    ("ATRV", Some("12.4V")),
    ("0902", Some("NO DATA")),
];

/// Logs of versions that sent `ATZ` once, whatever the reply, must keep replaying.
#[test]
fn logs_of_older_versions_replay() {
    let banner = Some("ELM327 v2.1");
    let (e0, l0) = (("ATE0", Some("ATE0\rOK")), ("ATL0", Some("OK")));
    for (name, start) in [
        ("usual", vec![("ATZ", Some("ATZ\r\r\rELM327 v2.1")), e0, l0]),
        ("no banner", vec![("ATZ", Some("OK")), e0, l0]),
        ("empty", vec![("ATZ", Some("")), e0, l0]),
        (
            "ATZ unanswered",
            vec![("ATZ", None), ("ATI", banner), e0, l0],
        ),
        (
            "ATZ unanswered, interrupted",
            vec![("ATZ", None), (" ", None), ("ATI", banner), e0, l0],
        ),
        (
            "two banners",
            vec![("ATZ", banner), ("ATE0", banner), ("ATL0", Some("OK"))],
        ),
        (
            "busy",
            vec![("ATZ", Some("STOPPED")), ("ATE0", Some("?")), l0],
        ),
    ] {
        for replay in both_timings(&log(&[&start[..], &AFTER_ATL0].concat())) {
            let progress = replay.progress();
            let info = block_on(ObdClient::new(replay).connect());
            let info = info.unwrap_or_else(|error| panic!("{name}: {error}"));
            assert!(info.supported_pids.iter().eq(&[0x0C, 0x0D]), "{name}");
            assert!(progress.is_complete(), "{name}");
        }
    }
}

// ---- A real car ----

/// What connecting exchanges with a 2026 BAIC U5 Plus through an ELM327 v2.1 clone. 7E8 is the
/// engine, 7E9 the gearbox.
///
/// The replies were captured with another client, and given for use under this project's license
/// by the Ecuvo team (obd-kotlin issue #1). They are arranged in the order in which this client
/// asks for them, and those to `0180` and `ATDP` are made up. The VIN was masked with zeros.
const BAIC: [(&str, Option<&str>); 16] = [
    ("ATZ", Some("ELM327 v2.1")),
    ("ATE0", Some("OK")),
    ("ATL0", Some("OK")),
    ("ATS0", Some("OK")),
    ("ATAT1", Some("OK")),
    ("ATH1", Some("OK")),
    ("ATSP6", Some("OK")),
    ("0100", Some("7E8064100BE3EB813\r7E9064100D8188013")),
    ("ATDPN", Some("6")),
    ("0120", Some("7E80641208005A011\r7E90641208001A001")),
    ("0140", Some("7E8064140FED00401\r7E9064140C08C0000")),
    ("0160", Some("7E806416002000001")),
    ("0180", Some("NO DATA")),
    ("ATDP", Some("ISO 15765-4 (CAN 11/500)")),
    ("ATRV", Some("13.2V")),
    (
        "0902",
        Some("7E81014490201000000\r7E82100000000000000\r7E82200000000000000"),
    ),
];

fn with_baic(
    exchanges: &[(&str, Option<&str>)],
    check: impl AsyncFnOnce(&ObdClient) -> Result<(), ObdError>,
) {
    let replay = ReplayTransport::new(log(&[&BAIC[..], exchanges].concat()));
    let progress = replay.progress();
    let client = ObdClient::new(replay.with_recorded_delays());
    block_on(async {
        assert_eq!(client.connect().await?.vin, None); // zeros aren't a VIN
        check(&client).await
    })
    .unwrap();
    assert!(progress.is_complete());
}

/// Both ECUs answered a request for the speed with the coolant temperature, read just before it.
#[test]
fn a_repeated_coolant_reply_is_not_taken_for_the_speed() {
    let coolant = Some("7E803410580\r7E903410580"); // 128 km/h if decoded blindly
    let exchanges = [
        ("0105", coolant),
        ("010D", coolant),
        ("010C", Some("7E804410C150C\r7E904410C1504")),
        ("010D", Some("7E803410D1E\r7E903410D1E")),
    ];
    with_baic(&exchanges, async |client| {
        assert_eq!(client.read_pid(0x05).await?.text, "88");
        let error = client.read_pid(0x0D).await.unwrap_err();
        assert!(matches!(error, ObdError::Adapter { command, .. } if command == "010D"));
        // The replies after it are matched to the right requests.
        assert_eq!(client.read_pid(0x0C).await?.text, "1347");
        assert_eq!(client.read_pid(0x0D).await?.text, "30");
        Ok(())
    });
}

/// The engine refuses mode 01 at its own address, but answers it at the one for every ECU.
#[test]
fn a_mode_refused_at_the_module_still_works_for_every_ecu() {
    let exchanges = [
        ("ATSH7E0", Some("OK")),
        ("ATCRA7E8", Some("OK")),
        ("010D", Some("7E8037F0111")),
        ("ATSH7DF", Some("OK")),
        ("ATAR", Some("OK")),
        ("010D", Some("7E803410D00\r7E903410D00")),
    ];
    with_baic(&exchanges, async |client| {
        let engine = client.module(ModuleAddress::new(0x7E0, 0x7E8).unwrap());
        let error = engine.request(&[0x01, 0x0D]).await.unwrap_err();
        assert!(matches!(
            error,
            ObdError::NegativeResponse {
                service: 0x01,
                code: 0x11
            }
        ));
        assert_eq!(client.read_pid(0x0D).await?.text, "0");
        Ok(())
    });
}

/// The car goes silent while the adapter still answers; then the adapter stops halfway through a
/// reply, and the link drops. Each stage is a different error.
#[test]
fn a_silent_car_a_stuck_adapter_and_a_lost_link_are_told_apart() {
    let silent = [
        ("010D", Some("NO DATA")),
        ("ATRV", Some("12.4V")),
        ("010C", Some("NO DATA")),
        ("ATRV", Some("12.1V")),
    ];
    let mut log = log(&[&BAIC[..], &silent].concat());
    let end = log.events.last().unwrap().at;
    log.events.extend([
        TranscriptEvent::sent(end, "010C\r"),
        TranscriptEvent::received(end + ms(100), "NO DATA\r"), // no prompt
        TranscriptEvent::connection_lost(end + ms(9967)),
    ]);
    let client = ObdClient::new(ReplayTransport::new(log).with_recorded_delays());
    block_on(async {
        client.connect().await.unwrap();
        for voltage in [12.4, 12.1] {
            let pid = if voltage > 12.3 { 0x0D } else { 0x0C };
            let error = client.read_pid(pid).await.unwrap_err();
            assert!(matches!(error, ObdError::NoData { .. }));
            assert_eq!(client.read_battery_voltage().await.unwrap(), Some(voltage));
        }
        let error = client.read_pid(0x0C).await.unwrap_err();
        assert!(matches!(error, ObdError::Timeout { .. }));
        let error = client.read_pid(0x0D).await.unwrap_err();
        assert!(matches!(error, ObdError::ConnectionLost { .. }));
    });
}
