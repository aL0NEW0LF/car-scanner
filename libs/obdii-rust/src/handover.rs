//! What a transport and the threads that do its work hand over to each other: bytes, and the end of
//! the link.

use std::collections::VecDeque;
#[cfg(feature = "bluetooth-le")]
use std::future::poll_fn;
use std::io::{self, ErrorKind, Read};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll, Waker};

use crate::ObdError;

/// How much may wait to be read, e.g. from an adapter that was left monitoring. The rest stays with
/// the system.
pub(crate) const MAX_WAITING: usize = 64 * 1024;

/// The transport's side. Dropping it ends the work.
#[derive(Default)]
pub(crate) struct Handover {
    shared: Arc<Shared>,
}

/// The side of the threads.
#[derive(Default)]
pub(crate) struct Shared {
    state: Mutex<State>,
    /// Wakes the threads: something to write, room for what was read, or the end.
    changed: Condvar,
}

#[derive(Default)]
pub(crate) struct State {
    pub received: VecDeque<u8>,
    pub outgoing: Vec<u8>,
    end: Option<End>,
    /// The transport was dropped.
    closed: bool,
    pub reader: Option<Waker>,
    pub writer: Option<Waker>,
    /// For a thread that runs futures, and can't wait for `changed`.
    worker: Option<Waker>,
}

/// Why the link is gone. Kept, because each later call fails as well.
pub(crate) enum End {
    Closed,
    Error(ErrorKind, String),
}

impl Handover {
    pub fn shared(&self) -> Arc<Shared> {
        Arc::clone(&self.shared)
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
            self.shared.wake_worker(&mut state);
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
        self.shared.wake_worker(&mut state);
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

impl Drop for Handover {
    fn drop(&mut self) {
        let mut state = lock(&self.shared.state);
        state.closed = true;
        self.shared.wake_worker(&mut state);
    }
}

impl Shared {
    /// Waits until `ready`. `None` if the threads have to end.
    pub fn wait_until(&self, ready: impl Fn(&State) -> bool) -> Option<MutexGuard<'_, State>> {
        let guard = self
            .changed
            .wait_while(lock(&self.state), |state| {
                !state.closed && state.end.is_none() && !ready(state)
            })
            .unwrap_or_else(PoisonError::into_inner);
        (!guard.closed && guard.end.is_none()).then_some(guard)
    }

    /// The same for a future. Several can wait at a time, but only in one task.
    #[cfg(feature = "bluetooth-le")]
    pub async fn until<T>(&self, ready: impl Fn(&State) -> Option<T>) -> Option<T> {
        poll_fn(|cx| {
            let mut state = lock(&self.state);
            if state.closed {
                return Poll::Ready(None);
            }
            let result = ready(&state);
            if result.is_none() {
                state.worker = Some(cx.waker().clone());
                return Poll::Pending;
            }
            Poll::Ready(result)
        })
        .await
    }

    fn wake_worker(&self, state: &mut State) {
        self.changed.notify_all();
        if let Some(worker) = state.worker.take() {
            worker.wake();
        }
    }

    /// Changes the state, then wakes whoever `waker` finds in it.
    pub fn update(&self, change: impl FnOnce(&mut State) -> [Option<Waker>; 2]) {
        let wakers = change(&mut lock(&self.state));
        for waker in wakers.into_iter().flatten() {
            waker.wake();
        }
    }

    pub fn end(&self, end: End) {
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

/// Nothing here panics while it holds a lock, and half a change can't be left behind.
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
