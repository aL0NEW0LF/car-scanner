use std::collections::BTreeSet;
use std::fmt;
use std::future::Future;
use std::sync::{Mutex as SyncMutex, MutexGuard, PoisonError};
use std::time::Duration;

use async_lock::Mutex;

use crate::adapter_setup::AdapterSetup;
use crate::ecus::{Answers, KnownEcus};
use crate::frame_parser::{self, Bus, EcuResponse};
use crate::hex::is_hex;
use crate::pid::{split_multi_pid_reply, supported_pids};
use crate::{
    Elm327, ObdError, ObdOptions, ObdProtocol, ObdTransport, PidSpec, PidValue, ProtocolAttempt,
};

/// SAE J1979 limit for one mode 01 request on CAN (7 data bytes with the service byte).
const MAX_PIDS_PER_REQUEST: usize = 6;

/// Grouping is given up after this many PIDs that the ECU only answered on their own.
const MAX_GROUPING_STRIKES: u8 = 3;

/// The refusals that mean "I don't have that", as opposed to "not now".
const NO_SUCH_SERVICE: [u8; 4] = [0x11, 0x12, 0x7E, 0x7F];

/// What undoes each setting of where requests go and which replies are shown, apart from the
/// header and the filter.
const UNDO_TARGET_SETTINGS: [&str; 7] = [
    "ATCFC1", "ATCRA", "ATCP18", "ATTAF1", "ATFCSM0", "ATCEA", "STCAF0",
];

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

/// OBD-II client for ELM327 adapters: connects to the car and reads its live values.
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
/// So far it only reads: nothing it sends can change something in the car.
///
/// Programs without async code use [`blocking::ObdClient`](crate::blocking::ObdClient).
#[derive(Debug)]
pub struct ObdClient {
    elm: Elm327,
    options: ObdOptions,
    /// What is known about the car. Never held across an `await`.
    car: SyncMutex<Car>,
    /// Held from pointing the adapter at all ECUs until the request to them is answered.
    target: Mutex<Target>,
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

/// Where the adapter sends requests and which replies it shows.
#[derive(Debug)]
enum Target {
    /// All ECUs (7DF), replies from the OBD range: the adapter's defaults.
    AllEcus,
    /// It may still have the header, filter or address of a module from an earlier connection.
    /// These commands take them back, before the header and the filter are set.
    Unknown { undo: Vec<&'static str> },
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
            target: Mutex::new(Target::AllEcus),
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
        *self.target.lock().await = Target::Unknown {
            undo: UNDO_TARGET_SETTINGS.into(),
        };
        let mut setup = AdapterSetup::new(&self.elm, self.options.command_timeout);
        setup.reset().await?;

        on_step(ConnectStep::ConfiguringAdapter);
        setup.configure().await?;
        self.car().headers = setup.headers_on;
        // Even in doubt: which header is the default isn't known before the protocol is.
        *self.target.lock().await = Target::AllEcus;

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
            *self.target.lock().await = Target::Unknown {
                undo: UNDO_TARGET_SETTINGS.into(),
            };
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
        let reply = {
            let car = self.car();
            let first = answers
                .positive
                .into_iter()
                .min_by(|a, b| a.ecu.cmp(&b.ecu));
            first.filter(|reply| car.ecus.is_engines(pid, reply))
        };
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
            let error = match self.send("0100", timeout).await {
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
                Err(error) if error.is_connection_lost() => return Err(error),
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
            let mut answers = self.ask_every_ecu(&[0x01, base]).await?;
            if answers.is_none() {
                answers = self.ask_every_ecu(&[0x01, base]).await?;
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

    /// The VIN (mode 09 PID 02), or `None` if the car doesn't report it. Asked for again if the
    /// engine's answer didn't come or was cut short.
    async fn read_vin(&self) -> Result<Option<String>, ObdError> {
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
    /// is known. `None` if the adapter didn't finish its reply.
    async fn ask_every_ecu(&self, request: &[u8]) -> Result<Option<Answers>, ObdError> {
        let Some(answers) = optional(self.exchange(request).await)? else {
            return Ok(None);
        };
        if !self.car().ecus.may_lack(request, &answers) {
            return Ok(Some(answers));
        }
        Ok(Some(match optional(self.exchange(request).await)? {
            Some(again) => answers.healed_by(again),
            None => answers,
        }))
    }

    /// Sends a request to all ECUs, once. Only an adapter that doesn't finish its reply and a lost
    /// connection are errors here; the others are in [`Answers::failure`].
    async fn exchange(&self, request: &[u8]) -> Result<Answers, ObdError> {
        let command = hex_command(request);
        let lines = self.send(&command, self.options.command_timeout).await?;
        let reply = {
            let car = self.car();
            frame_parser::read(&lines, car.bus, car.headers, None)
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
            self.car().ecus.see(request, &answers.positive);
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

    /// The reply to a command, `None` if there is none.
    async fn send_or_none(&self, command: &str) -> Result<Option<Vec<String>>, ObdError> {
        optional(self.send(command, self.options.command_timeout).await)
    }

    /// Points the adapter at all ECUs if needed, then sends `command`, as one step.
    async fn send(&self, command: &str, timeout: Duration) -> Result<Vec<String>, ObdError> {
        let mut target = self.target.lock().await;
        self.point_at_all_ecus(&mut target).await?;
        let (bus, headers) = {
            let car = self.car();
            (car.bus, car.headers)
        };
        let announces = |lines: &[String]| frame_parser::announces_answer(lines, bus, headers);
        self.elm.exchange(command, timeout, announces).await
    }

    async fn point_at_all_ecus(&self, target: &mut Target) -> Result<(), ObdError> {
        let Target::Unknown { undo } = target else {
            return Ok(());
        };
        let timeout = self.options.command_timeout;
        // Until every setting is confirmed, the target stays unknown: with the address of a module
        // still in front, a request would mean something else.
        while let Some(command) = undo.first() {
            match self.elm.send_timeout(command, timeout).await {
                Ok(lines) if is_accepted(&lines) || lines.iter().any(|line| line == "?") => {}
                Ok(lines) => return Err(rejected(command, &lines)),
                // It doesn't know the command, and doesn't even show a prompt.
                Err(ObdError::Timeout { .. }) => {}
                Err(error) => return Err(error),
            }
            undo.remove(0);
        }
        let mut commands = vec!["ATAR".to_owned()];
        if let Some(header) = self.functional_header() {
            commands.insert(0, format!("ATSH{header}"));
        }
        for command in commands {
            let lines = self.elm.send_timeout(&command, timeout).await?;
            if !is_accepted(&lines) {
                return Err(rejected(&command, &lines));
            }
        }
        *target = Target::AllEcus;
        Ok(())
    }

    /// The header the adapter uses by default for OBD requests on this protocol. `None` if it
    /// couldn't say which K-line or J1850 protocol it is: a wrong one would reach no ECU.
    fn functional_header(&self) -> Option<&'static str> {
        let car = self.car();
        match (car.bus, car.protocol_number) {
            (Bus::Can11, _) => Some("7DF"),
            (Bus::Can29, _) => Some("DB33F1"),
            (Bus::Legacy, Some('1')) => Some("616AF1"),
            (Bus::Legacy, Some('2' | '3')) => Some("686AF1"),
            // The adapter puts the length in place of the 1. With a 0 there, it would add a fourth
            // byte for it.
            (Bus::Legacy, Some('4' | '5')) => Some("C133F1"),
            (Bus::Legacy, _) => None,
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
fn optional<T>(result: Result<T, ObdError>) -> Result<Option<T>, ObdError> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.is_connection_lost() => Err(error),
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

/// Whether `reply` is a positive one to `request`: service + 0x40, and the PID it asked for,
/// where replies repeat it. That also catches a reply that belongs to another request.
fn is_positive_for(request: &[u8], reply: &EcuResponse) -> bool {
    match *request {
        [service @ (0x01 | 0x09), pid, ..] => reply.data.starts_with(&[service + 0x40, pid]),
        [service, ..] => reply.data.starts_with(&[service + 0x40]),
        [] => false,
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
