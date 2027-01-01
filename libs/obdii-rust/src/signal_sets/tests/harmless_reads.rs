//! A signal set is downloaded: whatever it says, and even if the client may write, it only gets
//! harmless reads sent.

use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Instant;

use async_io::block_on;

use super::*;
use crate::simulator::{DemoScenario, SimulatedElm327, SimulatedTime};
use crate::{ObdOptions, ObdTransport};

/// A simulated adapter, and every command that it got.
struct Tapped {
    adapter: SimulatedElm327,
    sent: Sent,
}

#[derive(Clone, Default)]
struct Sent(Arc<Mutex<Vec<u8>>>);

impl Sent {
    /// The commands since the last time.
    fn take(&self) -> Vec<String> {
        let sent = String::from_utf8(std::mem::take(&mut *self.0.lock().unwrap())).unwrap();
        sent.split_terminator('\r').map(str::to_owned).collect()
    }
}

impl ObdTransport for Tapped {
    fn poll_read(
        &mut self,
        cx: &mut Context<'_>,
        buffer: &mut [u8],
    ) -> Poll<Result<usize, ObdError>> {
        self.adapter.poll_read(cx, buffer)
    }

    fn poll_write(&mut self, cx: &mut Context<'_>, bytes: &[u8]) -> Poll<Result<usize, ObdError>> {
        let written = self.adapter.poll_write(cx, bytes);
        if let Poll::Ready(Ok(count)) = written {
            self.sent.0.lock().unwrap().extend(&bytes[..count]);
        }
        written
    }

    fn now(&self) -> Instant {
        self.adapter.now()
    }

    fn poll_time(&mut self, cx: &mut Context<'_>, deadline: Instant) -> Option<Poll<()>> {
        self.adapter.poll_time(cx, deadline)
    }
}

/// A client that may write.
fn connected() -> (ObdClient, Sent) {
    let sent = Sent::default();
    let adapter = Tapped {
        adapter: SimulatedElm327::new(DemoScenario::IbizaRunning).with_time(SimulatedTime::new()),
        sent: sent.clone(),
    };
    let options = ObdOptions {
        allow_writes: true,
        ..ObdOptions::default()
    };
    let client = ObdClient::with_options(adapter, options);
    block_on(client.connect()).unwrap();
    sent.take();
    (client, sent)
}

/// A command of the ABS that nothing is wrong with.
fn good() -> SignalCommand {
    command(&format!(
        r#"{{ "hdr": "760", "rax": "768", "cmd": {{"22": "F197"}}, "freq": 60, {SIGNALS} }}"#
    ))
}

#[test]
fn only_sessions_for_reading_are_started() {
    let (client, sent) = connected();
    let before = |session| SignalCommand {
        diagnostic_session: Some(session),
        ..good()
    };
    let after = |session| SignalCommand {
        session_after: Some(session),
        ..good()
    };
    for with_session in [&before as &dyn Fn(u8) -> SignalCommand, &after] {
        let mut started = Vec::new();
        for session in 0..=0xFF {
            let command = with_session(session);
            let result = block_on(client.read_signals(&command));
            let sent = sent.take();
            if command.address().is_none() {
                assert!(
                    matches!(result, Err(ObdError::InvalidCommand { .. })),
                    "{result:?}"
                );
                assert!(sent.is_empty(), "a refused command sends nothing: {sent:?}");
            }
            assert!(!sent.iter().any(|it| ObdClient::is_write(it)), "{sent:?}");
            if sent.iter().any(|it| it.starts_with("10")) {
                started.push(session);
            }
        }
        assert_eq!(started, [0x00, 0x01, 0x03, 0x81, 0x92, 0xC0]);
    }
}

#[test]
fn commands_changed_in_code_are_checked_too() {
    let (client, sent) = connected();
    assert!(good().address().is_some());
    for bad in [
        SignalCommand {
            service: 0x2E,
            ..good()
        },
        SignalCommand {
            service: 0x14,
            ..good()
        },
        SignalCommand {
            service: 0x04,
            identifier: 0,
            ..good()
        },
        SignalCommand {
            service: 0x31,
            ..good()
        },
        SignalCommand {
            service: 0x19,
            ..good()
        },
        SignalCommand {
            service: 0x21,
            identifier: 0x100,
            ..good()
        },
        SignalCommand {
            service: 0x01,
            identifier: 0x10C,
            ..good()
        },
        SignalCommand {
            identifier: 0xF190,
            ..good()
        },
        SignalCommand {
            diagnostic_session: Some(0x02),
            ..good()
        },
        SignalCommand {
            session_after: Some(0x82),
            ..good()
        },
    ] {
        assert_eq!(bad.address(), None, "{bad:?}");
        let error = block_on(client.read_signals(&bad)).unwrap_err();
        assert!(
            matches!(error, ObdError::InvalidCommand { .. }),
            "{error:?}"
        );
    }
    assert_eq!(sent.take(), [""; 0]);
}

/// The client reads those of OBD-II itself. Modules behind extended addresses could take one for
/// something else.
#[test]
fn obd_requests_do_not_go_to_extended_addresses() {
    let with_service = |service| SignalCommand {
        header: "6F1".into(),
        receive_address: None,
        extended_address: Some("12".into()),
        service,
        identifier: 0x0C,
        ..good()
    };
    assert_eq!(with_service(0x01).address(), None);
    assert!(with_service(0x21).address().is_some());
}

/// Files made of valid and odd pieces, in thousands of combinations.
#[test]
fn nothing_but_reads_ever_leaves() {
    const PIECES: [&str; 23] = [
        "760", "768", "7E0", "7DF", "6F1", "001", "7FF", "DA10", "01", "03", "04", "05", "07",
        "12", "F1", "02", "2E", "14", "0", "-1", "FFFF", "", "zz",
    ];
    const SERVICES: [&str; 10] = ["01", "21", "22", "22", "22", "2E", "04", "14", "31", "11"];
    let (client, sent) = connected();
    let mut state = 7_u64;
    let mut random = |below: usize| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (state >> 33) as usize % below
    };
    let mut read = 0;
    let mut services = BTreeSet::new();
    for _ in 0..20_000 {
        let header = PIECES[random(PIECES.len())];
        let reply = PIECES[random(PIECES.len())];
        let mut json = format!(r#"{{ "hdr": "{header}", "rax": "{reply}", "#);
        for key in ["eax", "pri", "tst", "din", "dout"] {
            if random(5) == 0 {
                json += &format!(r#""{key}": "{}", "#, PIECES[random(PIECES.len())]);
            }
        }
        let service = SERVICES[random(SERVICES.len())];
        let identifier = if random(2) == 0 {
            "F197"
        } else {
            PIECES[random(PIECES.len())]
        };
        json += &format!(r#""cmd": {{"{service}": "{identifier}"}}, "freq": 1, {SIGNALS} }}"#);
        // One that can't be read is an error, as it is alone in its file.
        let Ok(set) = file(&[&json]).parse::<SignalSet>() else {
            continue;
        };
        for command in &set.commands {
            if !command
                .address()
                .is_some_and(|address| client.can_reach(address))
            {
                continue;
            }
            read += 1;
            let _ = block_on(client.read_signals(command));
            for sent in sent.take().iter().filter(|sent| !sent.starts_with("AT")) {
                assert!(!ObdClient::is_write(sent), "{json}: {sent}");
                services.insert(sent[..2].to_owned());
            }
        }
    }
    assert!(read > 200, "only {read} were sent");
    assert_eq!(
        services.into_iter().collect::<Vec<_>>(),
        ["01", "10", "21", "22"]
    );
}
