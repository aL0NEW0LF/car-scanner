//! Tries the library on a real car, and only reads: nothing in the car is changed. Park, and turn
//! the ignition on first.
//!
//! ```text
//! cargo run -p obdii --example check_car                            lists the serial ports
//! cargo run -p obdii --example check_car -- COM5                    USB or Bluetooth adapter
//! cargo run -p obdii --example check_car -- COM5 9600               another baud rate (USB)
//! cargo run -p obdii --example check_car -- 192.168.0.10:35000      Wi-Fi adapter
//! cargo run -p obdii --example check_car -- demo                    simulated car
//! ```
//!
//! Bluetooth LE adapters need the feature, `--features bluetooth-le` after `-p obdii`:
//!
//! ```text
//! … --example check_car -- ble            lists the Bluetooth LE devices in range
//! … --example check_car -- ble ID         connects to the one with this ID
//! ```
//!
//! With `--signals FILE YEAR` at the end, it also reads values of the manufacturer, which an OBDb file
//! for the car's model describes (see `signal_sets`). That needs `--features signal-sets` before the
//! `--`. Values that need a diagnostic session are left out.
//!
//! With `--log FILE` at the end, what was sent and received is written to a new file, which the
//! library can replay. The VIN and serial numbers are masked there, as they stand for this one car.

use std::env;
use std::error::Error;
use std::fs::File;
use std::io::{self, Seek, Write};
use std::net::SocketAddr;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use obdii::blocking::{self, ObdClient};
use obdii::simulator::{DemoScenario, SimulatedElm327};
use obdii::{
    Dtc, MissingAnswer, ModuleAddress, ModuleScan, MonitorStatus, ObdError, ObdTransport, PidValue,
    Recording, RecordingTransport, SerialTransport,
};

/// Windows can take this long to find out that a Bluetooth adapter isn't there.
const OPEN_TIMEOUT: Duration = Duration::from_secs(30);

/// Engine speed, speed, coolant, intake air, throttle, load, and the oxygen sensors before and
/// behind the catalyst.
const VALUES: [u8; 8] = [0x0C, 0x0D, 0x05, 0x0F, 0x11, 0x04, 0x14, 0x15];
const ROUNDS: u32 = 10;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("\nStopped: {}", with_cause(&*error));
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Box<dyn Error>> {
    let mut args: Vec<String> = env::args().skip(1).collect();
    let mut file = None;
    if let Some(at) = args.iter().position(|arg| arg == "--log") {
        let name = args.get(at + 1).ok_or("--log needs the name of a file")?;
        // Never over an older log.
        file = Some(File::create_new(name).map_err(|e| format!("{name}: {e}"))?);
        args.drain(at..at + 2);
    }
    let mut signals = None;
    if let Some(at) = args.iter().position(|arg| arg == "--signals") {
        let (Some(name), Some(year)) = (args.get(at + 1), args.get(at + 2)) else {
            return Err("--signals needs the name of a file and a model year".into());
        };
        signals = Some(Signals::open(name, year)?);
        args.drain(at..at + 3);
    }
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let (target, baud_rate) = match args[..] {
        [] => return list_ports(),
        ["ble"] => return list_bluetooth_le(),
        ["ble", id] => {
            return check_through("Bluetooth LE", file, signals, || open_bluetooth_le(id));
        }
        [target] => (target, SerialTransport::DEFAULT_BAUD_RATE),
        [target, baud_rate] => (target, baud_rate.parse()?),
        _ => return Err("too many arguments, see the top of check_car.rs".into()),
    };

    check_through(target, file, signals, || {
        Ok(if target == "demo" {
            Box::new(SimulatedElm327::new(DemoScenario::IbizaRunning))
        } else if let Ok(address) = target.parse::<SocketAddr>() {
            Box::new(blocking::connect_tcp(address, OPEN_TIMEOUT)?)
        } else {
            Box::new(blocking::open_serial(target, baud_rate, OPEN_TIMEOUT)?)
        })
    })
}

fn check_through(
    name: &str,
    file: Option<File>,
    signals: Option<Signals>,
    open: impl FnOnce() -> Result<Box<dyn ObdTransport>, Box<dyn Error>>,
) -> Result<(), Box<dyn Error>> {
    println!("Opening {name}…");
    let recorder = RecordingTransport::new(open()?);
    let log = Log {
        file,
        recording: recorder.recording(),
    };
    let client = ObdClient::new(recorder);
    let mut result = check(&client, &log);
    if let (Ok(()), Some(signals)) = (&result, signals) {
        result = signals.read(&client, &log).map_err(Into::into);
    }
    log.save();
    result
}

fn list_ports() -> Result<(), Box<dyn Error>> {
    let ports = SerialTransport::ports()?;
    if ports.is_empty() {
        println!("No serial ports. Pair the Bluetooth adapter first, or plug in the USB one.");
    } else {
        println!("Serial ports (run it again with one of them):");
    }
    for port in ports {
        println!("  {}", port.display());
    }
    Ok(())
}

#[cfg(feature = "bluetooth-le")]
fn list_bluetooth_le() -> Result<(), Box<dyn Error>> {
    println!("Looking for Bluetooth LE devices…");
    let devices = blocking::scan_bluetooth_le(Duration::from_secs(8))?;
    if devices.is_empty() {
        println!("None in range.");
    }
    for device in devices {
        let name = device.name.as_deref().unwrap_or("(no name)");
        println!("  {}  {name}", device.id);
    }
    Ok(())
}

#[cfg(feature = "bluetooth-le")]
fn open_bluetooth_le(id: &str) -> Result<Box<dyn ObdTransport>, Box<dyn Error>> {
    Ok(Box::new(blocking::connect_bluetooth_le(id, OPEN_TIMEOUT)?))
}

#[cfg(not(feature = "bluetooth-le"))]
const NO_BLUETOOTH_LE: &str = "this needs --features bluetooth-le, see the top of check_car.rs";

#[cfg(not(feature = "bluetooth-le"))]
fn list_bluetooth_le() -> Result<(), Box<dyn Error>> {
    Err(NO_BLUETOOTH_LE.into())
}

#[cfg(not(feature = "bluetooth-le"))]
fn open_bluetooth_le(_: &str) -> Result<Box<dyn ObdTransport>, Box<dyn Error>> {
    Err(NO_BLUETOOTH_LE.into())
}

fn check(client: &ObdClient, log: &Log) -> Result<(), Box<dyn Error>> {
    let start = Instant::now();
    let info = client.connect_with(|step| {
        println!("  {step:?}");
        log.save();
    })?;
    println!("Connected in {:.1} s", start.elapsed().as_secs_f64());
    let unknown = || "unknown".to_owned();
    println!(
        "  Adapter:  {}",
        info.adapter_version.unwrap_or_else(unknown)
    );
    println!("  Protocol: {}", info.protocol.unwrap_or_else(unknown));
    println!("  ECUs:     {}", info.ecus.join(", "));
    println!("  Values:   {} supported", info.supported_pids.len());
    let vin = if info.vin.is_some() {
        "read (not shown)"
    } else {
        "not reported"
    };
    println!("  VIN:      {vin}");

    section(log, "VIN, read again", client.read_vin(), |vin| {
        let result = match vin {
            None => "not reported",
            vin if vin == info.vin => "the same",
            Some(_) => "ANOTHER ONE",
        };
        println!("  {result}");
    })?;
    section(log, "Adapter", client.identify_adapter(), |adapter| {
        println!("  Kind:        {:?}", adapter.family);
        println!(
            "  Firmware:    {}",
            adapter.firmware.unwrap_or_else(unknown)
        );
        println!(
            "  Description: {}",
            adapter.description.unwrap_or_else(unknown)
        );
        for (capability, accepted) in &adapter.capabilities {
            println!("  {capability:?}: {}", if *accepted { "yes" } else { "no" });
        }
    })?;
    section(log, "Battery", client.read_battery_voltage(), |voltage| {
        println!(
            "  {}",
            voltage.map_or_else(unknown, |volts| format!("{volts} V"))
        );
    })?;
    section(log, "Live values", read_values(client), |(values, time)| {
        for value in &values {
            println!("  {}: {} {}", value.name, value.text, value.unit);
        }
        println!("  {} values in {} ms", values.len(), time.as_millis());
    })?;
    section(log, "Fault codes", client.read_trouble_codes(), |codes| {
        print_codes("Stored", &codes.stored);
        print_codes("Pending", &codes.pending);
        match &codes.permanent {
            Some(permanent) => print_codes("Permanent", permanent),
            None => println!("  Permanent: not known"),
        }
        print_missing(&codes.missing);
    })?;
    section(log, "Freeze frame", client.read_freeze_frame(0), |frame| {
        let Some(frame) = frame else {
            return println!("  none");
        };
        for value in &frame.values {
            println!("  {}: {} {}", value.name, value.text, value.unit);
        }
        print_missing(&frame.missing);
    })?;
    section(log, "Readiness", client.read_readiness(), |readiness| {
        let Some(readiness) = readiness else {
            return println!("  not reported");
        };
        let light = if readiness.mil_on { "on" } else { "off" };
        println!("  Check-engine light: {light}");
        for monitor in &readiness.monitors {
            let status = match monitor.status {
                MonitorStatus::Complete => "complete",
                MonitorStatus::Incomplete => "not complete",
                _ => continue,
            };
            println!("  {}: {status}", monitor.name);
        }
        print_missing(&readiness.missing);
    })?;

    section(
        log,
        "Self-test results",
        client.read_monitor_tests(),
        |tests| {
            let Some(tests) = tests else {
                return println!("  not reported");
            };
            for test in &tests.results {
                println!(
                    "  {} {:02X}/{:02X} {}: {test} ({:?})",
                    test.ecu,
                    test.monitor_id,
                    test.test_id,
                    test.monitor_name().as_deref().unwrap_or("no name"),
                    test.status()
                );
            }
            if !tests.unread.is_empty() {
                println!("  MISSING: {:02X?}", tests.unread);
            }
        },
    )?;

    // Requests to single modules, then again one to the whole car: the adapter has to be pointed at
    // each of them and back.
    let engine = ModuleAddress::new(0x7E0, 0x7E8).ok_or("not an address")?;
    if client.can_reach(engine) {
        section(
            log,
            "Engine module",
            client.module(engine).read_identification(),
            |id| {
                let not_told = || "not told".to_owned();
                println!("  Name:        {}", id.system_name.unwrap_or_else(not_told));
                println!("  Part number: {}", id.part_number.unwrap_or_else(not_told));
                println!(
                    "  Software:    {}",
                    id.software_version.unwrap_or_else(not_told)
                );
                println!(
                    "  Hardware:    {}",
                    id.hardware_number.unwrap_or_else(not_told)
                );
                let serial = if id.serial_number.is_some() {
                    "read (not shown)"
                } else {
                    "not told"
                };
                println!("  Serial:      {serial}");
            },
        )?;
        section(
            log,
            "Engine module's fault codes",
            client.module(engine).read_fault_codes(),
            |codes| {
                println!("  Failed now or before: {}", codes.len());
                for fault in codes {
                    println!(
                        "    {}, type {:02X}, {:?}",
                        fault.code, fault.failure_type, fault.status
                    );
                }
            },
        )?;
    }
    let addresses = client.obd_modules();
    if addresses.iter().all(|&address| client.can_reach(address)) {
        let start = Instant::now();
        section(
            log,
            "Module scan",
            client.scan_modules(&addresses),
            |scan| {
                print_scan(&scan);
                println!(
                    "  {} addresses in {:.1} s",
                    addresses.len(),
                    start.elapsed().as_secs_f64()
                );
            },
        )?;
    }
    section(log, "Live value after it", client.read_pid(0x0C), |value| {
        println!("  {}: {} {}", value.name, value.text, value.unit);
    })?;
    println!("\nDone in {:.1} s.", start.elapsed().as_secs_f64());
    Ok(())
}

/// The manufacturer's values for one car.
#[cfg(feature = "signal-sets")]
struct Signals {
    set: obdii::signal_sets::SignalSet,
    year: i32,
}

#[cfg(feature = "signal-sets")]
impl Signals {
    fn open(name: &str, year: &str) -> Result<Self, Box<dyn Error>> {
        let json = std::fs::read_to_string(name).map_err(|e| format!("{name}: {e}"))?;
        Ok(Self {
            set: json.parse()?,
            year: year.parse()?,
        })
    }

    fn read(&self, client: &ObdClient, log: &Log) -> Result<(), ObdError> {
        println!("\nValues of the manufacturer");
        let (mut silent, mut failed, mut left_out) = (vec![], 0, 0);
        for command in self.set.commands_for(Some(self.year)) {
            let address = command.address().filter(|&it| client.can_reach(it));
            let has_session = command
                .diagnostic_session
                .or(command.session_after)
                .is_some();
            let Some(address) = address.filter(|_| !has_session) else {
                left_out += 1;
                continue;
            };
            if silent.contains(&address) {
                continue;
            }
            match client.read_signals(command) {
                Ok(values) => {
                    for value in values {
                        let text = value.text.as_deref().unwrap_or("no value");
                        let signal = &value.signal;
                        println!(
                            "  {address} {}: {text} {}",
                            signal.name,
                            signal.unit_symbol()
                        );
                    }
                }
                Err(error @ ObdError::ConnectionLost { .. }) => return Err(error),
                Err(ObdError::NoData { .. }) => silent.push(address),
                Err(_) => failed += 1, // mostly because this car doesn't have the value
            }
            log.save();
        }
        for address in silent {
            println!("  {address}: nothing");
        }
        println!("  {failed} requests refused or failed, {left_out} not sent");
        Ok(())
    }
}

#[cfg(not(feature = "signal-sets"))]
enum Signals {}

#[cfg(not(feature = "signal-sets"))]
impl Signals {
    fn open(_: &str, _: &str) -> Result<Self, Box<dyn Error>> {
        Err("--signals needs cargo's --features signal-sets".into())
    }

    fn read(&self, _: &ObdClient, _: &Log) -> Result<(), ObdError> {
        match *self {}
    }
}

/// Prints a result, or why there is none. Only a lost connection ends the program.
fn section<T>(
    log: &Log,
    title: &str,
    result: Result<T, ObdError>,
    print: impl FnOnce(T),
) -> Result<(), ObdError> {
    log.save();
    println!("\n{title}");
    match result {
        Ok(value) => print(value),
        Err(error @ ObdError::ConnectionLost { .. }) => return Err(error),
        Err(error) => println!("  FAILED: {}", with_cause(&error)),
    }
    Ok(())
}

/// The values, and how long one round of reading them takes.
fn read_values(client: &ObdClient) -> Result<(Vec<PidValue>, Duration), ObdError> {
    let supported = client.supported_pids();
    let pids: Vec<u8> = (VALUES.into_iter())
        .filter(|pid| supported.contains(pid))
        .collect();
    let start = Instant::now();
    let mut values = vec![];
    for _ in 0..ROUNDS {
        values = client.read_pids(&pids)?;
    }
    Ok((values, start.elapsed() / ROUNDS))
}

fn print_codes(kind: &str, codes: &[Dtc]) {
    println!("  {kind}: {}", codes.len());
    for code in codes {
        let description = code.description();
        println!(
            "    {code}: {}",
            description.as_deref().unwrap_or(code.system())
        );
    }
}

fn print_scan(scan: &ModuleScan) {
    for module in &scan.found {
        let id = module.identification.as_ref();
        let name = id.and_then(|id| id.system_name.as_deref());
        let codes = match &module.fault_codes {
            Ok(codes) => format!("{} fault codes", codes.len()),
            Err(error) if module.fault_codes_read_failed() => {
                format!("fault codes FAILED: {}", with_cause(error))
            }
            Err(error) => format!("no fault codes this way: {error}"),
        };
        println!(
            "  {}: {}, {codes}",
            module.address,
            name.unwrap_or("no name")
        );
    }
    for module in &scan.unanswered {
        let attempts: Vec<String> = module.attempts.iter().map(ToString::to_string).collect();
        println!("  {}: nothing ({})", module.address, attempts.join("; "));
    }
}

fn print_missing(missing: &[MissingAnswer]) {
    for answer in missing {
        println!(
            "  MISSING: {} for {:02X}: {}",
            answer.ecu, answer.service, answer.reason
        );
    }
}

fn with_cause(error: &dyn Error) -> String {
    match error.source() {
        Some(cause) => format!("{error} ({cause})"),
        None => error.to_string(),
    }
}

/// What was sent and received so far, in a file if the user wants one.
struct Log {
    file: Option<File>,
    recording: Recording,
}

impl Log {
    /// Called after each step: the program may be stopped at any time.
    fn save(&self) {
        let Some(file) = &self.file else { return };
        if let Err(error) = self.write(file) {
            eprintln!("The log can't be written: {error}");
        }
    }

    fn write(&self, mut file: &File) -> io::Result<()> {
        let program = concat!("check_car ", env!("CARGO_PKG_VERSION"));
        let transcript = self.recording.transcript().with_vin_redacted();
        let text = transcript.with_metadata("program", program).to_string();
        file.rewind()?;
        file.write_all(text.as_bytes())?;
        file.set_len(text.len() as u64)
    }
}
