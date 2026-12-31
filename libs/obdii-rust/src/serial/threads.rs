//! A port whose calls block, read and written without blocking: a thread reads it, another one
//! writes, and both hand over what they have in [`State`].

use std::collections::VecDeque;
use std::io::{self, ErrorKind, Read, Write};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll, Waker};
use std::thread;
use std::time::{Duration, Instant};

use super::lock;
use crate::ObdError;

/// How much may wait to be read, e.g. from an adapter that was left monitoring. The rest stays with
/// the system.
const MAX_WAITING: usize = 64 * 1024;

/// Some drivers return at once when there is nothing to read, instead of waiting. A pause keeps the
/// thread from spinning then.
const PAUSE: Duration = Duration::from_millis(5);

pub(super) struct PortThreads {
    shared: Arc<Shared>,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    /// Wakes the threads: something to write, room for what was read, or the end.
    changed: Condvar,
}

#[derive(Default)]
struct State {
    received: VecDeque<u8>,
    outgoing: Vec<u8>,
    end: Option<End>,
    /// The transport was dropped.
    closed: bool,
    reader: Option<Waker>,
    writer: Option<Waker>,
}

/// Why the link is gone. Kept, because each later call fails as well.
enum End {
    Closed,
    Error(ErrorKind, String),
}

impl PortThreads {
    /// `port` has to return after a while when it has nothing to read or can't write, with
    /// `TimedOut` or `WouldBlock`. If it can't write anything for `write_limit`, the link is lost.
    pub fn start<P>(port: P, write_limit: Duration) -> io::Result<Self>
    where
        P: Send + Sync + 'static,
        for<'a> &'a P: Read + Write,
    {
        let port = Arc::new(port);
        // Dropped if a thread can't be started, which ends the other one.
        let threads = Self {
            shared: Arc::default(),
        };
        let (reading, shared) = (Arc::clone(&port), Arc::clone(&threads.shared));
        thread::Builder::new()
            .name("obdii-serial-read".into())
            .spawn(move || shared.end(read_all(&*reading, &shared)))?;
        let shared = Arc::clone(&threads.shared);
        thread::Builder::new()
            .name("obdii-serial-write".into())
            .spawn(move || shared.end(write_all(&*port, &shared, write_limit)))?;
        Ok(threads)
    }

    pub fn poll_read(
        &mut self,
        cx: &mut Context<'_>,
        buffer: &mut [u8],
    ) -> Poll<Result<usize, ObdError>> {
        let mut state = lock(&self.shared.state);
        // What arrived before the end still counts.
        if !state.received.is_empty() {
            let count = state.received.read(buffer)?;
            self.shared.changed.notify_all();
            return Poll::Ready(Ok(count));
        }
        if let Some(end) = &state.end {
            return Poll::Ready(end.result());
        }
        state.reader = Some(cx.waker().clone());
        Poll::Pending
    }

    pub fn poll_write(
        &mut self,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<Result<usize, ObdError>> {
        let mut state = lock(&self.shared.state);
        if let Some(end) = &state.end {
            return Poll::Ready(end.result());
        }
        if !state.outgoing.is_empty() {
            state.writer = Some(cx.waker().clone());
            return Poll::Pending;
        }
        state.outgoing.extend(bytes);
        self.shared.changed.notify_all();
        Poll::Ready(Ok(bytes.len()))
    }

    /// Ready once the system has taken everything.
    pub fn poll_flush(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), ObdError>> {
        let mut state = lock(&self.shared.state);
        if state.outgoing.is_empty() {
            return Poll::Ready(Ok(()));
        }
        if let Some(end) = &state.end {
            end.result()?;
            return Poll::Ready(Err(ObdError::closed()));
        }
        state.writer = Some(cx.waker().clone());
        Poll::Pending
    }

    #[cfg(test)]
    pub fn waiting(&self) -> usize {
        lock(&self.shared.state).received.len()
    }
}

impl Drop for PortThreads {
    fn drop(&mut self) {
        lock(&self.shared.state).closed = true;
        self.shared.changed.notify_all();
    }
}

impl Shared {
    /// Waits until `ready`. `None` if the threads have to end.
    fn wait_until(&self, ready: impl Fn(&State) -> bool) -> Option<MutexGuard<'_, State>> {
        let guard = self
            .changed
            .wait_while(lock(&self.state), |state| {
                !state.closed && state.end.is_none() && !ready(state)
            })
            .unwrap_or_else(PoisonError::into_inner);
        (!guard.closed && guard.end.is_none()).then_some(guard)
    }

    /// Changes the state, then wakes whoever `waker` finds in it.
    fn update(&self, change: impl FnOnce(&mut State) -> [Option<Waker>; 2]) {
        let wakers = change(&mut lock(&self.state));
        for waker in wakers.into_iter().flatten() {
            waker.wake();
        }
    }

    fn end(&self, end: End) {
        self.update(|state| {
            state.end.get_or_insert(end);
            [state.reader.take(), state.writer.take()]
        });
        self.changed.notify_all();
    }
}

impl End {
    fn result(&self) -> Result<usize, ObdError> {
        match self {
            Self::Closed => Ok(0),
            Self::Error(kind, message) => Err(io::Error::new(*kind, message.clone()).into()),
        }
    }
}

impl From<io::Error> for End {
    fn from(error: io::Error) -> Self {
        Self::Error(error.kind(), error.to_string())
    }
}

fn read_all(mut port: impl Read, shared: &Shared) -> End {
    let mut buffer = [0; 1024];
    loop {
        if shared
            .wait_until(|state| state.received.len() < MAX_WAITING)
            .is_none()
        {
            return End::Closed;
        }
        match port.read(&mut buffer) {
            Ok(0) => return End::Closed,
            Ok(count) => shared.update(|state| {
                state.received.extend(&buffer[..count]);
                [state.reader.take(), None]
            }),
            Err(e) if is_wait_over(&e) => thread::sleep(PAUSE),
            Err(e) => return e.into(),
        }
    }
}

fn write_all(mut port: impl Write, shared: &Shared, limit: Duration) -> End {
    let mut last_progress = None;
    loop {
        let Some(state) = shared.wait_until(|state| !state.outgoing.is_empty()) else {
            return End::Closed;
        };
        let bytes = state.outgoing.clone();
        drop(state);
        let since = *last_progress.get_or_insert_with(Instant::now);
        match port.write(&bytes) {
            Ok(0) => return End::Closed,
            Ok(count) => {
                last_progress = None;
                shared.update(|state| {
                    state.outgoing.drain(..count);
                    let done = state.outgoing.is_empty();
                    [None, state.writer.take_if(|_| done)]
                });
            }
            Err(e) if is_wait_over(&e) && since.elapsed() < limit => thread::sleep(PAUSE),
            Err(e) => return e.into(),
        }
    }
}

/// Nothing happened for as long as one call waits.
fn is_wait_over(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        ErrorKind::TimedOut | ErrorKind::WouldBlock | ErrorKind::Interrupted
    )
}
