//! The connection to the car and what is read from it: the state that every page shows. Like the
//! Android app's `CarScanner`, it is the only one that talks to the adapter.

mod console;
mod recording;

use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::{App, AppContext as _, AsyncApp, Context, Task, WeakEntity};
use obdii::{
    AdapterIdentity, AdapterInfo, ConnectStep, ObdClient, ObdError, ObdOptions, ObdProtocol,
    ObdTransport,
};

use crate::adapter::Adapter;
use crate::codes::{self, Afterwards, Clear, Ending, FaultCodes, Work};
use crate::console::Console;
use crate::failure::ConnectError;
use crate::known_car::{KnownCar, SameCar, read_vins};
use crate::live::{LiveData, LiveValue, Reading};
use crate::monitor_tests::Progress;
use crate::reconnect;
use crate::settings::Settings;
use crate::silence::Silence;
use crate::t;
use crate::trips::{Ended, Trips};
use crate::words::Text;

/// On CAN, this many values share a request. The page is updated after each.
const VALUES_PER_REQUEST: usize = 6;

/// A round of reading takes at least this long, however fast the adapter is.
const SHORTEST_ROUND: Duration = Duration::from_millis(100);

/// How long the car may be silent until the user is told.
const SILENCE: Duration = Duration::from_secs(5);

pub enum Connection {
    Disconnected,
    Connecting {
        adapter: Adapter,
        step: Text,
    },
    Connected(Box<Car>),
    /// It was lost, and the app tries to get it back. The client of `car` is closed.
    Reconnecting {
        car: Box<Car>,
        step: Text,
    },
    /// It couldn't be made, or it was lost and didn't come back.
    Failed {
        adapter: Adapter,
        message: Text,
    },
}

/// The car that is connected, and its adapter.
pub struct Car {
    client: Arc<ObdClient>,
    pub adapter: Adapter,
    pub info: AdapterInfo,
    known: KnownCar,
    pub identity: Identity,
    /// The live values that it has.
    pub values: Vec<LiveValue>,
    pub live: LiveData,
    /// How long it took to read those that are needed.
    pub round: Option<Duration>,
    /// It has answered before, but doesn't any more: the ignition was probably turned off.
    pub is_silent: bool,
    silence: Silence,
}

impl Car {
    fn new(adapter: Adapter, client: Arc<ObdClient>, info: AdapterInfo) -> Self {
        Self {
            client,
            adapter,
            values: LiveValue::of_car(&info),
            known: KnownCar::new(&info),
            info,
            identity: Identity::Asking,
            live: LiveData::default(),
            round: None,
            is_silent: false,
            silence: Silence::default(),
        }
    }

    /// Nobody reads the live values any more.
    fn stop_reading(&mut self) {
        self.live.pause();
        self.round = None;
        self.is_silent = false;
        self.silence = Silence::default();
    }
}

/// What the adapter is. It is asked a moment after connecting, and only then: an adapter that drops
/// the connection over these questions must not get them again.
pub enum Identity {
    Asking,
    Known(AdapterIdentity),
    Unknown,
}

/// What the user must know about the car after a reconnection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CarNotice {
    /// The adapter is in another car now.
    Another,
    /// It may be.
    MaybeAnother,
}

type Link = io::Result<Box<dyn ObdTransport>>;
type Opener = Arc<dyn Fn(Adapter) -> Pin<Box<dyn Future<Output = Link> + Send>> + Send + Sync>;

pub struct Scanner {
    /// [`Adapter::open`], except in tests.
    open_link: Opener,
    connection: Connection,
    car_notice: Option<CarNotice>,
    codes: FaultCodes,
    console: Console,
    trips: Trips,
    /// Whether someone looks at the live values. Only a trip that is recorded needs them too, and the
    /// adapter does one thing at a time.
    live_visible: bool,
    // Dropping a task ends it, wherever it is: the library allows that.
    /// Connecting for the first time, or again.
    connecting: Option<Task<()>>,
    identifying: Option<Task<()>>,
    polling: Option<Task<()>>,
    /// Reading the fault codes, or clearing them.
    diagnosing: Option<Task<()>>,
    /// Reading the detailed test results.
    testing: Option<Task<()>>,
}

impl Scanner {
    pub fn new() -> Self {
        Self {
            open_link: Arc::new(|adapter| Box::pin(async move { adapter.open().await })),
            connection: Connection::Disconnected,
            car_notice: None,
            codes: FaultCodes::default(),
            console: Console::default(),
            trips: Trips::new(),
            live_visible: false,
            connecting: None,
            identifying: None,
            polling: None,
            diagnosing: None,
            testing: None,
        }
    }

    pub fn connection(&self) -> &Connection {
        &self.connection
    }

    pub fn codes(&self) -> &FaultCodes {
        &self.codes
    }

    pub fn trips(&self) -> &Trips {
        &self.trips
    }

    /// The car that can be asked for something.
    pub fn car(&self) -> Option<&Car> {
        match &self.connection {
            Connection::Connected(car) => Some(car),
            _ => None,
        }
    }

    /// The car that the pages are about: also while the app tries to get back to it.
    pub fn shown_car(&self) -> Option<&Car> {
        match &self.connection {
            Connection::Connected(car) | Connection::Reconnecting { car, .. } => Some(car),
            _ => None,
        }
    }

    pub fn car_notice(&self) -> Option<CarNotice> {
        self.car_notice
    }

    pub fn dismiss_car_notice(&mut self, cx: &mut Context<Self>) {
        self.car_notice = None;
        cx.notify();
    }

    #[cfg(test)]
    pub fn open_links_with(&mut self, open: Opener) {
        self.open_link = open;
    }

    fn car_mut(&mut self) -> Option<&mut Car> {
        match &mut self.connection {
            Connection::Connected(car) => Some(car),
            _ => None,
        }
    }

    /// Connects to `adapter`, unless there is a connection already.
    pub fn connect(&mut self, adapter: Adapter, cx: &mut Context<Self>) {
        if !matches!(
            self.connection,
            Connection::Disconnected | Connection::Failed { .. }
        ) {
            return;
        }
        self.connection = Connection::Connecting {
            adapter: adapter.clone(),
            step: opening(),
        };
        cx.notify();
        let open = self.open_link.clone();
        self.connecting = Some(cx.spawn(async move |this, cx| {
            let result = shake_hands(&open, &adapter, cx, |now, cx| {
                let _ = this.update(cx, |this, cx| {
                    if let Connection::Connecting { step, .. } = &mut this.connection {
                        *step = step_text(now);
                        cx.notify();
                    }
                });
            })
            .await;
            let _ = this.update(cx, |this, cx| match result {
                Ok((client, info)) => this.connected(client, adapter, info, cx),
                Err(error) => {
                    let message = error.message(&adapter);
                    this.failed(adapter, message, cx);
                }
            });
        }));
    }

    fn connected(
        &mut self,
        client: Arc<ObdClient>,
        adapter: Adapter,
        info: AdapterInfo,
        cx: &mut Context<Self>,
    ) {
        // Codes of one car must never pass for those of another.
        if info.vin.is_none() || info.vin != self.codes.vin {
            self.codes = FaultCodes::default();
        }
        self.console = Console::default();
        let car = Car::new(adapter, client.clone(), info);
        self.connection = Connection::Connected(Box::new(car));
        self.identifying = Some(cx.spawn(async move |this, cx| {
            let result = client.identify_adapter().await;
            let _ = this.update(cx, |this, cx| {
                if let Err(ObdError::ConnectionLost { .. }) = result {
                    return this.connection_lost(cx);
                }
                if let Some(car) = this.car_mut() {
                    car.identity = result.map_or(Identity::Unknown, Identity::Known);
                    cx.notify();
                }
            });
        }));
        self.poll_if_needed(cx);
        cx.notify();
    }

    /// Ends the connection, or an attempt to connect.
    pub fn disconnect(&mut self, cx: &mut Context<Self>) {
        self.close();
        self.end_recording(None, cx);
        self.results_end(Ending::ByUser);
        self.connection = Connection::Disconnected;
        self.car_notice = None;
        cx.notify();
    }

    fn failed(&mut self, adapter: Adapter, message: Text, cx: &mut Context<Self>) {
        self.connection = Connection::Failed { adapter, message };
        self.car_notice = None;
        cx.notify();
    }

    /// Tries to get the connection back, for a while.
    fn connection_lost(&mut self, cx: &mut Context<Self>) {
        if self.car().is_none() {
            return;
        }
        self.close();
        self.results_end(Ending::Lost);
        let before = std::mem::replace(&mut self.connection, Connection::Disconnected);
        let Connection::Connected(mut car) = before else {
            return;
        };
        car.stop_reading();
        if let Identity::Asking = car.identity {
            car.identity = Identity::Unknown;
        }
        let (adapter, known) = (car.adapter.clone(), car.known.clone());
        self.connection = Connection::Reconnecting {
            car,
            step: Text::default(),
        };
        cx.notify();
        let open = self.open_link.clone();
        self.connecting = Some(cx.spawn(async move |this, cx| {
            let result = connect_again(&open, &adapter, known, &this, cx).await;
            let _ = this.update(cx, |this, cx| match result {
                Ok(found) => this.reconnected(found, cx),
                Err(message) => {
                    this.failed(adapter, message, cx);
                    this.end_recording(Some(Ended::ConnectionNotRestored), cx);
                }
            });
        }));
    }

    fn reconnected(&mut self, found: Found, cx: &mut Context<Self>) {
        let before = std::mem::replace(&mut self.connection, Connection::Disconnected);
        let Connection::Reconnecting { mut car, .. } = before else {
            return;
        };
        if found.same == SameCar::No {
            // Nothing that was read from the first car may pass for what this one says.
            self.codes = FaultCodes::default();
            self.console = Console::default();
            self.end_recording(Some(Ended::OtherCar), cx);
            let identity = car.identity;
            *car = Car::new(car.adapter, found.client, found.info);
            car.identity = identity;
        } else {
            car.values = LiveValue::of_car(&found.info);
            car.client = found.client;
            car.info = found.info;
            car.known = found.known;
            self.recording_goes_on();
        }
        match found.same {
            SameCar::No => self.car_notice = Some(CarNotice::Another),
            SameCar::Unsure => self.car_notice = Some(CarNotice::MaybeAnother),
            // What was told before is still true.
            SameCar::Yes => {}
        }
        self.connection = Connection::Connected(car);
        self.poll_if_needed(cx);
        cx.notify();
    }

    /// The connection is gone, and with it what was asked and whatever was going on.
    fn results_end(&mut self, how: Ending) {
        self.codes.connection_ended(how);
        if let Some(clear) = self.console.connection_ended(how) {
            self.codes_cleared_by_command(clear);
        }
    }

    fn close(&mut self) {
        self.connecting = None;
        self.identifying = None;
        self.polling = None;
        self.diagnosing = None;
        self.testing = None;
        self.trips.starting = None;
        if let Some(car) = self.car() {
            car.client.close();
        }
    }

    /// The client, if it is free for something that the user asks for on the page with the codes.
    fn start_diagnosing(&mut self, work: Work) -> Option<Arc<ObdClient>> {
        if self.codes.work.is_some() {
            return None;
        }
        let car = self.car()?;
        let (client, vin) = (car.client.clone(), car.info.vin.clone());
        self.codes.work = Some(work);
        self.codes.notice = None;
        self.codes.vin = vin;
        Some(client)
    }

    /// Reads the fault codes, the freeze frame and the self-tests.
    pub fn read_codes(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.start_diagnosing(Work::Reading) else {
            return;
        };
        cx.notify();
        self.diagnosing = Some(cx.spawn(async move |this, cx| {
            let result = match codes::read(&client).await {
                Ok(report) => Ok(Ok(report)),
                Err(error @ ObdError::ConnectionLost { .. }) => Err(error),
                Err(error) => codes::why_not_read(&client, &error).await.map(Err),
            };
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(Ok(report)) => this.codes.report = Some(report),
                    Ok(Err((why, keep))) => this.codes.could_not_read(why, keep),
                    Err(_) => return this.connection_lost(cx),
                }
                this.codes.work_done();
                cx.notify();
            });
        }));
    }

    /// Reads the results of the car's self-tests in detail. It only reads: no test is started.
    pub fn read_tests(&mut self, cx: &mut Context<Self>) {
        if self.codes.work.is_some() || self.codes.tests.progress.is_some() {
            return;
        }
        let Some(car) = self.car() else { return };
        let (client, vin) = (car.client.clone(), car.info.vin.clone());
        self.codes.vin = vin;
        self.codes.tests.start();
        cx.notify();
        self.testing = Some(cx.spawn(async move |this, cx| {
            let tests = client.read_monitor_tests_with(|done, total| {
                let _ = this.update(cx, |this, cx| {
                    this.codes.tests.progress = Some(Progress { done, total });
                    cx.notify();
                });
            });
            let result = match tests.await {
                Ok(tests) => Ok(Ok(tests)),
                Err(error @ ObdError::ConnectionLost { .. }) => Err(error),
                Err(error) => codes::why_not_read(&client, &error).await.map(Err),
            };
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(Ok(tests)) => this.codes.tests.read(tests),
                    Ok(Err((why, _))) => this.codes.tests.ended(why),
                    Err(_) => return this.connection_lost(cx),
                }
                cx.notify();
            });
        }));
    }

    pub fn stop_tests(&mut self, cx: &mut Context<Self>) {
        self.testing = None;
        self.codes.tests.ended(t!("Reading stopped."));
        cx.notify();
    }

    /// Asks the user to confirm [`clear_codes`](Self::clear_codes).
    pub fn ask_to_clear_codes(&mut self, cx: &mut Context<Self>) {
        if self.car().is_some() && self.codes.work.is_none() {
            self.codes.asking = true;
            cx.notify();
        }
    }

    /// The user doesn't want to clear them.
    pub fn keep_codes(&mut self, cx: &mut Context<Self>) {
        self.codes.asking = false;
        cx.notify();
    }

    /// Clears the fault codes, then reads what is left. Only after
    /// [`ask_to_clear_codes`](Self::ask_to_clear_codes) on the same connection: without that
    /// question, nothing is sent.
    pub fn clear_codes(&mut self, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.codes.asking) {
            return;
        }
        let Some(client) = self.start_diagnosing(Work::Clearing(None)) else {
            return;
        };
        cx.notify();
        self.diagnosing = Some(cx.spawn(async move |this, cx| {
            let clear = match codes::clear(&client).await {
                Ok(clear) => clear,
                Err(error) => {
                    let _ = this.update(cx, |this, cx| {
                        if let ObdError::ConnectionLost { .. } = error {
                            return this.connection_lost(cx);
                        }
                        this.codes.clear_refused(&error);
                        this.codes.work_done();
                        cx.notify();
                    });
                    return;
                }
            };
            // From now on, those read before may be gone.
            let known = Some(clear.clone());
            let _ = this.update(cx, |this, cx| {
                this.codes.report = None;
                this.testing = None;
                this.codes
                    .tests
                    .forget(!matches!(clear, Clear::Unconfirmed { .. }));
                this.codes.work = Some(Work::Clearing(known));
                cx.notify();
            });
            let executor = cx.background_executor().clone();
            let afterwards = codes::read_after(&client, &clear, &executor).await;
            let _ = this.update(cx, |this, cx| {
                let Ok(afterwards) = afterwards else {
                    return this.connection_lost(cx);
                };
                this.codes.notice = Some(clear.notice(&afterwards));
                if let Afterwards::Read(report) = afterwards {
                    this.codes.report = Some(*report);
                }
                this.codes.work_done();
                cx.notify();
            });
        }));
    }

    /// Reads the live values for as long as somebody sees them, or a trip is recorded.
    pub fn set_live_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        self.live_visible = visible;
        if visible {
            self.poll_if_needed(cx);
        } else {
            self.stop_polling_if_unneeded();
        }
        cx.notify();
    }

    fn needs_values(&self) -> bool {
        self.live_visible || self.trips.recording.is_some()
    }

    fn stop_polling_if_unneeded(&mut self) {
        if !self.needs_values()
            && self.polling.take().is_some()
            && let Some(car) = self.car_mut()
        {
            car.stop_reading();
        }
    }

    fn poll_if_needed(&mut self, cx: &mut Context<Self>) {
        let Some(car) = self.car() else { return };
        if !self.needs_values() || self.polling.is_some() || car.values.is_empty() {
            return;
        }
        let client = car.client.clone();
        self.polling = Some(cx.spawn(async move |this, cx| {
            let result = poll(&client, &this, cx).await;
            if let Err(ObdError::ConnectionLost { .. }) = result {
                let _ = this.update(cx, |this, cx| this.connection_lost(cx));
            }
        }));
    }

    /// Those that the user sees, and those that are recorded, seen or not: the fewer they are, the more
    /// often each is read.
    pub fn values_to_read(&self, cx: &App) -> Vec<LiveValue> {
        let settings = Settings::of(cx);
        let recording = self.trips.recording.as_ref();
        let is_needed = |value: &LiveValue| {
            self.live_visible && settings.is_shown(*value)
                || recording.is_some_and(|recording| recording.columns.contains(value))
        };
        let values = self.car().map_or(&[][..], |car| &car.values);
        values.iter().copied().filter(is_needed).collect()
    }

    fn start_round(&mut self, cx: &Context<Self>) -> Vec<LiveValue> {
        let values = self.values_to_read(cx);
        if let Some(car) = self.car_mut() {
            if values.is_empty() {
                car.stop_reading();
            } else {
                car.live.keep_only(&values);
            }
        }
        values
    }

    fn show(&mut self, readings: Vec<(LiveValue, Option<Reading>)>, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        if let Some(car) = self.car_mut() {
            for (value, reading) in readings {
                car.live.record(value, reading, now);
            }
            cx.notify();
        }
    }

    fn round_ended(&mut self, took: Duration, car_answered: bool, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        if let Some(car) = self.car_mut() {
            car.round = Some(took);
            let silent_for = car.silence.after_round(car_answered, now);
            car.is_silent = silent_for.is_some_and(|time| time >= SILENCE);
            cx.notify();
        }
    }
}

fn opening() -> Text {
    t!("Opening the connection…")
}

/// Opens a link to the adapter and finds the car. `on_step` is told what it is doing.
async fn shake_hands(
    open: &Opener,
    adapter: &Adapter,
    cx: &mut AsyncApp,
    mut on_step: impl FnMut(ConnectStep, &mut AsyncApp),
) -> Result<(Arc<ObdClient>, AdapterInfo), ConnectError> {
    let (open, adapter) = (open.clone(), adapter.clone());
    // Looking up the name of a Wi-Fi adapter would block the window.
    let link = cx.background_spawn(async move { open(adapter).await });
    let transport = link.await.map_err(ConnectError::Link)?;
    // For clearing the fault codes and for what is typed on the Console. Both ask the user first: see
    // `clear_codes` and `send_command`.
    let mut options = ObdOptions::default();
    options.allow_writes = true;
    let client = Arc::new(ObdClient::with_options(transport, options));
    let info = client
        .connect_with(|now| on_step(now, cx))
        .await
        .map_err(ConnectError::Obd)?;
    Ok((client, info))
}

/// What a reconnection found.
struct Found {
    client: Arc<ObdClient>,
    info: AdapterInfo,
    known: KnownCar,
    same: SameCar,
}

/// Tries again and again to get back to the car. Returns what to tell the user if it gives up.
async fn connect_again(
    open: &Opener,
    adapter: &Adapter,
    known: KnownCar,
    scanner: &WeakEntity<Scanner>,
    cx: &mut AsyncApp,
) -> Result<Found, Text> {
    let tell = |text: Text, cx: &mut AsyncApp| {
        let _ = scanner.update(cx, |this, cx| {
            if let Connection::Reconnecting { step, .. } = &mut this.connection {
                *step = text;
                cx.notify();
            }
        });
    };
    let lost_at = cx.background_executor().now();
    let (mut attempt, mut last_error) = (1, None);
    loop {
        let elapsed = cx.background_executor().now().duration_since(lost_at);
        let Some(delay) = reconnect::delay_before(attempt, elapsed) else {
            let message = reconnect::gave_up(adapter, attempt - 1, last_error.as_ref());
            return Err(message);
        };
        let waiting = reconnect::waiting(attempt, delay, last_error.as_ref());
        tell(waiting, cx);
        cx.background_executor().timer(delay).await;

        let attempted = |step: Text| t!("Attempt {attempt}: {step}", attempt, step);
        tell(attempted(opening()), cx);
        let result = shake_hands(open, adapter, cx, |now, cx| {
            tell(attempted(step_text(now)), cx);
        });
        let result = match result.await {
            Ok((client, info)) => recognise(client, info, known.clone()).await,
            Err(error) => Err(error),
        };
        match result {
            Ok(found) => return Ok(found),
            Err(error) => last_error = Some(error),
        }
        attempt += 1;
    }
}

/// Whether the adapter is still in the car that is `known`.
async fn recognise(
    client: Arc<ObdClient>,
    mut info: AdapterInfo,
    mut known: KnownCar,
) -> Result<Found, ConnectError> {
    let same = known
        .recognise(&mut info, async || read_vins(&client).await)
        .await
        .map_err(ConnectError::Obd)?;
    Ok(Found {
        client,
        info,
        known,
        same,
    })
}

fn step_text(step: ConnectStep) -> Text {
    match step {
        ConnectStep::ResettingAdapter => t!("Resetting the adapter…"),
        ConnectStep::ConfiguringAdapter => t!("Configuring the adapter…"),
        ConnectStep::ContactingCar(ObdProtocol::Auto) => t!("Searching for the car's protocol…"),
        ConnectStep::ContactingCar(protocol) => t!(
            "Contacting the car ({protocol})…",
            protocol = protocol.to_string()
        ),
        ConnectStep::ReadingVehicleInfo => t!("Reading the car's details…"),
        _ => t!("Connecting…"),
    }
}

/// Reads the values that are needed again and again. Only ends if the connection is lost, or the scanner
/// is gone.
async fn poll(
    client: &ObdClient,
    scanner: &WeakEntity<Scanner>,
    cx: &mut AsyncApp,
) -> Result<(), ObdError> {
    loop {
        let start = cx.background_executor().now();
        // They can change from one round to the next.
        let Ok(values) = scanner.update(cx, |this, cx| this.start_round(cx)) else {
            return Ok(());
        };
        if values.is_empty() {
            cx.background_executor().timer(SHORTEST_ROUND).await;
            continue;
        }
        let pids: Vec<u8> = values.iter().filter_map(|value| value.pid()).collect();
        let mut car_answered = pids.is_empty();
        for group in pids.chunks(VALUES_PER_REQUEST) {
            let answers = match client.read_pids(group).await {
                Ok(answers) => answers,
                Err(error @ ObdError::ConnectionLost { .. }) => return Err(error),
                // The adapter didn't finish its reply: the others may still be read.
                Err(_) => Vec::new(),
            };
            car_answered |= !answers.is_empty();
            let readings = group.iter().map(|pid| {
                let answer = answers.iter().find(|answer| answer.pid == *pid);
                (LiveValue::Pid(*pid), answer.map(Reading::of_pid))
            });
            let readings = readings.collect();
            if scanner
                .update(cx, |this, cx| this.show(readings, cx))
                .is_err()
            {
                return Ok(());
            }
        }
        if values.contains(&LiveValue::Battery) {
            let volts = match client.read_battery_voltage().await {
                Ok(volts) => volts,
                Err(error @ ObdError::ConnectionLost { .. }) => return Err(error),
                Err(_) => None,
            };
            let reading = vec![(LiveValue::Battery, volts.map(Reading::of_battery))];
            let _ = scanner.update(cx, |this, cx| this.show(reading, cx));
        }
        let took = cx.background_executor().now().duration_since(start);
        let row = scanner.update(cx, |this, cx| {
            this.round_ended(took, car_answered, cx);
            this.next_row(car_answered, cx)
        });
        if let Ok(Some(write)) = row {
            let written = cx.background_spawn(async move { write() }).await;
            let _ = scanner.update(cx, |this, cx| this.row_written(written, cx));
        }
        let pause = SHORTEST_ROUND.saturating_sub(took);
        cx.background_executor().timer(pause).await;
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::time::Duration;

    use gpui_kit::{AppContext as _, Entity, TestAppContext};
    use obdii::simulator::DemoScenario;

    use super::{CarNotice, Connection, Identity, SILENCE, Scanner};
    use crate::adapter::Adapter;
    use crate::fake_link::{Faults, vin_frames};
    use crate::live::LiveValue;
    use crate::settings::Settings;

    const DEMO: Adapter = Adapter::Demo(DemoScenario::IbizaRunning);
    const ENGINE_SPEED: LiveValue = LiveValue::Pid(0x0C);
    /// Only `identify_adapter` sends this.
    const IDENTITY_QUESTION: &str = "STI";

    fn connected(cx: &mut TestAppContext) -> (Entity<Scanner>, Faults) {
        let scanner = cx.new(|_| Scanner::new());
        let faults = Faults::connect(&scanner, DemoScenario::IbizaRunning, cx);
        (scanner, faults)
    }

    fn show_live(scanner: &Entity<Scanner>, visible: bool, cx: &mut TestAppContext) {
        scanner.update(cx, |scanner, cx| scanner.set_live_visible(visible, cx));
        cx.run_until_parked();
    }

    fn let_pass(time: Duration, cx: &mut TestAppContext) {
        let step = Duration::from_millis(100);
        for _ in 0..time.as_millis().div_ceil(step.as_millis()) {
            cx.executor().advance_clock(step);
            cx.run_until_parked();
        }
    }

    fn samples(scanner: &Entity<Scanner>, cx: &TestAppContext) -> usize {
        scanner.read_with(cx, |scanner, _| {
            let car = scanner.shown_car().expect("a car");
            car.live.history(ENGINE_SPEED).len()
        })
    }

    fn failure(scanner: &Entity<Scanner>, cx: &TestAppContext) -> String {
        scanner.read_with(cx, |scanner, _| match scanner.connection() {
            Connection::Failed { message, .. } => message.to_string(),
            _ => panic!("no failure"),
        })
    }

    #[gpui_kit::test]
    fn connects_step_by_step_and_finds_out_about_the_adapter(cx: &mut TestAppContext) {
        let scanner = cx.new(|_| Scanner::new());
        let steps = Rc::new(RefCell::new(Vec::new()));
        let seen = steps.clone();
        let _observing = cx.update(|cx| {
            cx.observe(&scanner, move |scanner, cx| {
                if let Connection::Connecting { step, .. } = scanner.read(cx).connection() {
                    seen.borrow_mut().push(step.to_string());
                }
            })
        });
        scanner.update(cx, |scanner, cx| scanner.connect(DEMO, cx));
        cx.run_until_parked();

        let steps = steps.borrow();
        assert_eq!(steps[0], "Opening the connection…");
        assert!(steps.contains(&"Resetting the adapter…".to_owned()));
        assert_eq!(steps.last().unwrap(), "Reading the car's details…");
        scanner.read_with(cx, |scanner, _| {
            let car = scanner.car().expect("connected");
            assert_eq!(car.values.len(), 18);
            assert!(matches!(car.identity, Identity::Known(_)));
        });
    }

    #[gpui_kit::test]
    fn reads_the_live_values_only_while_they_are_seen(cx: &mut TestAppContext) {
        let (scanner, _) = connected(cx);
        let_pass(Duration::from_secs(1), cx);
        assert_eq!(samples(&scanner, cx), 0);

        show_live(&scanner, true, cx);
        let_pass(Duration::from_secs(1), cx);
        let read = samples(&scanner, cx);
        assert!(read >= 10, "{read}");
        scanner.read_with(cx, |scanner, _| {
            let car = scanner.car().unwrap();
            for value in &car.values {
                assert!(car.live.reading(*value).is_some(), "{}", value.name());
            }
        });

        show_live(&scanner, false, cx);
        let read = samples(&scanner, cx);
        let_pass(Duration::from_secs(1), cx);
        assert_eq!(samples(&scanner, cx), read);

        // The chart doesn't make up what happened in the meantime.
        show_live(&scanner, true, cx);
        scanner.read_with(cx, |scanner, _| {
            let history = scanner.car().unwrap().live.history(ENGINE_SPEED);
            assert!(history[read].after_gap);
        });
    }

    #[gpui_kit::test]
    fn hidden_values_are_not_asked_for(cx: &mut TestAppContext) {
        let (scanner, faults) = connected(cx);
        let (all, others) = scanner.read_with(cx, |scanner, _| {
            let all = scanner.car().unwrap().values.clone();
            (all.clone(), all[2..].to_vec())
        });
        let show_only = |values: &[LiveValue], cx: &mut TestAppContext| {
            cx.update(|cx| {
                Settings::change(cx, |settings| {
                    for value in &all {
                        settings.show(*value, values.contains(value));
                    }
                });
            });
            let_pass(Duration::from_secs(1), cx);
        };
        show_live(&scanner, true, cx);
        let_pass(Duration::from_secs(1), cx);

        // All but the first two: engine speed and vehicle speed.
        show_only(&others, cx);
        let read = samples(&scanner, cx);
        let_pass(Duration::from_secs(1), cx);
        assert_eq!(samples(&scanner, cx), read);
        scanner.read_with(cx, |scanner, cx| {
            assert_eq!(scanner.values_to_read(cx), others);
            let live = &scanner.car().unwrap().live;
            assert_eq!(live.reading(ENGINE_SPEED), None);
            assert!(others.iter().all(|value| live.reading(*value).is_some()));
        });

        // One alone, asked for by itself.
        show_only(&[ENGINE_SPEED], cx);
        assert!(faults.times_sent("010C") >= 5);
        scanner.read_with(cx, |scanner, _| {
            let history = scanner.car().unwrap().live.history(ENGINE_SPEED);
            assert!(history[read].after_gap);
        });

        // None: the car is left alone, and isn't called silent.
        show_only(&[], cx);
        let (sent, voltages) = (faults.times_sent("010C"), faults.times_sent("ATRV"));
        faults.fall_asleep();
        let_pass(SILENCE * 2, cx);
        assert_eq!(faults.times_sent("010C"), sent);
        assert_eq!(faults.times_sent("ATRV"), voltages);
        scanner.read_with(cx, |scanner, _| {
            let car = scanner.car().unwrap();
            assert!(!car.is_silent && car.round.is_none());
        });

        // It goes on by itself.
        faults.wake_up();
        show_only(&all, cx);
        scanner.read_with(cx, |scanner, _| {
            let live = &scanner.car().unwrap().live;
            assert!(all.iter().all(|value| live.reading(*value).is_some()));
        });
    }

    #[gpui_kit::test]
    fn says_when_the_car_stops_answering(cx: &mut TestAppContext) {
        let (scanner, faults) = connected(cx);
        let is_silent = |cx: &TestAppContext| {
            scanner.read_with(cx, |scanner, _| scanner.car().unwrap().is_silent)
        };
        show_live(&scanner, true, cx);

        faults.fall_asleep();
        let_pass(Duration::from_secs(1), cx);
        assert!(!is_silent(cx), "one lost answer is no reason to worry");
        let_pass(SILENCE, cx);
        assert!(is_silent(cx));
        scanner.read_with(cx, |scanner, _| {
            let live = &scanner.car().unwrap().live;
            assert!(live.is_missing(ENGINE_SPEED));
            // The adapter measures it, so it goes on.
            assert!(live.reading(LiveValue::Battery).is_some());
        });

        faults.wake_up();
        let_pass(Duration::from_secs(1), cx);
        assert!(!is_silent(cx));
    }

    fn is_connected(scanner: &Entity<Scanner>, cx: &TestAppContext) -> bool {
        scanner.read_with(cx, |scanner, _| scanner.car().is_some())
    }

    /// What the app says while it reconnects.
    fn step(scanner: &Entity<Scanner>, cx: &TestAppContext) -> String {
        scanner.read_with(cx, |scanner, _| match scanner.connection() {
            Connection::Reconnecting { step, .. } => step.to_string(),
            _ => panic!("not reconnecting"),
        })
    }

    fn read_codes(scanner: &Entity<Scanner>, cx: &mut TestAppContext) {
        scanner.update(cx, Scanner::read_codes);
        cx.run_until_parked();
    }

    /// The connection drops while the live values are read, and comes back.
    fn drop_and_reconnect(scanner: &Entity<Scanner>, faults: &Faults, cx: &mut TestAppContext) {
        faults.drop_at("ATRV");
        let_pass(Duration::from_millis(200), cx);
        assert_eq!(
            step(scanner, cx),
            "Connection lost. Trying again in 1\u{a0}s…"
        );
        let_pass(Duration::from_secs(1), cx);
        assert!(is_connected(scanner, cx));
    }

    #[gpui_kit::test]
    fn comes_back_by_itself_and_goes_on(cx: &mut TestAppContext) {
        let (scanner, faults) = connected(cx);
        read_codes(&scanner, cx);
        show_live(&scanner, true, cx);
        let_pass(Duration::from_secs(1), cx);
        let read = samples(&scanner, cx);
        assert!(read > 0);
        let asked = faults.times_sent(IDENTITY_QUESTION);
        assert_eq!(asked, 1);

        faults.drop_at("ATRV");
        let_pass(Duration::from_millis(200), cx);
        scanner.read_with(cx, |scanner, _| {
            let car = scanner.shown_car().expect("still on the page");
            assert!(car.live.reading(ENGINE_SPEED).is_none(), "not current");
            assert!(car.round.is_none());
        });
        let read = samples(&scanner, cx);
        let_pass(Duration::from_secs(2), cx);

        // The page is still open, so the values come by themselves, after a gap in the chart.
        assert!(samples(&scanner, cx) > read);
        scanner.read_with(cx, |scanner, _| {
            let car = scanner.car().expect("connected");
            assert!(car.live.history(ENGINE_SPEED)[read].after_gap);
            assert!(matches!(car.identity, Identity::Known(_)));
            assert!(scanner.codes().report.is_some(), "it is the same car");
            assert_eq!(scanner.car_notice(), None);
        });
        assert_eq!(faults.times_sent(IDENTITY_QUESTION), asked);
    }

    #[gpui_kit::test]
    fn an_adapter_that_cannot_take_the_questions_gets_them_once(cx: &mut TestAppContext) {
        let scanner = cx.new(|_| Scanner::new());
        let faults = Faults::default();
        faults.drop_at(IDENTITY_QUESTION);
        faults.take_over(&scanner, DemoScenario::IbizaRunning, cx);
        scanner.update(cx, |scanner, cx| scanner.connect(DEMO, cx));
        cx.run_until_parked();
        let_pass(Duration::from_secs(2), cx);
        assert_eq!(faults.times_sent(IDENTITY_QUESTION), 1);
        scanner.read_with(cx, |scanner, _| {
            let car = scanner.car().expect("connected");
            assert!(matches!(car.identity, Identity::Unknown));
        });
    }

    #[gpui_kit::test]
    fn keeps_trying_until_the_adapter_and_the_car_are_back(cx: &mut TestAppContext) {
        let (scanner, faults) = connected(cx);
        show_live(&scanner, true, cx);
        faults.unplug();
        let_pass(Duration::from_millis(1200), cx);
        assert_eq!(
            step(&scanner, cx),
            "Attempt 1 failed: the adapter can't be reached. Trying again in 2\u{a0}s…"
        );
        // Another connection would take the adapter away from this one.
        scanner.update(cx, |scanner, cx| scanner.connect(DEMO, cx));
        assert!(step(&scanner, cx).contains("2\u{a0}s"));

        faults.plug_in();
        faults.stay_silent("UNABLE TO CONNECT");
        let_pass(Duration::from_secs(2), cx);
        let text = step(&scanner, cx);
        assert!(
            text.starts_with("Attempt 2 failed: the car didn't answer (ignition off?)."),
            "{text}"
        );

        faults.wake_up();
        faults.drop_at("0902");
        let_pass(Duration::from_secs(4), cx);
        let text = step(&scanner, cx);
        assert!(
            text.starts_with("Attempt 3 failed: the connection dropped again."),
            "{text}"
        );
        let_pass(Duration::from_secs(8), cx);
        assert!(is_connected(&scanner, cx));
    }

    #[gpui_kit::test]
    fn gives_up_when_the_time_is_over(cx: &mut TestAppContext) {
        let (scanner, faults) = connected(cx);
        show_live(&scanner, true, cx);
        faults.unplug();
        let_pass(Duration::from_secs(110), cx);
        assert!(step(&scanner, cx).contains("Trying again in 8\u{a0}s"));
        let_pass(Duration::from_secs(12), cx);
        let message = failure(&scanner, cx);
        // After 1, 3, 7 and 15 seconds, then every 8 up to 119.
        assert!(
            message.contains(
                "17 attempts to reconnect failed. Last error: the adapter can't be reached."
            ),
            "{message}"
        );
        let tried = faults.times_opened();
        assert_eq!(tried, 1 + 17);
        faults.plug_in();
        let_pass(Duration::from_secs(10), cx);
        assert_eq!(faults.times_opened(), tried);

        scanner.update(cx, |scanner, cx| scanner.connect(DEMO, cx));
        cx.run_until_parked();
        let_pass(Duration::from_secs(1), cx);
        assert!(samples(&scanner, cx) > 0);
    }

    #[gpui_kit::test]
    fn the_user_can_stop_it(cx: &mut TestAppContext) {
        let (scanner, faults) = connected(cx);
        show_live(&scanner, true, cx);
        faults.drop_at("ATRV");
        let_pass(Duration::from_millis(200), cx);
        step(&scanner, cx);
        scanner.update(cx, Scanner::disconnect);
        let_pass(Duration::from_secs(5), cx);
        assert_eq!(faults.times_opened(), 1);
        scanner.read_with(cx, |scanner, _| {
            assert!(matches!(scanner.connection(), Connection::Disconnected));
        });
    }

    #[gpui_kit::test]
    fn nothing_of_the_first_car_is_shown_for_another_one(cx: &mut TestAppContext) {
        let (scanner, faults) = connected(cx);
        read_codes(&scanner, cx);
        show_live(&scanner, true, cx);
        let_pass(Duration::from_secs(3), cx);
        let read = samples(&scanner, cx);

        faults.reply("0902", &vin_frames("7E8", "TESTVIN0123456780"));
        drop_and_reconnect(&scanner, &faults, cx);
        assert!(samples(&scanner, cx) < read);
        scanner.read_with(cx, |scanner, _| {
            assert_eq!(scanner.car_notice(), Some(CarNotice::Another));
            assert!(scanner.codes().report.is_none());
            let car = scanner.car().unwrap();
            assert_eq!(car.info.vin.as_deref(), Some("TESTVIN0123456780"));
            assert!(
                matches!(car.identity, Identity::Known(_)),
                "the same adapter"
            );
        });

        // It is the known one from now on. What was said about it stays until the user has seen it.
        read_codes(&scanner, cx);
        drop_and_reconnect(&scanner, &faults, cx);
        scanner.read_with(cx, |scanner, _| {
            assert_eq!(scanner.car_notice(), Some(CarNotice::Another));
            assert!(scanner.codes().report.is_some());
        });
        scanner.update(cx, Scanner::dismiss_car_notice);
        drop_and_reconnect(&scanner, &faults, cx);
        scanner.read_with(cx, |scanner, _| assert_eq!(scanner.car_notice(), None));
    }

    #[gpui_kit::test]
    fn what_is_found_out_later_about_the_car_counts_too(cx: &mut TestAppContext) {
        let scanner = cx.new(|_| Scanner::new());
        let faults = Faults::default();
        faults.reply("0902", "NO DATA");
        faults.take_over(&scanner, DemoScenario::IbizaRunning, cx);
        scanner.update(cx, |scanner, cx| scanner.connect(DEMO, cx));
        cx.run_until_parked();
        show_live(&scanner, true, cx);
        let notice = |cx: &TestAppContext| scanner.read_with(cx, |scanner, _| scanner.car_notice());

        faults.reply("0902", &vin_frames("7E8", "TESTVIN0123456789"));
        drop_and_reconnect(&scanner, &faults, cx);
        assert_eq!(notice(cx), None, "its first VIN");
        faults.reply("0902", &vin_frames("7E8", "TESTVIN0123456780"));
        drop_and_reconnect(&scanner, &faults, cx);
        assert_eq!(notice(cx), Some(CarNotice::Another));
    }

    #[gpui_kit::test]
    fn says_if_it_may_be_another_car(cx: &mut TestAppContext) {
        let (scanner, faults) = connected(cx);
        read_codes(&scanner, cx);
        show_live(&scanner, true, cx);
        // Without a VIN and with other values, but not enough for proof.
        faults.take_over(&scanner, DemoScenario::GearboxFault, cx);
        faults.reply("0902", "NO DATA");
        faults.reply("0120", "NO DATA");
        drop_and_reconnect(&scanner, &faults, cx);
        scanner.read_with(cx, |scanner, _| {
            assert_eq!(scanner.car_notice(), Some(CarNotice::MaybeAnother));
            assert!(scanner.codes().report.is_some());
            // A lost reply doesn't take the values away.
            assert_eq!(scanner.car().unwrap().values.len(), 18);
        });
        scanner.update(cx, Scanner::disconnect);
        scanner.read_with(cx, |scanner, _| assert_eq!(scanner.car_notice(), None));
    }

    #[gpui_kit::test]
    fn says_why_it_cannot_connect(cx: &mut TestAppContext) {
        let scanner = cx.new(|_| Scanner::new());
        scanner.update(cx, |scanner, cx| {
            scanner.connect(Adapter::Demo(DemoScenario::IgnitionOff), cx);
        });
        cx.run_until_parked();
        assert!(failure(&scanner, cx).contains("Turn the ignition ON"));

        let faults = Faults::default();
        faults.unplug();
        faults.take_over(&scanner, DemoScenario::IbizaRunning, cx);
        scanner.update(cx, |scanner, cx| {
            let adapter = Adapter::Serial {
                port: "COM99".into(),
                baud_rate: 38_400,
            };
            scanner.connect(adapter, cx);
        });
        cx.run_until_parked();
        assert!(failure(&scanner, cx).contains("no port COM99"));
    }

    #[gpui_kit::test]
    fn one_connection_at_a_time_and_it_can_be_cancelled(cx: &mut TestAppContext) {
        let scanner = cx.new(|_| Scanner::new());
        scanner.update(cx, |scanner, cx| {
            scanner.connect(DEMO, cx);
            scanner.connect(Adapter::Demo(DemoScenario::Can29Bit), cx);
            match scanner.connection() {
                Connection::Connecting { adapter, .. } => assert_eq!(*adapter, DEMO),
                _ => panic!("not connecting"),
            }
            scanner.disconnect(cx);
        });
        cx.run_until_parked();
        scanner.read_with(cx, |scanner, _| {
            assert!(matches!(scanner.connection(), Connection::Disconnected));
        });
    }
}
