# obdii

> Work in progress: the driver is there, the client that reads values and fault codes isn't yet. Tested with
> scripted adapters only, not on a real car.

A Rust library for talking to cars through ELM327-compatible OBD-II adapters (USB, Bluetooth,
Wi-Fi), built for the quirks of cheap clone adapters. It is a port of the
[Kotlin OBD library](https://github.com/aL0NEW0LF/car-scanner/tree/main/libs/obd-kotlin) and powers the
[Car Scanner desktop app](https://github.com/aL0NEW0LF/car-scanner/tree/main/apps/desktop), but it has no
dependency on the app and can be used on its own.

## What works

- `Elm327`: a driver that sends one command at a time and stays in step, after a timeout and when a future is
  dropped half way, so that no reply is taken for the answer to another command.
- `TcpTransport`: Wi-Fi adapters, and anything else that speaks ELM327 over TCP. `StreamTransport` takes any other
  stream with `AsyncRead` and `AsyncWrite`; for the rest, implement `ObdTransport`.
- `simulator`: a simulated adapter with a car behind it, to develop and test without either.

```rust
use std::time::Duration;
use obdii::{Elm327, TcpTransport};

let timeout = Duration::from_secs(5);
let transport = TcpTransport::connect(TcpTransport::DEFAULT_ADDRESS, timeout).await?; // 192.168.0.10:35000
let elm = Elm327::new(transport);
println!("{:?}", elm.send("ATI").await?); // ["ELM327 v1.5"]
```

It works with any async runtime (Tokio, smol, a GUI's own) and needs none.

### Without a car

`SimulatedElm327` takes the place of a connection. It has an engine that warms up and drives, fault codes, self-tests
and six more modules. `DemoScenario` picks what is wrong with the car, or with the adapter.

```rust
use obdii::Elm327;
use obdii::simulator::{DemoScenario, SimulatedElm327, SimulatedTime};

let car = SimulatedElm327::new(DemoScenario::IbizaRunning)
    .with_time(SimulatedTime::new()); // for tests: nobody has to wait. Leave it out to feel like a real adapter
let elm = Elm327::new(car);
elm.send("ATSP6").await?;
assert_eq!(elm.send("03").await?, ["43 02 03 01 01 71"]); // P0301 and P0171
```

### Without async

`obdii::blocking` has the same driver with calls that wait. In an app with a user interface, call them from a
background thread.

```rust
use std::time::Duration;
use obdii::{TcpTransport, blocking};

let transport = blocking::connect_tcp(TcpTransport::DEFAULT_ADDRESS, Duration::from_secs(5))?;
let elm = blocking::Elm327::new(transport);
println!("{:?}", elm.send("ATI")?);
```

## Planned

- Replies as data: the parser (one answer per ECU, CAN ISO-TP multi-frame reassembly, "response pending") is
  written, and becomes usable with the client.
- Protocol detection, supported PIDs, VIN.
- Live values (mode 01), fault codes (modes 03, 07, 0A) with descriptions, freeze frame (mode 02),
  readiness monitors.
- A write guard: requests that change the car's state (clearing codes and similar) are refused
  unless explicitly enabled.
- More transports: serial (USB and Bluetooth COM ports), Bluetooth LE.
- Session recording and replay.

## Installation

**What is described here isn't on crates.io yet**: the version there, `0.1.0`, is empty. Until the next release, take it
from the repository:

```toml
[dependencies]
obdii = { git = "https://github.com/aL0NEW0LF/car-scanner" }
```

API documentation: <https://docs.rs/obdii>.

## Safety

Use it while parked. `Elm327` sends whatever it is given, also commands that change something in the car, such as
`04`, which clears the fault codes: ask the user first. The client will refuse such requests unless they are
explicitly enabled.

## License

[Apache License 2.0](LICENSE).
