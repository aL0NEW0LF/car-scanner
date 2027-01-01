use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use crate::transcript::{Transcript, TranscriptEvent};
use crate::{ObdError, ObdTransport};

/// Records everything that goes through another transport, and when.
///
/// The client takes the transport, so keep the [`Recording`] to get at the result:
///
/// ```no_run
/// use obdii::{ObdClient, RecordingTransport};
///
/// # async fn example(transport: obdii::TcpTransport) -> Result<(), Box<dyn std::error::Error>> {
/// let recorder = RecordingTransport::new(transport);
/// let recording = recorder.recording();
/// let client = ObdClient::new(recorder);
/// let result = client.connect().await; // save the recording also if this fails
///
/// let text = recording.transcript().with_vin_redacted().to_string();
/// std::fs::write("session.txt", text)?;
/// # result?;
/// # Ok(())
/// # }
/// ```
///
/// The recording is kept in memory. Reading values without a pause adds roughly 100 000 events an
/// hour, so set a [limit](Self::with_limit) for long sessions.
pub struct RecordingTransport<T> {
    transport: T,
    start: Instant,
    recording: Recording,
    /// Written, but not flushed yet.
    unsent: Vec<u8>,
}

impl<T: ObdTransport> RecordingTransport<T> {
    /// Records what goes through `transport` from now on.
    pub fn new(transport: T) -> Self {
        Self {
            start: transport.now(),
            transport,
            recording: Recording(Arc::new(Mutex::new(Events {
                first: Vec::new(),
                latest: VecDeque::new(),
                most_first: usize::MAX,
                most_latest: 0,
                is_truncated: false,
            }))),
            unsent: Vec::new(),
        }
    }

    /// Keeps the `first` events and the `latest` ones, and drops those between them once there are
    /// more. Most problems are at the start (connecting, finding the protocol), or right before
    /// someone saves the recording.
    #[must_use]
    pub fn with_limit(self, first: usize, latest: usize) -> Self {
        let mut events = self.recording.events();
        events.most_first = first;
        events.most_latest = latest;
        drop(events);
        self
    }

    /// What is recorded. It stays there when the client, and this transport with it, is dropped.
    pub fn recording(&self) -> Recording {
        self.recording.clone()
    }

    fn record(&self, event: impl FnOnce(Duration) -> TranscriptEvent) {
        let time = self.transport.now().saturating_duration_since(self.start);
        // Whole milliseconds, as in the file: a transcript that was saved and read again equals
        // this one.
        let whole = Duration::new(time.as_secs(), time.subsec_millis() * 1_000_000);
        self.recording.events().add(event(whole));
    }

    fn record_sent(&mut self) {
        if !self.unsent.is_empty() {
            let data = std::mem::take(&mut self.unsent);
            self.record(|at| TranscriptEvent::sent(at, data));
        }
    }

    fn note_loss<R>(&self, result: &Poll<Result<R, ObdError>>) {
        if matches!(result, Poll::Ready(Err(ObdError::ConnectionLost { .. }))) {
            self.record(TranscriptEvent::connection_lost);
        }
    }
}

impl<T: ObdTransport> ObdTransport for RecordingTransport<T> {
    fn poll_read(
        &mut self,
        cx: &mut Context<'_>,
        buffer: &mut [u8],
    ) -> Poll<Result<usize, ObdError>> {
        let result = self.transport.poll_read(cx, buffer);
        match result {
            Poll::Ready(Ok(0)) => self.record(TranscriptEvent::connection_lost),
            Poll::Ready(Ok(count)) => {
                self.record_sent();
                self.record(|at| TranscriptEvent::received(at, &buffer[..count]));
            }
            _ => self.note_loss(&result),
        }
        result
    }

    /// A transport may take a command in pieces. It is recorded as one event, when it is flushed.
    fn poll_write(&mut self, cx: &mut Context<'_>, bytes: &[u8]) -> Poll<Result<usize, ObdError>> {
        let result = self.transport.poll_write(cx, bytes);
        if let Poll::Ready(Ok(count)) = result {
            self.unsent.extend_from_slice(&bytes[..count]);
        }
        self.note_loss(&result);
        result
    }

    fn poll_flush(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), ObdError>> {
        let result = self.transport.poll_flush(cx);
        if matches!(result, Poll::Ready(Ok(()))) {
            self.record_sent();
        }
        self.note_loss(&result);
        result
    }

    fn now(&self) -> Instant {
        self.transport.now()
    }

    fn poll_time(&mut self, cx: &mut Context<'_>, deadline: Instant) -> Option<Poll<()>> {
        self.transport.poll_time(cx, deadline)
    }
}

/// What a [`RecordingTransport`] has recorded so far. Clones show the same recording.
#[derive(Clone)]
pub struct Recording(Arc<Mutex<Events>>);

impl Recording {
    /// Everything recorded so far. It can be called at any time, also while the session goes on.
    ///
    /// Without the VIN: [`Transcript::with_vin_redacted`].
    pub fn transcript(&self) -> Transcript {
        self.events().transcript()
    }

    /// Whether there was more than the [limit](RecordingTransport::with_limit), so that some of it
    /// isn't in the [`transcript`](Self::transcript).
    pub fn is_truncated(&self) -> bool {
        self.events().is_truncated
    }

    fn events(&self) -> MutexGuard<'_, Events> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl std::fmt::Debug for Recording {
    /// Without what was recorded, which has the VIN.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let events = self.events();
        f.debug_struct("Recording")
            .field("events", &(events.first.len() + events.latest.len()))
            .field("is_truncated", &events.is_truncated)
            .finish()
    }
}

struct Events {
    first: Vec<TranscriptEvent>,
    latest: VecDeque<TranscriptEvent>,
    most_first: usize,
    most_latest: usize,
    is_truncated: bool,
}

impl Events {
    fn add(&mut self, event: TranscriptEvent) {
        if self.first.len() < self.most_first {
            self.first.push(event);
            return;
        }
        self.latest.push_back(event);
        if self.latest.len() > self.most_latest {
            self.latest.pop_front();
            self.is_truncated = true;
        }
    }

    fn transcript(&self) -> Transcript {
        let is_request = |event: &TranscriptEvent| event.sent_data().is_some();
        let (mut end, mut skipped) = (self.first.len(), 0);
        if self.is_truncated && self.most_latest > 0 {
            // Half a reply on either side of the gap would look like one that the adapter sent.
            end = self.first.iter().rposition(is_request).unwrap_or(0);
            let next = self.latest.iter().position(is_request);
            skipped = next.unwrap_or(self.latest.len());
        }
        let latest = self.latest.iter().skip(skipped);
        Transcript::new(self.first[..end].iter().chain(latest).cloned().collect())
    }
}

#[cfg(test)]
mod tests;
