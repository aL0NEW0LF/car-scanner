use std::future::{Future, poll_fn};
use std::io::{self, ErrorKind};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpStream};
use std::pin::{Pin, pin};
use std::task::{Context, Poll};
use std::time::Duration;

use async_io::{Async, Timer};

use crate::{ObdError, ObdTransport, StreamTransport};

/// Connection to a Wi-Fi ELM327 adapter.
///
/// These adapters are plain TCP servers, almost always at [`Self::DEFAULT_ADDRESS`] on
/// the access point they create: join that Wi-Fi network first. This also works with any
/// ELM327 reachable over TCP, such as an emulator.
#[derive(Debug)]
pub struct TcpTransport {
    stream: StreamTransport<Async<TcpStream>>,
}

impl TcpTransport {
    /// The address used by nearly all Wi-Fi ELM327 adapters: 192.168.0.10, port 35000.
    pub const DEFAULT_ADDRESS: SocketAddr =
        SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::new(192, 168, 0, 10), 35000));

    /// Connects to the adapter, waiting up to `timeout` for it to accept.
    ///
    /// # Errors
    ///
    /// If the adapter can't be reached: wrong network, wrong address, adapter off or
    /// already used by another program.
    pub async fn connect(address: SocketAddr, timeout: Duration) -> io::Result<Self> {
        let mut connecting = pin!(Async::<TcpStream>::connect(address));
        let mut timer = Timer::after(timeout);
        let stream = poll_fn(|cx| match connecting.as_mut().poll(cx) {
            Poll::Ready(result) => Poll::Ready(result),
            Poll::Pending => Pin::new(&mut timer).poll(cx).map(|_| {
                let message = "the adapter didn't accept the connection in time";
                Err(io::Error::new(ErrorKind::TimedOut, message))
            }),
        })
        .await?;
        // Commands are a few bytes each: don't let Nagle's algorithm hold them back.
        stream.get_ref().set_nodelay(true)?;
        Ok(Self {
            stream: StreamTransport::new(stream),
        })
    }
}

impl ObdTransport for TcpTransport {
    fn poll_read(
        &mut self,
        cx: &mut Context<'_>,
        buffer: &mut [u8],
    ) -> Poll<Result<usize, ObdError>> {
        self.stream.poll_read(cx, buffer)
    }

    fn poll_write(&mut self, cx: &mut Context<'_>, bytes: &[u8]) -> Poll<Result<usize, ObdError>> {
        self.stream.poll_write(cx, bytes)
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::sync::Arc;
    use std::thread;
    use std::time::Instant;

    use super::*;
    use crate::Elm327;
    use crate::test_support::plain_block_on;

    const TIMEOUT: Duration = Duration::from_secs(5);

    fn listen() -> (TcpListener, SocketAddr) {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = server.local_addr().unwrap();
        (server, address)
    }

    /// An adapter that serves one connection, and leaves a command unanswered if
    /// `reply` gives nothing.
    fn adapter(reply: impl Fn(&str) -> Option<&'static str> + Send + 'static) -> SocketAddr {
        let (server, address) = listen();
        thread::spawn(move || {
            let (mut client, _) = server.accept().unwrap();
            for command in BufReader::new(client.try_clone().unwrap()).split(b'\r') {
                let Ok(command) = command else { return };
                let command = String::from_utf8(command).unwrap();
                if let Some(reply) = reply(&command) {
                    let _ = write!(client, "{command}\r{reply}\r\r>");
                }
            }
        });
        address
    }

    // `plain_block_on` knows nothing of the library's timers and sockets, so these tests
    // also show that any runtime will do.

    #[test]
    fn exchanges_commands_with_an_adapter() {
        let address = adapter(|command| Some(if command == "ATI" { "ELM327 v1.5" } else { "?" }));
        plain_block_on(async {
            let elm = Elm327::new(TcpTransport::connect(address, TIMEOUT).await.unwrap());
            assert_eq!(elm.send("ATI").await.unwrap(), ["ELM327 v1.5"]);
            assert_eq!(elm.send("ATXX").await.unwrap(), ["?"]);
        });
    }

    #[test]
    fn nagle_is_off() {
        let transport = plain_block_on(TcpTransport::connect(adapter(|_| None), TIMEOUT)).unwrap();
        assert!(transport.stream.get_ref().get_ref().nodelay().unwrap());
    }

    #[test]
    fn a_silent_adapter_times_out_in_real_time() {
        let address = adapter(|_| None);
        plain_block_on(async {
            let elm = Elm327::new(TcpTransport::connect(address, TIMEOUT).await.unwrap());
            let start = Instant::now();
            let result = elm.send_timeout("ATI", Duration::from_millis(150)).await;
            assert!(matches!(result, Err(ObdError::Timeout { .. })));
            assert!((Duration::from_millis(150)..TIMEOUT).contains(&start.elapsed()));
        });
    }

    #[test]
    fn a_closed_connection_is_an_error() {
        let (server, address) = listen();
        plain_block_on(async {
            let elm = Elm327::new(TcpTransport::connect(address, TIMEOUT).await.unwrap());
            drop(server.accept().unwrap());
            assert!(matches!(
                elm.send("ATI").await,
                Err(ObdError::ConnectionLost { .. })
            ));
        });
    }

    #[test]
    fn nothing_listening_is_an_error() {
        let (server, address) = listen();
        drop(server);
        assert!(plain_block_on(TcpTransport::connect(address, TIMEOUT)).is_err());
    }

    #[test]
    fn closing_the_driver_ends_a_wait_elsewhere() {
        let transport = plain_block_on(TcpTransport::connect(adapter(|_| None), TIMEOUT)).unwrap();
        let elm = Arc::new(Elm327::new(transport));
        let waiting = thread::spawn({
            let elm = Arc::clone(&elm);
            move || plain_block_on(elm.send_timeout("010C", Duration::from_secs(60)))
        });
        thread::sleep(Duration::from_millis(100)); // the command is on the wire

        let start = Instant::now();
        elm.close();
        assert!(matches!(
            waiting.join().unwrap(),
            Err(ObdError::ConnectionLost { .. })
        ));
        assert!(start.elapsed() < TIMEOUT);
    }
}
