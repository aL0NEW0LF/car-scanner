use std::cmp::Reverse;
use std::fmt;
use std::future::Future;
use std::io::{self, ErrorKind};
use std::path::Path;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::thread;
use std::time::Duration;

use futures_lite::StreamExt;
use futures_lite::future::or;
use tokio::sync::{mpsc, oneshot};
use tokio::time::{sleep, timeout};

use crate::handover::{End, Handover, MAX_WAITING, Shared};
use crate::serial::reserve;
use crate::{ObdError, ObdTransport};

mod profile;
mod radio;

pub use profile::BleProfile;
use profile::Channel;
use radio::{Device, Event, Radio, Replies, SystemRadio};

/// What fits in one write, whatever the adapter and the system have agreed on. Commands are mostly
/// shorter.
const CHUNK: usize = 20;

/// The link is taken for lost if a write isn't done after this.
const WRITE_LIMIT: Duration = Duration::from_secs(5);

/// How long the system may take to end a connection, before another one to the same adapter can
/// start.
const DISCONNECT_LIMIT: Duration = Duration::from_secs(5);

const BUSY_PAUSE: Duration = Duration::from_millis(50);

/// A Bluetooth LE device in range: see [`BleTransport::scan`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct BleDevice {
    /// What to give to [`BleTransport::connect`]. It stays the same on this computer, but may be
    /// another one on the next: on Windows it is the address of the device, on Linux it has the
    /// Bluetooth adapter of the computer in front, and macOS makes one up.
    pub id: String,
    /// The name it sends, such as `OBDII` or `IOS-Vlink`, if it does.
    pub name: Option<String>,
    /// How strong its signal is, in dBm: the closer to 0, the nearer it is.
    pub rssi: Option<i16>,
}

/// Connection to a Bluetooth LE adapter, often sold as "for iPhone". Needs the feature
/// `bluetooth-le`, and Rust 1.88.
///
/// These adapters needn't be paired: [`scan`](Self::scan) finds them. A few, such as the OBDLink CX,
/// only talk to a paired computer. Pair those in the settings of the system first. If the system
/// asks for it while this connects or right after, accept it and connect again.
///
/// - **Linux** needs BlueZ. To compile, it takes the headers of D-Bus (`libdbus-1-dev` on Debian and
///   Ubuntu).
/// - **macOS** asks the user to allow Bluetooth, and ends programs that don't say what for: an app
///   needs `NSBluetoothAlwaysUsageDescription` in its `Info.plist`. For a program in a terminal, it
///   is the terminal that has to be allowed.
///
/// Adapters with Bluetooth Classic, which are paired with a PIN, are for
/// [`SerialTransport`](crate::SerialTransport).
///
/// ```no_run
/// use std::time::Duration;
/// use obdii::{BleTransport, ObdClient};
///
/// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
/// let devices = BleTransport::scan(Duration::from_secs(5)).await?;
/// for device in &devices {
///     println!("{:?} {:?}", device.name, device.rssi);
/// }
/// let adapter = devices.iter().find(|device| device.name.as_deref() == Some("OBDII"));
/// let adapter = adapter.ok_or("no adapter")?;
/// let timeout = Duration::from_secs(15);
/// let client = ObdClient::new(BleTransport::connect(&adapter.id, timeout).await?);
/// # Ok(())
/// # }
/// ```
///
/// A thread of its own does the work. It ends the connection when this is dropped, which can take a
/// moment. Connecting to the same adapter again waits for that.
pub struct BleTransport {
    link: Handover,
}

impl BleTransport {
    /// Looks for devices for this long, and returns all that are in range, the nearest first. They
    /// are not only OBD-II adapters: nothing but the name tells them apart, so let the user choose.
    ///
    /// # Errors
    ///
    /// - [`Unsupported`](ErrorKind::Unsupported) if this computer has no Bluetooth.
    /// - [`NetworkDown`](ErrorKind::NetworkDown) if it is turned off.
    /// - [`PermissionDenied`](ErrorKind::PermissionDenied) if the system doesn't allow it.
    /// - Others that the system reports.
    pub async fn scan(time: Duration) -> io::Result<Vec<BleDevice>> {
        let mut devices = Vec::new();
        Self::scan_with(time, |device| update(&mut devices, device)).await?;
        Ok(nearest_first(devices))
    }

    /// Like [`scan`](Self::scan), but calls `on_device` each time a device is heard, to show them as
    /// they come. That is many times for the same one: [`BleDevice::rssi`] changes, and the name can
    /// come later. Dropping the future ends the scan.
    ///
    /// # Errors
    ///
    /// Those of [`scan`](Self::scan).
    pub async fn scan_with(time: Duration, on_device: impl FnMut(BleDevice)) -> io::Result<()> {
        scan_through(SystemRadio::open, time, on_device).await
    }

    /// Connects to the adapter with this [`BleDevice::id`], waiting up to `timeout` for it. 15
    /// seconds are enough.
    ///
    /// # Errors
    ///
    /// - [`NotFound`](ErrorKind::NotFound) if it isn't in range, or connected to another device: an
    ///   adapter that is connected can't be seen.
    /// - [`TimedOut`](ErrorKind::TimedOut) if it is there, but connecting took too long.
    /// - [`InvalidData`](ErrorKind::InvalidData) if it has nothing like a serial link, so it isn't an
    ///   OBD-II adapter.
    /// - [`ResourceBusy`](ErrorKind::ResourceBusy) if this program is connected to it already.
    /// - Those of [`scan`](Self::scan).
    pub async fn connect(id: &str, timeout: Duration) -> io::Result<Self> {
        Self::connect_with(id, BleProfile::KNOWN, timeout).await
    }

    /// Like [`connect`](Self::connect), for an adapter whose serial link isn't found: looks for
    /// `profiles` instead of [`BleProfile::KNOWN`], in this order. If none fits, it still searches the
    /// adapter for something similar.
    ///
    /// # Errors
    ///
    /// Those of [`connect`](Self::connect).
    pub async fn connect_with(
        id: &str,
        profiles: &[BleProfile],
        timeout: Duration,
    ) -> io::Result<Self> {
        connect_through(SystemRadio::open, id, profiles, timeout).await
    }
}

impl fmt::Debug for BleTransport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BleTransport").finish_non_exhaustive()
    }
}

impl ObdTransport for BleTransport {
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

/// Runs `work` in a thread, with the Tokio runtime that `btleplug` needs. So this library works
/// without one, and under any other.
fn in_thread<F: Future<Output = ()>>(work: impl FnOnce() -> F + Send + 'static) -> io::Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    thread::Builder::new()
        .name("obdii-bluetooth-le".into())
        .spawn(move || runtime.block_on(work()))?;
    Ok(())
}

// ---- Scanning ----

fn update(devices: &mut Vec<BleDevice>, seen: BleDevice) {
    match devices.iter_mut().find(|device| device.id == seen.id) {
        Some(device) => {
            let name = seen.name.or(device.name.take());
            *device = BleDevice { name, ..seen };
        }
        None => devices.push(seen),
    }
}

fn nearest_first(mut devices: Vec<BleDevice>) -> Vec<BleDevice> {
    devices.sort_by_key(|device| Reverse(device.rssi));
    devices
}

async fn scan_through<R: Radio, F: Future<Output = io::Result<R>>>(
    open: impl FnOnce() -> F + Send + 'static,
    time: Duration,
    mut on_device: impl FnMut(BleDevice),
) -> io::Result<()> {
    let (found, mut devices) = mpsc::unbounded_channel();
    in_thread(move || async move {
        let scan = async {
            let mut radio = open().await?;
            radio.start_scan().await?;
            let result = timeout(time, report(&mut radio, &found)).await;
            let _ = radio.stop_scan().await;
            result.unwrap_or(Ok(()))
        };
        if let Err(error) = scan.await {
            let _ = found.send(Err(error));
        }
    })?;
    while let Some(device) = devices.recv().await {
        on_device(device?);
    }
    Ok(())
}

/// Until nobody listens any more.
async fn report(
    radio: &mut impl Radio,
    found: &mpsc::UnboundedSender<io::Result<BleDevice>>,
) -> io::Result<()> {
    let devices = async {
        loop {
            if let Event::Seen(device) = next_event(radio).await? {
                let _ = found.send(Ok(device));
            }
        }
    };
    let unwanted = async {
        found.closed().await;
        Ok(())
    };
    or(devices, unwanted).await
}

/// An error if the radio is off, which ends whatever it was doing.
async fn next_event(radio: &mut impl Radio) -> io::Result<Event> {
    match radio.next_event().await {
        None | Some(Event::Off) => Err(turned_off()),
        Some(event) => Ok(event),
    }
}

fn turned_off() -> io::Error {
    io::Error::new(ErrorKind::NetworkDown, "Bluetooth is turned off")
}

// ---- Connecting ----

async fn connect_through<R: Radio, F: Future<Output = io::Result<R>>>(
    open: impl FnOnce() -> F + Send + 'static,
    id: &str,
    profiles: &[BleProfile],
    limit: Duration,
) -> io::Result<BleTransport> {
    let link = Handover::default();
    let shared = link.shared();
    let (id, profiles) = (id.to_owned(), profiles.to_vec());
    let (mut answer, connected) = oneshot::channel();
    in_thread(move || async move {
        let mut connection = Connection::default();
        let attempt = async {
            let result = timeout(limit, connection.open(open, &id, &profiles)).await;
            result.unwrap_or_else(|_| Err(connection.too_late()))
        };
        let unwanted = async {
            answer.closed().await;
            Err(ErrorKind::Interrupted.into())
        };
        match or(attempt, unwanted).await {
            Err(error) => {
                let _ = answer.send(Err(error));
            }
            Ok((channel, replies)) => {
                if answer.send(Ok(())).is_ok() {
                    let end = connection.serve(&channel, replies, &shared).await;
                    shared.end(end);
                }
            }
        }
        connection.close().await;
    })?;
    match connected.await {
        Ok(result) => result.map(|()| BleTransport { link }),
        Err(_) => Err(io::Error::other("the Bluetooth thread has ended")),
    }
}

/// What there is of a connection so far, to take down whatever happens.
struct Connection<R: Radio> {
    /// Two connections to one adapter are only one for the system: ending the first would cut off
    /// the second.
    reserved: Option<Arc<()>>,
    radio: Option<R>,
    device: Option<R::Device>,
}

impl<R: Radio> Default for Connection<R> {
    fn default() -> Self {
        Self {
            reserved: None,
            radio: None,
            device: None,
        }
    }
}

impl<R: Radio> Connection<R> {
    async fn open<F: Future<Output = io::Result<R>>>(
        &mut self,
        open: impl FnOnce() -> F,
        id: &str,
        profiles: &[BleProfile],
    ) -> io::Result<(Channel, Replies)> {
        // The one before may be about to end.
        let reserved = loop {
            match reserve(Path::new(id)) {
                Ok(reserved) => break reserved,
                Err(_) => sleep(BUSY_PAUSE).await,
            }
        };
        self.reserved = Some(reserved);
        let radio = self.radio.insert(open().await?);
        let device = self.device.insert(find(radio, id).await?);
        let services = device.connect().await?;
        let channel = Channel::choose(&services, profiles).ok_or_else(|| {
            let message = "this Bluetooth LE device has no serial link: it isn't an OBD-II adapter";
            io::Error::new(ErrorKind::InvalidData, message)
        })?;
        let replies = device.subscribe(&channel.notify).await?;
        Ok((channel, replies))
    }

    fn too_late(&self) -> io::Error {
        let (kind, message) = if self.reserved.is_none() {
            let message = "this program is connected to the adapter already";
            (ErrorKind::ResourceBusy, message)
        } else if self.device.is_none() {
            let message = "the Bluetooth LE adapter isn't in range, or connected to another device";
            (ErrorKind::NotFound, message)
        } else {
            let message = "the Bluetooth LE adapter didn't connect in time";
            (ErrorKind::TimedOut, message)
        };
        io::Error::new(kind, message)
    }

    /// Until the link is lost, or the transport dropped.
    async fn serve(&mut self, channel: &Channel, replies: Replies, shared: &Shared) -> End {
        let (Some(radio), Some(device)) = (&mut self.radio, &self.device) else {
            return End::Closed;
        };
        // What has arrived is taken before the end of the link is noticed.
        let data = or(receive(replies, shared), send(device, channel, shared));
        or(data, until_lost(radio, device)).await
    }

    async fn close(self) {
        if let Some(device) = &self.device {
            let _ = timeout(DISCONNECT_LIMIT, device.disconnect()).await;
        }
    }
}

/// Waits until the device is in range. Scanning goes on for no longer than that: many systems don't
/// connect reliably during a scan.
async fn find<R: Radio>(radio: &mut R, id: &str) -> io::Result<R::Device> {
    radio.start_scan().await?;
    let device = loop {
        let known = radio.devices().await?;
        if let Some(device) = known.into_iter().find(|device| device.id() == id) {
            break device;
        }
        next_event(radio).await?;
    };
    let _ = radio.stop_scan().await;
    Ok(device)
}

async fn until_lost<R: Radio>(radio: &mut R, device: &R::Device) -> End {
    loop {
        match next_event(radio).await {
            // The news can be old: of the connection before this one.
            Ok(Event::Disconnected(id)) if id == device.id() && !device.is_connected().await => {
                return End::Closed;
            }
            Ok(_) => {}
            Err(error) => return error.into(),
        }
    }
}

async fn receive(mut replies: Replies, shared: &Shared) -> End {
    loop {
        let has_room = shared.until(|state| (state.received.len() < MAX_WAITING).then_some(()));
        if has_room.await.is_none() {
            return End::Closed;
        }
        let Some(bytes) = replies.next().await else {
            return End::Closed;
        };
        shared.update(|state| {
            state.received.extend(&bytes);
            [state.reader.take(), None]
        });
    }
}

async fn send(device: &impl Device, channel: &Channel, shared: &Shared) -> End {
    loop {
        let waiting = shared.until(|state| {
            let bytes = &state.outgoing;
            (!bytes.is_empty()).then(|| bytes[..bytes.len().min(CHUNK)].to_vec())
        });
        let Some(bytes) = waiting.await else {
            return End::Closed;
        };
        match timeout(WRITE_LIMIT, device.write(channel, &bytes)).await {
            Ok(Ok(())) => shared.update(|state| {
                state.outgoing.drain(..bytes.len());
                let done = state.outgoing.is_empty();
                [None, state.writer.take_if(|_| done)]
            }),
            Ok(Err(error)) => return error.into(),
            Err(_) => {
                let message = "the adapter doesn't take the command";
                return io::Error::new(ErrorKind::TimedOut, message).into();
            }
        }
    }
}

#[cfg(test)]
mod tests;
