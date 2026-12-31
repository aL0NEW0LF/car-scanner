use std::pin::Pin;
use std::task::{Context, Poll};

use futures_io::{AsyncRead, AsyncWrite};

use crate::{ObdError, ObdTransport};

/// An adapter behind any stream with the `AsyncRead` and `AsyncWrite` of the
/// [`futures-io`](https://docs.rs/futures-io) crate, such as a serial port.
///
/// Streams of Tokio have traits of their own: `tokio_util::compat` converts them.
#[derive(Debug)]
pub struct StreamTransport<S> {
    stream: S,
}

impl<S: AsyncRead + AsyncWrite + Send + Unpin> StreamTransport<S> {
    /// A transport that reads and writes `stream`, and drops it with itself.
    pub fn new(stream: S) -> Self {
        Self { stream }
    }

    /// The stream.
    pub fn get_ref(&self) -> &S {
        &self.stream
    }
}

impl<S: AsyncRead + AsyncWrite + Send + Unpin> ObdTransport for StreamTransport<S> {
    fn poll_read(
        &mut self,
        cx: &mut Context<'_>,
        buffer: &mut [u8],
    ) -> Poll<Result<usize, ObdError>> {
        Pin::new(&mut self.stream)
            .poll_read(cx, buffer)
            .map_err(Into::into)
    }

    fn poll_write(&mut self, cx: &mut Context<'_>, bytes: &[u8]) -> Poll<Result<usize, ObdError>> {
        Pin::new(&mut self.stream)
            .poll_write(cx, bytes)
            .map_err(Into::into)
    }

    fn poll_flush(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), ObdError>> {
        Pin::new(&mut self.stream)
            .poll_flush(cx)
            .map_err(Into::into)
    }
}
