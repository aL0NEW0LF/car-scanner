//! For tests: a simulated car at the end of a link that can go wrong.

use std::collections::{HashMap, HashSet};
use std::io;
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Context, Poll, Waker};
use std::time::Instant;

use gpui_kit::{Entity, TestAppContext};
use obdii::simulator::{DemoScenario, SimulatedElm327, SimulatedTime};
use obdii::{ObdError, ObdTransport};

use crate::adapter::Adapter;
use crate::scanner::Scanner;

/// What goes wrong. Clones are about the same adapter, and so are all the links to it.
#[derive(Clone, Default)]
pub struct Faults(Arc<Mutex<State>>);

#[derive(Default)]
struct State {
    /// What the adapter says to everything but its own commands, instead of asking the car.
    silence: Option<String>,
    /// Instead of the car's own reply to a command; `None` never finishes.
    replies: HashMap<String, Option<String>>,
    /// Commands that the car gets even if its reply is another.
    carried_out: HashSet<String>,
    /// The reply to this comes once the car is woken up.
    hangs_at: Option<String>,
    /// The connection drops while waiting for the next reply to this.
    drops_at: Option<String>,
    unplugged: bool,
    opened: usize,
    sent: Vec<String>,
    waker: Option<Waker>,
}

impl Faults {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap()
    }

    /// The ignition is turned off.
    pub fn fall_asleep(&self) {
        self.stay_silent("NO DATA");
    }

    /// The same, in the words of another adapter.
    pub fn stay_silent(&self, reply: &str) {
        self.state().silence = Some(reply.into());
    }

    pub fn wake_up(&self) {
        let mut state = self.state();
        state.silence = None;
        state.hangs_at = None;
        if let Some(waker) = state.waker.take() {
            waker.wake();
        }
    }

    /// The reply to `command` doesn't come until [`wake_up`](Self::wake_up).
    pub fn hang_at(&self, command: &str) {
        self.state().hangs_at = Some(command.into());
    }

    /// The links to the adapter drop, and there won't be another one.
    pub fn unplug(&self) {
        self.state().unplugged = true;
    }

    pub fn plug_in(&self) {
        self.state().unplugged = false;
    }

    pub fn reply(&self, command: &str, reply: &str) {
        let reply = Some(reply.to_owned());
        self.state().replies.insert(command.into(), reply);
    }

    /// Takes [`reply`](Self::reply) back.
    pub fn own_reply(&self, command: &str) {
        self.state().replies.remove(command);
    }

    pub fn never_finish(&self, command: &str) {
        self.state().replies.insert(command.into(), None);
    }

    /// Only the reply gets lost: the car does what it is told.
    pub fn carry_out(&self, command: &str) {
        self.state().carried_out.insert(command.into());
    }

    /// The connection drops at the next `command`. The adapter is still there.
    pub fn drop_at(&self, command: &str) {
        self.state().drops_at = Some(command.into());
    }

    /// How often someone tried to open a link to the adapter.
    pub fn times_opened(&self) -> usize {
        self.state().opened
    }

    /// Makes `scanner` find this adapter and a `car`, whatever it connects to.
    pub fn take_over(&self, scanner: &Entity<Scanner>, car: DemoScenario, cx: &mut TestAppContext) {
        let faults = self.clone();
        let open = move |_: Adapter| {
            let link = faults.open(car);
            Box::pin(async { link }) as _
        };
        scanner.update(cx, |scanner, _| scanner.open_links_with(Arc::new(open)));
    }

    /// Connects `scanner` to a new adapter in `car`.
    pub fn connect(scanner: &Entity<Scanner>, car: DemoScenario, cx: &mut TestAppContext) -> Self {
        let faults = Self::default();
        faults.take_over(scanner, car, cx);
        scanner.update(cx, |scanner, cx| scanner.connect(Adapter::Demo(car), cx));
        cx.run_until_parked();
        faults
    }

    fn open(&self, car: DemoScenario) -> io::Result<Box<dyn ObdTransport>> {
        let mut state = self.state();
        state.opened += 1;
        if state.unplugged {
            return Err(io::ErrorKind::NotFound.into());
        }
        drop(state);
        Ok(Box::new(FakeLink::to(car, self)))
    }

    pub fn times_sent(&self, command: &str) -> usize {
        let state = self.state();
        state.sent.iter().filter(|sent| *sent == command).count()
    }
}

/// The reply to `0902` of a computer with this VIN.
pub fn vin_frames(ecu: &str, vin: &str) -> String {
    let hex: String = vin.bytes().map(|byte| format!("{byte:02X}")).collect();
    let (first, rest) = hex.split_at(6);
    let (second, third) = rest.split_at(14);
    format!("{ecu}1014490201{first}\r{ecu}21{second}\r{ecu}22{third}")
}

pub struct FakeLink {
    car: SimulatedElm327,
    faults: Faults,
    dropped: bool,
    command: String,
    /// What the car itself says is thrown away, up to its prompt.
    discards: bool,
    /// What is left to read of a reply that isn't the car's; `None` while the car speaks.
    reply: Option<Vec<u8>>,
}

impl FakeLink {
    pub fn new(scenario: DemoScenario) -> (Self, Faults) {
        let faults = Faults::default();
        (Self::to(scenario, &faults), faults)
    }

    fn to(scenario: DemoScenario, faults: &Faults) -> Self {
        Self {
            car: SimulatedElm327::new(scenario).with_time(SimulatedTime::new()),
            faults: faults.clone(),
            dropped: false,
            command: String::new(),
            discards: false,
            reply: None,
        }
    }
}

const LOST: ObdError = ObdError::ConnectionLost { cause: None };

impl ObdTransport for FakeLink {
    fn poll_read(
        &mut self,
        cx: &mut Context<'_>,
        buffer: &mut [u8],
    ) -> Poll<Result<usize, ObdError>> {
        {
            let mut state = self.faults.state();
            if state.drops_at.take_if(|at| *at == self.command).is_some() {
                self.dropped = true;
            }
            self.dropped |= state.unplugged;
            if self.dropped {
                return Poll::Ready(Err(LOST));
            }
            if state.hangs_at.as_ref() == Some(&self.command) {
                state.waker = Some(cx.waker().clone());
                return Poll::Pending;
            }
        }
        while self.discards {
            let mut byte = [0];
            match self.car.poll_read(cx, &mut byte) {
                Poll::Ready(Ok(_)) => self.discards = byte[0] != b'>',
                other => return other,
            }
        }
        let Some(reply) = &mut self.reply else {
            return self.car.poll_read(cx, buffer);
        };
        if reply.is_empty() {
            return Poll::Pending;
        }
        let length = reply.len().min(buffer.len());
        buffer[..length].copy_from_slice(&reply[..length]);
        reply.drain(..length);
        Poll::Ready(Ok(length))
    }

    fn poll_write(&mut self, cx: &mut Context<'_>, bytes: &[u8]) -> Poll<Result<usize, ObdError>> {
        let mut state = self.faults.state();
        self.dropped |= state.unplugged;
        if self.dropped {
            return Poll::Ready(Err(LOST));
        }
        self.command = String::from_utf8_lossy(bytes).trim_end().to_owned();
        state.sent.push(self.command.clone());
        let silence = state
            .silence
            .as_ref()
            .filter(|_| !self.command.starts_with("AT"));
        let reply = match state.replies.get(&self.command) {
            Some(reply) => Some(reply.as_ref()),
            None => silence.map(Some),
        };
        self.reply = reply.map(|reply| {
            let text = reply.map(|reply| format!("{reply}\r\r>"));
            text.unwrap_or_default().into_bytes()
        });
        if self.reply.is_some() {
            self.discards = state.carried_out.contains(&self.command);
            if !self.discards {
                return Poll::Ready(Ok(bytes.len()));
            }
        }
        self.car.poll_write(cx, bytes)
    }

    fn now(&self) -> Instant {
        self.car.now()
    }

    fn poll_time(&mut self, cx: &mut Context<'_>, deadline: Instant) -> Option<Poll<()>> {
        if self.faults.state().hangs_at.as_ref() == Some(&self.command) {
            // No time passes: otherwise it would be over at once.
            return Some(Poll::Pending);
        }
        self.car.poll_time(cx, deadline)
    }
}
