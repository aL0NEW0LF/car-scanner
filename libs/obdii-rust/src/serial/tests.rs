use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;

use super::*;
use crate::Elm327;
use crate::test_support::{cancel_after, ms, plain_block_on};

const LONG: Duration = Duration::from_secs(10);

/// A port that does what it is told, one step per call. After the last step it waits forever, as
/// one without anything to read does.
#[derive(Clone, Default)]
struct ScriptedPort(Arc<Mutex<Script>>);

#[derive(Default)]
struct Script {
    reads: VecDeque<io::Result<&'static str>>,
    writes: VecDeque<io::Result<usize>>,
    written: Vec<u8>,
    read_calls: usize,
    /// Every write fails like this once there are no `writes` left. Otherwise they all work.
    stuck: Option<ErrorKind>,
}

impl ScriptedPort {
    fn new(script: Script) -> Self {
        Self(Arc::new(Mutex::new(script)))
    }

    fn start(&self, write_limit: Duration) -> Elm327 {
        Elm327::new(SerialTransport {
            link: start_threads::<Self>(self.clone(), write_limit).unwrap(),
        })
    }

    fn written(&self) -> String {
        String::from_utf8(lock(&self.0).written.clone()).unwrap()
    }
}

impl Read for &ScriptedPort {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let mut script = lock(&self.0);
        script.read_calls += 1;
        // A reply comes after its command.
        if script.written.is_empty() && script.stuck.is_none() {
            return Err(ErrorKind::TimedOut.into());
        }
        let text = (script.reads.pop_front()).unwrap_or(Err(ErrorKind::TimedOut.into()))?;
        buffer[..text.len()].copy_from_slice(text.as_bytes());
        Ok(text.len())
    }
}

impl Write for &ScriptedPort {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let mut script = lock(&self.0);
        let count = match (script.writes.pop_front(), script.stuck) {
            (Some(result), _) => result?.min(bytes.len()),
            (None, Some(kind)) => return Err(kind.into()),
            (None, None) => bytes.len(),
        };
        script.written.extend(&bytes[..count]);
        Ok(count)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn is_lost<T>(result: &Result<T, ObdError>, cause: Option<ErrorKind>) -> bool {
    matches!(result, Err(ObdError::ConnectionLost { cause: found })
        if found.as_ref().map(io::Error::kind) == cause)
}

/// Both ends of a connection. Ours gives up waiting after a while, like a serial port.
fn connection() -> (TcpStream, TcpStream) {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let ours = TcpStream::connect(server.local_addr().unwrap()).unwrap();
    ours.set_read_timeout(Some(ms(20))).unwrap();
    ours.set_write_timeout(Some(ms(20))).unwrap();
    ours.set_nodelay(true).unwrap();
    let theirs = server.accept().unwrap().0;
    theirs.set_read_timeout(Some(LONG)).unwrap();
    (ours, theirs)
}

fn transport(port: TcpStream) -> SerialTransport {
    SerialTransport {
        link: start_threads::<TcpStream>(port, WRITE_LIMIT).unwrap(),
    }
}

/// Answers each command with itself until the connection ends, and returns all that came.
fn answer(mut adapter: impl Read + Write + Send + 'static) -> thread::JoinHandle<String> {
    thread::spawn(move || {
        let (mut all, mut command) = (String::new(), String::new());
        let mut byte = [0];
        while matches!(adapter.read(&mut byte), Ok(1)) {
            all.push(byte[0].into());
            if byte[0] != b'\r' {
                command.push(byte[0].into());
                continue;
            }
            let reply = format!("{command}\r{command}-reply\r\r>");
            command.clear();
            if adapter.write_all(reply.as_bytes()).is_err() {
                break;
            }
        }
        all
    })
}

#[test]
fn exchanges_commands_with_an_adapter() {
    let (ours, theirs) = connection();
    let adapter = answer(theirs);
    let elm = Elm327::new(transport(ours));
    for i in 0..200 {
        let command = format!("AT{i}");
        let reply = plain_block_on(elm.send(&command)).unwrap();
        assert_eq!(reply, [format!("{command}-reply")]);
    }
    drop(elm);
    assert_eq!(adapter.join().unwrap().matches('\r').count(), 200);
}

#[test]
fn a_reply_is_there_without_delay() {
    let (ours, theirs) = connection();
    ours.set_read_timeout(Some(LONG)).unwrap(); // Reading doesn't have to end to write.
    answer(theirs);
    let elm = Elm327::new(transport(ours));
    let start = Instant::now();
    for _ in 0..20 {
        plain_block_on(elm.send("ATI")).unwrap();
    }
    assert!(start.elapsed() < Duration::from_secs(2));
}

#[test]
fn dropping_it_closes_the_port() {
    let (ours, mut theirs) = connection();
    drop(transport(ours));
    assert_eq!(theirs.read(&mut [0]).unwrap(), 0);
}

#[test]
fn a_silent_adapter_times_out() {
    let (ours, _theirs) = connection();
    let elm = Elm327::new(transport(ours));
    let result = plain_block_on(elm.send_timeout("ATI", ms(100)));
    assert!(matches!(result, Err(ObdError::Timeout { .. })));
}

#[test]
fn an_unplugged_adapter_is_an_error_from_then_on() {
    let (ours, theirs) = connection();
    let elm = Elm327::new(transport(ours));
    let waiting = async {
        cancel_after(1, elm.send("ATI")); // Now it waits for the reply.
        drop(theirs);
        elm.send("ATI").await
    };
    let result = plain_block_on(waiting);
    assert!(matches!(result, Err(ObdError::ConnectionLost { .. })));
    let result = plain_block_on(elm.send("ATI"));
    assert!(matches!(result, Err(ObdError::ConnectionLost { .. })));
}

#[test]
fn what_arrived_before_the_end_is_read_first() {
    let port = ScriptedPort::new(Script {
        reads: [Ok("ELM327"), Ok(" v1.5\r\r>"), Err(ErrorKind::Other.into())].into(),
        ..Script::default()
    });
    let elm = port.start(LONG);
    assert_eq!(plain_block_on(elm.send("ATI")).unwrap(), ["ELM327 v1.5"]);
    let result = plain_block_on(elm.send("ATI"));
    assert!(is_lost(&result, Some(ErrorKind::Other)));
}

#[test]
fn the_end_of_the_stream_is_a_lost_connection() {
    let port = ScriptedPort::new(Script {
        reads: [Ok("")].into(),
        ..Script::default()
    });
    assert!(is_lost(&plain_block_on(port.start(LONG).send("ATI")), None));
}

#[test]
fn a_port_that_takes_a_few_bytes_at_a_time_gets_each_once() {
    let port = ScriptedPort::new(Script {
        reads: [Ok("OK\r\r>")].into(),
        writes: [
            Ok(2),
            Err(ErrorKind::TimedOut.into()),
            Ok(1),
            Err(ErrorKind::Interrupted.into()),
            Ok(1),
        ]
        .into(),
        ..Script::default()
    });
    plain_block_on(port.start(LONG).send("ATSP6")).unwrap();
    assert_eq!(port.written(), "ATSP6\r");
}

#[test]
fn a_port_that_takes_nothing_is_given_up() {
    // Without this, sending would never end: the time for a reply only starts after it.
    let port = ScriptedPort::new(Script {
        stuck: Some(ErrorKind::TimedOut),
        ..Script::default()
    });
    let elm = port.start(ms(150));
    let start = Instant::now();
    let result = plain_block_on(elm.send("ATI"));
    assert!(is_lost(&result, Some(ErrorKind::TimedOut)));
    assert!((ms(150)..LONG).contains(&start.elapsed()));
}

#[test]
fn a_slow_port_is_not_given_up() {
    let command = format!("{:59}", "ATSH7E1");
    let mut writes = VecDeque::new();
    for _ in 0..=command.len() {
        writes.extend((0..3).map(|_| Err(ErrorKind::TimedOut.into())));
        writes.push_back(Ok(1));
    }
    let port = ScriptedPort::new(Script {
        reads: [Ok("OK\r\r>")].into(),
        writes,
        ..Script::default()
    });
    // Shorter than all the bytes take, and much longer than one: a busy computer can make each pause
    // many times as long.
    let limit = ms(600);
    let elm = port.start(limit);
    let start = Instant::now();
    plain_block_on(elm.send(&command)).unwrap();
    assert!(start.elapsed() > limit);
    assert_eq!(port.written(), format!("{command}\r"));
}

#[test]
fn a_write_waits_for_the_one_before() {
    let port = ScriptedPort::new(Script {
        stuck: Some(ErrorKind::TimedOut),
        ..Script::default()
    });
    let mut link = start_threads::<ScriptedPort>(port, LONG).unwrap();
    let mut cx = Context::from_waker(Waker::noop());
    assert!(matches!(
        link.poll_write(&mut cx, b"ATI\r"),
        Poll::Ready(Ok(4))
    ));
    assert!(link.poll_write(&mut cx, b"ATZ\r").is_pending());
    assert!(link.poll_flush(&mut cx).is_pending());
}

#[test]
fn a_failed_write_is_a_lost_connection() {
    let port = ScriptedPort::new(Script {
        stuck: Some(ErrorKind::BrokenPipe),
        ..Script::default()
    });
    let result = plain_block_on(port.start(LONG).send("ATI"));
    assert!(is_lost(&result, Some(ErrorKind::BrokenPipe)));
}

#[test]
fn a_driver_that_never_waits_does_not_keep_the_processor_busy() {
    let port = ScriptedPort::default();
    let elm = port.start(LONG);
    thread::sleep(ms(200));
    drop(elm);
    assert!((1..=45).contains(&lock(&port.0).read_calls));
}

#[test]
fn a_flood_waits_until_it_is_read() {
    let (ours, mut theirs) = connection();
    let mut transport = transport(ours);
    let bytes: Vec<u8> = (0..400_000u32).map(|i| (i % 251) as u8).collect();
    let flood = bytes.clone();
    let sender = thread::spawn(move || theirs.write_all(&flood).map(|()| theirs));
    thread::sleep(ms(300));
    let waiting = transport.link.waiting();
    assert!((64 * 1024..66 * 1024).contains(&waiting), "{waiting}");

    let mut received: Vec<u8> = Vec::new();
    let mut buffer = [0; 5000];
    while received.len() < bytes.len() {
        let count = plain_block_on(poll_fn(|cx| transport.poll_read(cx, &mut buffer))).unwrap();
        assert_ne!(count, 0);
        received.extend(&buffer[..count]);
    }
    assert!(received == bytes);
    sender.join().unwrap().unwrap();
}

#[test]
fn a_port_that_does_not_exist_is_not_found() {
    let name = if cfg!(windows) {
        "COM250"
    } else {
        "/dev/ttyUSB250"
    };
    let open = SerialTransport::open(name, SerialTransport::DEFAULT_BAUD_RATE, LONG);
    assert_eq!(
        plain_block_on(open).unwrap_err().kind(),
        ErrorKind::NotFound
    );
}

#[test]
fn a_port_in_use_is_tried_again() {
    for kind in [ErrorKind::PermissionDenied, ErrorKind::ResourceBusy] {
        let mut failures = 3;
        let result = retry_while_busy(|| {
            failures -= 1;
            if failures > 0 {
                Err(kind.into())
            } else {
                Ok(7)
            }
        });
        assert_eq!(result.unwrap(), 7);
    }

    let start = Instant::now();
    let result: io::Result<()> = retry_while_busy(|| Err(ErrorKind::PermissionDenied.into()));
    assert_eq!(result.unwrap_err().kind(), ErrorKind::PermissionDenied);
    assert!((BUSY_WAIT..LONG).contains(&start.elapsed()));
}

#[test]
fn a_port_has_one_user_at_a_time() {
    let port = Path::new("COM-one-user");
    let user = reserve(port).unwrap();
    let kind = reserve(port).unwrap_err().kind();
    assert_eq!(kind, ErrorKind::ResourceBusy);
    reserve(Path::new("COM-another")).unwrap();
    drop(user);
    reserve(port).unwrap();
}

#[test]
fn other_errors_are_not_tried_again() {
    let calls = AtomicUsize::new(0);
    let result: io::Result<()> = retry_while_busy(|| {
        calls.fetch_add(1, Ordering::Relaxed);
        Err(ErrorKind::NotFound.into())
    });
    assert!(result.is_err());
    assert_eq!(calls.into_inner(), 1);
}

#[test]
fn a_port_is_there_as_soon_as_it_opens() {
    let start = Instant::now();
    let result = plain_block_on(in_thread(LONG, || {
        thread::sleep(ms(100));
        Ok(7)
    }));
    assert_eq!(result.unwrap(), 7);
    assert!(start.elapsed() < LONG / 2);
}

#[test]
fn a_port_that_opens_too_late_is_closed_again() {
    struct Port(mpsc::Sender<&'static str>);
    impl Drop for Port {
        fn drop(&mut self) {
            self.0.send("closed").unwrap();
        }
    }
    let (sender, events) = mpsc::channel();
    let start = Instant::now();
    let result = plain_block_on(in_thread(ms(100), move || {
        thread::sleep(ms(400));
        Ok(Port(sender))
    }));
    assert_eq!(result.err().unwrap().kind(), ErrorKind::TimedOut);
    assert!((ms(100)..ms(390)).contains(&start.elapsed()));
    assert_eq!(events.recv_timeout(LONG), Ok("closed"));
}

#[test]
fn ports_are_in_order_and_there_once() {
    let ports = |names: &[&str]| tidy(names.iter().map(PathBuf::from).collect());
    let sorted = |names: &[&str]| names.iter().map(PathBuf::from).collect::<Vec<_>>();
    assert_eq!(
        ports(&["COM10", "COM9", "COM3", "COM10"]),
        sorted(&["COM3", "COM9", "COM10"])
    );
    assert_eq!(
        ports(&[
            "/dev/ttyUSB1",
            "/dev/rfcomm0",
            "/dev/ttyACM0",
            "/dev/ttyUSB0"
        ]),
        sorted(&[
            "/dev/rfcomm0",
            "/dev/ttyACM0",
            "/dev/ttyUSB0",
            "/dev/ttyUSB1"
        ])
    );
    assert_eq!(
        ports(&["/dev/tty.OBDII", "/dev/cu.OBDII"]),
        sorted(&["/dev/cu.OBDII"])
    );
    SerialTransport::ports().unwrap();
}

/// Pseudo-terminals: real ports for the system, with the adapter at the other end.
#[cfg(unix)]
mod terminals {
    use super::*;

    #[test]
    fn a_whole_session_goes_through_a_port() {
        let (ours, theirs) = SerialPort::pair().unwrap();
        let adapter = answer(theirs);
        let elm = Elm327::new(SerialTransport {
            link: start_threads::<SerialPort>(ours, WRITE_LIMIT).unwrap(),
        });
        for command in ["ATZ", "ATE0", "0100"] {
            let reply = plain_block_on(elm.send(command)).unwrap();
            assert_eq!(reply, [format!("{command}-reply")]);
        }
        drop(elm);
        drop(adapter);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_port_is_opened_by_its_name_and_released() {
        use std::os::fd::AsRawFd;

        let (theirs, ours) = SerialPort::pair().unwrap();
        let name = std::fs::read_link(format!("/proc/self/fd/{}", ours.as_raw_fd())).unwrap();
        drop(ours);
        // Each one right after the last: its thread must not take what is for the next.
        for _ in 0..8 {
            let theirs = theirs.try_clone().unwrap();
            let open = SerialTransport::open(&name, SerialTransport::DEFAULT_BAUD_RATE, LONG);
            let elm = Elm327::new(plain_block_on(open).unwrap());
            let adapter = thread::spawn(move || {
                let mut command = vec![];
                // It is an error to read while nobody has the other end open.
                while command.last() != Some(&b'\r') {
                    let mut byte = [0];
                    if matches!(theirs.read(&mut byte), Ok(1)) {
                        command.extend(byte);
                    }
                }
                theirs.write_all(b"ELM327 v1.5\r\r>").unwrap();
                command
            });
            assert_eq!(plain_block_on(elm.send("ATI")).unwrap(), ["ELM327 v1.5"]);
            assert_eq!(adapter.join().unwrap(), b"ATI\r");
        }
    }
}

#[test]
fn leaves_out_the_ports_that_linux_only_has_a_name_for() {
    let ttys = std::env::temp_dir().join(format!("obdii-ttys-{}", std::process::id()));
    for (name, kind) in [
        ("ttyS0", Some("4\n")),
        ("ttyS1", Some("0\n")),
        ("ttyUSB0", None),
    ] {
        std::fs::create_dir_all(ttys.join(name)).unwrap();
        if let Some(kind) = kind {
            std::fs::write(ttys.join(name).join("type"), kind).unwrap();
        }
    }
    let is_placeholder = |port: &str| is_placeholder(Path::new(port), &ttys);
    let found = ["/dev/ttyS0", "/dev/ttyS1", "/dev/ttyUSB0", "/dev/rfcomm0"].map(is_placeholder);
    std::fs::remove_dir_all(&ttys).unwrap();
    assert_eq!(found, [false, true, false, false]);
}
