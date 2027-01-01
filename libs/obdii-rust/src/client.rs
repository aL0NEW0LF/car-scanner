use std::collections::BTreeSet;
use std::fmt;
use std::future::Future;
use std::sync::{Mutex as SyncMutex, MutexGuard, PoisonError};
use std::time::Duration;

use async_lock::Mutex;

use crate::adapter_setup::AdapterSetup;
use crate::ecus::{Answers, KnownEcus, NO_SUCH_SERVICE};
use crate::frame_parser::{self, Bus};
use crate::guard;
use crate::hex::is_hex;
use crate::pid::{split_multi_pid_reply, supported_pids};
use crate::{
    DiagnosticModule, EcuResponse, Elm327, ModuleAddress, ObdError, ObdOptions, ObdProtocol,
    ObdTransport, PidSpec, PidValue, ProtocolAttempt,
};

mod adapter_identity;
mod freeze_frame;
mod module_scan;
mod monitor_tests;
mod readiness;
mod target;
mod trouble_codes;

pub use adapter_identity::{AdapterCapability, AdapterFamily, AdapterIdentity};
pub use module_scan::{ModuleScan, ScannedModule, UnansweredModule};
use target::{Adapter, Pointer, Setting, Target};
pub(crate) use trouble_codes::CLEAR_TIMEOUT;

/// SAE J1979 limit for one mode 01 request on CAN (7 data bytes with the service byte).
const MAX_PIDS_PER_REQUEST: usize = 6;

/// Grouping is given up after this many PIDs that the ECU only answered on their own.
const MAX_GROUPING_STRIKES: u8 = 3;

/// For an ECU that is busy, or whose conditions aren't right yet.
const REFUSED_WAIT: Duration = Duration::from_millis(200);

/// What [`ObdClient::connect`] found out about the adapter and the car.
#[derive(Clone, PartialEq)]
#[non_exhaustive]
pub struct AdapterInfo {
    /// e.g. "ELM327 v2.1". Clones often claim a version they don't fully implement. `None` if
    /// the adapter doesn't say.
    pub adapter_version: Option<String>,
    /// The protocol in use, as the adapter describes it (`ATDP`).
    pub protocol: Option<String>,
    /// Battery voltage at the OBD port ([`ObdClient::read_battery_voltage`]).
    pub battery_voltage: Option<f64>,
    /// The car's VIN; `None` if it doesn't report it. This is personal data: don't log it. The
    /// `Debug` output of this struct only shows the manufacturer's part.
    pub vin: Option<String>,
    /// Mode 01 PIDs supported by at least one ECU, including the range PIDs 20, 40…
    pub supported_pids: BTreeSet<u8>,
    /// Addresses of the ECUs that answered (e.g. "7E8" engine, "7E9" gearbox); empty if the
    /// adapter can't show them.
    pub ecus: Vec<String>,
}

impl fmt::Debug for AdapterInfo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mask = |(i, c)| if i < 3 { c } else { 'X' };
        let vin = self
            .vin
            .as_ref()
            .map(|vin| vin.chars().enumerate().map(mask).collect::<String>());
        f.debug_struct("AdapterInfo")
            .field("adapter_version", &self.adapter_version)
            .field("protocol", &self.protocol)
            .field("battery_voltage", &self.battery_voltage)
            .field("vin", &vin)
            .field("supported_pids", &self.supported_pids)
            .field("ecus", &self.ecus)
            .finish()
    }
}

/// What [`ObdClient::connect_with`] is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ConnectStep {
    /// Bringing the adapter to its defaults.
    ResettingAdapter,
    /// Choosing how it shows replies.
    ConfiguringAdapter,
    /// Trying to reach the car with this protocol. With [`ObdProtocol::Auto`], the adapter
    /// searches, which can take a while.
    ContactingCar(ObdProtocol),
    /// Reading the VIN and the like.
    ReadingVehicleInfo,
}

/// OBD-II client for ELM327 adapters: connects to the car, reads its live values, and sends
/// requests of yours.
///
/// ```
/// use obdii::ObdClient;
/// use obdii::simulator::{DemoScenario, SimulatedElm327, SimulatedTime};
///
/// # async_io::block_on(async {
/// let car = SimulatedElm327::new(DemoScenario::IbizaRunning).with_time(SimulatedTime::new());
/// let client = ObdClient::new(car);
/// let info = client.connect().await?;
/// println!("{:?}, {:?}", info.adapter_version, info.protocol);
///
/// let rpm = client.read_pid(0x0C).await?;
/// println!("{}: {} {}", rpm.name, rpm.text, rpm.unit); // Engine speed: 812 rpm
///
/// // On CAN, up to 6 values share one request: much faster than one by one.
/// for value in client.read_pids(&[0x0C, 0x0D, 0x05]).await? {
///     println!("{}: {} {}", value.name, value.text, value.unit);
/// }
/// # Ok::<(), obdii::ObdError>(())
/// # }).unwrap();
/// ```
///
/// It can be shared between tasks and threads: requests are queued (see [`Elm327`]). As with
/// that, a future can be dropped at any time. [`ObdError::ConnectionLost`] means that the link is
/// gone: make a new client for a new connection.
///
/// # Safety for the car
///
/// What would change something in the car, such as clearing the fault codes, fails with
/// [`ObdError::WriteNotAllowed`] unless [`ObdOptions::allow_writes`] is set. Everything that is
/// sent goes through this guard.
///
/// Programs without async code use [`blocking::ObdClient`](crate::blocking::ObdClient).
#[derive(Debug)]
pub struct ObdClient {
    elm: Elm327,
    options: ObdOptions,
    /// What is known about the car. Never held across an `await`.
    car: SyncMutex<Car>,
    /// Held from pointing the adapter at a target until the request to it is answered.
    pointer: Mutex<Pointer>,
}

#[derive(Debug)]
struct Car {
    bus: Bus,
    /// The adapter's number for the protocol in use, if it could tell.
    protocol_number: Option<char>,
    /// Whether the adapter shows who sent each reply.
    headers: bool,
    supported_pids: BTreeSet<u8>,
    /// Who should answer a request for the whole car.
    ecus: KnownEcus,
    /// A reply to a request for several PIDs held several: the ECU handles them.
    grouping_works: bool,
    /// Times the ECU answered a PID on its own after leaving it out of such a reply.
    grouping_strikes: u8,
}

impl Default for Car {
    fn default() -> Self {
        Self {
            bus: Bus::Can11,
            protocol_number: None,
            headers: false,
            supported_pids: BTreeSet::new(),
            ecus: KnownEcus::default(),
            grouping_works: false,
            grouping_strikes: 0,
        }
    }
}

impl ObdClient {
    /// A client for the adapter at the other end of `transport`, with the default options.
    pub fn new(transport: impl ObdTransport + 'static) -> Self {
        Self::with_options(transport, ObdOptions::default())
    }

    /// A client with other options.
    pub fn with_options(transport: impl ObdTransport + 'static, options: ObdOptions) -> Self {
        Self {
            elm: Elm327::new(transport),
            options,
            car: SyncMutex::default(),
            pointer: Mutex::new(Pointer::at_defaults()),
        }
    }

    /// Resets and configures the adapter, finds the car's protocol and reads basic vehicle
    /// info.
    ///
    /// # Errors
    ///
    /// - [`ObdError::EcuNotResponding`] if the adapter works but the car doesn't answer; its
    ///   `attempts` say what happened on each protocol.
    /// - [`ObdError::Timeout`] if the adapter itself doesn't answer: it hangs, or isn't an
    ///   ELM327.
    /// - [`ObdError::ConnectionLost`] if the link fails.
    pub async fn connect(&self) -> Result<AdapterInfo, ObdError> {
        self.connect_with(|_| {}).await
    }

    /// The same as [`connect`](Self::connect). `on_step` is told what it is doing, for the user.
    ///
    /// # Errors
    ///
    /// Those of [`connect`](Self::connect).
    pub async fn connect_with(
        &self,
        mut on_step: impl FnMut(ConnectStep),
    ) -> Result<AdapterInfo, ObdError> {
        on_step(ConnectStep::ResettingAdapter);
        *self.car() = Car::default();
        // Until the adapter is known to be back at its defaults.
        *self.pointer.lock().await = Pointer::in_doubt();
        let mut setup = AdapterSetup::new(&self.elm, self.options.command_timeout);
        setup.reset().await?;

        on_step(ConnectStep::ConfiguringAdapter);
        setup.configure().await?;
        self.car().headers = setup.headers_on;
        // Even in doubt: which header is the default isn't known before the protocol is.
        *self.pointer.lock().await = Pointer::at_defaults();

        let mut attempts = Vec::new();
        let mut answer = None;
        for &protocol in &self.options.protocols {
            on_step(ConnectStep::ContactingCar(protocol));
            self.send_or_none(&format!("ATSP{}", protocol.elm_number()))
                .await?;
            if let Some(reply) = self.first_pid_range(protocol, &mut attempts).await? {
                self.detect_bus(protocol, &reply).await?;
                answer = Some((protocol, reply));
                break;
            }
        }
        if !setup.at_defaults {
            *self.pointer.lock().await = Pointer::in_doubt();
        }
        let Some((protocol, reply)) = answer else {
            return Err(ObdError::EcuNotResponding { attempts });
        };

        let mut first = self.parse(&reply);
        first.retain(|response| is_positive_for(&[0x01, 0x00], response));
        let first = self.with_the_engine(first).await?;
        self.car().ecus = KnownEcus::connected(&first);
        let supported = self.read_supported_pids(&first).await?;
        self.car().supported_pids.clone_from(&supported);
        if supported.is_empty() {
            // Something answered, but not with a list of PIDs (a refusal, for example).
            let reply = format!("unexpected reply: {}", reply.join(" / "));
            let error = ObdError::Adapter {
                command: "0100".into(),
                reply,
            };
            attempts.push(ProtocolAttempt { protocol, error });
            return Err(ObdError::EcuNotResponding { attempts });
        }

        on_step(ConnectStep::ReadingVehicleInfo);
        let description = self.send_or_none("ATDP").await?;
        Ok(AdapterInfo {
            adapter_version: setup.version,
            protocol: description.and_then(|lines| lines.into_iter().next()),
            battery_voltage: optional(self.read_battery_voltage().await)?.flatten(),
            vin: self.read_vin().await?,
            supported_pids: supported,
            ecus: first
                .into_iter()
                .map(|reply| reply.ecu)
                .filter(|ecu| !ecu.is_empty())
                .collect(),
        })
    }

    /// Mode 01 PIDs supported by at least one ECU; empty before [`connect`](Self::connect).
    /// Not all of them can be decoded: see [`PidSpec`].
    pub fn supported_pids(&self) -> BTreeSet<u8> {
        self.car().supported_pids.clone()
    }

    /// Reads a live value (a mode 01 PID) and decodes it: see [`PidSpec`]. With several ECUs
    /// answering, the engine's reply is used; another's doesn't stand in for it if it is lost.
    ///
    /// # Errors
    ///
    /// - [`ObdError::UnknownPid`] if this library can't decode `pid`.
    /// - [`ObdError::NoData`] if the car doesn't answer this PID.
    /// - [`ObdError::Adapter`], [`ObdError::NegativeResponse`], [`ObdError::Timeout`] or
    ///   [`ObdError::ConnectionLost`] if the request fails.
    pub async fn read_pid(&self, pid: u8) -> Result<PidValue, ObdError> {
        let spec = PidSpec::find(pid).ok_or(ObdError::UnknownPid { pid })?;
        let command = || format!("01{pid:02X}");
        let answers = self.exchange(&[0x01, pid]).await?;
        if let Some(failure) = answers.failure {
            return Err(failure);
        }
        let reply = self.car().ecus.engines_reply(pid, answers.positive);
        let reply = reply.ok_or_else(|| ObdError::NoData { command: command() })?;
        spec.decode(&reply.data[2..])
            .ok_or_else(|| ObdError::Adapter {
                command: command(),
                reply: format!("reply too short: {:02X?}", reply.data),
            })
    }

    /// Reads several live values and decodes them. On CAN, up to 6 share one request, so a
    /// dashboard refreshes several times faster than with one [`read_pid`](Self::read_pid) per
    /// value; K-line and J1850 only allow one per request.
    ///
    /// The result holds the values that were answered, in the order of `pids`: one that the car
    /// didn't answer is left out rather than failing the others. With several ECUs answering,
    /// the engine's value is used.
    ///
    /// Values missing from a grouped reply are asked for again on their own. Some ECUs only
    /// answer the first PID of a group: if that keeps happening before any reply has held
    /// several, the client stops grouping until the next [`connect`](Self::connect).
    ///
    /// If the adapter doesn't finish its reply twice in a row, it isn't asked for the rest: it
    /// hangs, and each request would take [`ObdOptions::command_timeout`] and more.
    ///
    /// # Errors
    ///
    /// - [`ObdError::UnknownPid`] if this library can't decode one of `pids`.
    /// - [`ObdError::Timeout`] if the adapter doesn't finish its replies and no value was read.
    /// - [`ObdError::ConnectionLost`] if the link fails.
    pub async fn read_pids(&self, pids: &[u8]) -> Result<Vec<PidValue>, ObdError> {
        let mut wanted: Vec<u8> = Vec::new();
        for &pid in pids {
            PidSpec::find(pid).ok_or(ObdError::UnknownPid { pid })?;
            if !wanted.contains(&pid) {
                wanted.push(pid);
            }
        }
        let is_grouping = {
            let car = self.car();
            car.bus.is_can() && car.grouping_strikes < MAX_GROUPING_STRIKES
        };
        let mut values = Vec::new();
        let mut patience = Patience::default();
        for group in wanted.chunks(if is_grouping { MAX_PIDS_PER_REQUEST } else { 1 }) {
            self.read_group(group, &mut values, &mut patience).await?;
        }
        match patience.timeout {
            Some(timeout) if values.is_empty() => Err(timeout),
            _ => {
                values.sort_by_key(|value| wanted.iter().position(|&pid| pid == value.pid));
                Ok(values)
            }
        }
    }

    /// Reads the car's VIN (mode 09 PID 02) again. [`connect`](Self::connect) has read it already:
    /// see [`AdapterInfo::vin`]. Another read helps if it is missing there, or to make sure that
    /// this is still the same car.
    ///
    /// `None` if the car doesn't report it, or didn't answer: it is asked for again if the engine's
    /// answer didn't come or was cut short, but only once. `None` is thus no sign of another car.
    ///
    /// This is personal data: don't log it.
    ///
    /// # Errors
    ///
    /// [`ObdError::ConnectionLost`] if the link fails.
    pub async fn read_vin(&self) -> Result<Option<String>, ObdError> {
        let mut vin = None;
        for _ in 0..2 {
            let Some(answers) = optional(self.exchange(&[0x09, 0x02]).await)? else {
                continue;
            };
            let reply = answers.positive.iter().min_by(|a, b| a.ecu.cmp(&b.ecu));
            vin = reply.and_then(|reply| decode_vin(&reply.data)).or(vin);
            if vin.is_some() {
                let car = self.car();
                let main = car.ecus.main();
                if main.is_none() || reply.is_some_and(|reply| Some(reply.ecu.as_str()) == main) {
                    break;
                }
            }
            // It has understood the request, and has none.
            let has_none = |reply: &EcuResponse| NO_SUCH_SERVICE.contains(&reply.data[2]);
            if answers.positive.is_empty() && answers.refused.iter().any(has_none) {
                return Ok(None);
            }
        }
        Ok(vin)
    }

    /// The battery voltage at the OBD port in volts, as the adapter measures it (`ATRV`), e.g.
    /// 12.6 with the engine off or about 14 while the alternator charges. This works before
    /// [`connect`](Self::connect) and with the ignition off. It is not a precise measurement:
    /// expect it to be a few tenths of a volt off.
    ///
    /// `None` if the adapter doesn't measure it.
    ///
    /// # Errors
    ///
    /// [`ObdError::Timeout`] if the adapter doesn't answer in time, [`ObdError::ConnectionLost`]
    /// if the link fails.
    pub async fn read_battery_voltage(&self) -> Result<Option<f64>, ObdError> {
        let lines = self
            .elm
            .send_timeout("ATRV", self.options.command_timeout)
            .await?;
        Ok(lines.iter().find_map(|line| parse_voltage(line)))
    }

    /// Sends any OBD-II or UDS request to all ECUs, e.g. `[0x01, 0x0C]` or `[0x22, 0xF1, 0x90]`,
    /// and returns the positive reply of each that answered.
    ///
    /// # Errors
    ///
    /// - [`ObdError::NoData`] if no ECU answered, [`ObdError::NegativeResponse`] if they only
    ///   refused.
    /// - [`ObdError::WriteNotAllowed`] for a request that changes something in the car, unless
    ///   [`ObdOptions::allow_writes`] is set.
    /// - [`ObdError::Adapter`], [`ObdError::Timeout`] or [`ObdError::ConnectionLost`] if the
    ///   adapter or the link has a problem.
    pub async fn request(&self, request: &[u8]) -> Result<Vec<EcuResponse>, ObdError> {
        self.request_timeout(request, self.options.command_timeout)
            .await
    }

    /// The same with another time to wait for the reply.
    ///
    /// # Errors
    ///
    /// Those of [`request`](Self::request).
    pub async fn request_timeout(
        &self,
        request: &[u8],
        timeout: Duration,
    ) -> Result<Vec<EcuResponse>, ObdError> {
        self.exchange_with(Target::AllEcus, request, timeout)
            .await?
            .into_positive()
    }

    /// One control module, at its own address. That needs a CAN bus of the kind the address is
    /// for: see [`can_reach`](Self::can_reach).
    pub fn module(&self, address: ModuleAddress) -> DiagnosticModule<'_> {
        DiagnosticModule::new(self, address)
    }

    /// Whether requests to `address` can be sent on the bus that this car uses for OBD-II, known
    /// after [`connect`](Self::connect): 11-bit addresses need 11-bit CAN, and 29-bit ones 29-bit
    /// CAN. It doesn't tell whether there is a module.
    pub fn can_reach(&self, address: ModuleAddress) -> bool {
        let car = self.car();
        // J1939 (A) has 29-bit IDs too, but its messages aren't laid out like these requests.
        address.bus() == car.bus && car.protocol_number != Some('A')
    }

    /// Sends a command typed by a user, e.g. `ATRV` or `09 02`, and returns the adapter's reply
    /// lines. Spaces and case don't matter.
    ///
    /// Requests go to all ECUs, as with [`request`](Self::request), also after one to a module. A
    /// header, a filter or another setting of where requests go, e.g. `ATSH7E0`, only applies to
    /// what is sent here, until [`connect`](Self::connect): the client's other requests put the
    /// adapter's defaults back first, and the next one sent here sets it again.
    ///
    /// # Errors
    ///
    /// - [`ObdError::WriteNotAllowed`] if the command [`is_write`](Self::is_write), unless
    ///   [`ObdOptions::allow_writes`] is set.
    /// - [`ObdError::InvalidCommand`] for adapter commands that would change settings this client
    ///   relies on (reset, headers off, another protocol): reconnect instead. Also for those after
    ///   which a harmless request could change something in the car (raw frames, several commands
    ///   per line, the CAN extended addresses 01 to 07), and if it is empty or holds something
    ///   else than plain ASCII characters.
    /// - [`ObdError::Adapter`] if the adapter refuses to be pointed where the request goes.
    /// - [`ObdError::Timeout`] or [`ObdError::ConnectionLost`].
    ///
    /// What the adapter or the car says otherwise is in the lines: `?`, `NO DATA`, a refusal.
    pub async fn send_raw(&self, command: &str) -> Result<Vec<String>, ObdError> {
        self.send_raw_timeout(command, self.options.command_timeout)
            .await
    }

    /// The same with another time to wait for the reply.
    ///
    /// # Errors
    ///
    /// Those of [`send_raw`](Self::send_raw).
    pub async fn send_raw_timeout(
        &self,
        command: &str,
        timeout: Duration,
    ) -> Result<Vec<String>, ObdError> {
        let command = guard::normalise(command);
        if let Some(reason) = guard::refusal(&command) {
            return Err(ObdError::InvalidCommand { command, reason });
        }
        if !self.options.allow_writes && guard::is_write(&command) {
            return Err(ObdError::WriteNotAllowed { command });
        }
        let setting = Setting::changed_by(&command);
        let mut pointer = self.pointer.lock().await;
        // A request to a module leaves its header and filter in the adapter. A typed request must
        // not go to that module, and a typed header must not keep its filter. Commands about the
        // adapter itself, such as ATRV, depend on neither.
        if setting.is_some() || !command.starts_with("AT") {
            let target = pointer.typed_target();
            pointer.point_at(self.adapter(), target).await?;
        }
        match setting {
            Some(setting) => pointer.change(&self.elm, setting, &command, timeout).await,
            None => self.send_as_pointed(&command, timeout).await,
        }
    }

    /// Whether `command`, as typed for [`send_raw`](Self::send_raw), changes something in the car:
    /// `04` clears the fault codes, for example. Also true for adapter commands that carry a
    /// message of their own, such as `ATWM`, whatever the message. A program that sets
    /// [`ObdOptions::allow_writes`] can use this to ask the user before sending it. What it can't
    /// tell is in [`is_unknown`](Self::is_unknown).
    ///
    /// ```
    /// use obdii::ObdClient;
    ///
    /// assert!(ObdClient::is_write("04"));
    /// assert!(!ObdClient::is_write("01 0C"));
    /// ```
    pub fn is_write(command: &str) -> bool {
        guard::is_write(&guard::normalise(command))
    }

    /// Whether this library can't tell if `command`, as typed for [`send_raw`](Self::send_raw),
    /// changes something in the car: a request for a service that is neither in the standards nor
    /// among the makers' that it knows, or a command for the adapter that is neither ELM327's
    /// (`AT…`) nor OBDLink's (`ST…`). Such a command is sent even without
    /// [`ObdOptions::allow_writes`]: a program that lets its user type commands should ask first,
    /// as for [`is_write`](Self::is_write).
    pub fn is_unknown(command: &str) -> bool {
        guard::is_unknown(&guard::normalise(command))
    }

    /// Closes the link to the adapter: see [`Elm327::close`].
    pub fn close(&self) {
        self.elm.close();
    }

    // ---- Connecting ----

    /// First "PIDs supported" request; `None` if no ECU answered. Tried twice, as clones sometimes
    /// miss it. `attempts` gets the reason of each failed one.
    async fn first_pid_range(
        &self,
        protocol: ObdProtocol,
        attempts: &mut Vec<ProtocolAttempt>,
    ) -> Result<Option<Vec<String>>, ObdError> {
        let timeout = match protocol {
            ObdProtocol::Auto => self.options.search_timeout,
            _ => self.options.command_timeout,
        };
        for _ in 0..2 {
            let error = match self.send(Target::AllEcus, "0100", timeout).await {
                Ok(lines) => {
                    let is_data = |line: &String| {
                        let line = line.replace(' ', "");
                        is_hex(&line) && line.len() >= 6
                    };
                    if lines.iter().any(is_data) {
                        return Ok(Some(lines));
                    }
                    error_for("0100", &lines)
                }
                Err(error) if error.is_fatal() => return Err(error),
                Err(error) => error,
            };
            attempts.push(ProtocolAttempt { protocol, error });
        }
        Ok(None)
    }

    async fn detect_bus(
        &self,
        selected: ObdProtocol,
        first_reply: &[String],
    ) -> Result<(), ObdError> {
        // "6", or "A6" if it was found by the search. A is also a protocol of its own.
        let number = self.send_or_none("ATDPN").await?.and_then(|lines| {
            let text = lines.first()?.trim().to_ascii_uppercase();
            text.chars()
                .last()
                .filter(|number| number.is_ascii_hexdigit() && *number != '0')
        });
        let number = number.or(match selected {
            ObdProtocol::Auto => None,
            _ => Some(selected.elm_number()),
        });
        let mut car = self.car();
        car.protocol_number = number;
        car.bus = match number {
            Some(number) => Bus::from_protocol_number(number),
            None => first_reply
                .iter()
                .map(|line| line.replace(' ', ""))
                .find(|line| is_hex(line))
                .filter(|_| car.headers)
                .map_or(Bus::Can11, |line| Bus::guess(&line)),
        };
        Ok(())
    }

    /// The answers to the `first` 01 00, asked again once if the engine's isn't among them. Taken
    /// for absent, it would give its place to the gearbox, and its values would stay hidden for
    /// the whole connection.
    async fn with_the_engine(
        &self,
        mut first: Vec<EcuResponse>,
    ) -> Result<Vec<EcuResponse>, ObdError> {
        let bus = self.car().bus;
        if first.is_empty() || first.iter().any(|reply| looks_like_engine(reply, bus)) {
            return Ok(first);
        }
        let again = match optional(self.exchange(&[0x01, 0x00]).await)? {
            Some(answers) => answers.positive,
            None => vec![],
        };
        // Without addresses, nobody knows whose answers these are.
        if again.iter().any(|reply| reply.ecu.is_empty()) {
            return Ok(if again.len() > first.len() {
                again
            } else {
                first
            });
        }
        for reply in again {
            if first.iter().all(|known| known.ecu != reply.ecu) {
                first.push(reply);
            }
        }
        first.sort_by(|a, b| a.ecu.cmp(&b.ecu));
        Ok(first)
    }

    /// Queries PIDs 00, 20, 40…; the last bit of each range says whether the next range exists.
    async fn read_supported_pids(&self, first: &[EcuResponse]) -> Result<BTreeSet<u8>, ObdError> {
        let mut supported: BTreeSet<u8> = first
            .iter()
            .flat_map(|reply| supported_pids(&reply.data[2..], 0x00))
            .collect();
        for base in (0x20..=0xE0).step_by(0x20) {
            if !supported.contains(&base) {
                break;
            }
            // One lost reply would hide up to 32 values, or more, for the whole connection.
            let mut answers = optional(self.ask_every_ecu(&[0x01, base]).await)?;
            if answers.is_none() {
                answers = optional(self.ask_every_ecu(&[0x01, base]).await)?;
            }
            let Some(answers) = answers.filter(|answers| answers.failure.is_none()) else {
                break;
            };
            supported.extend(
                answers
                    .positive
                    .iter()
                    .flat_map(|reply| supported_pids(&reply.data[2..], base)),
            );
        }
        Ok(supported)
    }

    // ---- Live values ----

    /// Reads `group` with one request, then each PID missing from the reply on its own.
    async fn read_group(
        &self,
        group: &[u8],
        values: &mut Vec<PidValue>,
        patience: &mut Patience,
    ) -> Result<(), ObdError> {
        if let &[pid] = group {
            values.extend(patience.allow(self.read_pid(pid)).await?);
            return Ok(());
        }
        let answered = patience
            .allow(self.request_pids(group))
            .await?
            .unwrap_or_default();
        let missing: Vec<u8> = group
            .iter()
            .copied()
            .filter(|&pid| answered.iter().all(|value| value.pid != pid))
            .collect();
        values.extend(answered);
        let mut recovered = false;
        for pid in missing {
            if let Some(value) = patience.allow(self.read_pid(pid)).await? {
                values.push(value);
                recovered = true;
            }
        }
        // Answered alone but not in a group. Once grouping has worked, it's a dropped reply
        // instead.
        let mut car = self.car();
        if recovered && !car.grouping_works {
            car.grouping_strikes += 1;
        }
        Ok(())
    }

    /// One mode 01 request for several PIDs: the values in the reply, empty if there were none.
    async fn request_pids(&self, group: &[u8]) -> Result<Vec<PidValue>, ObdError> {
        let lines = self
            .send(
                Target::AllEcus,
                &hex_command(&[&[0x01], group].concat()),
                self.options.command_timeout,
            )
            .await?;
        let mut responses = self.parse(&lines);
        // Lowest address first, so the engine's value wins, as with read_pid.
        responses.sort_by(|a, b| a.ecu.cmp(&b.ecu));
        let mut values: Vec<PidValue> = Vec::new();
        for response in responses
            .iter()
            .filter(|response| response.data.starts_with(&[0x41]))
        {
            let Some(decoded) = split_multi_pid_reply(&response.data, group) else {
                // The late reply to an earlier request: this one's reply is still on its way.
                self.elm.mark_desynchronised().await;
                return Ok(vec![]);
            };
            let mut car = self.car();
            car.grouping_works |= decoded.len() >= 2;
            for value in decoded {
                let is_new = values.iter().all(|known| known.pid != value.pid);
                if is_new && car.ecus.is_engines(value.pid, response) {
                    values.push(value);
                }
            }
        }
        Ok(values)
    }

    // ---- Requests ----

    /// Asks every ECU, and once more if the answer of one that is known to be there didn't come or
    /// was damaged: that usually heals it. Nothing is asked twice before connecting, when nobody
    /// is known. Only for reading.
    async fn ask_every_ecu(&self, request: &[u8]) -> Result<Answers, ObdError> {
        let answers = self.exchange(request).await?;
        if !self.car().ecus.may_lack(request, &answers) {
            return Ok(answers);
        }
        Ok(match optional(self.exchange(request).await)? {
            Some(again) => answers.healed_by(again),
            None => answers,
        })
    }

    /// Sends a request to all ECUs, once: see [`exchange_with`](Self::exchange_with).
    async fn exchange(&self, request: &[u8]) -> Result<Answers, ObdError> {
        self.exchange_with(Target::AllEcus, request, self.options.command_timeout)
            .await
    }

    /// Sends a request to the module at `address` and returns its positive reply.
    pub(crate) async fn request_module(
        &self,
        address: ModuleAddress,
        request: &[u8],
        timeout: Duration,
    ) -> Result<Vec<u8>, ObdError> {
        if !self.can_reach(address) {
            return Err(ObdError::WrongBus { address });
        }
        if let Some(reason) = address.refusal(request) {
            return Err(ObdError::InvalidCommand {
                command: hex_command(request),
                reason,
            });
        }
        let answers = self
            .exchange_with(Target::Module(address), request, timeout)
            .await?;
        let mut replies = answers.into_positive()?;
        // With headers on, the filter only lets this module's replies through.
        let ecu = address.response_hex();
        let position = replies
            .iter()
            .position(|reply| reply.ecu == ecu)
            .unwrap_or(0);
        Ok(replies.swap_remove(position).data)
    }

    pub(crate) fn options(&self) -> &ObdOptions {
        &self.options
    }

    /// Sends a request, once. Only one that isn't sent, an adapter that doesn't finish its reply
    /// and a lost connection are errors here; the others are in [`Answers::failure`].
    async fn exchange_with(
        &self,
        target: Target,
        request: &[u8],
        timeout: Duration,
    ) -> Result<Answers, ObdError> {
        let command = hex_command(request);
        if request.is_empty() {
            return Err(ObdError::InvalidCommand {
                command,
                reason: "it is empty",
            });
        }
        if !self.options.allow_writes && guard::is_write_request(request) {
            return Err(ObdError::WriteNotAllowed { command });
        }
        let lines = self.send(target, &command, timeout).await?;
        let (extended, needs_flow_control) = match target {
            Target::Module(address) => (
                address.extended_reply_address(),
                address.needs_own_flow_control(),
            ),
            _ => (None, false),
        };
        let (reply, is_cut) = {
            let car = self.car();
            let reply = frame_parser::read(&lines, car.bus, car.headers, extended);
            let is_cut = needs_flow_control
                && frame_parser::has_first_frame(&lines, car.bus, car.headers, extended);
            (reply, is_cut)
        };
        let is_empty = reply.responses.is_empty();
        let mut answers = Answers {
            positive: vec![],
            refused: vec![],
            damaged: reply.damaged,
            failure: None,
        };
        for response in reply.responses {
            if is_positive_for(request, &response) {
                answers.positive.push(response);
            } else if matches!(response.data[..], [0x7F, service, _, ..] if service == request[0]) {
                answers.refused.push(response);
            } else {
                answers.damaged.insert(response.ecu);
            }
        }

        if !answers.positive.is_empty() {
            if target == Target::AllEcus {
                self.car().ecus.see(request, &answers.positive);
            }
        } else if is_empty && is_cut {
            let reply = lines.join(" / ");
            answers.failure = Some(ObdError::LongReply { command, reply });
        } else if is_empty {
            answers.failure = Some(error_for(&command, &lines));
        } else if let Some(refusal) = answers.refused.first() {
            let (service, code) = (refusal.data[1], refusal.data[2]);
            answers.failure = Some(ObdError::NegativeResponse { service, code });
        } else {
            // Probably the late reply to an earlier request: drop whatever follows it before the
            // next command.
            self.elm.mark_desynchronised().await;
            let reply = format!("unexpected reply: {}", lines.join(" / "));
            answers.failure = Some(ObdError::Adapter { command, reply });
        }
        Ok(answers)
    }

    /// Lets time pass before an ECU that refused for the moment is asked again. Nothing is expected
    /// to come.
    async fn wait_after_refusal(&self) -> Result<(), ObdError> {
        self.elm.next_reply(REFUSED_WAIT).await.map(drop)
    }

    /// The reply to a command, `None` if there is none.
    async fn send_or_none(&self, command: &str) -> Result<Option<Vec<String>>, ObdError> {
        optional(
            self.send(Target::AllEcus, command, self.options.command_timeout)
                .await,
        )
    }

    /// Points the adapter at `target` if needed, then sends `command`, as one step.
    async fn send(
        &self,
        target: Target,
        command: &str,
        timeout: Duration,
    ) -> Result<Vec<String>, ObdError> {
        let mut pointer = self.pointer.lock().await;
        pointer.point_at(self.adapter(), target).await?;
        self.send_as_pointed(command, timeout).await
    }

    /// Sends `command` wherever the adapter points. The caller holds the lock on the pointer.
    async fn send_as_pointed(
        &self,
        command: &str,
        timeout: Duration,
    ) -> Result<Vec<String>, ObdError> {
        let (bus, headers) = {
            let car = self.car();
            (car.bus, car.headers)
        };
        let announces = |lines: &[String]| frame_parser::announces_answer(lines, bus, headers);
        self.elm.exchange(command, timeout, announces).await
    }

    fn adapter(&self) -> Adapter<'_> {
        let car = self.car();
        Adapter {
            elm: &self.elm,
            timeout: self.options.command_timeout,
            bus: car.bus,
            protocol_number: car.protocol_number,
        }
    }

    fn parse(&self, lines: &[String]) -> Vec<EcuResponse> {
        let car = self.car();
        frame_parser::read(lines, car.bus, car.headers, None).responses
    }

    fn car(&self) -> MutexGuard<'_, Car> {
        self.car.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// For several requests one after the other, of which some may fail: gives up on an adapter that
/// hangs.
#[derive(Debug, Default)]
struct Patience {
    /// Why the last request failed, if the adapter didn't finish its reply.
    timeout: Option<ObdError>,
    given_up: bool,
}

impl Patience {
    /// The result of `request`, or `None` if it failed. Once the adapter is taken for hanging,
    /// sends nothing more.
    async fn allow<T>(
        &mut self,
        request: impl Future<Output = Result<T, ObdError>>,
    ) -> Result<Option<T>, ObdError> {
        if self.given_up {
            return Ok(None);
        }
        match request.await {
            Err(error @ ObdError::Timeout { .. }) => {
                self.given_up = self.timeout.is_some();
                self.timeout = Some(error);
                Ok(None)
            }
            result => {
                let result = optional(result)?;
                self.timeout = None;
                Ok(result)
            }
        }
    }
}

/// For what can be done without: `None` on any error but a lost connection.
pub(crate) fn optional<T>(result: Result<T, ObdError>) -> Result<Option<T>, ObdError> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.is_fatal() => Err(error),
        Err(_) => Ok(None),
    }
}

fn hex_command(request: &[u8]) -> String {
    request.iter().map(|byte| format!("{byte:02X}")).collect()
}

fn is_accepted(lines: &[String]) -> bool {
    lines.iter().any(|line| line == "OK")
}

fn rejected(command: &str, lines: &[String]) -> ObdError {
    let reply = if lines.is_empty() {
        "(empty reply)".to_owned()
    } else {
        lines.join(" / ")
    };
    ObdError::Adapter {
        command: command.to_owned(),
        reply,
    }
}

/// Turns a reply without any ECU data into the right error.
fn error_for(command: &str, lines: &[String]) -> ObdError {
    if lines.iter().any(|line| line.starts_with("NO DATA")) {
        return ObdError::NoData {
            command: command.to_owned(),
        };
    }
    rejected(command, lines)
}

/// Whether `reply` is a positive one to `request`: service + 0x40, and the PID or identifier it
/// asked for, where replies repeat it. That also catches a reply that belongs to another request.
fn is_positive_for(request: &[u8], reply: &EcuResponse) -> bool {
    let Some((&service, parameters)) = request.split_first() else {
        return false;
    };
    let Some((&answered, data)) = reply.data.split_first() else {
        return false;
    };
    if service.checked_add(0x40) != Some(answered) {
        return false;
    }
    // UDS leaves out bit 80, which only asks for no reply. In KWP2000 it is part of the number,
    // also of the makers' own sessions: C0, 92.
    let repeats = |parameter: u8| matches!(data, [first, ..] if *first == parameter || *first == parameter & 0x7F);
    match (service, parameters) {
        // 1A and 21 are KWP2000's reads by local identifier, which older modules have in place of
        // 22.
        (0x01 | 0x02 | 0x05 | 0x06 | 0x09 | 0x1A | 0x21, [pid, ..]) => data.first() == Some(pid),
        (0x22, [high, low, ..]) => data.starts_with(&[*high, *low]),
        (0x10 | 0x19, [sub_function, ..]) => repeats(*sub_function),
        // KWP2000's tester present, 3E 01, has nothing to repeat: its answer is 7E alone.
        (0x3E, [sub_function, ..]) => data.is_empty() || repeats(*sub_function),
        _ => true,
    }
}

fn looks_like_engine(reply: &EcuResponse, bus: Bus) -> bool {
    match bus {
        Bus::Can11 if !reply.ecu.is_empty() => reply.ecu == "7E8",
        Bus::Can29 if !reply.ecu.is_empty() => reply.ecu.ends_with("10"),
        // Every engine has its speed. A gearbox may have it too, but most of these cars have one
        // ECU.
        _ => supported_pids(&reply.data[2..], 0x00).contains(&0x0C),
    }
}

/// `12.6V`; whole volts and a space before the unit are tolerated.
fn parse_voltage(line: &str) -> Option<f64> {
    let number = line.trim().strip_suffix(['V', 'v'])?;
    let number = number.strip_suffix(' ').unwrap_or(number);
    let (volts, decimals) = number.split_once('.').unwrap_or((number, "0"));
    let is_number =
        |text: &str| (1..=2).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit());
    if is_number(volts) && is_number(decimals) {
        number.parse().ok()
    } else {
        None
    }
}

/// The VIN in a mode 09 PID 02 reply (`49 02 <count> …`); `None` if it isn't 17 characters.
fn decode_vin(data: &[u8]) -> Option<String> {
    let text: Vec<char> = data
        .iter()
        .skip(3)
        .filter(|byte| byte.is_ascii_graphic())
        .map(|&byte| char::from(byte))
        .collect();
    text.last_chunk::<17>().map(|vin| vin.iter().collect())
}

#[cfg(test)]
mod tests;
