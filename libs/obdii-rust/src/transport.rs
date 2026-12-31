use std::task::{Context, Poll};
use std::time::Instant;

use crate::ObdError;

/// A byte pipe to an ELM327-compatible adapter: Wi-Fi, Bluetooth, USB serial, or a
/// simulator.
///
/// For anything that has `AsyncRead` and `AsyncWrite`, there is
/// [`StreamTransport`](crate::StreamTransport). [`Elm327`](crate::Elm327) makes one
/// call at a time. Dropping the transport must release the link.
///
/// As usual for `poll_` functions, one that returns [`Poll::Pending`] has done nothing
/// yet, and wakes the task of `cx` when it is worth another try.
pub trait ObdTransport: Send {
    /// Reads what has arrived into `buffer`, and returns how many bytes that is. 0
    /// means that the link was closed at the other end.
    ///
    /// # Errors
    ///
    /// [`ObdError::ConnectionLost`] if the link is gone.
    fn poll_read(
        &mut self,
        cx: &mut Context<'_>,
        buffer: &mut [u8],
    ) -> Poll<Result<usize, ObdError>>;

    /// Writes some of `bytes`, and returns how many.
    ///
    /// # Errors
    ///
    /// [`ObdError::ConnectionLost`] if the link is gone.
    fn poll_write(&mut self, cx: &mut Context<'_>, bytes: &[u8]) -> Poll<Result<usize, ObdError>>;

    /// Sends what [`poll_write`](Self::poll_write) only put into a buffer, if this
    /// transport has one.
    ///
    /// # Errors
    ///
    /// [`ObdError::ConnectionLost`] if the link is gone.
    fn poll_flush(&mut self, _cx: &mut Context<'_>) -> Poll<Result<(), ObdError>> {
        Poll::Ready(Ok(()))
    }

    /// The clock that timeouts are measured with. Only for a simulated transport, whose
    /// time can pass faster than the real one: see [`poll_time`](Self::poll_time).
    fn now(&self) -> Instant {
        Instant::now()
    }

    /// `None`, unless the transport has its own clock ([`now`](Self::now)). Then it is
    /// ready once that clock shows `deadline`.
    ///
    /// It is called when there is nothing to read, so nothing would happen before the
    /// next bytes arrive: the clock can move on to that moment, and the task be woken to
    /// read them, or to `deadline` if that is earlier.
    fn poll_time(&mut self, _cx: &mut Context<'_>, _deadline: Instant) -> Option<Poll<()>> {
        None
    }
}

impl<T: ObdTransport + ?Sized> ObdTransport for Box<T> {
    fn poll_read(
        &mut self,
        cx: &mut Context<'_>,
        buffer: &mut [u8],
    ) -> Poll<Result<usize, ObdError>> {
        (**self).poll_read(cx, buffer)
    }

    fn poll_write(&mut self, cx: &mut Context<'_>, bytes: &[u8]) -> Poll<Result<usize, ObdError>> {
        (**self).poll_write(cx, bytes)
    }

    fn poll_flush(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), ObdError>> {
        (**self).poll_flush(cx)
    }

    fn now(&self) -> Instant {
        (**self).now()
    }

    fn poll_time(&mut self, cx: &mut Context<'_>, deadline: Instant) -> Option<Poll<()>> {
        (**self).poll_time(cx, deadline)
    }
}
