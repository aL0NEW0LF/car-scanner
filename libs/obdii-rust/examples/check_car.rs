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
//! With `--log FILE` at the end, what was sent and received is written to a new file. The answers
//! with the VIN and a module's serial number are masked there, as they stand for this one car.

use std::env;
use std::error::Error;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::net::SocketAddr;
use std::process::ExitCode;
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use obdii::blocking::{self, ObdClient};
use obdii::simulator::{DemoScenario, SimulatedElm327};
use obdii::{
    Dtc, MissingAnswer, ModuleAddress, ModuleScan, MonitorStatus, ObdError, ObdTransport, PidValue,
    SerialTransport,
};

/// Windows can take this long to find out that a Bluetooth adapter isn't there.
const OPEN_TIMEOUT: Duration = Duration::from_secs(30);

/// Engine speed, speed, coolant, intake air, throttle, load.
const VALUES: [u8; 6] = [0x0C, 0x0D, 0x05, 0x0F, 0x11, 0x04];
const ROUNDS: u32 = 10;

/// The requests whose answers are masked in the log: the VIN, and a module's serial number.
const MASKED: [&str; 2] = ["0902", "22F18C"];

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
    let mut log = None;
    if let Some(at) = args.iter().position(|arg| arg == "--log") {
        let name = args.get(at + 1).ok_or("--log needs the name of a file")?;
        // Never over an older log.
        log = Some(File::create_new(name).map_err(|e| format!("{name}: {e}"))?);
        args.drain(at..at + 2);
    }
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let (target, baud_rate) = match args[..] {
        [] => return list_ports(),
        [target] => (target, SerialTransport::DEFAULT_BAUD_RATE),
        [target, baud_rate] => (target, baud_rate.parse()?),
        _ => return Err("too many arguments, see the top of check_car.rs".into()),
    };

    println!("Opening {target}…");
    let transport: Box<dyn ObdTransport> = if target == "demo" {
        Box::new(SimulatedElm327::new(DemoScenario::IbizaRunning))
    } else if let Ok(address) = target.parse::<SocketAddr>() {
        Box::new(blocking::connect_tcp(address, OPEN_TIMEOUT)?)
    } else {
        Box::new(blocking::open_serial(target, baud_rate, OPEN_TIMEOUT)?)
    };
    let client = match log {
        Some(file) => ObdClient::new(Logged::new(transport, file)?),
        None => ObdClient::new(transport),
    };
    check(&client)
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

fn check(client: &ObdClient) -> Result<(), Box<dyn Error>> {
    let start = Instant::now();
    let info = client.connect_with(|step| println!("  {step:?}"))?;
    println!("Connected in {:.1} s", start.elapsed().as_secs_f64());
    let unknown = || "unknown".to_owned();
    println!(
        "  Adapter:  {}",
        info.adapter_version.unwrap_or_else(unknown)
    );
    println!("  Protocol: {}", info.protocol.unwrap_or_else(unknown));
    println!("  ECUs:     {}", info.ecus.join(", "));
    println!("  Values:   {} supported", info.supported_pids.len());
    let has_vin = info.vin.is_some_and(|vin| vin.len() == 17);
    println!(
        "  VIN:      {}",
        if has_vin {
            "read (not shown)"
        } else {
            "not reported"
        }
    );

    section("Battery", client.read_battery_voltage(), |voltage| {
        println!(
            "  {}",
            voltage.map_or_else(unknown, |volts| format!("{volts} V"))
        );
    })?;
    section("Live values", read_values(client), |(values, time)| {
        for value in &values {
            println!("  {}: {} {}", value.name, value.text, value.unit);
        }
        println!("  {} values in {} ms", values.len(), time.as_millis());
    })?;
    section("Fault codes", client.read_trouble_codes(), |codes| {
        print_codes("Stored", &codes.stored);
        print_codes("Pending", &codes.pending);
        match &codes.permanent {
            Some(permanent) => print_codes("Permanent", permanent),
            None => println!("  Permanent: not known"),
        }
        print_missing(&codes.missing);
    })?;
    section("Freeze frame", client.read_freeze_frame(0), |frame| {
        let Some(frame) = frame else {
            return println!("  none");
        };
        for value in &frame.values {
            println!("  {}: {} {}", value.name, value.text, value.unit);
        }
        print_missing(&frame.missing);
    })?;
    section("Readiness", client.read_readiness(), |readiness| {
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

    section("Self-test results", client.read_monitor_tests(), |tests| {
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
    })?;

    // Requests to single modules, then again one to the whole car: the adapter has to be pointed at
    // each of them and back.
    let engine = ModuleAddress::new(0x7E0, 0x7E8).ok_or("not an address")?;
    if client.can_reach(engine) {
        section(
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
        section("Module scan", client.scan_modules(&addresses), |scan| {
            print_scan(&scan);
            println!(
                "  {} addresses in {:.1} s",
                addresses.len(),
                start.elapsed().as_secs_f64()
            );
        })?;
    }
    section("Live value after it", client.read_pid(0x0C), |value| {
        println!("  {}: {} {}", value.name, value.text, value.unit);
    })?;
    println!("\nDone in {:.1} s.", start.elapsed().as_secs_f64());
    Ok(())
}

/// Prints a result, or why there is none. Only a lost connection ends the program.
fn section<T>(
    title: &str,
    result: Result<T, ObdError>,
    print: impl FnOnce(T),
) -> Result<(), ObdError> {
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

/// Writes down what goes through a transport, in the format of the Kotlin library's session logs.
struct Logged {
    transport: Box<dyn ObdTransport>,
    file: BufWriter<File>,
    start: Instant,
    /// Until the end of a reply to one of [`MASKED`].
    is_masked: bool,
}

impl Logged {
    fn new(transport: Box<dyn ObdTransport>, file: File) -> std::io::Result<Self> {
        let mut file = BufWriter::new(file);
        writeln!(file, "obd-transcript 1")?;
        writeln!(
            file,
            "# The digits of the replies to 0902 (VIN) and 22F18C (serial number) are masked with X."
        )?;
        Ok(Self {
            transport,
            file,
            start: Instant::now(),
            is_masked: false,
        })
    }

    fn write(&mut self, kind: &str, bytes: &[u8]) {
        let text: String = (bytes.iter())
            .map(|&byte| match byte {
                b'0'..=b'9' | b'A'..=b'F' if self.is_masked && kind == "RX" => "X".to_owned(),
                b'"' | b'\\' => format!("\\{}", char::from(byte)),
                b'\r' => "\\r".to_owned(),
                b'\n' => "\\n".to_owned(),
                b' '..=b'~' => char::from(byte).to_string(),
                _ => format!("\\x{byte:02X}"),
            })
            .collect();
        let time = self.start.elapsed().as_millis();
        // Flushed each time: the end matters most if the program is stopped.
        let result =
            writeln!(self.file, "{time} {kind} \"{text}\"").and_then(|()| self.file.flush());
        if let Err(error) = result {
            eprintln!("The log can't be written: {error}");
        }
    }
}

impl ObdTransport for Logged {
    fn poll_read(
        &mut self,
        cx: &mut Context<'_>,
        buffer: &mut [u8],
    ) -> Poll<Result<usize, ObdError>> {
        let result = self.transport.poll_read(cx, buffer);
        if let Poll::Ready(Ok(count @ 1..)) = result {
            self.write("RX", &buffer[..count]);
            if buffer[..count].contains(&b'>') {
                self.is_masked = false;
            }
        }
        result
    }

    fn poll_write(&mut self, cx: &mut Context<'_>, bytes: &[u8]) -> Poll<Result<usize, ObdError>> {
        let result = self.transport.poll_write(cx, bytes);
        if let Poll::Ready(Ok(count @ 1..)) = result {
            self.is_masked |= (MASKED.iter()).any(|request| bytes.starts_with(request.as_bytes()));
            self.write("TX", &bytes[..count]);
        }
        result
    }

    fn poll_flush(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), ObdError>> {
        self.transport.poll_flush(cx)
    }
}
