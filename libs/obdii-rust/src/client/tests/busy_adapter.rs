//! The adapter may still be at work for a connection that was dropped or lost when the next one
//! starts.

use std::pin::pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
use std::time::Instant;

use super::*;

/// How a [`LastingAdapter`] behaves.
#[derive(Clone)]
struct Traits {
    /// Its replies to `ATZ`, each with its prompt; none means that it never finishes one.
    banners: Vec<&'static str>,
    reset: u64,
    /// What it can't carry out: it answers `?`.
    refused: &'static str,
    /// Whether the characters right behind the one that stopped it are lost too.
    loses_the_rest: bool,
    /// Whether it reads what arrives during a reset afterwards, instead of losing it.
    buffers: bool,
    /// How much later than usual its word that it stopped arrives.
    stop: u64,
    search: u64,
    /// Whether a character stops it; if not, it is busy until it is done.
    can_be_stopped: bool,
    header: &'static str,
}

/// A header with which 0100 takes as long as a search.
const SEARCHING: &str = "SEARCHING";
const ELM: &str = "\r\rELM327 v1.5\r\r>";

impl Default for Traits {
    fn default() -> Self {
        Self {
            banners: vec![ELM],
            reset: 600,
            refused: "",
            loses_the_rest: false,
            buffers: false,
            stop: 20,
            search: 8_000,
            can_be_stopped: true,
            header: "7DF",
        }
    }
}

/// An ELM327 that outlives its connections. As the datasheet says, any character stops it while
/// it waits for the car, and is discarded; when idle, it ignores spaces and a CR alone repeats
/// the last command. Its header stays until a reset.
struct State {
    traits: Traits,
    start: Instant,
    now: Instant,
    output: VecDeque<(Instant, String)>,
    line: String,
    last: String,
    waiting_until: Instant,
    deaf_until: Instant,
    free_at: Instant,
    echo: bool,
    header: String,
    carried_out: Vec<String>,
    /// What went to the car, with the header it had.
    requests: Vec<String>,
}

#[derive(Clone)]
struct LastingAdapter(Arc<Mutex<State>>);

impl LastingAdapter {
    fn new(traits: Traits) -> Self {
        let now = Instant::now();
        Self(Arc::new(Mutex::new(State {
            header: traits.header.to_owned(),
            traits,
            start: now,
            now,
            output: VecDeque::new(),
            line: String::new(),
            last: String::new(),
            waiting_until: now,
            deaf_until: now,
            free_at: now,
            echo: true,
            carried_out: vec![],
            requests: vec![],
        })))
    }

    fn with<T>(&self, use_it: impl FnOnce(&mut State) -> T) -> T {
        use_it(&mut self.0.lock().unwrap())
    }

    fn carried_out(&self) -> Vec<String> {
        self.with(|state| state.carried_out.clone())
    }

    fn elapsed(&self) -> Duration {
        self.with(|state| state.now - state.start)
    }

    /// Something it says by itself, or that is still on its way.
    fn say(self, text: &str, after: u64) -> Self {
        self.with(|state| {
            state
                .output
                .push_back((state.now + ms(after), format!("{text}\r\r>")))
        });
        self
    }

    /// Leaves it waiting for the car, in the middle of a request.
    fn searching(self) -> Self {
        self.with(|state| {
            state.header = SEARCHING.into();
            state.echo = false;
            "0100\r".chars().for_each(|c| state.receive(c));
            state.now += ms(500);
        });
        self
    }

    /// A new connection to it. Closing it doesn't stop the adapter.
    fn client(&self) -> ObdClient {
        ObdClient::new(Link(self.clone()))
    }

    /// Polls `future` until `time` has passed, then drops it.
    fn run_for<T>(&self, time: Duration, future: impl Future<Output = T>) {
        let end = self.elapsed() + time;
        let mut future = pin!(future);
        let mut cx = Context::from_waker(Waker::noop());
        while self.elapsed() < end && future.as_mut().poll(&mut cx).is_pending() {}
    }
}

impl State {
    fn receive(&mut self, c: char) {
        let is_waiting = self.now < self.waiting_until;
        if self.now < self.deaf_until
            || is_waiting && !self.traits.can_be_stopped && !self.traits.buffers
        {
            return;
        }
        if is_waiting && self.traits.can_be_stopped {
            self.waiting_until = self.now;
            self.free_at = self.now;
            self.output.pop_back();
            self.output
                .push_back((self.now + ms(self.traits.stop), "STOPPED\r\r>".into()));
            if self.traits.loses_the_rest {
                self.deaf_until = self.now + ms(10);
            }
        } else if c == '\r' {
            let line = std::mem::take(&mut self.line);
            if !line.is_empty() {
                self.last = line;
            }
            self.carry_out(&self.last.clone());
        } else if c != ' ' {
            self.line.push(c);
        }
    }

    fn carry_out(&mut self, command: &str) {
        self.carried_out.push(command.to_owned());
        let start = self.now.max(self.free_at);
        if command == "ATZ" {
            self.restore_defaults();
            self.free_at = start + ms(self.traits.reset);
            if !self.traits.buffers {
                self.deaf_until = self.free_at;
            }
            for (i, &banner) in (0..).zip(&self.traits.banners) {
                self.output
                    .push_back((self.free_at + ms(i * 100), banner.into()));
            }
            return;
        }
        let echo = if self.echo {
            format!("{command}\r")
        } else {
            String::new()
        };
        let mut time = 30;
        let answer = match command {
            _ if command == self.traits.refused => "?".into(),
            "ATD" => {
                self.restore_defaults();
                "OK".into()
            }
            "ATI" => "ELM327 v1.5".into(),
            "ATDPN" => "6".into(),
            "ATDP" => "ISO 15765-4 (CAN 11/500)".into(),
            "ATRV" => "12.4V".into(),
            "ATE0" => {
                self.echo = false;
                "OK".into()
            }
            _ if command.starts_with("ATSH") => {
                command[4..].clone_into(&mut self.header);
                "OK".into()
            }
            _ if command.starts_with("AT") => "OK".into(),
            _ if !is_hex(command) => "?".into(),
            _ => {
                self.requests.push(format!("{} {command}", self.header));
                let is_search = command == "0100" && self.header == SEARCHING;
                time = if is_search { self.traits.search } else { 60 };
                match command {
                    _ if self.header != "7DF" => "NO DATA".into(),
                    "0100" => "7E8064100001800010000".into(),
                    "0120" => "7E80641200000000000".into(),
                    "010C" => "7E804410C1AF8".into(),
                    "010D" => "7E803410D39".into(),
                    _ => "NO DATA".to_owned(),
                }
            }
        };
        self.free_at = start + ms(time);
        if is_hex(command) {
            self.waiting_until = self.free_at;
        }
        self.output
            .push_back((self.free_at, format!("{echo}{answer}\r\r>")));
    }

    fn restore_defaults(&mut self) {
        self.header = "7DF".into();
        self.echo = true;
    }
}

struct Link(LastingAdapter);

impl ObdTransport for Link {
    fn poll_read(
        &mut self,
        _cx: &mut Context<'_>,
        buffer: &mut [u8],
    ) -> Poll<Result<usize, ObdError>> {
        self.0.with(|state| {
            if state
                .output
                .front()
                .is_none_or(|(ready, _)| *ready > state.now)
            {
                return Poll::Pending;
            }
            let (_, text) = state.output.pop_front().unwrap();
            buffer[..text.len()].copy_from_slice(text.as_bytes());
            Poll::Ready(Ok(text.len()))
        })
    }

    fn poll_write(&mut self, _cx: &mut Context<'_>, bytes: &[u8]) -> Poll<Result<usize, ObdError>> {
        self.0.with(|state| {
            bytes
                .iter()
                .for_each(|&byte| state.receive(char::from(byte)))
        });
        Poll::Ready(Ok(bytes.len()))
    }

    fn now(&self) -> Instant {
        self.0.with(|state| state.now)
    }

    /// In small steps, so that a test can stop in between.
    fn poll_time(&mut self, cx: &mut Context<'_>, deadline: Instant) -> Option<Poll<()>> {
        self.0
            .with(|state| state.now = deadline.min(state.now + ms(5)));
        Some(if self.now() == deadline {
            Poll::Ready(())
        } else {
            cx.waker().wake_by_ref();
            Poll::Pending
        })
    }
}

/// Connects and checks that the replies are in step and that requests go to all ECUs.
fn assert_connects(adapter: &LastingAdapter, what: &str) -> AdapterInfo {
    let client = adapter.client();
    let info = block_on(client.connect())
        .unwrap_or_else(|error| panic!("{what}: {error} after {:?}", adapter.carried_out()));
    assert_eq!(
        info.protocol.as_deref(),
        Some("ISO 15765-4 (CAN 11/500)"),
        "{what}"
    );
    assert_eq!(info.battery_voltage, Some(12.4), "{what}");
    adapter.with(|state| state.requests.clear());
    assert_eq!(
        block_on(client.read_pid(0x0D)).unwrap().text,
        "57",
        "{what}"
    );
    assert_eq!(
        block_on(client.read_pid(0x0C)).unwrap().text,
        "1726",
        "{what}"
    );
    assert_eq!(
        adapter.with(|state| state.requests.clone()),
        ["7DF 010D", "7DF 010C"],
        "{what}"
    );
    info
}

#[test]
fn an_idle_adapter_gets_no_more_than_it_needs() {
    let adapter = LastingAdapter::new(Traits::default());
    block_on(adapter.client().connect()).unwrap();
    let expected = [
        "ATZ", "ATE0", "ATL0", "ATS0", "ATAT1", "ATH1", "ATSP6", "0100",
    ];
    assert_eq!(adapter.carried_out()[..8], expected);
    // 0.6 s for the reset, 30 to 60 ms for each of the others, and 0.15 s to see that it is idle.
    assert!(adapter.elapsed() < ms(1_500), "{:?}", adapter.elapsed());
}

#[test]
fn a_busy_adapter_is_stopped_and_reset() {
    for loses_the_rest in [false, true] {
        for stop in [20, 140, 400, 900] {
            let adapter = LastingAdapter::new(Traits {
                loses_the_rest,
                stop,
                ..Traits::default()
            })
            .searching();
            let info = assert_connects(
                &adapter,
                &format!("loses the rest: {loses_the_rest}, stops after {stop} ms"),
            );
            assert_eq!(info.adapter_version.as_deref(), Some("ELM327 v1.5"));
        }
    }
}

/// Setting up a K-line can take several seconds, during which nothing stops some adapters.
#[test]
fn an_adapter_that_cannot_be_stopped_is_waited_for() {
    for buffers in [false, true] {
        for search in (1_000..=12_000).step_by(500) {
            let traits = Traits {
                buffers,
                search,
                can_be_stopped: false,
                ..Traits::default()
            };
            let adapter = LastingAdapter::new(traits).searching();
            assert_connects(
                &adapter,
                &format!("busy for {search} ms, buffers: {buffers}"),
            );
        }
    }
}

#[test]
fn replies_still_on_their_way_are_dropped() {
    for reply in [
        "7E803410D39",
        "OK",
        "?",
        "NO DATA",
        "12.4V",
        "7E8037F0122\r7E9",
    ] {
        for after in [0, 100, 200, 400, 700] {
            let adapter = LastingAdapter::new(Traits::default()).say(reply, after);
            assert_connects(&adapter, &format!("{reply} after {after} ms"));
        }
    }
    let several = (0..4).fold(LastingAdapter::new(Traits::default()), |adapter, i| {
        adapter.say("7E803410D39", 100 + i * 200)
    });
    assert_connects(&several, "four");
}

/// The user stops the connection and starts it again, at any moment of the handshake.
#[test]
fn a_dropped_connection_does_not_spoil_the_next() {
    for buffers in [false, true] {
        for after in (0..=1_500).step_by(50) {
            let adapter = LastingAdapter::new(Traits {
                buffers,
                reset: 1_000,
                ..Traits::default()
            });
            adapter.run_for(ms(after), adapter.client().connect());
            assert_connects(
                &adapter,
                &format!("stopped after {after} ms, buffers: {buffers}"),
            );
        }
    }
}

/// The same without a new link: the client goes on with what the adapter still has to say.
#[test]
fn a_dropped_connect_can_be_followed_by_another_call() {
    for after in (5..=1_500).step_by(5) {
        let adapter = LastingAdapter::new(Traits {
            stop: 100,
            ..Traits::default()
        })
        .searching();
        let client = adapter.client();
        adapter.run_for(ms(after), client.connect());
        // It may not be set up yet, but the reply is its own.
        assert_eq!(
            block_on(client.read_battery_voltage()).unwrap(),
            Some(12.4),
            "{after} ms"
        );
        block_on(client.connect()).unwrap();
        assert_eq!(
            block_on(client.read_pid(0x0D)).unwrap().text,
            "57",
            "{after} ms"
        );
    }
}

#[test]
fn a_request_of_the_earlier_connection_is_never_repeated() {
    for loses_the_rest in [false, true] {
        let adapter = LastingAdapter::new(Traits {
            loses_the_rest,
            ..Traits::default()
        })
        .searching();
        adapter.with(|state| state.requests.clear());
        block_on(adapter.client().connect()).unwrap();
        let requests = adapter.with(|state| state.requests.clone());
        assert_eq!(
            requests
                .iter()
                .filter(|request| request.ends_with(" 0100"))
                .count(),
            1,
            "{requests:?}"
        );
        assert!(!adapter.carried_out().contains(&String::new()));
    }
}

#[test]
fn banners_of_all_kinds() {
    let kinds: [(&str, &[&str]); 9] = [
        ("twice", &[ELM, ELM]),
        ("behind a prompt of its own", &["ATZ\r\r>", ELM]),
        ("another name", &["\r\rOBDII v1.5\r\r>"]),
        ("no version", &["ELM 327\r>"]),
        ("OK", &["OK\r\r>"]),
        ("nothing", &["\r\r>"]),
        ("refused", &["?\r\r>"]),
        ("in pieces", &["ATZ\r\r\rELM3", "27 v1.5", "\r\r>"]),
        ("never finished", &[]),
    ];
    for (kind, banners) in kinds {
        for reset in [300, 1_000, 2_000] {
            let traits = Traits {
                banners: banners.to_vec(),
                reset,
                buffers: true,
                header: "714",
                ..Traits::default()
            };
            assert_connects(
                &LastingAdapter::new(traits),
                &format!("{kind} after {reset} ms"),
            );
        }
    }
}

/// Neither a banner nor `ATD`: then the settings are put back one by one, once the protocol is
/// known.
#[test]
fn without_any_reset_the_header_is_set_before_the_next_request() {
    let traits = Traits {
        banners: vec!["\r\r>"],
        refused: "ATD",
        ..Traits::default()
    };
    let adapter = LastingAdapter::new(traits);
    assert_connects(&adapter, "no reset");
    let sent = adapter.carried_out();
    let position = |command: &str| {
        sent.iter()
            .position(|sent| sent == command)
            .unwrap_or_else(|| panic!("{command}: {sent:?}"))
    };
    for command in ["ATCEA", "ATSH7DF", "ATAR"] {
        assert!(position(command) > position("ATDPN"), "{sent:?}"); // before, it would spoil the search
    }
}

/// It would take minutes, and look like a car that doesn't answer.
#[test]
fn a_dead_adapter_is_given_up_during_the_set_up() {
    let (transport, log) = ScriptedTransport::new(|_| vec![]);
    let start = log.now();
    let result = block_on(ObdClient::new(transport).connect());
    assert!(
        matches!(result, Err(ObdError::Timeout { .. })),
        "{result:?}"
    );
    assert!(log.now() - start <= ms(19_000), "{:?}", log.now() - start);
}

#[test]
fn an_adapter_that_wakes_up_during_the_set_up_is_still_put_back_to_its_defaults() {
    let mut commands = 0;
    let (transport, log) = ScriptedTransport::new(move |command| {
        commands += usize::from(command != " ");
        let reply = match command {
            _ if commands <= 2 => return vec![], // ATZ and ATI
            "0100" => "7E806410000180000",
            " " => return vec![],
            _ => "OK",
        };
        vec![(ms(30), format!("{reply}\r\r>"))]
    });
    block_on(ObdClient::new(transport).connect()).unwrap();
    let sent = requests(&log);
    assert_eq!(sent[..2], ["ATZ", "ATI"]);
    let defaults = sent
        .iter()
        .position(|sent| sent == "ATD")
        .expect("put back to its defaults");
    // The settings are lost with that, so they follow again.
    assert_eq!(
        sent[defaults + 1..defaults + 6],
        ["ATE0", "ATL0", "ATS0", "ATAT1", "ATH1"]
    );
}
