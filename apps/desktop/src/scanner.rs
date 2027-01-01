//! The connection to the car and what is read from it: the state that every page shows. Like the
//! Android app's `CarScanner`, it is the only one that talks to the adapter.

use std::io;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::{AppContext as _, AsyncApp, Context, SharedString, Task, WeakEntity};
use obdii::{
    AdapterIdentity, AdapterInfo, ConnectStep, ObdClient, ObdError, ObdOptions, ObdProtocol,
    ObdTransport,
};

use crate::adapter::Adapter;
use crate::codes::{self, Afterwards, Ending, FaultCodes, Work};
use crate::failure::ConnectError;
use crate::live::{LiveData, LiveValue, Reading};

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
        step: SharedString,
    },
    Connected(Box<Car>),
    /// It couldn't be made, or it was lost.
    Failed {
        adapter: Adapter,
        message: SharedString,
    },
}

/// The car that is connected, and its adapter.
pub struct Car {
    client: Arc<ObdClient>,
    pub adapter: Adapter,
    pub info: AdapterInfo,
    /// Found out a moment after connecting.
    pub identity: Option<AdapterIdentity>,
    /// The live values that it has.
    pub values: Vec<LiveValue>,
    pub live: LiveData,
    /// How long it took to read all of them.
    pub round: Option<Duration>,
    /// It has answered before, but doesn't any more: the ignition was probably turned off.
    pub is_silent: bool,
    silent_since: Option<Instant>,
}

pub struct Scanner {
    connection: Connection,
    codes: FaultCodes,
    /// Whether someone looks at the live values. Nobody else needs them, and the adapter does one
    /// thing at a time.
    live_visible: bool,
    /// Dropping a task ends it, wherever it is: the library allows that.
    connecting: Option<Task<()>>,
    identifying: Option<Task<()>>,
    polling: Option<Task<()>>,
    /// Reading the fault codes, or clearing them.
    diagnosing: Option<Task<()>>,
}

impl Scanner {
    pub fn new() -> Self {
        Self {
            connection: Connection::Disconnected,
            codes: FaultCodes::default(),
            live_visible: false,
            connecting: None,
            identifying: None,
            polling: None,
            diagnosing: None,
        }
    }

    pub fn connection(&self) -> &Connection {
        &self.connection
    }

    pub fn codes(&self) -> &FaultCodes {
        &self.codes
    }

    pub fn car(&self) -> Option<&Car> {
        match &self.connection {
            Connection::Connected(car) => Some(car),
            _ => None,
        }
    }

    fn car_mut(&mut self) -> Option<&mut Car> {
        match &mut self.connection {
            Connection::Connected(car) => Some(car),
            _ => None,
        }
    }

    /// Connects to `adapter`, unless there is a connection already.
    pub fn connect(&mut self, adapter: Adapter, cx: &mut Context<Self>) {
        let to_open = adapter.clone();
        // Looking up the name of a Wi-Fi adapter would block the window.
        let link = cx.background_spawn(async move { to_open.open().await });
        self.connect_through(adapter, link, cx);
    }

    /// [`connect`](Self::connect) through a link that is open already.
    pub(crate) fn connect_through(
        &mut self,
        adapter: Adapter,
        link: Task<io::Result<Box<dyn ObdTransport>>>,
        cx: &mut Context<Self>,
    ) {
        if matches!(
            self.connection,
            Connection::Connecting { .. } | Connection::Connected(_)
        ) {
            return;
        }
        self.connection = Connection::Connecting {
            adapter: adapter.clone(),
            step: "Opening the connection…".into(),
        };
        cx.notify();
        self.connecting = Some(cx.spawn(async move |this, cx| {
            let result = shake_hands(link, &this, cx).await;
            let _ = this.update(cx, |this, cx| match result {
                Ok((client, info)) => this.connected(client, adapter, info, cx),
                Err(error) => {
                    let message = error.message(&adapter).into();
                    this.connection = Connection::Failed { adapter, message };
                    cx.notify();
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
        self.connection = Connection::Connected(Box::new(Car {
            client: client.clone(),
            adapter,
            values: LiveValue::of_car(&info),
            info,
            identity: None,
            live: LiveData::default(),
            round: None,
            is_silent: false,
            silent_since: None,
        }));
        self.identifying = Some(cx.spawn(async move |this, cx| {
            let result = client.identify_adapter().await;
            let _ = this.update(cx, |this, cx| match result {
                Err(ObdError::ConnectionLost { .. }) => this.connection_lost(cx),
                // Nothing depends on it.
                Err(_) => {}
                Ok(identity) => {
                    if let Some(car) = this.car_mut() {
                        car.identity = Some(identity);
                        cx.notify();
                    }
                }
            });
        }));
        self.poll_if_needed(cx);
        cx.notify();
    }

    /// Ends the connection, or an attempt to connect.
    pub fn disconnect(&mut self, cx: &mut Context<Self>) {
        self.close();
        self.codes.connection_ended(Ending::ByUser);
        self.connection = Connection::Disconnected;
        cx.notify();
    }

    fn connection_lost(&mut self, cx: &mut Context<Self>) {
        let Some(car) = self.car() else { return };
        let adapter = car.adapter.clone();
        let message = format!(
            "The connection to {} was lost. Check that the adapter is plugged in and in range, then connect again.",
            adapter.name()
        );
        self.close();
        self.codes.connection_ended(Ending::Lost);
        self.connection = Connection::Failed {
            adapter,
            message: message.into(),
        };
        cx.notify();
    }

    fn close(&mut self) {
        self.connecting = None;
        self.identifying = None;
        self.polling = None;
        self.diagnosing = None;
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
                    Ok(Err((why, keep))) => this.codes.could_not_read(&why, keep),
                    Err(_) => return this.connection_lost(cx),
                }
                this.codes.work = None;
                cx.notify();
            });
        }));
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
                        this.codes.work = None;
                        this.codes.clear_refused(&error);
                        cx.notify();
                    });
                    return;
                }
            };
            // From now on, those read before may be gone.
            let known = Some(clear.clone());
            let _ = this.update(cx, |this, cx| {
                this.codes.report = None;
                this.codes.work = Some(Work::Clearing(known));
                cx.notify();
            });
            let executor = cx.background_executor().clone();
            let afterwards = codes::read_after(&client, &clear, &executor).await;
            let _ = this.update(cx, |this, cx| {
                let Ok(afterwards) = afterwards else {
                    return this.connection_lost(cx);
                };
                this.codes.work = None;
                this.codes.notice = Some(clear.notice(&afterwards));
                if let Afterwards::Read(report) = afterwards {
                    this.codes.report = Some(*report);
                }
                cx.notify();
            });
        }));
    }

    /// Reads the live values for as long as somebody sees them.
    pub fn set_live_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        self.live_visible = visible;
        if visible {
            self.poll_if_needed(cx);
        } else if self.polling.take().is_some()
            && let Some(car) = self.car_mut()
        {
            car.live.pause();
            car.round = None;
            car.is_silent = false;
            car.silent_since = None;
        }
        cx.notify();
    }

    fn poll_if_needed(&mut self, cx: &mut Context<Self>) {
        let Some(car) = self.car() else { return };
        if !self.live_visible || self.polling.is_some() || car.values.is_empty() {
            return;
        }
        let (client, values) = (car.client.clone(), car.values.clone());
        self.polling = Some(cx.spawn(async move |this, cx| {
            let result = poll(&client, &values, &this, cx).await;
            if let Err(ObdError::ConnectionLost { .. }) = result {
                let _ = this.update(cx, |this, cx| this.connection_lost(cx));
            }
        }));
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
            if car_answered {
                car.silent_since = None;
            } else {
                car.silent_since.get_or_insert(now);
            }
            car.is_silent = car
                .silent_since
                .is_some_and(|since| now.duration_since(since) >= SILENCE);
            cx.notify();
        }
    }
}

async fn shake_hands(
    link: Task<io::Result<Box<dyn ObdTransport>>>,
    scanner: &WeakEntity<Scanner>,
    cx: &mut AsyncApp,
) -> Result<(Arc<ObdClient>, AdapterInfo), ConnectError> {
    let transport = link.await.map_err(ConnectError::Link)?;
    // For clearing the fault codes, which is the only write in this app: see `clear_codes`.
    let mut options = ObdOptions::default();
    options.allow_writes = true;
    let client = Arc::new(ObdClient::with_options(transport, options));
    let info = client
        .connect_with(|now| {
            let _ = scanner.update(cx, |this, cx| {
                if let Connection::Connecting { step, .. } = &mut this.connection {
                    *step = step_text(now);
                    cx.notify();
                }
            });
        })
        .await
        .map_err(ConnectError::Obd)?;
    Ok((client, info))
}

fn step_text(step: ConnectStep) -> SharedString {
    match step {
        ConnectStep::ResettingAdapter => "Resetting the adapter…".into(),
        ConnectStep::ConfiguringAdapter => "Configuring the adapter…".into(),
        ConnectStep::ContactingCar(ObdProtocol::Auto) => "Searching for the car's protocol…".into(),
        ConnectStep::ContactingCar(protocol) => format!("Contacting the car ({protocol})…").into(),
        ConnectStep::ReadingVehicleInfo => "Reading the car's details…".into(),
        _ => "Connecting…".into(),
    }
}

/// Reads `values` again and again. Only ends if the connection is lost, or the scanner is gone.
async fn poll(
    client: &ObdClient,
    values: &[LiveValue],
    scanner: &WeakEntity<Scanner>,
    cx: &mut AsyncApp,
) -> Result<(), ObdError> {
    let pids: Vec<u8> = values.iter().filter_map(|value| value.pid()).collect();
    loop {
        let start = cx.background_executor().now();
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
        let _ = scanner.update(cx, |this, cx| this.round_ended(took, car_answered, cx));
        let pause = SHORTEST_ROUND.saturating_sub(took);
        cx.background_executor().timer(pause).await;
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::io;
    use std::rc::Rc;
    use std::time::Duration;

    use gpui_kit::{AppContext as _, Entity, Task, TestAppContext};
    use obdii::simulator::DemoScenario;

    use super::{Connection, SILENCE, Scanner};
    use crate::adapter::Adapter;
    use crate::fake_link::{FakeLink, Faults};
    use crate::live::LiveValue;

    const DEMO: Adapter = Adapter::Demo(DemoScenario::IbizaRunning);
    const ENGINE_SPEED: LiveValue = LiveValue::Pid(0x0C);

    fn connected(cx: &mut TestAppContext) -> (Entity<Scanner>, Faults) {
        let (link, faults) = FakeLink::new(DemoScenario::IbizaRunning);
        let scanner = cx.new(|_| Scanner::new());
        scanner.update(cx, |scanner, cx| {
            scanner.connect_through(DEMO, Task::ready(Ok(Box::new(link))), cx);
        });
        cx.run_until_parked();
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
            let car = scanner.car().expect("connected");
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
            assert!(car.identity.is_some());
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

    #[gpui_kit::test]
    fn says_when_the_connection_is_lost_and_connects_again(cx: &mut TestAppContext) {
        let (scanner, faults) = connected(cx);
        show_live(&scanner, true, cx);
        faults.unplug();
        let_pass(Duration::from_secs(1), cx);
        let message = failure(&scanner, cx);
        assert!(message.contains("was lost"), "{message}");

        // The page is still open, so the values come by themselves.
        scanner.update(cx, |scanner, cx| scanner.connect(DEMO, cx));
        cx.run_until_parked();
        let_pass(Duration::from_secs(1), cx);
        assert!(samples(&scanner, cx) > 0);
    }

    #[gpui_kit::test]
    fn says_why_it_cannot_connect(cx: &mut TestAppContext) {
        let scanner = cx.new(|_| Scanner::new());
        scanner.update(cx, |scanner, cx| {
            scanner.connect(Adapter::Demo(DemoScenario::IgnitionOff), cx);
        });
        cx.run_until_parked();
        assert!(failure(&scanner, cx).contains("Turn the ignition ON"));

        scanner.update(cx, |scanner, cx| {
            let adapter = Adapter::Serial {
                port: "COM99".into(),
                baud_rate: 38_400,
            };
            let gone = Err(io::ErrorKind::NotFound.into());
            scanner.connect_through(adapter, Task::ready(gone), cx);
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
