use std::fmt;
use std::future::{Future, poll_fn};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex as SyncMutex, PoisonError};
use std::task::{Context, Poll, Waker, ready};
use std::time::{Duration, Instant};

use async_io::Timer;
use async_lock::Mutex;

use crate::{ObdError, ObdTransport};

/// How long to wait for a late reply before the adapter is interrupted.
const RESYNC_WAIT: Duration = Duration::from_secs(1);
const INTERRUPT_WAIT: Duration = Duration::from_millis(500);

/// An ECU has 5 seconds for its answer after `7F xx 78`. The adapter then listens for
/// others, and shows its prompt.
const ANNOUNCED_WAIT: Duration = Duration::from_secs(6);
const MAX_ANNOUNCED_WAITS: usize = 5;

/// Any character stops a busy adapter, which discards it; an idle one ignores spaces.
/// Not a CR: that would make an idle adapter repeat its last command.
const INTERRUPT: &str = " ";

/// How long to wait for a sign of life when connecting. Most busy adapters stop within this. It
/// is short because every connection pays for it: what comes later is recognised by the
/// set-up.
const QUIET: Duration = Duration::from_millis(150);
const SETTLE_LIMIT: Duration = Duration::from_secs(2);

/// Longer timeouts are cut to this one, so that adding one to a time can't overflow.
const MAX_TIMEOUT: Duration = Duration::from_secs(24 * 60 * 60);

/// Low-level ELM327 driver: sends one text command at a time and returns the reply
/// lines.
///
/// - **Serialised:** it can be shared between tasks and threads. Their commands wait
///   for each other, and only one is on the wire at a time.
/// - **Safe to cancel:** the future of a command can be dropped at any time. If the
///   command was already on its way, the next one first reads the reply to it. An
///   unread reply would be taken for the answer to the next command, and every reply
///   after it would be shifted by one.
/// - **Timeout recovery:** if the adapter's prompt doesn't arrive in time, a late reply
///   is swallowed before the next command is sent. If none comes, the adapter is
///   interrupted first: while it is busy, it would take the start of that command for
///   an interruption and carry out only the rest.
///
/// It has no write guard: it sends whatever it is given.
///
/// Programs without async code use [`blocking::Elm327`](crate::blocking::Elm327).
pub struct Elm327 {
    link: Mutex<Link>,
    closed: Closed,
}

impl Elm327 {
    /// Default time to wait for the `>` prompt.
    pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(5);

    /// A driver for the adapter at the other end of `transport`.
    pub fn new(transport: impl ObdTransport + 'static) -> Self {
        Self {
            link: Mutex::new(Link {
                transport: Some(Box::new(transport)),
                sending: None,
                awaiting: None,
                desynchronised: false,
            }),
            closed: Closed::default(),
        }
    }

    /// Sends `command` (e.g. `ATZ`, `010C`) and returns the non-empty reply lines,
    /// without the echo, the `>` prompt and progress lines such as `SEARCHING...`.
    ///
    /// Adapter messages such as `NO DATA` are returned as lines: what they mean is up
    /// to the caller. Waits up to [`Self::DEFAULT_TIMEOUT`].
    ///
    /// Dropping the future takes back a command that is still waiting for its turn. One
    /// that is on its way to the adapter is carried out all the same.
    ///
    /// # Errors
    ///
    /// - [`ObdError::Timeout`] if the reply isn't complete in time.
    /// - [`ObdError::ConnectionLost`] if the link is gone, or the driver closed.
    /// - [`ObdError::InvalidCommand`] if `command` holds a line break.
    pub async fn send(&self, command: &str) -> Result<Vec<String>, ObdError> {
        self.send_timeout(command, Self::DEFAULT_TIMEOUT).await
    }

    /// The same as [`send`](Self::send), with another time to wait for the reply.
    ///
    /// The time that a command waits for its turn isn't part of it. Neither is what it
    /// takes to get back in step after an earlier timeout, up to 1.5 seconds, or to read
    /// the reply to a command whose future was dropped.
    ///
    /// # Errors
    ///
    /// Those of [`send`](Self::send).
    pub async fn send_timeout(
        &self,
        command: &str,
        timeout: Duration,
    ) -> Result<Vec<String>, ObdError> {
        self.exchange(command, timeout, |_| false).await
    }

    /// Closes the link to the adapter. A command that is waiting for its reply ends with
    /// [`ObdError::ConnectionLost`], and so does every later one. Dropping the driver
    /// closes the link too.
    pub fn close(&self) {
        self.closed.set();
        // If a command is under way, it lets go of the transport itself.
        if let Some(mut link) = self.link.try_lock() {
            link.transport = None;
        }
    }

    /// `announces_answer` tells whether the lines of a reply that isn't finished say
    /// that the car needs longer for its answer. The adapter then waits too.
    pub(crate) async fn exchange(
        &self,
        command: &str,
        timeout: Duration,
        announces_answer: impl Fn(&[String]) -> bool,
    ) -> Result<Vec<String>, ObdError> {
        if command.contains(['\r', '\n']) {
            return Err(ObdError::InvalidCommand {
                command: command.to_owned(),
                reason: "it holds a line break, so it is more than one command",
            });
        }
        let mut link = self.link.lock().await;
        let result = link
            .exchange(command, timeout, announces_answer, &self.closed)
            .await;
        self.let_go_if_closed(&mut link);
        result
    }

    /// Called when a reply turned out to belong to another request: a late reply may still be on
    /// its way, so it is swallowed before the next command.
    pub(crate) async fn mark_desynchronised(&self) {
        self.link.lock().await.desynchronised = true;
    }

    /// Stops what the adapter may still be doing for an earlier connection, whose replies this
    /// driver doesn't know of, and drops what it has to say about that. An idle adapter costs
    /// [`QUIET`] and does nothing.
    pub(crate) async fn settle(&self) -> Result<(), ObdError> {
        let mut link = self.link.lock().await;
        let result = link.settle(&self.closed).await;
        self.let_go_if_closed(&mut link);
        result
    }

    /// The next reply without sending anything, for when the last one was the reply to something
    /// earlier. `None` if none is complete within `timeout`.
    pub(crate) async fn next_reply(
        &self,
        timeout: Duration,
    ) -> Result<Option<Vec<String>>, ObdError> {
        let mut link = self.link.lock().await;
        let result = link.next_reply(timeout, &self.closed).await;
        self.let_go_if_closed(&mut link);
        result
    }

    fn let_go_if_closed(&self, link: &mut Link) {
        if self.closed.is_set() {
            link.transport = None;
        }
    }
}

impl fmt::Debug for Elm327 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Elm327")
            .field("closed", &self.closed.is_set())
            .finish_non_exhaustive()
    }
}

/// Whether the driver was closed, and the task to tell about it. There is at most one:
/// the others are waiting for the link.
#[derive(Default)]
struct Closed {
    flag: AtomicBool,
    waiting: SyncMutex<Option<Waker>>,
}

impl Closed {
    fn is_set(&self) -> bool {
        self.flag.load(Ordering::SeqCst)
    }

    fn set(&self) {
        self.flag.store(true, Ordering::SeqCst);
        let waiting = self
            .waiting
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(task) = waiting {
            task.wake();
        }
    }

    /// Fails if the driver was closed; if that happens later, it wakes the task.
    fn check(&self, cx: &Context<'_>) -> Result<(), ObdError> {
        // In this order, or a `set` in between would go unnoticed.
        *self.waiting.lock().unwrap_or_else(PoisonError::into_inner) = Some(cx.waker().clone());
        if self.is_set() {
            Err(ObdError::closed())
        } else {
            Ok(())
        }
    }
}

/// The transport and how far the last command got.
///
/// A future can be dropped wherever it waits, so everything that the next command has to
/// know is here, and not in the future, before each `await`.
struct Link {
    /// `None` once the driver is closed.
    transport: Option<Box<dyn ObdTransport>>,
    /// What is being written.
    sending: Option<Sending>,
    /// Until when the reply to the command that was sent may take. `None` once its prompt
    /// was read, and after a timeout.
    awaiting: Option<Instant>,
    /// Set after a timeout: the reply to the timed-out command may still arrive.
    desynchronised: bool,
}

struct Sending {
    bytes: Vec<u8>,
    written: usize,
    /// How long the reply may take, counted from the end of writing. The interruption has
    /// none of its own.
    timeout: Option<Duration>,
}

impl Link {
    async fn exchange(
        &mut self,
        command: &str,
        timeout: Duration,
        announces_answer: impl Fn(&[String]) -> bool,
        closed: &Closed,
    ) -> Result<Vec<String>, ObdError> {
        self.recover(closed).await?;

        self.sending = Some(Sending {
            bytes: format!("{command}\r").into_bytes(),
            written: 0,
            timeout: Some(timeout),
        });
        self.finish_sending(closed).await?;
        let mut received = String::new();
        let mut complete = self.finish_reply(&mut received, closed).await?;
        if !complete && announces_answer(&reply_lines(&received, command)) {
            // The adapter is still waiting for the answer too, and starts over each time
            // the ECU asks for more time.
            for _ in 0..MAX_ANNOUNCED_WAITS {
                let before = received.len();
                self.awaiting = Some(self.deadline(ANNOUNCED_WAIT)?);
                complete = self.finish_reply(&mut received, closed).await?;
                if complete || received.len() == before {
                    break;
                }
            }
        }
        if complete {
            Ok(reply_lines(&received, command))
        } else {
            Err(ObdError::Timeout {
                command: command.to_owned(),
            })
        }
    }

    /// Gets the adapter ready for a command: finishes the last one, if its future was
    /// dropped, and gets back in step after a timeout.
    async fn recover(&mut self, closed: &Closed) -> Result<(), ObdError> {
        self.finish_last(closed).await?;
        if self.desynchronised {
            // Swallow the late reply to the command that timed out, if it comes.
            let wait = self.deadline(RESYNC_WAIT)?;
            if !self
                .read_until_prompt(&mut String::new(), wait, closed)
                .await?
            {
                // A busy adapter now stops and shows its prompt; an idle one ignores
                // this, and stays silent.
                self.interrupt(closed).await?;
                let wait = self.deadline(INTERRUPT_WAIT)?;
                self.read_until_prompt(&mut String::new(), wait, closed)
                    .await?;
            }
            self.desynchronised = false;
        }
        Ok(())
    }

    async fn settle(&mut self, closed: &Closed) -> Result<(), ObdError> {
        self.finish_last(closed).await?;
        // If this future is dropped, the next command gets back in step first.
        let was_desynchronised = std::mem::replace(&mut self.desynchronised, true);
        self.interrupt(closed).await?;
        let limit = self.deadline(SETTLE_LIMIT)?;
        let mut buffer = [0; 512];
        loop {
            let quiet = self.deadline(QUIET)?.min(limit);
            if self.read_some(&mut buffer, quiet, closed).await?.is_none() {
                self.desynchronised = was_desynchronised;
                return Ok(());
            }
        }
    }

    async fn next_reply(
        &mut self,
        timeout: Duration,
        closed: &Closed,
    ) -> Result<Option<Vec<String>>, ObdError> {
        self.finish_last(closed).await?;
        let deadline = self.deadline(timeout)?;
        // If this future is dropped, the next command reads the rest.
        self.awaiting = Some(deadline);
        let mut received = String::new();
        let complete = self
            .read_until_prompt(&mut received, deadline, closed)
            .await?;
        self.awaiting = None;
        if complete {
            return Ok(Some(reply_lines(&received, "")));
        }
        if !received.is_empty() {
            self.desynchronised = true; // the rest may still come
        }
        Ok(None)
    }

    async fn interrupt(&mut self, closed: &Closed) -> Result<(), ObdError> {
        self.sending = Some(Sending {
            bytes: INTERRUPT.into(),
            written: 0,
            timeout: None,
        });
        self.finish_sending(closed).await
    }

    /// Finishes the last command, if its future was dropped.
    async fn finish_last(&mut self, closed: &Closed) -> Result<(), ObdError> {
        match &self.sending {
            // None of it left, so the adapter knows nothing of it.
            Some(sending) if sending.written == 0 => self.sending = None,
            // Part of a command would be taken for the start of the next one.
            Some(_) => self.finish_sending(closed).await?,
            None => {}
        }
        if self.awaiting.is_some() {
            self.finish_reply(&mut String::new(), closed).await?;
        }
        Ok(())
    }

    async fn finish_sending(&mut self, closed: &Closed) -> Result<(), ObdError> {
        poll_fn(|cx| self.poll_sending(cx, closed)).await
    }

    fn poll_sending(
        &mut self,
        cx: &mut Context<'_>,
        closed: &Closed,
    ) -> Poll<Result<(), ObdError>> {
        closed.check(cx)?;
        let transport = self.transport.as_mut().ok_or_else(ObdError::closed)?;
        let Some(sending) = &mut self.sending else {
            return Poll::Ready(Ok(()));
        };
        while sending.written < sending.bytes.len() {
            let count = ready!(transport.poll_write(cx, &sending.bytes[sending.written..]))?;
            if count == 0 {
                return Poll::Ready(Err(ObdError::closed()));
            }
            sending.written += count;
        }
        ready!(transport.poll_flush(cx))?;
        self.awaiting = sending
            .timeout
            .map(|timeout| transport.now() + timeout.min(MAX_TIMEOUT));
        self.sending = None;
        Poll::Ready(Ok(()))
    }

    /// Reads the rest of the reply that is awaited. False, and out of step, if it isn't
    /// complete in time.
    async fn finish_reply(
        &mut self,
        reply: &mut String,
        closed: &Closed,
    ) -> Result<bool, ObdError> {
        let Some(deadline) = self.awaiting else {
            return Ok(false);
        };
        let complete = self.read_until_prompt(reply, deadline, closed).await?;
        self.awaiting = None;
        self.desynchronised = !complete;
        Ok(complete)
    }

    /// Adds what the adapter sends before its prompt to `reply`. False if the prompt
    /// doesn't come by `deadline`.
    async fn read_until_prompt(
        &mut self,
        reply: &mut String,
        deadline: Instant,
        closed: &Closed,
    ) -> Result<bool, ObdError> {
        let mut buffer = [0; 512];
        loop {
            let Some(count) = self.read_some(&mut buffer, deadline, closed).await? else {
                return Ok(false);
            };
            for &byte in &buffer[..count] {
                match byte {
                    b'>' => return Ok(true),
                    0 => {} // some clones send NUL bytes
                    _ => reply.push(char::from(byte)),
                }
            }
        }
    }

    /// Reads at least one byte and returns how many; `None` if none came by `deadline`.
    async fn read_some(
        &mut self,
        buffer: &mut [u8],
        deadline: Instant,
        closed: &Closed,
    ) -> Result<Option<usize>, ObdError> {
        let mut timer = None;
        poll_fn(|cx| self.poll_read(cx, buffer, deadline, &mut timer, closed)).await
    }

    fn poll_read(
        &mut self,
        cx: &mut Context<'_>,
        buffer: &mut [u8],
        deadline: Instant,
        timer: &mut Option<Timer>,
        closed: &Closed,
    ) -> Poll<Result<Option<usize>, ObdError>> {
        closed.check(cx)?;
        let transport = self.transport.as_mut().ok_or_else(ObdError::closed)?;
        // First, because an adapter that never stops sending would never let it pass.
        if transport.now() > deadline {
            return Poll::Ready(Ok(None));
        }
        match transport.poll_read(cx, buffer)? {
            Poll::Ready(0) => return Poll::Ready(Err(ObdError::closed())),
            Poll::Ready(count) => return Poll::Ready(Ok(Some(count))),
            Poll::Pending => {}
        }
        let time = transport.poll_time(cx, deadline).unwrap_or_else(|| {
            let timer = timer.get_or_insert_with(|| Timer::at(deadline));
            Pin::new(timer).poll(cx).map(|_| ())
        });
        time.map(|()| Ok(None))
    }

    /// `wait` from now, on the transport's clock.
    fn deadline(&self, wait: Duration) -> Result<Instant, ObdError> {
        let transport = self.transport.as_ref().ok_or_else(ObdError::closed)?;
        Ok(transport.now() + wait)
    }
}

/// Splits a raw reply into lines, dropping blank lines, the command echo and progress
/// messages.
fn reply_lines(reply: &str, command: &str) -> Vec<String> {
    let compact = |text: &str| -> String {
        text.chars()
            .filter(|c| !c.is_whitespace())
            .map(|c| c.to_ascii_uppercase())
            .collect()
    };
    let sent = compact(command);
    reply
        .split(['\r', '\n'])
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .enumerate()
        .filter(|(i, line)| *i > 0 || compact(line) != sent)
        .map(|(_, line)| line)
        .filter(|line| {
            let progress = line.starts_with("SEARCHING")
                || (line.starts_with("BUS INIT") && line.ends_with("OK"));
            !progress
        })
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests;
