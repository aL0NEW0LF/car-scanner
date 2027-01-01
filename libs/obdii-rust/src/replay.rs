use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use crate::adapter_setup::reply_in_replay;
use crate::transcript::{Transcript, TranscriptEvent, TranscriptEventKind, quote};
use crate::{ObdError, ObdTransport};

/// Plays a [`Transcript`] back as an adapter, to turn a recorded session into a test that needs no
/// car:
///
/// ```
/// use obdii::{ObdClient, ReplayTransport, Transcript};
///
/// # async_io::block_on(async {
/// # let text = r#"obd-transcript 1
/// # 0 TX "ATRV\r"
/// # 9 RX "12.6V\r\r>""#;
/// let transcript: Transcript = text.parse()?;
/// let replay = ReplayTransport::new(transcript);
/// let progress = replay.progress();
/// let client = ObdClient::new(replay);
/// assert_eq!(client.read_battery_voltage().await?, Some(12.6));
/// assert!(progress.is_complete());
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// # }).unwrap();
/// ```
///
/// The client must send exactly the recorded bytes, in order. Anything else fails with
/// [`ObdError::ReplayMismatch`], and so does everything after it. Each recorded reply can be read
/// once the client has sent everything that came before it. Where the link was lost in the
/// recording, it is lost again, for good. After the last reply, the adapter is silent.
///
/// A recording may be older than the client. So these may differ from it:
///
/// - The single space that interrupts a busy adapter is ignored where the recording has none.
/// - Connecting adds or repeats some commands if it isn't sure that the adapter was reset. They
///   get an answer from the replay itself.
/// - A request that only reads may be sent again at once, because its answer was missing
///   something. It gets the recorded answer once more.
///
/// Nobody has to wait: time is made up, and passes at once while the client waits for a reply.
pub struct ReplayTransport {
    events: Vec<TranscriptEvent>,
    keeps_delays: bool,
    /// The first event that the client hasn't caught up with: something that was sent, and isn't
    /// written yet, or the loss of the link. Every reply before it can be read.
    next_sent: usize,
    /// How much of it is written.
    written: usize,
    /// The next event to read, and how much of it was read.
    next_read: usize,
    read: usize,
    /// Answers to commands that aren't in the recording. They come after the recorded replies to
    /// those before them.
    own_replies: Vec<u8>,
    start: Instant,
    now: Instant,
    /// When each request was written, for the delays of the replies to it.
    sent_at: Vec<Option<Instant>>,
    mismatch: Option<String>,
    is_complete: Arc<AtomicBool>,
}

impl ReplayTransport {
    /// An adapter that answers as in `transcript`.
    pub fn new(transcript: Transcript) -> Self {
        let events = transcript.events;
        let now = Instant::now();
        let mut replay = Self {
            keeps_delays: false,
            next_sent: 0,
            written: 0,
            next_read: 0,
            read: 0,
            own_replies: Vec::new(),
            start: now,
            now,
            sent_at: vec![None; events.len()],
            mismatch: None,
            is_complete: Arc::default(),
            events,
        };
        replay.move_to_request(0);
        replay
    }

    /// Replies take as long as in the recording, measured from the request before them, so that
    /// what came too late comes too late again. Otherwise they are there at once.
    #[must_use]
    pub fn with_recorded_delays(mut self) -> Self {
        self.keeps_delays = true;
        self
    }

    /// How far the replay is. Take it before the client takes the transport.
    pub fn progress(&self) -> ReplayProgress {
        ReplayProgress(Arc::clone(&self.is_complete))
    }

    /// Looks for the next event to catch up with, from `index` on.
    fn move_to_request(&mut self, index: usize) {
        let rest = self.events[index..].iter();
        let length = rest
            .take_while(|event| match &event.kind {
                // Nothing to wait for, in a file that was edited by hand.
                TranscriptEventKind::Sent(data) => data.is_empty(),
                TranscriptEventKind::Received(_) => true,
                TranscriptEventKind::ConnectionLost => false,
            })
            .count();
        self.next_sent = index + length;
        self.written = 0;
        let rest = &self.events[self.next_sent..];
        let is_complete = rest.iter().all(|event| event.sent_data().is_none());
        self.is_complete.store(is_complete, Ordering::SeqCst);
    }

    fn is_lost(&self) -> bool {
        let next = self.events.get(self.next_sent);
        next.is_some_and(|event| event.kind == TranscriptEventKind::ConnectionLost)
    }

    fn write(&mut self, bytes: &[u8]) -> Result<(), ObdError> {
        if self.written == 0 && !self.is_lost() {
            if self.is_unrecorded_interrupt(bytes) {
                return Ok(());
            }
            let reply = (self.reply_to_setup(bytes)).or_else(|| self.reply_to_repeated(bytes));
            if let Some(reply) = reply {
                self.own_replies.extend(reply);
                return Ok(());
            }
        }
        for (i, &byte) in bytes.iter().enumerate() {
            if self.is_lost() {
                return Err(ObdError::closed());
            }
            let Some(event) = self.events.get(self.next_sent) else {
                let problem = "the recording has no more requests";
                return Err(self.fail(format!("{} was sent, but {problem}", quote(bytes))));
            };
            let expected = event.sent_data().unwrap_or_default();
            if expected.get(self.written) != Some(&byte) {
                let problem = format!(
                    "{} was sent, but event {} at {} ms is {}: byte {} differs",
                    quote(bytes),
                    self.next_sent + 1,
                    event.at.as_millis(),
                    quote(expected),
                    i + 1
                );
                return Err(self.fail(problem));
            }
            self.written += 1;
            if self.written == expected.len() {
                self.sent_at[self.next_sent] = Some(self.now);
                self.move_to_request(self.next_sent + 1);
            }
        }
        Ok(())
    }

    fn fail(&mut self, problem: String) -> ObdError {
        self.mismatch = Some(problem.clone());
        ObdError::ReplayMismatch { problem }
    }

    fn check(&self) -> Result<(), ObdError> {
        match &self.mismatch {
            Some(problem) => Err(ObdError::ReplayMismatch {
                problem: problem.clone(),
            }),
            None => Ok(()),
        }
    }

    /// What is to be sent next in the recording.
    fn expected(&self) -> Option<&[u8]> {
        self.events.get(self.next_sent)?.sent_data()
    }

    /// The recorded client sent nothing here, so its adapter had nothing to say to it either.
    fn is_unrecorded_interrupt(&self, bytes: &[u8]) -> bool {
        bytes == b" " && !(self.expected()).is_some_and(|data| data.starts_with(b" "))
    }

    /// The reply to a command of the set-up that the recorded client didn't send at this point.
    fn reply_to_setup(&self, bytes: &[u8]) -> Option<Vec<u8>> {
        let reply = reply_in_replay(bytes)?;
        if self.expected()?.starts_with(bytes) {
            return None;
        }
        let sent = self.events[..self.next_sent].iter().rev();
        let mut sent = sent.filter_map(TranscriptEvent::sent_data);
        let previous = sent.find(|data| !data.trim_ascii().is_empty())?;
        let is_in_setup = previous == b"ATI\r" || reply_in_replay(previous).is_some();
        is_in_setup.then(|| reply.into())
    }

    /// The recorded reply to the last request, if this is the same one again and the recording
    /// has it once.
    fn reply_to_repeated(&self, bytes: &[u8]) -> Option<Vec<u8>> {
        if !only_reads(bytes) || self.expected() == Some(bytes) {
            return None;
        }
        // The client asks for the protocol before it can tell that the engine's answer to its
        // first request is missing.
        let may_be_between = |data: &[u8]| bytes == b"0100\r" && data == b"ATDPN\r";
        let before = &self.events[..self.next_sent];
        let previous = before.iter().rposition(|event| {
            (event.sent_data()).is_some_and(|data| !data.is_empty() && !may_be_between(data))
        })?;
        if before[previous].sent_data() != Some(bytes) {
            return None;
        }
        let replies = before[previous + 1..].iter();
        let replies = replies.take_while(|event| event.sent_data().is_none());
        Some(
            replies
                .filter_map(TranscriptEvent::received_data)
                .collect::<Vec<_>>()
                .concat(),
        )
    }

    /// When the event to read next comes; `None` if something has to be sent first.
    fn next_output(&mut self) -> Option<Instant> {
        while self.next_read < self.next_sent
            && self.events[self.next_read]
                .received_data()
                .is_none_or(<[u8]>::is_empty)
        {
            self.next_read += 1;
        }
        if self.next_read == self.next_sent && !self.is_lost() {
            return (!self.own_replies.is_empty()).then_some(self.now);
        }
        if !self.keeps_delays {
            return Some(self.now);
        }
        let before = &self.events[..self.next_read];
        let previous = before.iter().rposition(|event| event.sent_data().is_some());
        let (asked, asked_at) = previous.map_or((Duration::ZERO, None), |previous| {
            (self.events[previous].at, self.sent_at[previous])
        });
        let delay = self.events[self.next_read].at.saturating_sub(asked);
        Some(asked_at.unwrap_or(self.start) + delay)
    }
}

/// Whether `request` is an OBD request that may be sent again: never a clear (04), nor one that
/// controls something (08).
fn only_reads(request: &[u8]) -> bool {
    match request {
        [
            b'0',
            b'1'..=b'3' | b'5'..=b'7' | b'9' | b'A',
            data @ ..,
            b'\r',
        ] => data
            .iter()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'A'..=b'F')),
        _ => false,
    }
}

impl ObdTransport for ReplayTransport {
    fn poll_read(
        &mut self,
        _cx: &mut Context<'_>,
        buffer: &mut [u8],
    ) -> Poll<Result<usize, ObdError>> {
        self.check()?;
        if self.next_output().is_none_or(|time| time > self.now) {
            return Poll::Pending; // `poll_time` comes next
        }
        if self.next_read < self.next_sent {
            let data = self.events[self.next_read].received_data();
            let rest = &data.unwrap_or_default()[self.read..];
            let count = rest.len().min(buffer.len());
            buffer[..count].copy_from_slice(&rest[..count]);
            if count == rest.len() {
                self.next_read += 1;
                self.read = 0;
            } else {
                self.read += count;
            }
            return Poll::Ready(Ok(count));
        }
        if self.is_lost() {
            return Poll::Ready(Err(ObdError::closed()));
        }
        let count = self.own_replies.len().min(buffer.len());
        for (slot, byte) in buffer.iter_mut().zip(self.own_replies.drain(..count)) {
            *slot = byte;
        }
        Poll::Ready(Ok(count))
    }

    fn poll_write(&mut self, _cx: &mut Context<'_>, bytes: &[u8]) -> Poll<Result<usize, ObdError>> {
        self.check()?;
        Poll::Ready(self.write(bytes).map(|()| bytes.len()))
    }

    fn now(&self) -> Instant {
        self.now
    }

    fn poll_time(&mut self, cx: &mut Context<'_>, deadline: Instant) -> Option<Poll<()>> {
        let next = self.next_output().filter(|time| *time <= deadline);
        self.now = self.now.max(next.unwrap_or(deadline));
        Some(if next.is_some() {
            cx.waker().wake_by_ref(); // there is something to read now
            Poll::Pending
        } else {
            Poll::Ready(())
        })
    }
}

/// How far a [`ReplayTransport`] is.
#[derive(Debug, Clone)]
pub struct ReplayProgress(Arc<AtomicBool>);

impl ReplayProgress {
    /// Whether the client has sent every recorded request. A replay may also stop earlier.
    pub fn is_complete(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

#[cfg(test)]
mod tests;
