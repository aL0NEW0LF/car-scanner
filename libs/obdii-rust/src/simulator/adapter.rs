use std::collections::VecDeque;
use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use async_io::Timer;

use super::addressing::{Addressing, TESTER, id_digits};
use super::modules::{Car, Module};
use super::random::Random;
use super::{DemoScenario, Reply, SimulatedAdapter, SimulatedTime};
use crate::hex::hex_bytes;
use crate::{ObdError, ObdTransport};

const CAN_11_500: char = '6';
const CAN_29_500: char = '7';
const SEARCH_LATENCY_MS: u64 = 1_500;

/// How long the adapter waits for a reply that never comes before printing NO DATA.
const NO_REPLY_WAIT_MS: u64 = 200;

/// Extra time a module takes after each "response pending".
const RESPONSE_PENDING_MS: u64 = 150;

/// Gap between the two halves of a reply on the flaky clone (Bluetooth packet split).
const SPLIT_GAP: Duration = Duration::from_millis(120);

/// In-process ELM327 v2.1 emulator (or another [`SimulatedAdapter`]) with a simulated car behind
/// it, to develop and test without either.
///
/// It behaves like the real chip as described in the ELM327 datasheet: commands end with CR,
/// replies end with a blank line and the `>` prompt, echo is on after reset, AT E/L/S/H settings
/// change the formatting, unknown commands answer `?`, the first request in automatic protocol
/// mode prints `SEARCHING...`, and CAN multi-frame replies use the `014 / 0: / 1:` layout
/// (headers off) or ISO-TP frames (headers on). Replies come after a while, like a real
/// adapter's.
///
/// Requests go to the functional address 7DF by default, where the engine ECU answers, and the
/// gearbox's too with [`DemoScenario::GearboxFault`]. `AT SH` sends them to one module instead:
/// the car has engine, gearbox, ABS, airbag, body and instrument cluster modules that answer UDS
/// (ISO 14229-1) read requests. The receive filter decides which replies are shown: by default
/// only the OBD response range 7E8-7EF, so modules outside it need `AT CRA` (which works the
/// same on real adapters). Replies longer than a frame need flow control that reaches the
/// module: automatic for standard address pairs, set with `AT FC` for the others. With
/// [`DemoScenario::Can29Bit`] the addresses are 29-bit ones, e.g. `18DB33F1` and `18DAF110`.
///
/// ```
/// use obdii::blocking::Elm327;
/// use obdii::simulator::{DemoScenario, SimulatedElm327, SimulatedTime};
///
/// // Without `with_time`, it takes as long as a real adapter.
/// let car = SimulatedElm327::new(DemoScenario::IbizaRunning).with_time(SimulatedTime::new());
/// let elm = Elm327::new(car);
/// elm.send("ATSP6")?;
/// assert_eq!(elm.send("03")?, ["43 02 03 01 01 71"]); // P0301 and P0171
/// # Ok::<(), obdii::ObdError>(())
/// ```
#[derive(Debug)]
pub struct SimulatedElm327 {
    adapter: SimulatedAdapter,
    scenario: DemoScenario,
    car: Car,
    random: Random,
    clock: Clock,
    /// What the adapter shows, and when.
    outgoing: VecDeque<(Instant, u8)>,
    line: String,
    last_command: String,
    settings: Settings,
}

/// Defaults after a reset.
#[derive(Debug)]
struct Settings {
    echo: bool,
    line_feeds: bool,
    spaces: bool,
    headers: bool,
    /// '0' is automatic.
    protocol: char,
    protocol_found: bool,
    addressing: Addressing,
}

impl Settings {
    fn new(scenario: DemoScenario) -> Self {
        Self {
            echo: true,
            line_feeds: false,
            spaces: true,
            headers: false,
            protocol: '0',
            protocol_found: false,
            addressing: Addressing::new(scenario == DemoScenario::Can29Bit),
        }
    }
}

#[derive(Debug)]
struct Clock {
    start: Instant,
    /// `None` for the real time.
    simulated: Option<SimulatedTime>,
    /// Wakes the reader when the next byte is due, in real time.
    timer: Option<Timer>,
}

impl Clock {
    fn now(&self) -> Instant {
        self.simulated
            .as_ref()
            .map_or_else(Instant::now, SimulatedTime::now)
    }

    /// Since the adapter was created.
    fn milliseconds(&self) -> u64 {
        let elapsed = self.now().saturating_duration_since(self.start);
        u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
    }
}

/// What the adapter prints, and after how long.
struct Output {
    lines: Vec<String>,
    latency_ms: u64,
    split: bool,
}

impl SimulatedElm327 {
    /// The adapter and the car of `scenario`.
    ///
    /// The adapter is a [`SimulatedAdapter::LimitedClone`] for [`DemoScenario::FlakyClone`], and
    /// a [`SimulatedAdapter::Elm327`] otherwise.
    pub fn new(scenario: DemoScenario) -> Self {
        let mut car = match scenario {
            DemoScenario::Can29Bit => Car::on_29_bit_can(0),
            _ => Car::on_11_bit_can(0, scenario == DemoScenario::GearboxFault),
        };
        if scenario == DemoScenario::CodesCleared {
            // A generic scan tool's clear (mode 04) only reaches the emissions ECUs, so the
            // other modules keep their codes: one of the things a used-car check can notice.
            car.engine.clear(0);
        }
        Self {
            adapter: match scenario {
                DemoScenario::FlakyClone => SimulatedAdapter::LimitedClone,
                _ => SimulatedAdapter::Elm327,
            },
            scenario,
            car,
            random: Random::from_entropy(),
            clock: Clock {
                start: Instant::now(),
                simulated: None,
                timer: None,
            },
            outgoing: VecDeque::new(),
            line: String::new(),
            last_command: String::new(),
            settings: Settings::new(scenario),
        }
    }

    /// Another adapter: which commands it knows.
    #[must_use]
    pub fn with_adapter(mut self, adapter: SimulatedAdapter) -> Self {
        self.adapter = adapter;
        self
    }

    /// The same values, delays and lost replies every time, for tests.
    #[must_use]
    pub fn with_seed(mut self, seed: u64) -> Self {
        self.random = Random::new(seed);
        self
    }

    /// A time of its own, which passes only while someone waits for a reply: tests don't have to
    /// wait. Keep a clone of `time` to let more of it pass.
    #[must_use]
    pub fn with_time(mut self, time: SimulatedTime) -> Self {
        self.clock = Clock {
            start: time.now(),
            simulated: Some(time),
            timer: None,
        };
        self
    }

    // ---- Command handling ----

    fn receive(&mut self, byte: u8) {
        match byte {
            b'\r' => {
                let line = std::mem::take(&mut self.line);
                self.carry_out(&line);
            }
            b'\n' => {}
            _ => self.line.push(char::from(byte)),
        }
    }

    fn carry_out(&mut self, line: &str) {
        let echo = self.settings.echo; // before the command: ATE0 itself is echoed
        let mut command: String = line
            .chars()
            .filter(|c| !c.is_whitespace())
            .map(|c| c.to_ascii_uppercase())
            .collect();
        if command.is_empty() {
            command.clone_from(&self.last_command); // CR alone repeats
        } else {
            self.last_command.clone_from(&command);
        }

        let stn = self.adapter == SimulatedAdapter::Stn2120;
        let output = if command.is_empty() {
            self.at_output(&[])
        } else if let Some(setting) = command.strip_prefix("AT") {
            self.at_command(setting)
        } else if stn && command == "STI" {
            self.at_output(&["STN2120 v5.6.19"])
        } else if stn && command == "STDI" {
            self.at_output(&["Simulated OBDLink r1.0"])
        } else {
            self.obd_request(&command)
        };
        if self.adapter == SimulatedAdapter::SilentClone && output.lines == ["?"] {
            return; // not even a prompt
        }

        let end = if self.settings.line_feeds {
            "\r\n"
        } else {
            "\r"
        };
        let mut text = String::new();
        for line in echo
            .then_some(line)
            .into_iter()
            .chain(output.lines.iter().map(String::as_str))
        {
            text += line;
            text += end;
        }
        text += end;
        text.push('>');
        self.show(&text, output.latency_ms, output.split);
    }

    fn at_output(&mut self, lines: &[&str]) -> Output {
        let (min, max) = if self.is_flaky() { (20, 80) } else { (5, 15) };
        Output {
            lines: lines.iter().map(|line| (*line).to_owned()).collect(),
            latency_ms: self.random.delay(min, max),
            split: false,
        }
    }

    /// `command` without the AT.
    fn at_command(&mut self, command: &str) -> Output {
        let limited = matches!(
            self.adapter,
            SimulatedAdapter::LimitedClone | SimulatedAdapter::SilentClone
        );
        if limited && (command.starts_with("CE") || command.starts_with("FC")) {
            return self.at_output(&["?"]);
        }
        let text = match command {
            "Z" | "WS" => {
                self.settings = Settings::new(self.scenario);
                return Output {
                    lines: vec![String::new(), self.adapter.version().to_owned()],
                    latency_ms: if command == "Z" { 600 } else { 300 },
                    split: false,
                };
            }
            "D" => {
                self.settings = Settings::new(self.scenario);
                "OK".to_owned()
            }
            "I" => self.adapter.version().to_owned(),
            "@1" => "OBDII to RS232 Interpreter".to_owned(),
            "RV" => self.battery_voltage(),
            "IGN" => if self.ignition_on() { "ON" } else { "OFF" }.to_owned(),
            "DP" => self.describe_protocol(),
            "DPN" => match self.settings.protocol {
                '0' if self.settings.protocol_found => format!("A{}", self.bus_protocol()),
                protocol => protocol.to_string(),
            },
            _ if self.change_setting(command) => "OK".to_owned(),
            _ => "?".to_owned(),
        };
        self.at_output(&[&text])
    }

    /// False if the adapter doesn't know `command`.
    fn change_setting(&mut self, command: &str) -> bool {
        let settings = &mut self.settings;
        let on_off = match command.as_bytes() {
            [name, value @ (b'0' | b'1')] => Some((*name, *value == b'1')),
            _ => None,
        };
        match on_off {
            Some((b'E', on)) => settings.echo = on,
            Some((b'L', on)) => settings.line_feeds = on,
            Some((b'S', on)) => settings.spaces = on,
            Some((b'H', on)) => settings.headers = on,
            Some((b'M' | b'R', _)) => {}
            _ => match command {
                "PC" => settings.protocol_found = false,
                "AT0" | "AT1" | "AT2" => return !self.is_flaky(), // some clones lack AT AT
                "AL" | "NL" | "CAF0" | "CAF1" => {}
                _ if settings.addressing.set(command) => {}
                _ => {
                    if let Some(protocol) = selected_protocol(command) {
                        settings.protocol = protocol;
                        settings.protocol_found = false;
                    } else {
                        // The timeout.
                        let digits = command.strip_prefix("ST").unwrap_or_default();
                        return (1..=2).contains(&digits.len()) && crate::hex::is_hex(digits);
                    }
                }
            },
        }
        true
    }

    fn obd_request(&mut self, command: &str) -> Output {
        // An odd trailing digit is the optional "number of responses" hint (e.g. "010C1").
        let digits = command.get(..command.len() & !1).unwrap_or_default();
        let is_request = command
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'A'..=b'F').contains(&b));
        let Some(request) = hex_bytes(digits).filter(|bytes| is_request && !bytes.is_empty())
        else {
            return self.at_output(&["?"]);
        };
        let output = |lines: &[&str], latency_ms| Output {
            lines: lines.iter().map(|line| (*line).to_owned()).collect(),
            latency_ms,
            split: false,
        };
        let automatic = self.settings.protocol == '0';
        if !self.ignition_on() {
            return if automatic {
                output(&["SEARCHING...", "UNABLE TO CONNECT"], SEARCH_LATENCY_MS)
            } else {
                output(&["CAN ERROR"], 300)
            };
        }
        if !automatic && self.settings.protocol != self.bus_protocol() {
            return output(&["NO DATA"], 300);
        }

        let (min, max) = if self.is_flaky() { (80, 400) } else { (25, 60) };
        let mut output = output(&[], self.random.delay(min, max));
        if automatic && !self.settings.protocol_found {
            output.lines.push("SEARCHING...".to_owned());
            output.latency_ms += SEARCH_LATENCY_MS;
            self.settings.protocol_found = true;
        }
        if self.is_flaky() && request[0] == 0x01 && self.random.fraction() < 0.06 {
            output.lines.push("NO DATA".to_owned());
            return output;
        }

        // Functional requests (7DF) reach every OBD-II ECU, others one module.
        let now_ms = self.clock.milliseconds();
        let addressing = &self.settings.addressing;
        let mut answers = Vec::new();
        for i in 0..self.car.modules.len() {
            if let Some(request) = addressing.received_by(&self.car.modules[i], &request) {
                let replies = self.car.handle(i, &request, now_ms, &mut self.random);
                if addressing.shows(&self.car.modules[i]) {
                    answers.push((i, replies));
                }
            }
        }
        let Some(pending) = answers.iter().map(|(_, replies)| replies.len() - 1).max() else {
            output.lines.push("NO DATA".to_owned());
            output.latency_ms += NO_REPLY_WAIT_MS;
            return output;
        };
        output.latency_ms += RESPONSE_PENDING_MS * u64::try_from(pending).expect("one or two");

        let frames: Vec<Vec<String>> = answers
            .iter()
            .map(|(i, replies)| {
                let module = &self.car.modules[*i];
                replies
                    .iter()
                    .flat_map(|reply| match reply {
                        Reply::Positive(bytes) => self.format_frames(bytes, module),
                        Reply::NoData => vec![],
                        // To a request for all, an ECU keeps silent about what it doesn't have.
                        // This engine doesn't, as some.
                        Reply::Negative { .. } if addressing.is_functional() && *i > 0 => vec![],
                        Reply::Negative { service, code } => {
                            self.format_frames(&[0x7F, *service, *code], module)
                        }
                    })
                    .collect()
            })
            .collect();
        // The first frames arrive together: the rest of a long reply waits for flow control.
        // Without headers, the length has a line of its own.
        let first = if self.settings.headers { 1 } else { 2 };
        let start = frames.iter().flat_map(|lines| lines.iter().take(first));
        let rest = frames.iter().flat_map(|lines| lines.iter().skip(first));
        let body: Vec<String> = start.chain(rest).cloned().collect();
        if body.is_empty() {
            output.lines.push("NO DATA".to_owned());
        }
        output.lines.extend(body);
        output.split = self.is_flaky() && self.random.fraction() < 0.3;
        output
    }

    /// An ECU's reply as the ELM327 shows it on ISO 15765-4 (CAN), honouring ATS and ATH.
    fn format_frames(&self, bytes: &[u8], module: &Module) -> Vec<String> {
        let separator = if self.settings.spaces { " " } else { "" };
        let hex = |bytes: &[u8]| -> String {
            bytes
                .iter()
                .map(|byte| format!("{byte:02X}"))
                .collect::<Vec<_>>()
                .join(separator)
        };
        // An extended address takes one of the 8 bytes of every frame.
        let extended = module.extended_address.is_some();
        let room = if extended { 6 } else { 7 };
        let mut id = id_digits(module.response_id);
        if id.len() == 8 {
            id = hex(&module.response_id.to_be_bytes());
        }
        if extended {
            id = format!("{id}{separator}{TESTER:02X}");
        }
        let line = |frame: &[u8]| format!("{id}{separator}{}", hex(frame));

        let [high, low] = u16::try_from(bytes.len())
            .expect("a short reply")
            .to_be_bytes();
        if bytes.len() <= room {
            return vec![if self.settings.headers {
                line(&[&[low], bytes].concat())
            } else {
                hex(bytes)
            }];
        }

        // ISO-TP: the first frame carries 6 data bytes, consecutive frames 7 (the last one
        // padded), one less with an address.
        let (first, rest) = bytes.split_at(room - 1);
        let rest = if self.settings.addressing.flow_control_reaches(module) {
            rest
        } else {
            &[]
        };
        let consecutive =
            rest.chunks(room)
                .zip((0..=0x0F).cycle().skip(1))
                .map(|(chunk, number)| {
                    let mut data = chunk.to_vec();
                    data.resize(room, 0x00);
                    (number, data)
                });
        if self.settings.headers {
            let first = line(&[&[0x10 | high, low], first].concat());
            let consecutive =
                consecutive.map(|(number, data)| line(&[&[0x20 | number], &data[..]].concat()));
            [first].into_iter().chain(consecutive).collect()
        } else {
            let first = [
                format!("{:03X}", bytes.len()),
                format!("0:{separator}{}", hex(first)),
            ];
            let consecutive =
                consecutive.map(|(number, data)| format!("{number:X}:{separator}{}", hex(&data)));
            first.into_iter().chain(consecutive).collect()
        }
    }

    // ---- Helpers ----

    fn is_flaky(&self) -> bool {
        self.scenario == DemoScenario::FlakyClone
    }

    fn ignition_on(&self) -> bool {
        self.scenario != DemoScenario::IgnitionOff
    }

    fn bus_protocol(&self) -> char {
        if self.scenario == DemoScenario::Can29Bit {
            CAN_29_500
        } else {
            CAN_11_500
        }
    }

    fn describe_protocol(&self) -> String {
        match self.settings.protocol {
            '0' if self.settings.protocol_found => {
                format!("AUTO, {}", protocol_name(self.bus_protocol()))
            }
            '0' => "AUTO".to_owned(),
            protocol => protocol_name(protocol).to_owned(),
        }
    }

    fn battery_voltage(&mut self) -> String {
        let volts = if self.ignition_on() {
            14.1 + self.random.fraction() * 0.2
        } else {
            12.4
        };
        format!("{:.1}V", (volts * 10.0).round() / 10.0)
    }

    fn show(&mut self, text: &str, latency_ms: u64, split: bool) {
        let ready = self.clock.now() + Duration::from_millis(latency_ms);
        let half = if split { text.len() / 2 } else { text.len() };
        self.outgoing.extend(
            text.bytes()
                .enumerate()
                .map(|(i, byte)| (if i < half { ready } else { ready + SPLIT_GAP }, byte)),
        );
    }
}

/// `SP6`, `TP6`, `SPA6` (automatic, starting with 6): the protocol, '0' for automatic.
fn selected_protocol(command: &str) -> Option<char> {
    let number = command
        .strip_prefix("SP")
        .or_else(|| command.strip_prefix("TP"))?;
    let is_protocol = |c: char| c.is_ascii_digit() || ('A'..='C').contains(&c);
    let mut digits = number.chars();
    match (digits.next()?, digits.next(), digits.next()) {
        (protocol, None, None) if is_protocol(protocol) => Some(protocol),
        ('A', Some(protocol), None) if is_protocol(protocol) => Some('0'),
        _ => None,
    }
}

fn protocol_name(number: char) -> &'static str {
    match number {
        '1' => "SAE J1850 PWM",
        '2' => "SAE J1850 VPW",
        '3' => "ISO 9141-2",
        '4' => "ISO 14230-4 (KWP 5BAUD)",
        '5' => "ISO 14230-4 (KWP FAST)",
        '6' => "ISO 15765-4 (CAN 11/500)",
        '7' => "ISO 15765-4 (CAN 29/500)",
        '8' => "ISO 15765-4 (CAN 11/250)",
        '9' => "ISO 15765-4 (CAN 29/250)",
        'A' => "SAE J1939 (CAN 29/250)",
        'B' => "USER1 CAN (11/125)",
        _ => "USER2 CAN (11/50)",
    }
}

impl ObdTransport for SimulatedElm327 {
    fn poll_read(
        &mut self,
        cx: &mut Context<'_>,
        buffer: &mut [u8],
    ) -> Poll<Result<usize, ObdError>> {
        let now = self.clock.now();
        let ready = self
            .outgoing
            .iter()
            .take_while(|(ready, _)| *ready <= now)
            .count();
        let count = ready.min(buffer.len());
        for (slot, (_, byte)) in buffer.iter_mut().zip(self.outgoing.drain(..count)) {
            *slot = byte;
        }
        if count > 0 {
            return Poll::Ready(Ok(count));
        }
        if self.clock.simulated.is_none() {
            self.clock.timer = self.outgoing.front().map(|(ready, _)| Timer::at(*ready));
            if let Some(timer) = &mut self.clock.timer {
                if Pin::new(timer).poll(cx).is_ready() {
                    cx.waker().wake_by_ref(); // it has just become due
                }
            }
        }
        Poll::Pending
    }

    fn poll_write(&mut self, _cx: &mut Context<'_>, bytes: &[u8]) -> Poll<Result<usize, ObdError>> {
        for &byte in bytes {
            self.receive(byte);
        }
        Poll::Ready(Ok(bytes.len()))
    }

    fn now(&self) -> Instant {
        self.clock.now()
    }

    fn poll_time(&mut self, cx: &mut Context<'_>, deadline: Instant) -> Option<Poll<()>> {
        let time = self.clock.simulated.as_ref()?;
        let next = self
            .outgoing
            .front()
            .map(|(ready, _)| *ready)
            .filter(|ready| *ready <= deadline);
        time.move_to(next.unwrap_or(deadline));
        Some(if next.is_some() {
            cx.waker().wake_by_ref(); // there is something to read now
            Poll::Pending
        } else {
            Poll::Ready(())
        })
    }
}

#[cfg(test)]
mod tests;
