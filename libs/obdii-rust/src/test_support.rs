//! Adapters for the tests. Their time is made up: it moves on only when nothing else can
//! happen.

use std::collections::VecDeque;
use std::future::Future;
use std::pin::pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};
use std::time::{Duration, Instant};

use crate::{ObdError, ObdTransport};

pub(crate) fn ms(milliseconds: u64) -> Duration {
    Duration::from_millis(milliseconds)
}

/// Answers a command with itself, `delay` after it was sent.
pub(crate) fn echo(command: &str, delay: Duration) -> Vec<(Duration, String)> {
    vec![(delay, format!("{command}-reply\r\r>"))]
}

/// The simplest way to run a future: it knows nothing of timers or sockets.
pub(crate) fn plain_block_on<T>(future: impl Future<Output = T>) -> T {
    struct Unpark(Thread);
    impl Wake for Unpark {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = Waker::from(Arc::new(Unpark(thread::current())));
    let mut cx = Context::from_waker(&waker);
    let mut future = pin!(future);
    loop {
        match future.as_mut().poll(&mut cx) {
            Poll::Ready(result) => return result,
            Poll::Pending => thread::park(),
        }
    }
}

/// Polls `future` up to `polls` times and drops it, as a cancelled caller would. The
/// result, if it was faster.
pub(crate) fn cancel_after<T>(polls: usize, future: impl Future<Output = T>) -> Option<T> {
    let mut cx = Context::from_waker(Waker::noop());
    let mut future = pin!(future);
    (0..polls).find_map(|_| match future.as_mut().poll(&mut cx) {
        Poll::Ready(result) => Some(result),
        Poll::Pending => None,
    })
}

/// What an adapter saw, still there after the driver took it.
#[derive(Clone)]
pub(crate) struct Log(Arc<Mutex<Record>>);

struct Record {
    start: Instant,
    now: Instant,
    sent: Vec<String>,
    written: String,
    dropped: bool,
}

impl Log {
    fn new() -> Self {
        let start = Instant::now();
        Self(Arc::new(Mutex::new(Record {
            start,
            now: start,
            sent: Vec::new(),
            written: String::new(),
            dropped: false,
        })))
    }

    fn with<T>(&self, use_it: impl FnOnce(&mut Record) -> T) -> T {
        use_it(&mut self.0.lock().unwrap())
    }

    pub(crate) fn now(&self) -> Instant {
        self.with(|record| record.now)
    }

    /// When nothing had been sent yet.
    pub(crate) fn start(&self) -> Instant {
        self.with(|record| record.start)
    }

    /// The commands that the adapter got, whole.
    pub(crate) fn sent(&self) -> Vec<String> {
        self.with(|record| record.sent.clone())
    }

    /// Forgets the commands so far.
    pub(crate) fn clear(&self) {
        self.with(|record| record.sent.clear());
    }

    /// Every character that the adapter got.
    pub(crate) fn written(&self) -> String {
        self.with(|record| record.written.clone())
    }

    /// Whether the driver let go of the transport.
    pub(crate) fn dropped(&self) -> bool {
        self.with(|record| record.dropped)
    }
}

type Script = dyn FnMut(&str) -> Vec<(Duration, String)> + Send;

/// Answers each command with the pieces that a script gives, each at its time after the
/// command.
pub(crate) struct ScriptedTransport {
    script: Box<Script>,
    pieces: VecDeque<(Instant, String)>,
    line: String,
    strict: bool,
    /// Takes one byte at a time, every other time it is asked.
    slow_writes: bool,
    ready_to_write: bool,
    log: Log,
}

impl ScriptedTransport {
    pub(crate) fn new(
        script: impl FnMut(&str) -> Vec<(Duration, String)> + Send + 'static,
    ) -> (Self, Log) {
        let log = Log::new();
        let transport = Self {
            script: Box::new(script),
            pieces: VecDeque::new(),
            line: String::new(),
            strict: false,
            slow_writes: false,
            ready_to_write: false,
            log: log.clone(),
        };
        (transport, log)
    }

    /// Panics if a command comes before the reply to the last one was read.
    pub(crate) fn strict(mut self) -> Self {
        self.strict = true;
        self
    }

    pub(crate) fn slow_writes(mut self) -> Self {
        self.slow_writes = true;
        self
    }

    fn receive(&mut self, c: char) {
        assert!(
            !self.strict || self.pieces.is_empty(),
            "{c:?} came too early"
        );
        self.log.with(|record| record.written.push(c));
        // A space alone is the interruption.
        let command = match c {
            '\r' => std::mem::take(&mut self.line),
            ' ' if self.line.is_empty() => " ".to_owned(),
            _ => return self.line.push(c),
        };
        let now = self.now();
        let reply = (self.script)(&command);
        self.log.with(|record| record.sent.push(command));
        self.pieces
            .extend(reply.into_iter().map(|(delay, text)| (now + delay, text)));
    }
}

impl ObdTransport for ScriptedTransport {
    fn poll_read(
        &mut self,
        _cx: &mut Context<'_>,
        buffer: &mut [u8],
    ) -> Poll<Result<usize, ObdError>> {
        let now = self.now();
        if self.pieces.front().is_none_or(|(ready, _)| *ready > now) {
            return Poll::Pending;
        }
        let (_, text) = self.pieces.pop_front().unwrap();
        buffer[..text.len()].copy_from_slice(text.as_bytes());
        Poll::Ready(Ok(text.len()))
    }

    fn poll_write(&mut self, cx: &mut Context<'_>, bytes: &[u8]) -> Poll<Result<usize, ObdError>> {
        if self.slow_writes {
            self.ready_to_write = !self.ready_to_write;
            if self.ready_to_write {
                cx.waker().wake_by_ref();
                return Poll::Pending;
            }
        }
        let count = if self.slow_writes { 1 } else { bytes.len() };
        for &byte in &bytes[..count] {
            self.receive(char::from(byte));
        }
        Poll::Ready(Ok(count))
    }

    fn now(&self) -> Instant {
        self.log.now()
    }

    fn poll_time(&mut self, cx: &mut Context<'_>, deadline: Instant) -> Option<Poll<()>> {
        let next = self.pieces.front().map(|(ready, _)| *ready);
        let piece = next.filter(|ready| *ready <= deadline);
        self.log
            .with(|record| record.now = piece.unwrap_or(deadline));
        Some(if piece.is_some() {
            cx.waker().wake_by_ref(); // there is something to read now
            Poll::Pending
        } else {
            Poll::Ready(())
        })
    }
}

impl Drop for ScriptedTransport {
    fn drop(&mut self) {
        // The lock is poisoned if the test failed: don't panic again.
        if let Ok(mut record) = self.log.0.lock() {
            record.dropped = true;
        }
    }
}

/// An adapter that never finishes one command by itself. As the ELM327 datasheet says,
/// any character interrupts it and is discarded; when idle, it ignores spaces and a CR
/// alone repeats the last command.
pub(crate) struct BusyAdapter {
    slow_command: &'static str,
    busy: bool,
    line: String,
    last: String,
    output: VecDeque<u8>,
    log: Log,
}

impl BusyAdapter {
    /// It carries this out, but its reply gets lost.
    pub(crate) const LOST: &'static str = "LOST";

    pub(crate) fn new(slow_command: &'static str) -> (Self, Log) {
        let log = Log::new();
        let adapter = Self {
            slow_command,
            busy: false,
            line: String::new(),
            last: String::new(),
            output: VecDeque::new(),
            log: log.clone(),
        };
        (adapter, log)
    }

    fn carry_out(&mut self) {
        let line = std::mem::take(&mut self.line);
        if !line.is_empty() {
            self.last = line;
        }
        let command = self.last.clone();
        self.log.with(|record| record.sent.push(command.clone()));
        if command == self.slow_command {
            self.busy = true;
        } else if command != Self::LOST {
            self.output.extend(format!("{command}-reply\r\r>").bytes());
        }
    }
}

impl ObdTransport for BusyAdapter {
    fn poll_read(
        &mut self,
        _cx: &mut Context<'_>,
        buffer: &mut [u8],
    ) -> Poll<Result<usize, ObdError>> {
        if self.output.is_empty() {
            return Poll::Pending;
        }
        let count = buffer.len().min(self.output.len());
        for (slot, byte) in buffer.iter_mut().zip(self.output.drain(..count)) {
            *slot = byte;
        }
        Poll::Ready(Ok(count))
    }

    fn poll_write(&mut self, _cx: &mut Context<'_>, bytes: &[u8]) -> Poll<Result<usize, ObdError>> {
        for c in bytes.iter().copied().map(char::from) {
            self.log.with(|record| record.written.push(c));
            match c {
                _ if self.busy => {
                    self.busy = false;
                    self.output.extend(b"STOPPED\r\r>");
                }
                '\r' => self.carry_out(),
                ' ' => {}
                _ => self.line.push(c),
            }
        }
        Poll::Ready(Ok(bytes.len()))
    }

    fn now(&self) -> Instant {
        self.log.now()
    }

    /// In steps of a second, so that a test can stop in between.
    fn poll_time(&mut self, cx: &mut Context<'_>, deadline: Instant) -> Option<Poll<()>> {
        let next = deadline.min(self.now() + ms(1_000));
        self.log.with(|record| record.now = next);
        Some(if next == deadline {
            Poll::Ready(())
        } else {
            cx.waker().wake_by_ref();
            Poll::Pending
        })
    }
}
