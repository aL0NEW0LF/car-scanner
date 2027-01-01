# obdii

> Work in progress: it does what the Kotlin library does, but was tested with simulated and scripted adapters only, not on
> a real car.

A Rust library for talking to cars through ELM327-compatible OBD-II adapters (USB, Bluetooth,
Wi-Fi), built for the quirks of cheap clone adapters. It is a port of the
[Kotlin OBD library](https://github.com/aL0NEW0LF/car-scanner/tree/main/libs/obd-kotlin) and powers the
[Car Scanner desktop app](https://github.com/aL0NEW0LF/car-scanner/tree/main/apps/desktop), but it has no
dependency on the app and can be used on its own.

## What works

- `ObdClient`: resets the adapter, finds the car's protocol, its VIN and the values it supports, then reads live
  values. Up to 6 values share a request on CAN. One lost reply doesn't hide a value or the VIN. `read_vin` reads the
  VIN again, for instance to make sure that the adapter is still in the same car.
- Fault codes: stored, pending and permanent (modes 03, 07 and 0A), from every ECU, with offline descriptions of the
  common generic ones. An ECU that doesn't answer is reported, never taken for one without codes.
- Clearing the fault codes (mode 04), if you allow it. Every ECU that keeps codes has to confirm it.
- Single modules (ABS, airbag…), with UDS: their name, part number and versions, and their fault codes with status, to
  read and to clear.
- A scan that finds out which modules answer, at the standard addresses or those you give it.
- Freeze frame (mode 02): the values that the car saved with a fault code.
- Readiness: whether the check-engine light is on, which self-tests have run, and the distance since the codes were
  cleared.
- Self-test results in detail (mode 06): what each test measured and the limits it was compared with.
- Values of the manufacturers, such as the odometer or the oil temperature, as the files of the
  [OBDb](https://github.com/OBDb) describe them (feature `signal-sets`).
- Requests of your own: `request` asks every ECU, `module` one of them (engine, gearbox, ABS…) with UDS, at 11-bit,
  29-bit and extended addresses, and `send_raw` sends a command as typed, for a console.
- A write guard for all of this: what could change something in the car is refused, unless you allow it (see
  [Safety](#safety)).
- `PidSpec`: what the library can decode, 40 of the standard values (mode 01), with their names and units.
- `Elm327`: the driver below it. It sends one command at a time and stays in step, after a timeout and when a future
  is dropped half way, so that no reply is taken for the answer to another command.
- `identify_adapter`: whether the adapter is an ELM327, an OBDLink or a clone, and what it can't do.
- `SerialTransport`: USB adapters, and those with Bluetooth Classic, through their serial port.
- `TcpTransport`: Wi-Fi adapters, and anything else that speaks ELM327 over TCP. `StreamTransport` takes any other
  stream with `AsyncRead` and `AsyncWrite`; for the rest, implement `ObdTransport`.
- `BleTransport`: adapters with Bluetooth LE, with the feature `bluetooth-le`. Not tried with a real adapter yet.
- `simulator`: a simulated adapter with a car behind it, to develop and test without either.
- `RecordingTransport` and `ReplayTransport`: record a session with a real car as readable text, and replay it as a test.

```rust
use std::time::Duration;
use obdii::{ObdClient, TcpTransport};

let timeout = Duration::from_secs(5);
let transport = TcpTransport::connect(TcpTransport::DEFAULT_ADDRESS, timeout).await?; // 192.168.0.10:35000
let client = ObdClient::new(transport);
let info = client.connect().await?;
println!("{:?} on {:?}", info.adapter_version, info.protocol);

let speed = client.read_pid(0x0D).await?;
println!("{}: {} {}", speed.name, speed.text, speed.unit); // Vehicle speed: 57 km/h

for value in client.read_pids(&[0x0C, 0x05, 0x42]).await? {
    println!("{}: {} {}", value.name, value.text, value.unit);
}
```

`connect` fails with `EcuNotResponding` if the adapter works but the car doesn't answer (is the ignition on?), and with
`Timeout` if the adapter itself doesn't. After `ConnectionLost`, make a new client for a new connection.

It works with any async runtime (Tokio, smol, a GUI's own) and needs none.

### USB and Bluetooth adapters

```rust
use std::time::Duration;
use obdii::{ObdClient, SerialTransport};

for port in SerialTransport::ports()? {
    println!("{}", port.display()); // COM5, /dev/ttyUSB0, /dev/cu.OBDII-Port…
}

let timeout = Duration::from_secs(20);
let transport = SerialTransport::open("COM5", SerialTransport::DEFAULT_BAUD_RATE, timeout).await?;
let client = ObdClient::new(transport);
```

Pair a Bluetooth adapter in the settings of the system first; the PIN is usually 1234 or 0000.

- Windows then makes COM ports for it, mostly two: use the one that the Bluetooth settings call "outgoing".
- Linux needs `rfcomm bind` to make `/dev/rfcomm0`, and the user in the group for serial ports, mostly `dialout`.
- macOS names the port after the adapter.

The baud rate only matters for USB. Most adapters have 38400, the default; if one doesn't answer, try 9600 and 115200.

### Bluetooth LE adapters

Some adapters (Vgate iCar Pro BLE, Veepeak BLE+, OBDLink CX, many sold as "for iPhone") have no serial port, and
needn't be paired. They take a feature, which isn't on by default because of the crates it needs:

```toml
obdii = { version = "…", features = ["bluetooth-le"] }
```

```rust
use std::time::Duration;
use obdii::{BleTransport, ObdClient};

let devices = BleTransport::scan(Duration::from_secs(5)).await?; // the nearest first
for device in &devices {
    println!("{} {:?} {:?}", device.id, device.name, device.rssi);
}
let adapter = devices.iter().find(|device| device.name.as_deref() == Some("OBDII")).ok_or("no adapter")?;
let client = ObdClient::new(BleTransport::connect(&adapter.id, Duration::from_secs(15)).await?);
```

The scan finds every device around, not only adapters: let the user choose by name. `scan_with` shows them as they come.

- The feature needs Rust 1.88. On Linux it also takes BlueZ and, to compile, the headers of D-Bus (`libdbus-1-dev` on
  Debian and Ubuntu).
- A macOS app needs `NSBluetoothAlwaysUsageDescription` in its `Info.plist`. In a terminal, it is the terminal that has
  to be allowed to use Bluetooth.
- A few adapters, such as the OBDLink CX, only talk to a paired computer: pair them in the settings of the system first.
- `BleProfile::KNOWN` has the GATT layouts of common adapters. Others are searched for a characteristic that sends and
  one that can be written to. If that finds the wrong ones, give your own to `connect_with`.

### What the adapter can do

Clones often claim a version whose commands they don't have. `identify_adapter` asks the adapter itself, with 6 or 7
short commands that only read or turn off what is off already:

```rust
use obdii::AdapterCapability;

let adapter = client.identify_adapter().await?; // once, after connect
println!("{:?} {:?} {:?}", adapter.family, adapter.firmware, adapter.description); // Stn Some("STN2232 v5.10.3") …
if adapter.supports(AdapterCapability::CustomFlowControl) == Some(false) {
    // Modules whose two addresses aren't 8 apart may lose replies longer than one frame.
}
```

`supports` is `None` if the adapter didn't give a clear answer. `AdapterFamily::Clone` needs evidence: a version that
never existed, or a command missing that the claimed version has. Serial numbers are not asked for.

### Trying it on a car

`check_car` is a small program that connects and shows what it can read: values, fault codes, freeze frame, self-tests
and their results, modules. It changes nothing in the car. In a copy of the repository:

```shell
cargo run -p obdii --example check_car                             # lists the serial ports
cargo run -p obdii --example check_car -- COM5 --log target/car.log
cargo run -p obdii --example check_car -- 192.168.0.10:35000       # Wi-Fi
cargo run -p obdii --example check_car -- demo                     # no car needed
cargo run -p obdii --features bluetooth-le --example check_car -- ble      # lists Bluetooth LE devices; add an ID
```

With `--features signal-sets`, it also reads the [values of the manufacturer](#values-of-the-manufacturers-obdb-signal-sets)
that an OBDb file describes: add `--signals default.json 2012` at the end, with the model year.

The log has everything that was sent and received, with the VIN and serial numbers masked. It helps when you
[report a problem](https://github.com/aL0NEW0LF/car-scanner/issues), as it can be
[replayed](#recording-and-replaying-a-session).

### Fault codes

```rust
let codes = client.read_trouble_codes().await?;
for code in &codes.stored {
    // P0301: Cylinder 1 misfire detected
    println!("{code}: {}", code.description().as_deref().unwrap_or(code.system()));
}
if !codes.stored_known() {
    println!("There may be more: {:?}", codes.missing);
}
```

An empty list only means "no codes" if nothing is `missing` from it. If the car doesn't answer at all, that is an error.
Codes that each car maker defines (`P1…`) have no description, only the system they belong to.

### Clearing fault codes

This changes something in the car, so it has to be allowed, and **the user should be asked first**. It also erases the
freeze frame, and the self-tests that an inspection looks at start over, which can take days of driving.

```rust
use obdii::{ObdClient, ObdError, ObdOptions};

let mut options = ObdOptions::default();
options.allow_writes = true;
let client = ObdClient::with_options(transport, options);
client.connect().await?;

match client.clear_trouble_codes().await {
    Ok(()) => println!("Cleared"),
    Err(error @ ObdError::NegativeResponse { .. }) => {
        println!("Nothing was cleared: {error}"); // Often because the engine is running.
    }
    Err(error @ ObdError::IncompleteClear { .. }) => println!("Not every ECU did it: {error}"),
    Err(error) => println!("It may have worked, read the codes again: {error}"),
}
```

It is sent once and never repeated, whatever happens to the answers. A fault that is still there comes back, so read the
codes again afterwards in any case.

### Fault codes of one module

The car's OBD-II codes are about emissions. The ABS, the airbags or the instrument cluster have fault codes of their own,
which have to be asked for at the module's address:

```rust
use obdii::{DtcStatus, ModuleAddress};

let abs = client.module(ModuleAddress::new(0x760, 0x768).unwrap());
for fault in abs.read_fault_codes().await? {
    let now = if fault.status.test_failed() { "now" } else { "earlier" };
    println!("{}, failed {now}", fault.code); // C0035, failed earlier
}

// Also those whose test hasn't run since the last clear, or passed.
let all = abs.read_fault_codes_with(DtcStatus::ANY).await?;
```

The addresses depend on the make. A module that doesn't answer is an error, `NoData`, not an empty list. This works on
CAN, with modules that speak UDS; those of older cars often speak something else.

`abs.clear_fault_codes()` clears those of this module only. The same goes for it as for `clear_trouble_codes`: it needs
`allow_writes`, **ask the user first**, and read the codes again afterwards.

### Identifying a module

```rust
let abs = client.module(obdii::ModuleAddress::new(0x760, 0x768).unwrap());
let id = abs.read_identification().await?;
println!("{:?} {:?}", id.system_name, id.part_number); // Some("ABS ESP") Some("SIM0ABS0001")
```

It also has the software version, the hardware number and the serial number. Each is `None` if the module doesn't tell.

### Scanning for modules

To find out which modules there are, give `scan_modules` the addresses to try. `obd_modules` has the standard ones, where
the engine and often the gearbox are; those of other modules depend on the make:

```rust
use obdii::ModuleAddress;

let mut addresses = client.obd_modules();
addresses.push(ModuleAddress::new(0x760, 0x768).unwrap());

let scan = client.scan_modules(&addresses).await?;
for module in &scan.found {
    let name = module.identification.as_ref().and_then(|id| id.system_name.as_deref());
    match &module.fault_codes {
        Ok(codes) => println!("{} {name:?}: {} fault codes", module.address, codes.len()),
        Err(error) => println!("{} {name:?}: {error}", module.address),
    }
}
for module in &scan.unanswered {
    println!("{}: {:?}", module.address, module.attempts);
}
```

The scan only reads, and asks nobody but these addresses. Each gets a second chance, as a reply can get lost.
`scan_modules_with` also tells how far it is, for a progress bar.

- **Fault codes that can't be read** are an error, not an empty list. Many engines don't report them this way, which is
  fine; `fault_codes_read_failed` is true if the module may have some that didn't arrive.
- **No answer** doesn't prove that there is no module: it may be at another address, or behind a gateway. `attempts` tells
  `NoData` (nothing replied) from a problem of the adapter or the bus.

### Freeze frame and readiness

```rust
if let Some(frame) = client.read_freeze_frame(0).await? {
    for value in &frame.values {
        println!("{}: {} {}", value.name, value.text, value.unit); // Engine speed: 2140 rpm
    }
}

if let Some(readiness) = client.read_readiness().await? {
    println!("Check-engine light: {}", if readiness.mil_on { "on" } else { "off" });
    for monitor in readiness.incomplete() {
        println!("{} hasn't run since the codes were cleared", monitor.name);
    }
}
```

Both have a `missing` too, for ECUs that should have answered and didn't. `all_complete` is only true without any.

### Self-test results

Readiness only says whether the self-tests have run. Their results (mode 06) can show a part that is getting weak before
there is a fault code for it:

```rust
use obdii::MonitorTestStatus;

if let Some(tests) = client.read_monitor_tests().await? {
    for test in &tests.results {
        if test.status() == MonitorTestStatus::Failed {
            // Catalyst, bank 1: 0.56000, at least 0.70001
            println!("{}: {test}", test.monitor_name().as_deref().unwrap_or("Unknown test"));
        }
    }
    if !tests.unread.is_empty() {
        println!("Not read: {:02X?}", tests.unread);
    }
}
```

It is `None` for a car that doesn't report them, and for any car before CAN, where the layout was up to the car maker.
Each test has a value, its limits and its unit, and a `status`: `Passed`, `Failed`, `NotRun` or `NoLimits`. A failed test
isn't a fault code: most codes need the failure to be seen again. It takes one request per monitor, often dozens;
`read_monitor_tests_with` tells how far it is.

### Values of the manufacturers (OBDb signal sets)

Beyond standard OBD-II, the [OBDb](https://github.com/OBDb) documents what the modules of each model report: the real
odometer, oil temperature, gearbox values and more. Every model has a repository there, whose
`signalsets/v3/default.json` (and files for some model years) lists the requests and how to decode the replies. With the
feature `signal-sets`, the library reads those files. It contains none of them and downloads none: where a program gets
them from is up to it.

```rust
use obdii::signal_sets::SignalSet;

let set: SignalSet = json.parse()?; // e.g. OBDb/Seat-Ibiza, signalsets/v3/default.json
for command in set.commands_for(Some(2012)) {
    // Not every command can be sent, or is for the kind of CAN bus that this car has.
    if !command.address().is_some_and(|address| client.can_reach(address)) {
        continue;
    }
    match client.read_signals(command).await {
        Ok(values) => {
            for value in values {
                let text = value.text.as_deref().unwrap_or("-");
                println!("{}: {text} {}", value.signal.name, value.signal.unit_symbol()); // Odometer: 15501 km
            }
        }
        Err(error) => println!("{error}"), // Most cars don't have every value.
    }
}
```

The decoding is checked against replies that OBDb contributors recorded. `refresh_seconds` of a command says how often its
values are worth reading again, and `debug` that they are still being verified.

Whatever a file says, it is only used to read, even with `allow_writes`: with the services 01, 21 and 22, and only in
diagnostic sessions known to be for reading. A command that asks for anything else has no `address`, and neither has one
that reads the VIN.

**The data has its own license**: [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/), by the OBDb
contributors. A program that uses it must credit them, for example with "Vehicle signal definitions from the OBDb
(https://github.com/OBDb), by OBDb contributors, licensed under CC BY-SA 4.0". The OBDb's maintainers ask to be told before
a product with their data launches.

### Requests of your own

```rust
use obdii::ModuleAddress;

// Every ECU that answers, with its address and the bytes it sent.
for answer in client.request(&[0x09, 0x04]).await? {
    println!("{}: {:02X?}", answer.ecu, answer.data);
}

// One module: its request and response address.
let gearbox = client.module(ModuleAddress::new(0x7E1, 0x7E9).unwrap());
let name = gearbox.read_identifier(0xF197).await?;

// A command as typed, with the adapter's reply lines.
let lines = client.send_raw("ATRV").await?;
```

They can be mixed with live values. Each request goes where it should: the client points the adapter at the module, and
back at every ECU before the next request to the whole car. Settings typed for `send_raw` (`ATSH7E1`) apply to what is
typed after them, and to nothing else.

### Without a car

`SimulatedElm327` takes the place of a connection. It has an engine that warms up and drives, fault codes, self-tests
and six more modules. `DemoScenario` picks what is wrong with the car, or with the adapter.

```rust
use obdii::ObdClient;
use obdii::simulator::{DemoScenario, SimulatedElm327, SimulatedTime};

let car = SimulatedElm327::new(DemoScenario::IbizaRunning)
    .with_time(SimulatedTime::new()); // for tests: nobody has to wait. Leave it out to feel like a real adapter
let client = ObdClient::new(car);
assert_eq!(client.connect().await?.ecus, ["7E8"]);
```

### Recording and replaying a session

`RecordingTransport` takes any other transport and notes every byte sent and received, with the time. The client takes
the transport, so keep its `recording`:

```rust
use obdii::{ObdClient, RecordingTransport};

let recorder = RecordingTransport::new(transport);
let recording = recorder.recording();
let client = ObdClient::new(recorder);
let result = client.connect().await;

// Also if something failed: that is when it is needed.
let transcript = recording.transcript().with_vin_redacted();
std::fs::write("ibiza-2012.txt", transcript.to_string())?;
```

```text
obd-transcript 1
# TX: sent to the adapter. RX: received from it. Times in ms from the start.
  0 TX "ATZ\r"
602 RX "ATZ\r\rELM327 v2.1\r\r>"
609 TX "ATE0\r"
621 RX "ATE0\rOK\r\r>"
```

**The VIN is personal data: call `with_vin_redacted` before you share or store a transcript.** It masks the VIN wherever
it stands, except for the three characters of the manufacturer, and the serial numbers. What you add `with_metadata`
stays as it is.

Recordings are kept in memory. For hours of live values, `with_limit(10_000, 40_000)` keeps the first 10,000 events and
the latest 40,000.

`ReplayTransport` then takes the place of the adapter, in a test that needs no car:

```rust
use obdii::{ObdClient, ReplayTransport, Transcript};

let transcript: Transcript = std::fs::read_to_string("ibiza-2012.txt")?.parse()?;
let client = ObdClient::new(ReplayTransport::new(transcript));
assert_eq!(client.connect().await?.ecus, ["7E8"]);
```

A replay is strict: the client must send what was recorded, in the same order. Otherwise it fails with `ReplayMismatch`,
and so does everything after it. It may stop early, and what newer versions send in addition while connecting is
allowed. Nobody has to wait for the replies; `with_recorded_delays` keeps their delays, to see a timeout again, but in
made-up time.

The [Kotlin library](https://github.com/aL0NEW0LF/car-scanner/tree/main/libs/obd-kotlin) and the session logs of the
Android app have the same format.

### Without async

`obdii::blocking` has the same client and driver with calls that wait, and `open_serial` and `connect_tcp` to connect. In an app with a user interface, call them from a
background thread.

```rust
use std::time::Duration;
use obdii::{TcpTransport, blocking};

let transport = blocking::connect_tcp(TcpTransport::DEFAULT_ADDRESS, Duration::from_secs(5))?;
let client = blocking::ObdClient::new(transport);
client.connect()?;
println!("{} rpm", client.read_pid(0x0C)?.text);
```

## Installation

**What is described here isn't on crates.io yet**: the version there, `0.1.0`, is empty. Until the next release, take it
from the repository:

```toml
[dependencies]
obdii = { git = "https://github.com/aL0NEW0LF/car-scanner" } # features = ["bluetooth-le", "signal-sets"]
```

API documentation: <https://docs.rs/obdii>.

## Safety

Use it while parked. `ObdClient` refuses requests that change something in the car (clearing codes, tests of actuators,
writes, routines, resets, security access) with `WriteNotAllowed`, before anything is sent. To send them, set
`allow_writes` in `ObdOptions`, and ask the user before each one: `ObdClient::is_write` tells for a command as typed, and
`ObdClient::is_unknown` when the library can't know.

Some commands are refused in any case with `InvalidCommand`: those after which a harmless request could change something
in the car, and those that would take away a setting the client relies on.

`Elm327`, the driver without a client, has no guard: it sends whatever it is given, also `04`, which clears the fault
codes.

The VIN is personal data. `AdapterInfo` hides most of it in its `Debug` output, so that it doesn't end up in a log by
accident. `ModuleIdentification` does the same with the serial number. A recorded session has both, until you call
`with_vin_redacted`.

## License

[Apache License 2.0](LICENSE).
