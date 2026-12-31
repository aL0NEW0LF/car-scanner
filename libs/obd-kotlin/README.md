# OBD library for ELM327 adapters (Kotlin)

> Work in progress, `0.10.0` (see [Installation](#installation)). Tested against the built-in simulator;
> real-car testing is next. Maven group and package: `io.github.al0new0lf.obd`.

A Kotlin library for talking to cars through ELM327-compatible OBD-II adapters (Bluetooth, Wi-Fi,
USB), built for coroutines and for the quirks of cheap clone adapters.

| Module | What it contains |
|---|---|
| `obd-core` | ELM327 driver, `ObdClient`, reply parser, PID / fault code / readiness / freeze frame decoding, session recording and replay, `WifiConnector` (Wi-Fi adapters, JVM). Kotlin Multiplatform (JVM target today; no `java.*` in common code). |
| `obd-android` | Android transports: `BluetoothConnector` (Bluetooth Classic, SPP) and `BleConnector` + `BleScanner` (Bluetooth LE). |
| `obd-simulator` | `SimulatedElm327`: an in-process ELM327 + petrol engine ECU, to develop and test without a car. Gearbox, ABS, airbag, body and instrument cluster modules answer UDS read requests (session, tester present, identification, fault codes; the engine and gearbox also a few values from the OBDb's Seat-Ibiza definitions) and clearing, once addressed with `AT SH` (and `AT CRA` outside 7E8-7EF); `DemoScenario.moduleAddresses` lists them. With `DemoScenario.GEARBOX_FAULT`, the gearbox answers OBD-II requests too, and it is the one that turned on the check-engine light. `SimulatedAdapter` picks the adapter: ELM327, STN chip, or a clone that refuses some commands or goes silent on them. |
| `obd-signalsets` | Reads manufacturer-specific values (odometer, oil temperature, gearbox data…) described by [OBDb](https://github.com/OBDb) signal sets: parses the files, picks the commands for a model year, sends them to the right module and decodes the replies. Contains no OBDb data. |

## Installation

Releases are published to a Maven repository on GitHub Pages, not to Maven Central (only `0.2.0` is
on Central). Add the repository, restricted to the library's group so Gradle doesn't look there for
anything else:

```kotlin
// settings.gradle.kts
dependencyResolutionManagement {
    repositories {
        google()
        mavenCentral()
        maven("https://obd.fakhreeddine.dev/maven") {
            content { includeGroup("io.github.al0new0lf.obd") }
        }
    }
}
```

```kotlin
// build.gradle.kts
dependencies {
    implementation("io.github.al0new0lf.obd:obd-core:0.10.0")
    implementation("io.github.al0new0lf.obd:obd-android:0.10.0")     // Android Bluetooth transports
    implementation("io.github.al0new0lf.obd:obd-signalsets:0.10.0")  // OBDb signal sets
    testImplementation("io.github.al0new0lf.obd:obd-simulator:0.10.0")
}
```

The repository's older address, `https://al0new0lf.github.io/obd-kotlin/maven`, still works.

The artifacts are signed with the maintainer's GPG key (`.asc` files next to each artifact).

## Quick start

```kotlin
val transport = BluetoothConnector(bluetoothAdapter).connect("00:1D:A5:68:98:8B")
// or, Wi-Fi:         val transport = WifiConnector().connect()  // 192.168.0.10:35000
// or, without a car: val transport = SimulatedElm327(DemoScenario.IBIZA_RUNNING)

ObdClient(transport).use { client ->
    val info = client.connect { step -> println(step) }  // "Resetting adapter…", …
    println("${info.adapterVersion}, ${info.protocol}, VIN ${info.vin}")

    val rpm = client.readPid(0x0C)                        // PidValue(name = "Engine speed", text = "812", unit = "rpm")
    val live = client.readPids(listOf(0x0C, 0x0D, 0x05)) // one request on CAN (up to 6 PIDs): much faster
    val codes = client.readTroubleCodes()                 // stored, pending, permanent
    val readiness = client.readReadiness()                // emissions monitors, MIL
    val tests = client.readMonitorTests()                 // self-test results with their limits (mode 06)
    val frame = client.readFreezeFrame()                  // engine values when the fault was set
    val volts = client.readBatteryVoltage()               // 14.1, measured by the adapter (also works before connect())
    codes.stored.forEach { println(DtcDescriptions.describe(it)) }
}
```

#### When the car or an ECU doesn't answer

A car that doesn't answer isn't reported as a car without codes: `readTroubleCodes()` throws
`NoDataException` (e.g. the ignition was turned off), or `NegativeResponseException` if the car refuses,
unless its own count (PID 01) says that there are none. An adapter error or a timeout there throws too.
Once the stored codes are read, they aren't lost to a later failure other than a dropped connection: if
the pending codes couldn't be read, for whatever reason, `codes.pendingKnown` is false; if the permanent
ones couldn't, `codes.permanent` is null (most often because the car doesn't support them).

In a car with several ECUs, "no codes" from one says nothing about another whose answer got lost, was cut short or
was a refusal. The client asks once more, and if the answer still doesn't come, says so instead of giving a clean
result: check `codes.missing` (or `codes.storedKnown`), `readiness.missing` and `frame.missing` before telling a user
that there is nothing. Each `MissingAnswer` has the ECU's address, the service and the reason. ECUs that don't have
a service, or count no stored codes (PID 01), aren't missing. `clearTroubleCodes()` throws
`IncompleteClearException` if only some of the ECUs confirmed it. Only `NegativeResponseException` means that the
car refused: after a `NoDataException`, an adapter error, a timeout or a lost connection, the codes may have been
cleared with only the answer lost, so read them again instead of telling a user that nothing happened.

#### Self-test results

`readMonitorTests()` returns null for a car that doesn't report its test results, and for any car
before CAN, where the layout was up to the car maker. Each `MonitorTest` has a `status` (`Passed`,
`Failed`, `NotRun`, `NoLimits`) that compares the car's raw numbers; its KDoc says what that can't tell.
`tests.unread` lists the monitors that couldn't be read.

### Wi-Fi adapters

Wi-Fi ELM327 adapters create their own access point and listen on TCP, nearly always at
`192.168.0.10:35000` (the defaults of `connect()`). Join the adapter's network, then:

```kotlin
val transport = WifiConnector().connect()                  // or connect("192.168.1.10", 23)
ObdClient(transport).use { client -> /* same as above */ }
```

`WifiConnector` is in `obd-core` (JVM), so it also works on desktop, e.g. against an ELM327
emulator. On Android the app needs the `INTERNET` permission. If it targets Android 17 (API 37) or
later, it also needs `ACCESS_LOCAL_NETWORK` there, a runtime permission the user has to grant:
without it, `connect()` times out as if the adapter were off.

The adapter's network has no internet access, so Android may route the connection over mobile data
instead: bind it to the Wi-Fi network with `WifiConnector(socketFactory = network.socketFactory)`,
where `network` comes from a `NetworkRequest` with `TRANSPORT_WIFI`.

### Bluetooth LE adapters

Some adapters (Vgate iCar Pro BLE, Veepeak BLE+, OBDLink CX, many "BLE 4.0" clones) don't use
Bluetooth Classic, and needn't be paired in Android settings first. Find them with a scan, then connect:

```kotlin
// Needs BLUETOOTH_SCAN for scanning and BLUETOOTH_CONNECT for connecting (Android 12+).
val device = BleScanner(context).scan()
    .first { it.name?.contains("OBD", ignoreCase = true) == true }
val transport = BleConnector(context).connect(device.address)
ObdClient(transport).use { client -> /* same as above */ }
```

`BleConnector` knows the GATT layouts used by common adapters (`BleProfile.KNOWN`: FFF0, FFE0 /
HM-10, the Vgate/OBDLink 128-bit service, 18F0). For anything else it picks a characteristic that
can notify and write. Pass your own `BleProfile` list for adapters it doesn't recognise. Writes are
sent in 20-byte chunks, so the default ATT MTU is enough.

A few adapters, such as the OBDLink CX, only talk to a paired phone. Android then asks the user to pair during
the first `connect`, which waits for the answer, up to 40 seconds. If the user refuses, it throws an `IOException`.

### What the adapter can do

Clones often claim a version whose commands they don't have. `identifyAdapter` asks the adapter itself, with
6 or 7 short commands that only read or turn off what is off already:

```kotlin
val adapter = client.identifyAdapter()   // once, after connect()
println("${adapter.family} ${adapter.firmware} ${adapter.description}")  // "STN STN2232 v5.10.3 OBDLink MX+ r3.2.1"
if (adapter.supports(AdapterCapability.CUSTOM_FLOW_CONTROL) == false) {
    // Modules whose two addresses aren't 8 apart may lose replies longer than one frame.
}
```

`supports` is null when the adapter didn't give a clear answer. `AdapterFamily.CLONE` needs evidence: a version
that never existed, or a command missing that the claimed version has. Serial numbers are not asked for.

### Other modules (UDS)

Beyond the OBD-II engine data, a car's other modules (gearbox, ABS, airbag, body…) can be read
with UDS (ISO 14229-1) on CAN, if you know their addresses:

```kotlin
val abs = client.module(ModuleAddress(0x760, 0x768))   // request ID / reply ID
val id = abs.readIdentification()      // system name, part number, software and hardware numbers, serial
val codes = abs.readFaultCodes()       // UdsTroubleCode("C0035", failureType = 0, status = DtcStatus(0x28))
                                       // readFaultCodes(0xFF) adds those whose test hasn't run yet
abs.startSession(UdsSession.EXTENDED)  // keep it there with abs.testerPresent()
val raw = abs.readIdentifier(0xF187)   // any data identifier; abs.request(...) for anything else
abs.clearFaultCodes()                  // needs ObdOptions(allowWrites = true)
```

#### Module addresses

How modules are addressed depends on the make:

```kotlin
ModuleAddress(0x760, 0x768)              // 11-bit CAN IDs
ModuleAddress.normalFixed(0x28)          // 29-bit CAN, ISO 15765-4's IDs: 18DA28F1 / 18DAF128
ModuleAddress(0x17FC007B, 0x17FE007B)    // 29-bit CAN, a manufacturer's own IDs
ModuleAddress(0x6F1, 0x612, 0x12)        // 11-bit CAN, with the module's address in the first data byte (BMW, MINI)
```

A car's OBD connector carries one kind of ID, 11-bit or 29-bit: `client.canReach(address)` says whether requests
to an address can be sent, and those that can't throw `IllegalStateException`. The last kind needs `AT CEA`. An
adapter without it gets no request at all, and the caller an `UnsupportedAddressException`. Addresses 01 to 07
there are for replies of up to 6 bytes: asking for the rest of a longer one could change something in modules that
use no such addresses, so it throws `LongReplyException`. None of the last three kinds has been tried on a real car
yet; replies recorded by OBDb contributors decode correctly.

#### Scanning for modules

To find out which modules answer, scan a list of address pairs. By default only those of emission-related
ECUs are tried (`client.obdModules`): on 11-bit CAN the 8 pairs ISO 15765-4 reserves for them (7E0 / 7E8 to
7E7 / 7EF), on 29-bit CAN the ECUs that answered in `connect()`. Other modules need
their manufacturer's addresses. Only the given addresses are contacted, and the scan only reads:

```kotlin
val found = client.scanModules(ModuleAddress.OBD_ECUS + ModuleAddress(0x760, 0x768)) { checked, total -> }
found.forEach { println("${it.address} ${it.identification?.systemName}: ${it.faultCodes?.map { c -> c.code }}") }
```

Where `faultCodes` is null, `faultCodesError` says why, and `faultCodesReadFailed` whether a read failed that should
have worked (a timeout, a reply cut short, "busy"), so there may be codes. If it is false, the module doesn't report
them this way, as many engines don't.

#### When nothing answers

An address that doesn't answer is asked twice. To know why it was left out, use
`scanModulesWithReport`: its `unanswered` list has the error of each attempt, so `NO DATA` (nothing
replied) can be told from a timeout (the adapter didn't finish its reply) or a bus error. `NO DATA`
doesn't prove the module is missing: it may use another address or sit behind a gateway.

In the same way, when `connect()` gets no answer from the car, `EcuNotRespondingException.attempts`
lists each protocol tried and its error, such as `BUS INIT: ...ERROR`. An adapter that doesn't answer
at all is an `ObdTimeoutException` instead, after about 18 seconds.

#### Together with live data

Module requests can run while live data is polled: the client points the adapter at the module
(`AT SH`, `AT CRA`, and custom flow control for address pairs that aren't the standard's) and back at all
ECUs (7DF or 18DB33F1) for OBD-II requests, holding the adapter until each request is answered. Module addresses
are manufacturer-specific; `ModuleAddress.ENGINE` (7E0 / 7E8, 11-bit CAN) is the only standard one.
`readIdentification` leaves out the VIN on purpose. Adapters older than ELM327 v2.1 don't wait for
modules that answer "response pending", so slow modules may give `NO DATA` on them.

### Manufacturer data (OBDb signal sets)

Beyond standard OBD-II, the [OBDb](https://github.com/OBDb) documents what each make and model's
modules report: the real odometer, oil temperature, gearbox values and more. Each car has a
repository whose `signalsets/v3/default.json` (and files for particular model years) lists the
requests and how to decode their replies. `obd-signalsets` reads those files; it doesn't ship or
download any, so where an app gets them from is up to it:

```kotlin
val signalSet = SignalSet.parse(json)            // e.g. OBDb/Seat-Ibiza signalsets/v3/default.json
for (command in signalSet.commandsFor(modelYear = 2012)) {
    val address = command.address ?: continue    // can't be sent: K-line, or the file doesn't say where to
    if (!client.canReach(address)) continue      // for cars with another kind of CAN
    val values = client.readSignals(command)     // module request, e.g. 714 / 77E 22 22 03
    values.forEach { println("${it.signal.name}: ${it.text} ${it.signal.unitSymbol}") }  // "Odometer: 15501 km"
}
```

#### What is decoded and sent

Decoding follows the OBDb's rules (bit offset and length, byte order, sign, scaling, limits, values
marked unavailable, named states) and is checked against replies recorded by OBDb contributors. Only
read services are sent (01, 21 and 22); a command that needs a diagnostic session gets it first. A file
can't do more than read, even with `allowWrites = true`: the only sessions are those known to be for
reading (01, 03, 81, 92, C0, and 00 to end one), and a command that names another, such as the
programming one, has no `address`. The VIN identifier (22 F190) is never read this way.
`SignalCommand.refreshSeconds` says how often a value is worth reading again, and
`SignalCommand.debug` marks values the OBDb contributors are still verifying.

#### License of the data

OBDb data is licensed [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/) by the OBDb
contributors. An app that uses it must credit the OBDb, for example on its licenses screen
("Vehicle signal definitions from the OBDb (https://github.com/OBDb), by OBDb contributors, licensed
under CC BY-SA 4.0"), and the OBDb maintainers ask to be told before a product using their data
launches: see https://github.com/OBDb.

### Recording and replaying sessions

`RecordingTransport` wraps any transport and logs every byte sent and received, with timings.
The resulting `Transcript` saves as readable text. Attach it to an adapter report, or replay it with
`ReplayTransport` to turn a real-car session into a test that needs no car:

```kotlin
val recorder = RecordingTransport(transport)
ObdClient(recorder).use { client -> client.connect(); client.readTroubleCodes() }
File("ibiza-2012.txt").writeText(recorder.transcript().withVinRedacted().encode())

// For hours of polling: the first 10 000 events and the last 40 000.
val long = RecordingTransport(transport, TimeSource.Monotonic, maxEvents = 50_000, latestEvents = 40_000)

// Later, in a test:
val replay = ReplayTransport(Transcript.parse(File("ibiza-2012.txt").readText()))
ObdClient(replay).use { client ->
    assertEquals("ISO 15765-4 (CAN 11/500)", client.connect().protocol)
    assertEquals(listOf("P0301"), client.readTroubleCodes().stored)
}
```

```text
obd-transcript 1
# TX: sent to the adapter. RX: received from it. Times in ms from the start.
  0 TX "ATZ\r"
602 RX "ATZ\r\rELM327 v2.1\r\r>"
609 TX "ATE0\r"
621 RX "ATE0\rOK\r\r>"
```

#### How strict a replay is

Replay is strict: the client must send exactly the recorded requests in order, or it throws
`TranscriptMismatchException` (not an `ObdException`, so no fallback hides it). A replay can stop
early: replaying only `connect()` from a longer session is fine. Each reply is readable as soon as
the request before it is written. The space that the driver sends to interrupt a busy adapter after a
timeout is ignored if the recording doesn't have it, as in recordings of older versions; so are the
extra commands that `connect()` sends when it isn't sure that the adapter was reset. Pass
`useRecordedTiming = true` to keep the recorded delays, e.g. to reproduce a timeout; in `runTest` they
run in virtual time.

## What it does differently

- **Cancellation-safe.** Once a request is on the wire, its reply is always read to the `>` prompt,
  even if the caller is cancelled (e.g. a screen closes). Otherwise every later reply is shifted by
  one: the classic "my RPM shows the coolant temperature" bug. Nothing more is sent for that caller. After
  a timeout, an adapter that is still busy is interrupted first, because it would cut the next command
  short. `connect()` doesn't count on a quiet adapter either: it may still be at work for a connection that
  was cancelled or lost, or be pointed at one module, so its reset is checked and repeated if needed.
  `readPids` gives up after two unfinished replies in a row: it returns the values that came before them, or
  throws `ObdTimeoutException` if there are none.
- **Several ECUs.** Headers are on (`ATH1`), so replies from the engine, gearbox, ABS… are kept apart
  per ECU address, and CAN multi-frame (ISO-TP) messages are reassembled per ECU. Padding bytes and
  "response pending" (`7F xx 78`) replies are handled: the answer that follows is the one that counts. ELM327
  v2.1 and later wait up to 5 seconds for it, each time the ECU asks for more, and so does the client. Older adapters, and maybe clones, stop listening after about
  0.2 seconds: the fault codes are then asked for once more, but a clear is never sent twice. The
  check-engine light, the fault codes and the freeze frame are found whichever ECU has them, and an ECU
  whose answer is missing is reported; live values are the engine's.
- **Clone-friendly.** Tolerates adapters that reject AT commands, send NUL bytes, split replies
  across packets or ignore `ATH1`. Tries CAN 11-bit / 500 kbps first (most cars from about 2008),
  then the automatic search.
- **Locale-independent.** Values are decoded to numbers (`PidValue.value`) and formatted with a `.`
  separator, whatever the phone's language.
- **Read-only by default.** Requests that change the car's state (clearing codes, mode 08, UDS
  writes, routines, resets, security access, authentication, response on
  event, secured requests, GM device control) throw
  `WriteNotAllowedException` unless `ObdOptions(allowWrites = true)`. The raw console (`sendRaw`) and
  the adapter driver (`client.elm`) are guarded the same way, and `client.isWrite("04")` tells an app
  that allows writes when to ask the user first. `client.isUnknown("B001")` says when the library can't tell:
  such requests are sent, so an app with a raw console should ask before them too. Only an `Elm327` you create yourself, without a
  client, has no guard.
  Adapter settings after which a harmless request could change the car are refused too: raw frames,
  several commands per line, and the CAN extended addresses 01 to 07. Address 07 is the high-voltage
  battery of some BMW and Mini models: `client.module` reads its short values, the longer ones take
  `client.elm` and `allowWrites = true`.
- **Low-level access** when you need it: `client.request(0x22, 0xF1, 0x90)` returns each ECU's
  positive reply; `client.elm.send("ATRV")` returns the adapter's raw lines, and also takes settings
  that `sendRaw` refuses because the client relies on them, such as `ATZ` and every change of protocol
  (`ATSP`, `STP`, `STPBR`, `ATIB`). `client.request` and
  requests sent with `sendRaw` go to all ECUs (7DF) after a module request. A header, filter or
  extended address set with `sendRaw("ATSH…")` applies to the requests sent with `sendRaw`, until a
  reconnect: the client sets the defaults back for its other requests.

## Protocol support

| Protocol | Status |
|---|---|
| ISO 15765-4 CAN (11 / 29 bit, 250 / 500 kbps) | Implemented and tested with the simulator |
| ISO 9141-2, ISO 14230-4 KWP, SAE J1850 | Parser implemented and unit-tested; not yet tested on a real car |

## Building

| Command | What it does |
|---|---|
| `./gradlew check` | Unit tests, Android lint, and the public API check of the `obd-*` modules |
| `./gradlew :dokkaGenerate` | API docs for the four modules, in `build/dokka/html` (the latest release's are at <https://obd.fakhreeddine.dev/kotlin/api/>) |
| `./gradlew publishToMavenLocal` | All artifacts, POMs and javadoc jars, into `~/.m2` |
| `./gradlew publishAllPublicationsToGithubPagesRepository` | The release's Maven repository layout, unsigned, into `build/maven-repo` |
| `./gradlew updateKotlinAbi` | Accepts a public API change (rewrites `libs/obd-kotlin/*/api/*.api`) |

### Public API check

Each module's public API is recorded in `libs/obd-kotlin/<module>/api/<module>.api`. `checkKotlinAbi` (run by
`check`) fails when the compiled API no longer matches that file. A removed or changed declaration
breaks users of the library. If the change is intended, run `updateKotlinAbi` and commit the updated
`.api` file with the change; the diff makes API changes visible in review.

`obd-core`, `obd-simulator` and `obd-signalsets` use Kotlin's built-in ABI validation. `obd-android` uses the
standalone binary-compatibility-validator tasks on its release classes, because Kotlin's validation
doesn't see AGP 9's built-in Kotlin compilation yet. Both produce the same file format.

GitHub Actions (`.github/workflows/ci.yml`) runs `check`, builds the sample app and the API docs,
and publishes the library to a local Maven repository, on every push to `main` and on pull requests. The docs and the debug APK are uploaded as artifacts.
Pushing a tag `obd-vX.Y.Z` publishes the four modules to the Maven repository and the API docs on
GitHub Pages (`.github/workflows/release.yml`; see "Releasing" in [CONTRIBUTING.md](../../CONTRIBUTING.md)).

## Privacy

The library never sends anything anywhere. Be careful with logs: the VIN is personal data in the EU.
When reporting adapter problems, please redact your VIN. `Transcript.withVinRedacted()` does this for
transcripts: it finds the VIN the car reported (mode 09, UDS identifier F190 or KWP2000
identification 90) and masks it everywhere except the manufacturer code (`VSSXXXXXXXXXXXXXX`),
keeping the transcript replayable. What is left of an incomplete reply with the VIN is masked too, and so
are a VIN that you sent and the serial numbers of the modules and the adapter.

## Standards

Formulas and encodings follow SAE J1979 / ISO 15031-5 and the ELM327 datasheet. No text or tables
from those documents are copied; fault code descriptions are written in this library's own words.

## License

[Apache License 2.0](LICENSE). The OBDb test data in `signalsets/src/jvmTest/resources/obdb` is
CC BY-SA 4.0 (see the README there).
