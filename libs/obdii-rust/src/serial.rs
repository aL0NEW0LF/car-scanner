use std::fmt;
use std::future::{Future, poll_fn};
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex, Weak};
use std::task::{Context, Poll, Waker};
use std::thread;
use std::time::{Duration, Instant};

use async_io::Timer;
use serial2::SerialPort;

use crate::handover::{Handover, lock};
use crate::{ObdError, ObdTransport};

mod threads;

use threads::start_threads;

/// How long one read of the port may wait: closing takes effect after that.
const READ_WAIT: Duration = Duration::from_millis(100);

/// The same for a write. Longer, so that a slow Bluetooth link isn't cut short.
const WRITE_WAIT: Duration = Duration::from_secs(1);

/// The link is taken for lost if not a single byte could be written for this long. A Bluetooth
/// adapter that is out of range doesn't always cause an error.
const WRITE_LIMIT: Duration = Duration::from_secs(5);

/// How long a port that is in use is tried again: a transport that was just dropped takes up to
/// [`WRITE_WAIT`] to release it.
const BUSY_WAIT: Duration = Duration::from_millis(1200);
const BUSY_PAUSE: Duration = Duration::from_millis(50);

/// The ports that this program has open, or is about to open, and its Bluetooth LE adapters. Only Windows makes sure that there is
/// one user at a time: elsewhere, the thread of a transport that was just dropped could still read
/// what the adapter sends to the next one.
static IN_USE: Mutex<Vec<(PathBuf, Weak<()>)>> = Mutex::new(Vec::new());

/// Connection to a USB adapter, or to one with Bluetooth Classic, through its serial port.
///
/// A Bluetooth adapter has to be paired in the settings of the system first (the PIN is usually
/// 1234 or 0000).
///
/// - **Windows** then makes COM ports for it, mostly two. The one to use is called "outgoing" in the
///   Bluetooth settings, under the COM ports.
/// - **Linux** needs `rfcomm bind` to make `/dev/rfcomm0` for it. The user has to be in the group that
///   may use serial ports, mostly `dialout`.
/// - **macOS** names it after the adapter, such as `/dev/cu.OBDII-Port`.
///
/// Bluetooth LE adapters have no serial port.
///
/// ```no_run
/// use std::time::Duration;
/// use obdii::{ObdClient, SerialTransport};
///
/// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
/// for port in SerialTransport::ports()? {
///     println!("{}", port.display());
/// }
/// let timeout = Duration::from_secs(20);
/// let baud_rate = SerialTransport::DEFAULT_BAUD_RATE;
/// let client = ObdClient::new(SerialTransport::open("COM5", baud_rate, timeout).await?);
/// # Ok(())
/// # }
/// ```
///
/// The port is read and written by two threads of its own, which end when this is dropped. It can
/// take a moment until another program can open the port.
pub struct SerialTransport {
    link: Handover,
}

impl SerialTransport {
    /// The speed of most USB adapters: 38400 baud. Others have 9600, 115200 or 230400. With
    /// Bluetooth it makes no difference.
    pub const DEFAULT_BAUD_RATE: u32 = 38_400;

    /// The serial ports of this computer, whatever is connected to them. Linux has names for built-in
    /// ports that the computer doesn't have, often `/dev/ttyS0` to `/dev/ttyS31`: those are left out.
    ///
    /// # Errors
    ///
    /// If the system can't list them.
    pub fn ports() -> io::Result<Vec<PathBuf>> {
        let mut ports = SerialPort::available_ports()?;
        ports.extend(bluetooth_ports());
        ports.retain(|port| !is_placeholder(port, Path::new("/sys/class/tty")));
        Ok(tidy(ports))
    }

    /// Opens a port, such as `COM5` or `/dev/ttyUSB0`, waiting up to `timeout` for it.
    ///
    /// With Bluetooth, this is what connects to the adapter. It takes a few seconds, and the system
    /// can need 20 to find out that the adapter isn't there. After a timeout, it goes on trying in
    /// the background until then, and the port stays in use.
    ///
    /// # Errors
    ///
    /// - [`NotFound`](ErrorKind::NotFound) if there is no such port.
    /// - [`PermissionDenied`](ErrorKind::PermissionDenied) if another program uses it (Windows), or if
    ///   the user isn't allowed to (Linux).
    /// - [`ResourceBusy`](ErrorKind::ResourceBusy) if this program has it open already.
    /// - [`TimedOut`](ErrorKind::TimedOut) if it took too long.
    /// - Others if the adapter can't be reached: it is off, out of range, or connected to another
    ///   device.
    pub async fn open(
        port: impl AsRef<Path>,
        baud_rate: u32,
        timeout: Duration,
    ) -> io::Result<Self> {
        let path = port.as_ref().to_owned();
        let port = in_thread(timeout, move || {
            retry_while_busy(|| open_port(&path, baud_rate))
        })
        .await?;
        Ok(Self {
            link: start_threads::<OpenPort>(port, WRITE_LIMIT)?,
        })
    }
}

impl fmt::Debug for SerialTransport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SerialTransport").finish_non_exhaustive()
    }
}

impl ObdTransport for SerialTransport {
    fn poll_read(
        &mut self,
        cx: &mut Context<'_>,
        buffer: &mut [u8],
    ) -> Poll<Result<usize, ObdError>> {
        self.link.poll_read(cx, buffer)
    }

    fn poll_write(&mut self, cx: &mut Context<'_>, bytes: &[u8]) -> Poll<Result<usize, ObdError>> {
        self.link.poll_write(cx, bytes)
    }

    fn poll_flush(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), ObdError>> {
        self.link.poll_flush(cx)
    }
}

/// A port, and the entry in [`IN_USE`] that goes with it.
struct OpenPort {
    port: SerialPort,
    _in_use: Arc<()>,
}

impl Read for &OpenPort {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.port.read(buffer)
    }
}

impl Write for &OpenPort {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.port.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.port.flush()
    }
}

/// Makes sure that nothing else in this program uses the port, or the Bluetooth LE adapter with this
/// ID, for as long as the result exists.
pub(crate) fn reserve(path: &Path) -> io::Result<Arc<()>> {
    // The same port can have several names on Linux, such as those in /dev/serial/by-id.
    let path = path.canonicalize().unwrap_or_else(|_| path.to_owned());
    let mut in_use = lock(&IN_USE);
    in_use.retain(|(_, user)| user.strong_count() > 0);
    if in_use.iter().any(|(other, _)| *other == path) {
        let message = "this program is using it already";
        return Err(io::Error::new(ErrorKind::ResourceBusy, message));
    }
    let user = Arc::new(());
    in_use.push((path, Arc::downgrade(&user)));
    Ok(user)
}

fn open_port(path: &Path, baud_rate: u32) -> io::Result<OpenPort> {
    let in_use = reserve(path)?;
    let mut port = SerialPort::open(path, baud_rate)?;
    port.set_read_timeout(READ_WAIT)?;
    port.set_write_timeout(WRITE_WAIT)?;
    // "The computer is ready", as every terminal program says it: some adapters stay silent
    // without it. Not every port has these lines.
    let _ = port.set_dtr(true);
    let _ = port.set_rts(true);
    // What arrived for someone else, before.
    let _ = port.discard_input_buffer();
    Ok(OpenPort {
        port,
        _in_use: in_use,
    })
}

fn retry_while_busy<T>(mut open: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let start = Instant::now();
    loop {
        match open() {
            Err(e) if is_busy(&e) && start.elapsed() < BUSY_WAIT => thread::sleep(BUSY_PAUSE),
            result => return result,
        }
    }
}

fn is_busy(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        ErrorKind::PermissionDenied | ErrorKind::ResourceBusy
    )
}

/// Runs `work`, which can block, in a thread. After `timeout`, or if this future is dropped,
/// nobody waits for it any more, and its result is dropped once it is there.
async fn in_thread<T: Send + 'static>(
    timeout: Duration,
    work: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> io::Result<T> {
    struct Slot<T> {
        result: Option<io::Result<T>>,
        waker: Option<Waker>,
    }
    let slot = Arc::new(Mutex::new(Slot {
        result: None,
        waker: None,
    }));
    let answer = Arc::clone(&slot);
    thread::Builder::new()
        .name("obdii-serial-open".into())
        .spawn(move || {
            let result = work();
            let waker = {
                let mut slot = lock(&answer);
                slot.result = Some(result);
                slot.waker.take()
            };
            if let Some(waker) = waker {
                waker.wake();
            }
        })?;

    let mut timer = Timer::after(timeout);
    poll_fn(|cx| {
        {
            let mut slot = lock(&slot);
            if let Some(result) = slot.result.take() {
                return Poll::Ready(result);
            }
            slot.waker = Some(cx.waker().clone());
        }
        Pin::new(&mut timer).poll(cx).map(|_| {
            let message = "the port didn't open in time";
            Err(io::Error::new(ErrorKind::TimedOut, message))
        })
    })
    .await
}

/// Bluetooth ports on Linux, which `serial2` doesn't list.
fn bluetooth_ports() -> Vec<PathBuf> {
    if !cfg!(target_os = "linux") {
        return vec![];
    }
    let Ok(entries) = std::fs::read_dir("/dev") else {
        return vec![];
    };
    entries
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| path.to_string_lossy().starts_with("/dev/rfcomm"))
        .collect()
}

/// Whether Linux only keeps the name for a port, and found none there: its type is 0, "unknown". USB
/// and Bluetooth ports have no type, so without one the port is taken for real.
fn is_placeholder(port: &Path, ttys: &Path) -> bool {
    port.file_name()
        .and_then(|name| std::fs::read_to_string(ttys.join(name).join("type")).ok())
        .is_some_and(|kind| kind.trim() == "0")
}

/// Sorted, with COM10 after COM9. Of the two names that macOS has for each port, only the one for
/// calling out: the other waits for a carrier signal.
fn tidy(mut ports: Vec<PathBuf>) -> Vec<PathBuf> {
    ports.retain(|port| !port.to_string_lossy().starts_with("/dev/tty."));
    ports.sort_by_cached_key(|port| {
        let name = port.to_string_lossy().into_owned();
        let digits = name.len() - name.trim_end_matches(|c: char| c.is_ascii_digit()).len();
        let (name, number) = name.split_at(name.len() - digits);
        (name.to_owned(), number.parse::<u64>().ok())
    });
    ports.dedup();
    ports
}

#[cfg(test)]
mod tests;
