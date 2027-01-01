//! For tests: a simulated car at the end of a link that can go wrong.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Context, Poll};
use std::time::Instant;

use obdii::simulator::{DemoScenario, SimulatedElm327, SimulatedTime};
use obdii::{ObdError, ObdTransport};

/// What goes wrong. Clones are about the same link.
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
    /// The connection drops for good while waiting for the reply to this.
    drops_at: Option<String>,
    dropped: bool,
    sent: Vec<String>,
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
        self.state().silence = None;
    }

    pub fn unplug(&self) {
        self.state().dropped = true;
    }

    pub fn reply(&self, command: &str, reply: &str) {
        let reply = Some(reply.to_owned());
        self.state().replies.insert(command.into(), reply);
    }

    pub fn never_finish(&self, command: &str) {
        self.state().replies.insert(command.into(), None);
    }

    /// Only the reply gets lost: the car does what it is told.
    pub fn carry_out(&self, command: &str) {
        self.state().carried_out.insert(command.into());
    }

    pub fn drop_at(&self, command: &str) {
        self.state().drops_at = Some(command.into());
    }

    pub fn times_sent(&self, command: &str) -> usize {
        let state = self.state();
        state.sent.iter().filter(|sent| *sent == command).count()
    }
}

pub struct FakeLink {
    car: SimulatedElm327,
    faults: Faults,
    command: String,
    /// What the car itself says is thrown away, up to its prompt.
    discards: bool,
    /// What is left to read of a reply that isn't the car's; `None` while the car speaks.
    reply: Option<Vec<u8>>,
}

impl FakeLink {
    pub fn new(scenario: DemoScenario) -> (Self, Faults) {
        let faults = Faults::default();
        let link = Self {
            car: SimulatedElm327::new(scenario).with_time(SimulatedTime::new()),
            faults: faults.clone(),
            command: String::new(),
            discards: false,
            reply: None,
        };
        (link, faults)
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
            if state.drops_at.as_ref() == Some(&self.command) {
                state.dropped = true;
            }
            if state.dropped {
                return Poll::Ready(Err(LOST));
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
        if state.dropped {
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
        self.car.poll_time(cx, deadline)
    }
}
