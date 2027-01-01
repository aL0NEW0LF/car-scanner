use std::collections::BTreeSet;
use std::future::pending;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::Instant;

use btleplug::api::{CharPropFlags, Characteristic, Service, WriteType};
use futures_lite::stream;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use super::*;
use crate::Elm327;
use crate::handover::lock;
use crate::test_support::{cancel_after, ms, plain_block_on};

const LONG: Duration = Duration::from_secs(10);
const NOTIFY: CharPropFlags = CharPropFlags::NOTIFY;
const INDICATE: CharPropFlags = CharPropFlags::INDICATE;
const WRITE: CharPropFlags = CharPropFlags::WRITE;
const WRITE_ONLY_SENT: CharPropFlags = CharPropFlags::WRITE_WITHOUT_RESPONSE;
const READ: CharPropFlags = CharPropFlags::READ;

fn service(uuid: u128, characteristics: &[(u128, CharPropFlags)]) -> Service {
    let text = |uuid: u128| format!("{uuid:032x}");
    Service {
        uuid: text(uuid).parse().unwrap(),
        primary: true,
        characteristics: (characteristics.iter())
            .map(|&(id, properties)| Characteristic {
                uuid: text(id).parse().unwrap(),
                service_uuid: text(uuid).parse().unwrap(),
                properties,
                descriptors: BTreeSet::new(),
            })
            .collect(),
    }
}

fn short(uuid: u16, characteristics: &[(u16, CharPropFlags)]) -> Service {
    let all: Vec<_> = (characteristics.iter())
        .map(|&(id, properties)| (BleProfile::uuid16(id), properties))
        .collect();
    service(BleProfile::uuid16(uuid), &all)
}

// ---- The serial link of an adapter ----

fn choose(services: &[Service]) -> Option<(u128, u128, u128, WriteType)> {
    let services = services.iter().cloned().collect();
    let channel = Channel::choose(&services, BleProfile::KNOWN)?;
    assert_eq!(channel.notify.service_uuid, channel.write.service_uuid);
    Some((
        channel.notify.service_uuid.as_u128(),
        channel.notify.uuid.as_u128(),
        channel.write.uuid.as_u128(),
        channel.write_type(),
    ))
}

fn chosen(
    service: u16,
    notify: u16,
    write: u16,
    write_type: WriteType,
) -> Option<(u128, u128, u128, WriteType)> {
    let [service, notify, write] = [service, notify, write].map(BleProfile::uuid16);
    Some((service, notify, write, write_type))
}

fn gap() -> Service {
    short(0x1800, &[(0x2A00, READ)])
}

#[test]
fn short_uuids_stand_for_long_ones() {
    let base = 0x0000fff0_0000_1000_8000_00805f9b34fb;
    assert_eq!(BleProfile::uuid16(0xFFF0), base);
    assert!(format!("{:?}", BleProfile::KNOWN[0]).contains("0x0000fff000001000800000805f9b34fb"));
}

#[test]
fn a_usual_clone_has_two_characteristics() {
    // An acknowledged write is better, if there is a choice.
    let clone = short(
        0xFFF0,
        &[(0xFFF1, NOTIFY), (0xFFF2, WRITE | WRITE_ONLY_SENT)],
    );
    let info = short(0x180A, &[(0x2A29, READ)]);
    let expected = chosen(0xFFF0, 0xFFF1, 0xFFF2, WriteType::WithResponse);
    assert_eq!(choose(&[gap(), info, clone]), expected);
}

#[test]
fn an_hm_10_has_one_for_both_directions() {
    let module = short(0xFFE0, &[(0xFFE1, NOTIFY | WRITE_ONLY_SENT)]);
    let expected = chosen(0xFFE0, 0xFFE1, 0xFFE1, WriteType::WithoutResponse);
    assert_eq!(choose(&[gap(), module]), expected);
}

#[test]
fn a_manufacturer_can_have_uuids_of_its_own() {
    let BleProfile {
        service: id, write, ..
    } = BleProfile::KNOWN[2];
    let vgate = service(id, &[(write, NOTIFY | WRITE)]);
    let expected = Some((id, write, write, WriteType::WithResponse));
    assert_eq!(choose(&[gap(), vgate]), expected);
}

#[test]
fn a_known_profile_wins() {
    let other = short(0xABCD, &[(0xABCE, NOTIFY | WRITE)]);
    let known = short(0xFFF0, &[(0xFFF1, NOTIFY), (0xFFF2, WRITE)]);
    let expected = chosen(0xFFF0, 0xFFF1, 0xFFF2, WriteType::WithResponse);
    assert_eq!(choose(&[other, known]), expected);
}

#[test]
fn an_unknown_adapter_is_searched() {
    let battery = short(0x180F, &[(0x2A19, NOTIFY | WRITE)]); // never the link
    let unknown = short(0xBEEF, &[(0xBEE1, INDICATE), (0xBEE2, WRITE)]);
    let expected = chosen(0xBEEF, 0xBEE1, 0xBEE2, WriteType::WithResponse);
    assert_eq!(choose(&[gap(), battery, unknown]), expected);

    // One for both directions is more likely to be it.
    let three = short(0xBEEF, &[(1, NOTIFY), (2, WRITE), (3, NOTIFY | WRITE)]);
    let expected = chosen(0xBEEF, 3, 3, WriteType::WithResponse);
    assert_eq!(choose(&[three]), expected);

    // The right UUIDs, but they can't do what they should.
    for (first, second) in [(READ, WRITE), (NOTIFY, READ)] {
        let other = short(0xFFF0, &[(0xFFF1, first), (0xFFF2, second)]);
        let link = short(0xFFF5, &[(1, NOTIFY | WRITE)]);
        let expected = chosen(0xFFF5, 1, 1, WriteType::WithResponse);
        assert_eq!(choose(&[other, link]), expected);
    }

    // FFF1 doesn't send anything here, so this isn't the known profile.
    let odd = short(0xFFF0, &[(0xFFF1, WRITE), (0xFFF3, NOTIFY)]);
    let expected = chosen(0xFFF0, 0xFFF3, 0xFFF1, WriteType::WithResponse);
    assert_eq!(choose(&[odd]), expected);
}

#[test]
fn other_devices_have_no_serial_link() {
    assert_eq!(choose(&[]), None);
    assert_eq!(choose(&[gap(), short(0xAAAA, &[(0xAAAB, READ)])]), None);
    // Nor do halves in two services make one.
    let halves = [short(0xAAAA, &[(1, NOTIFY)]), short(0xBBBB, &[(2, WRITE)])];
    assert_eq!(choose(&halves), None);
}

// ---- A Bluetooth that does what it is told ----

/// The system's Bluetooth and the one adapter in it. Each has its own ID: a program can have only
/// one connection to the same.
#[derive(Clone)]
struct World(Arc<Mutex<State>>);

struct State {
    id: String,
    services: Vec<Service>,
    is_in_range: bool,
    is_connected: bool,
    /// What never ends.
    hangs_on: Option<&'static str>,
    fails_on: Option<&'static str>,
    /// Everything that was asked of it. Writes are there as text.
    log: Vec<String>,
    command: String,
    events: Option<UnboundedSender<Event>>,
    replies: Option<UnboundedSender<Vec<u8>>>,
    subscribed: Option<u128>,
}

struct FakeRadio {
    world: World,
    events: UnboundedReceiver<Event>,
}

impl World {
    fn new() -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        Self(Arc::new(Mutex::new(State {
            id: format!("adapter {}", COUNT.fetch_add(1, Ordering::Relaxed)),
            services: vec![short(0xFFF0, &[(0xFFF1, NOTIFY), (0xFFF2, WRITE)])],
            is_in_range: true,
            is_connected: false,
            hangs_on: None,
            fails_on: None,
            log: vec![],
            command: String::new(),
            events: None,
            replies: None,
            subscribed: None,
        })))
    }

    fn with(change: impl FnOnce(&mut State)) -> Self {
        let world = Self::new();
        change(&mut world.state());
        world
    }

    fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.0)
    }

    fn id(&self) -> String {
        self.state().id.clone()
    }

    async fn open(self) -> io::Result<FakeRadio> {
        self.does("open").await?;
        let (sender, events) = unbounded_channel();
        self.state().events = Some(sender);
        Ok(FakeRadio {
            world: self,
            events,
        })
    }

    async fn does(&self, what: &'static str) -> io::Result<()> {
        let (hangs_on, fails_on) = {
            let mut state = self.state();
            state.log.push(what.into());
            (state.hangs_on, state.fails_on)
        };
        if hangs_on == Some(what) {
            pending::<()>().await;
        }
        if fails_on == Some(what) {
            return Err(io::Error::new(ErrorKind::BrokenPipe, what));
        }
        Ok(())
    }

    async fn connect(&self, timeout: Duration) -> io::Result<BleTransport> {
        let world = self.clone();
        connect_through(move || world.open(), &self.id(), BleProfile::KNOWN, timeout).await
    }

    fn driver(&self) -> Elm327 {
        Elm327::new(plain_block_on(self.connect(LONG)).unwrap())
    }

    /// Once the thread has come that far.
    fn event(&self, event: Event) {
        self.wait_for(|state| state.events.is_some());
        let state = self.state();
        let _ = state.events.as_ref().unwrap().send(event);
    }

    fn reply(&self, text: &str) {
        let state = self.state();
        let _ = (state.replies.as_ref().unwrap()).send(text.as_bytes().to_vec());
    }

    fn wait_for(&self, done: impl Fn(&State) -> bool) {
        let start = Instant::now();
        while !done(&self.state()) {
            assert!(start.elapsed() < LONG, "{:?}", self.state().log);
            thread::sleep(ms(5));
        }
    }

    fn wait_for_end(&self) {
        self.wait_for(|state| state.log.last().is_some_and(|last| last == "disconnect"));
    }
}

fn seen(id: &str, name: Option<&str>, rssi: Option<i16>) -> Event {
    Event::Seen(BleDevice {
        id: id.into(),
        name: name.map(str::to_owned),
        rssi,
    })
}

impl Radio for FakeRadio {
    type Device = World;

    async fn start_scan(&self) -> io::Result<()> {
        self.world.does("start scan").await
    }

    async fn stop_scan(&self) -> io::Result<()> {
        self.world.does("stop scan").await
    }

    async fn devices(&self) -> io::Result<Vec<World>> {
        let other = World::new();
        let is_in_range = self.world.state().is_in_range;
        Ok(if is_in_range {
            vec![other, self.world.clone()]
        } else {
            vec![other]
        })
    }

    async fn next_event(&mut self) -> Option<Event> {
        self.events.recv().await
    }
}

impl Device for World {
    fn id(&self) -> String {
        World::id(self)
    }

    async fn connect(&self) -> io::Result<BTreeSet<Service>> {
        self.does("connect").await?;
        let mut state = self.state();
        state.is_connected = true;
        Ok(state.services.iter().cloned().collect())
    }

    async fn subscribe(&self, characteristic: &Characteristic) -> io::Result<Replies> {
        self.does("subscribe").await?;
        let (sender, receiver) = unbounded_channel();
        let mut state = self.state();
        state.replies = Some(sender);
        state.subscribed = Some(characteristic.uuid.as_u128());
        drop(state);
        let replies = stream::unfold(receiver, async |mut receiver| {
            Some((receiver.recv().await?, receiver))
        });
        Ok(Box::pin(replies))
    }

    /// Answers each command with itself, 20 bytes at a time.
    async fn write(&self, _: &Channel, bytes: &[u8]) -> io::Result<()> {
        self.does("write").await?;
        let mut state = self.state();
        let text = String::from_utf8(bytes.to_vec()).unwrap();
        state.log.pop();
        state.log.push(text.clone());
        state.command += &text;
        if state.command.ends_with('\r') {
            let command = std::mem::take(&mut state.command);
            let reply = format!("{command}{}-reply\r\r>", command.trim_end());
            for part in reply.as_bytes().chunks(20) {
                let _ = state.replies.as_ref().unwrap().send(part.to_vec());
            }
        }
        Ok(())
    }

    async fn is_connected(&self) -> bool {
        self.state().is_connected
    }

    async fn disconnect(&self) -> io::Result<()> {
        self.does("disconnect").await?;
        self.state().is_connected = false;
        Ok(())
    }
}

fn is_lost<T>(result: &Result<T, ObdError>, cause: Option<ErrorKind>) -> bool {
    matches!(result, Err(ObdError::ConnectionLost { cause: found })
        if found.as_ref().map(io::Error::kind) == cause)
}

// ---- Scanning ----

fn scan(world: &World, time: Duration) -> io::Result<Vec<BleDevice>> {
    let world = world.clone();
    let mut devices = vec![];
    let scan = scan_through(move || world.open(), time, |it| update(&mut devices, it));
    plain_block_on(scan)?;
    Ok(nearest_first(devices))
}

#[test]
fn a_scan_finds_what_is_in_range() {
    let world = World::new();
    let radio = world.clone();
    let events = thread::spawn(move || {
        radio.event(seen("far", Some("TV"), Some(-90)));
        radio.event(seen("unknown", None, None));
        radio.event(seen("near", Some("OBDII"), Some(-95)));
        radio.event(Event::Disconnected("near".into()));
        radio.event(seen("near", None, Some(-40))); // not every signal has the name
    });
    let devices = scan(&world, ms(400)).unwrap();
    events.join().unwrap();
    let all: Vec<_> = (devices.iter())
        .map(|it| (it.id.as_str(), it.name.as_deref(), it.rssi))
        .collect();
    let expected = [
        ("near", Some("OBDII"), Some(-40)),
        ("far", Some("TV"), Some(-90)),
        ("unknown", None, None),
    ];
    assert_eq!(all, expected);
    assert_eq!(world.state().log, ["open", "start scan", "stop scan"]);
}

#[test]
fn a_dropped_scan_ends() {
    let world = World::new();
    let radio = world.clone();
    let scan = scan_through(move || radio.open(), LONG * 100, |_| {});
    cancel_after(1, scan);
    world.wait_for(|state| state.log.last().is_some_and(|last| last == "stop scan"));
}

#[test]
fn a_scan_tells_why_it_cannot_work() {
    for step in ["open", "start scan"] {
        let world = World::with(|state| state.fails_on = Some(step));
        assert_eq!(
            scan(&world, LONG).unwrap_err().kind(),
            ErrorKind::BrokenPipe
        );
    }
    // Turned off meanwhile.
    let world = World::new();
    let radio = world.clone();
    let user = thread::spawn(move || radio.event(Event::Off));
    assert_eq!(
        scan(&world, LONG).unwrap_err().kind(),
        ErrorKind::NetworkDown
    );
    user.join().unwrap();
}

// ---- Connecting ----

#[test]
fn exchanges_commands_with_an_adapter() {
    let world = World::new();
    let elm = world.driver();
    let connected = ["open", "start scan", "stop scan", "connect", "subscribe"];
    assert_eq!(world.state().log, connected);
    for i in 0..200 {
        let command = format!("AT{i}");
        let reply = plain_block_on(elm.send(&command)).unwrap();
        assert_eq!(reply, [format!("{command}-reply")]);
    }
    // 45 bytes with the end of the line.
    let long = "0123456789ABCDEF0123456789ABCDEF0123456789AB";
    let reply = plain_block_on(elm.send(long)).unwrap();
    assert_eq!(reply, [format!("{long}-reply")]);
    let parts = [&long[..20], &long[20..40], "89AB\r"];
    assert!(world.state().log.ends_with(&parts.map(str::to_owned)));
}

#[test]
fn an_adapter_is_waited_for() {
    let world = World::with(|state| state.is_in_range = false);
    let radio = world.clone();
    let driver = thread::spawn(move || {
        radio.event(seen("another", None, None));
        thread::sleep(ms(100));
        radio.state().is_in_range = true;
        radio.event(seen("adapter", None, None));
    });
    world.driver();
    driver.join().unwrap();
}

#[test]
fn an_adapter_that_is_not_there_is_not_found() {
    let world = World::with(|state| state.is_in_range = false);
    let start = Instant::now();
    let error = plain_block_on(world.connect(ms(150))).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::NotFound);
    assert!((ms(150)..LONG).contains(&start.elapsed()));
}

/// Whatever goes wrong, the connection doesn't stay open: nobody could use the adapter then.
#[test]
fn a_failed_attempt_is_taken_back() {
    for step in ["connect", "subscribe"] {
        let world = World::with(|state| state.hangs_on = Some(step));
        let error = plain_block_on(world.connect(ms(150))).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::TimedOut, "{step}");
        world.wait_for_end();

        let world = World::with(|state| state.fails_on = Some(step));
        let error = plain_block_on(world.connect(LONG)).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::BrokenPipe, "{step}");
        world.wait_for_end();

        // The caller didn't wait for it.
        let world = World::with(|state| state.hangs_on = Some(step));
        let attempt = async {
            let start = Instant::now();
            let connect = world.connect(LONG * 100);
            let reached = async {
                while !world.state().log.iter().any(|it| it == step) {
                    assert!(start.elapsed() < LONG);
                    async_io::Timer::after(ms(5)).await;
                }
                Err(ErrorKind::Interrupted.into())
            };
            or(connect, reached).await
        };
        assert!(plain_block_on(attempt).is_err());
        world.wait_for_end();
    }
    for step in ["open", "start scan"] {
        let world = World::with(|state| state.fails_on = Some(step));
        let error = plain_block_on(world.connect(LONG)).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::BrokenPipe, "{step}");
    }
}

#[test]
fn a_device_without_serial_link_is_not_an_adapter() {
    let world = World::with(|state| state.services = vec![gap()]);
    let error = plain_block_on(world.connect(LONG)).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::InvalidData);
    world.wait_for_end();
}

#[test]
fn profiles_of_your_own_are_used() {
    let world = World::with(|state| {
        state
            .services
            .push(short(0xABCD, &[(1, NOTIFY), (2, WRITE)]));
    });
    let own = [BleProfile::new(
        BleProfile::uuid16(0xABCD),
        BleProfile::uuid16(1),
        BleProfile::uuid16(2),
    )];
    let (radio, id) = (world.clone(), world.id());
    let connect = connect_through(move || radio.open(), &id, &own, LONG);
    plain_block_on(connect).unwrap();
    assert_eq!(world.state().subscribed, Some(BleProfile::uuid16(1)));
}

#[test]
fn an_adapter_has_one_connection_at_a_time() {
    let world = World::new();
    let first = world.driver();
    let error = plain_block_on(world.connect(ms(150))).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::ResourceBusy);

    // The next one waits until the system has ended the first.
    drop(first);
    let second = world.driver();
    let log = world.state().log.join(", ");
    assert!(log.contains("subscribe, disconnect, open"), "{log}");
    plain_block_on(second.send("ATI")).unwrap();
}

// ---- The end of the link ----

#[test]
fn dropping_it_disconnects() {
    let world = World::new();
    drop(world.driver());
    world.wait_for_end();
}

#[test]
fn a_lost_link_is_an_error_from_then_on() {
    let world = World::new();
    let elm = world.driver();
    // Old news, and that of another device.
    world.event(Event::Disconnected(world.id()));
    world.event(Event::Disconnected("another".into()));
    thread::sleep(ms(50));
    plain_block_on(elm.send("ATI")).unwrap();

    world.state().is_connected = false;
    world.event(Event::Disconnected(world.id()));
    world.wait_for_end();
    for _ in 0..2 {
        assert!(is_lost(&plain_block_on(elm.send("ATI")), None));
    }
}

#[test]
fn turning_bluetooth_off_ends_the_link() {
    let world = World::new();
    let elm = world.driver();
    world.event(Event::Off);
    world.wait_for_end();
    let result = plain_block_on(elm.send("ATI"));
    assert!(is_lost(&result, Some(ErrorKind::NetworkDown)));
}

#[test]
fn what_arrived_before_the_end_is_read_first() {
    let world = World::new();
    let mut transport = plain_block_on(world.connect(LONG)).unwrap();
    {
        let mut state = world.state(); // so that the thread gets both at once
        let replies = state.replies.take().unwrap();
        for part in ["ELM327", " v1.5"] {
            replies.send(part.as_bytes().to_vec()).unwrap();
        }
        state.is_connected = false;
        let id = state.id.clone();
        let _ = state.events.as_ref().unwrap().send(Event::Disconnected(id));
    }
    world.wait_for_end();
    let mut buffer = [0; 64];
    let mut read = || {
        let result = std::future::poll_fn(|cx| transport.poll_read(cx, &mut buffer));
        plain_block_on(result).unwrap()
    };
    assert_eq!((read(), read()), ("ELM327 v1.5".len(), 0));
}

#[test]
fn a_failed_write_is_a_lost_link() {
    let world = World::with(|state| state.fails_on = Some("write"));
    let result = plain_block_on(world.driver().send("ATI"));
    assert!(is_lost(&result, Some(ErrorKind::BrokenPipe)));
}

#[test]
fn a_write_that_never_ends_is_a_lost_link() {
    let world = World::with(|state| state.hangs_on = Some("write"));
    let elm = world.driver();
    let start = Instant::now();
    let result = plain_block_on(elm.send("ATI"));
    assert!(is_lost(&result, Some(ErrorKind::TimedOut)));
    assert!((WRITE_LIMIT..LONG).contains(&start.elapsed()));
}

/// As with a system that doesn't answer: the adapter isn't blocked for ever.
#[test]
fn a_disconnection_that_never_ends_is_given_up() {
    let world = World::with(|state| state.hangs_on = Some("disconnect"));
    drop(world.driver());
    let start = Instant::now();
    world.driver();
    assert!((DISCONNECT_LIMIT - ms(500)..LONG).contains(&start.elapsed()));
}

#[test]
fn a_flood_waits_until_it_is_read() {
    let world = World::new();
    let mut transport = plain_block_on(world.connect(LONG)).unwrap();
    for _ in 0..10_000 {
        world.reply("0123456789");
    }
    thread::sleep(ms(200));
    let waiting = transport.link.waiting();
    assert!(
        (MAX_WAITING..MAX_WAITING + 20).contains(&waiting),
        "{waiting}"
    );
    let (mut count, mut buffer) = (0, [0; 5000]);
    while count < 100_000 {
        let read = std::future::poll_fn(|cx| transport.poll_read(cx, &mut buffer));
        count += plain_block_on(read).unwrap();
    }
    assert_eq!(count, 100_000);
}
