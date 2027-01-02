# CLAUDE.md: the desktop app and the Rust library

Adds to the root [CLAUDE.md](../../CLAUDE.md), whose conventions apply here too. Paths are from the root of the
repository unless they start with `src/` or `packaging/`. Run the commands from the root.

## What this is

A desktop OBD-II scanner (Windows, Linux, macOS) for ELM327-compatible adapters, and the Rust
library it is built on. It is the desktop sibling of the Android app and Kotlin library:

- `libs/obdii-rust/`: the library, crate **`obdii`**, published to crates.io on its own (tags `obdii-vX.Y.Z`).
  A port of the Kotlin library (`libs/obd-kotlin/core`): same layering, behaviour, write guard and
  session log format, so logs from either side can replay as tests on the other.
- `apps/desktop/`: the desktop app, crate `car-scanner` (`publish = false`), GPUI through `gpui-kit` 0.13.
  To be released with the Android app, in one GitHub release (tag `app-vX.Y.Z`); not yet. Features follow the Android app
  (Connect, Live, Codes, Trips, Console) plus in-app updates.

## Commands

```shell
cargo run                                                # the app
cargo test --workspace                                   # what CI runs, with:
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test -p obdii                                      # library only (fast, no GPUI)
cargo test -p obdii <name>                               # tests whose name contains <name>
cargo run -p obdii --example check_car -- demo           # all it can read; a COM port or IP:port for a real car
cargo test -p obdii --features bluetooth-le              # with Bluetooth LE, which is off by default
cargo test -p obdii --features signal-sets               # with OBDb signal sets, which are off by default
cargo +1.85 check -p obdii                               # library MSRV (CI job "obdii library")
RUSTDOCFLAGS="-D warnings" cargo doc -p obdii --no-deps  # docs.rs docs, warnings as errors
cargo publish -p obdii --dry-run                         # package check (CI runs it)
```

The app toolchain is pinned in `rust-toolchain.toml`. Linux needs `apps/desktop/scripts/install-linux-deps.sh`.

## Boundaries

- **`libs/obdii-rust/` must never depend on `apps/`, GPUI or UI crates.** CI fails if `cargo tree -p obdii`
  shows `car-scanner` or `gpui`. It keeps its own `LICENSE` and `README.md` (shipped in the crate).
- `obdii` has `rust-version = "1.85"` (older than the app toolchain): no newer language/std
  features there. Raising it means updating `OBD_MSRV` in `desktop-ci.yml` too.
- `missing_docs` is on and `unsafe_code` forbidden in `obdii`; every public item needs rustdoc.
- Before 1.0, breaking API changes need a minor bump at release; `cargo-semver-checks` enforces
  it in `obdii-release.yml`. Avoid breaking changes unless agreed.
- Keep library dependencies few and light (`async-io`, `async-lock` and `futures-io`, which GPUI
  brings anyway, and `serial2`). Bluetooth LE is the feature `bluetooth-le`, off by default, as `btleplug` brings Tokio
  and needs Rust 1.88 (`OBD_BLE_MSRV` in `desktop-ci.yml`), and D-Bus headers on Linux. `serde_json` comes with the feature
  `signal-sets`, off by default too. **Code of a feature isn't compiled without `--features`**: run clippy and the tests
  of `obdii` with and without both.
- The library's API is **async and works with any runtime**: never use Tokio's types in it, as GPUI doesn't run on
  Tokio. `obdii::blocking` wraps it for programs without async code: every public async function gets its wrapper
  there, a line or two each. Logic and its tests belong in the async part.
- The app depends on `obdii` by path, so app releases don't need library releases.

## Library (`obdii`)

Ported bottom up from `libs/obd-kotlin/core`, file by file under the same names, so read the Kotlin file first. Done:
`Elm327.kt`, `ObdTransport.kt`, `WifiConnector.kt`, `FrameParser.kt`, `AdapterSetup.kt`, `Pids.kt` (`pid.rs`),
`ObdOptions.kt`, the simulator (`libs/obd-kotlin/simulator`) as the module `simulator`, and of `ObdClient.kt` and
`EveryEcu.kt` (`client.rs`, `ecus.rs`) connecting, live values, reading and clearing fault codes (`client/trouble_codes.rs`), freeze frame,
readiness, requests and the write guard; `Readiness.kt`, `DtcDescriptions.kt` (`dtc.rs`), `ModuleAddressing.kt`
(`module_address.rs`), `DiagnosticModule.kt` (`module.rs`, `uds_codes.rs`, `identification.rs`), `ModuleScan.kt`
(`client/module_scan.rs`), `AdapterIdentity.kt` (`client/adapter_identity.rs`), `MonitorTests.kt` with `MonitorTestNames.kt` (`monitor_tests.rs`,
`client/monitor_tests.rs`), `Transcript.kt`, `RecordingTransport.kt` (`recording.rs`), `ReplayTransport.kt`
(`replay.rs`), and `VinRedaction.kt`, `VinReplies.kt` and `TypedVin.kt` (`transcript/`). The Kotlin tests are the specification: port them with the code.

**The write guard is `guard.rs`, and its rules must stay the same as Kotlin's** (`isWrite`, `isUnknown` and what
`sendRaw` refuses in `ObdClient.kt`, `requireNoHiddenWrite` and `flowControlFor` in `ModuleAddressing.kt`): when one side
changes, change the other, with the tests. Everything that `ObdClient` sends for a caller goes through it, and what
changes something in the car needs `ObdOptions::allow_writes`. A way around it is a security issue (`SECURITY.md`).

What differs on purpose:

- Kotlin finishes a cancelled exchange in `NonCancellable`. A Rust future can be dropped wherever it waits, so `Link`
  keeps how far a command got, and the next command first reads the rest. **Whatever the next command has to know
  must be in `Link` before each `await`**; `futures_dropped_at_random_never_shift_a_reply` watches over that.
- A simulated transport has its own clock (`ObdTransport::now` and `poll_time`), so tests with timeouts of seconds
  take none.
- The simulated cars must stay the same as Kotlin's, to the byte: when one changes, change the other. `SimulatedTime`
  takes the place of the `clock` parameter.
- There is no `client.elm`: Kotlin's driver behind the guard has no use here that `send_raw` doesn't cover. `Elm327`
  without a client is the bare adapter, without a guard, as in Kotlin.
- `Pointer` (`client/target.rs`) knows where the adapter sends requests and which settings must be taken back. As with
  `Link`, **it must be up to date before each `await`**: a setting counts as made before it is sent, and as taken back
  only once the adapter confirmed it. Otherwise a dropped future could send the next request to the wrong module.
- **A clear is sent once**, also when its future is dropped or its answers are lost: never put it through
  `ask_every_ecu`, which asks again.
- A fault code is a type, `Dtc`, which knows its description and system. The texts are Kotlin's: when one changes, change
  the other. `pending_known` isn't stored, it follows from `missing`, and a refusal's code is in `MissingReason`.
- A module scan checks that the car's bus can carry every address before it sends anything; Kotlin notices it on the way.
  On 29-bit CAN, `obd_modules` also has the ECUs that first answered after `connect`. The wait after a refusal goes
  through the driver (`Elm327::next_reply`), so that it runs on the transport's clock.
- A replay that doesn't match is `ObdError::ReplayMismatch`, not a panic. `ObdError::is_fatal` keeps the client's
  fallbacks from hiding it, and it stays: everything sent later fails too.
- What was recorded is read through a handle (`Recording`, `ReplayProgress`), as the client owns the transport.
- `Debug` of `AdapterInfo` masks the VIN, and that of `ModuleIdentification` the serial number.
- `SerialTransport` (`serial.rs`) has no Kotlin counterpart: on a computer, Bluetooth Classic is a serial port. Its calls
  block, so two threads do them (`serial/threads.rs`). They can outlive the transport for a moment, and Linux and macOS
  let two readers open one port: `IN_USE` keeps a new connection from losing its first reply to the last one's thread.
- `BleTransport` (`bluetooth_le.rs`) is `BleConnector.kt`, `BleProfile.kt` and `BleScanner.kt` of `libs/obd-kotlin/android`.
  `btleplug` only works inside Tokio, so all of it runs in one thread with a runtime of its own, and nothing of both is
  in the API. That thread and those of the serial port hand over bytes through `handover.rs`. Whatever needs the system
  is behind the traits in `bluetooth_le/radio.rs`, so the tests have a radio that does what they say; `SystemRadio` itself
  can only be tried by hand. Characteristics come sorted by UUID here, not in the order of the device as on Android.
- `signal_sets` is `obd-signalsets`, as a feature and not as a crate, which would need releases of its own. It is
  stricter: a number in quotes makes a command malformed (no OBDb file has one), and so does a negative `bix` or `len`. A
  command that can't be sent is `InvalidCommand`, and leaving the session may fail in any way once the values are read.
  A file is downloaded, so **it must never get anything but a harmless read sent**: `SignalCommand::address` decides, and
  `tests/harmless_reads.rs` tries thousands of odd files. Rules that change there change in Kotlin too.
- `libs/obdii-rust/tests/obdb` has replies of real cars from the OBDb, licensed CC BY-SA 4.0: a copy of Kotlin's excerpt,
  with its attribution README. Never ship OBDb data: `include` in `Cargo.toml` keeps it out of the package.
- `examples/check_car.rs` is for real cars and **must stay read-only**: no `allow_writes`, no clear, no session.
- Nothing panics on what an adapter sends: a reply that can't be read is reported as damaged.

## Layout (app)

The pages so far are Connection, Live values, Fault codes, Trips, Console and Settings. The look is T3 Code's (github.com/pingdotgg/t3code), made with the
components of `gpui-kit`: use one of those before writing one, and `ui/parts.rs` before new markup.

- `src/main.rs`: DPI setup, then application and window only.
- `src/window.rs`: window options; `enable_per_monitor_dpi()` must run before any window opens.
- `src/actions.rs`: global key bindings (Ctrl+Q quits, Ctrl+B hides the sidebar, Ctrl+, opens the settings). `KeyBinding` doesn't accept `secondary-`.
- `src/theme.rs`: the font Inter and the themes of `assets/themes/car-scanner.json`; the user decides between light
  and dark, or leaves it to the system. Take colours from `cx.theme()`, never literal ones.
- `src/assets.rs`: the icons. One that isn't in the kit's default set must be listed there, or it stays invisible.
- `src/settings.rs` (`SettingsPrefs.kt`, `DashboardPrefs.kt`): what the user chose, a GPUI global: read it with
  `Settings::of(cx)`, change it with `Settings::change`, which writes the file and draws the windows again. The keys in the
  file (`Choice::key`, `LiveValue::key`) must not change, or users lose what they chose. The values that are hidden are
  kept, not those shown, so that new ones show. Without `Settings::load` nothing is written: tests must never touch the
  user's settings. `src/folders.rs` says where the app's files are. The pages are `src/ui/settings.rs` and the dialog
  `src/ui/choose_values.rs`.
- `src/units.rs` (`Units.kt`, pure): **everything stays metric inside and in the trip files**, and is converted only when it is
  shown, with `Settings::of(cx).units`. Use it for any new value with a unit.
- `src/scanner.rs`: `Scanner`, the only state and the only one that talks to the adapter, like Android's `CarScanner`;
  pages observe it. Dropping a task is how a connection attempt or the polling ends. It polls only while the
  Live values page is open or a trip is recorded, and each round asks `values_to_read` again: those shown on that page,
  and those that the trip records, which are the ones shown when it started. Its client has `allow_writes`, for clearing the fault codes and for what is typed on the
  Console: **anything that changes the car needs a question of its own first.** When the connection drops, it opens the same adapter again with a
  new client and the whole handshake (`AdapterLink.kt`). Meanwhile the connection is `Reconnecting`: `car()` is the car
  that can be asked for something, `shown_car()` also the one that the app tries to get back to. What is true of one car
  only must be dropped in `reconnected` if it is another one. What the adapter is isn't asked again.
- `src/reconnect.rs` (when it tries again, and what it says meanwhile) and `src/known_car.rs` (`KnownCar.kt`: whether it is
  the same car, which is only denied on proof) are pure and unit-tested. The VIN stays in memory.
- `src/codes.rs` (`DtcActions.kt`) reads and clears the fault codes, `src/codes/texts.rs` has what the page says about
  them (`MissingAnswers.kt`, `FreezeFrameValues.kt`, `DtcScreen.kt`); tests go through the scanner. The question whether
  to clear is `FaultCodes::asking`, in the scanner and not in the dialog, which only follows it: it ends with the
  connection, and `clear_codes` without it sends nothing. The Enter key doesn't answer it. What is known about a clear
  is kept in `Work::Clearing`, so that whatever ends the connection can say it. The codes stay after the connection, and
  for the next one only if the VIN is the same.
- `src/monitor_tests.rs` (`MonitorTestList.kt`, `MonitorTestsReader.kt`): the detailed test results (mode 06) in order and
  in words. They are `FaultCodes::tests`, so what ends the codes ends them too, and **whatever may have cleared the codes
  must `forget` them**. Their read is a task of its own, `Scanner::testing`, which takes dozens of requests.
- `src/console.rs` (`ConsoleActions.kt`) has what was typed and answered, `src/scanner/console.rs` sends it, and
  `src/ui/console.rs` is the page. What `is_write` says changes the car, or `is_unknown` can't tell, is only sent once
  confirmed: the question is `Console::asking`, in the scanner like the one for clearing, and with the same rules. Nothing
  is sent again by itself. What was said stays after the connection, until the next one that the user makes, or another car.
- `src/console/settings.rs` (`ConsoleSettings.kt`): the settings typed before (`ATSH7E1`), which say in the question where
  a request goes. They end with the connection, so the first request after a reconnection is held back. `KINDS` must match
  `SETTINGS` of the library's `client/target.rs`; a test compares them by what is sent.
- `src/console/clearing.rs` (`ClearingCommand.kt`): which typed commands clear fault codes, however they are written, and
  what the reply says about it. After one that worked or may have, `FaultCodes::cleared_by_command` drops what was read
  before and says why, also for a read that is still going on.
- `src/trips.rs` and `src/trips/` (`TripCsv.kt`, `CsvReader.kt`, `TripRecorder.kt`, `TripStore.kt`): the files, what is known
  about them and what the page says; `src/scanner/recording.rs` does the recording. **The columns are the Android app's**:
  files are recognised by them, so a change to a name or unit breaks older ones on both sides. Each row is written at once
  and in the background, never the whole trip kept in memory. A trip without rows deletes its file. It ends with the
  connection, in another car, or after `SILENCE_LIMIT` without an answer (`src/silence.rs`, `CarSilence.kt`), and every such
  end goes through `end_recording`. In tests each `TripStore` has a temporary folder: they must never touch the user's trips.
- `src/trips/reader.rs` and `src/trips/series.rs` (`TripReader.kt`, `SeriesBuilder.kt`) read a trip for its viewer in one go,
  whatever its columns, and keep at most a few thousand points per value, with the peaks and the gaps: **never load a whole
  trip into memory**. The viewer, `src/ui/trip_view.rs`, belongs to the Trips page and not to the scanner: it has nothing to
  do with the connection. Unlike Android's, it shows all charts at once, and the moment under the mouse in all of them.
- `src/fake_link.rs` (tests only): an adapter in a simulated car whose replies get lost, or whose connection drops at a
  given command. `Faults::connect` puts it in the place of `Adapter::open`, for reconnections too.
- `src/adapter.rs` (which adapters, and opening them), `src/failure.rs` (why it failed, in the user's words; the texts are
  those of Android's `FailureReasons.kt`), `src/live.rs` (which values, readings, two minutes of history; the order is
  that of Android's `DASHBOARD_PIDS`), `src/chart_math.rs`: pure and unit-tested.
- `src/ui/mod.rs`: `Workspace`, the sidebar and the header, which is the title bar too. What is at its right must leave
  room for the window buttons in the smallest window (560 x 420). A control in it needs a parent with `occlude()`, or
  Windows drags the window instead of clicking it; clicks in headless tests and posted ones don't show that.
  `notices()` is what stands above every page: that the app reconnects, that the car may be another one, and what became
  of a trip.
- `src/words.rs`: what the app says, in the user's language. **Every text that is shown is made with `t!`, or `tn!` if it
  depends on a number, and stays a `Text`** until it is shown: then the screen and the state change with the language.
  The English in the code is the key of `assets/languages/fr.json`, so a text that changes needs its key changed there;
  the tests in `src/words/tests.rs` find what is missing or left over. The library's English (names of values, self-tests,
  refusals…) goes through `Text::known`, what is typed or read through `Text::raw`. Never build a sentence with `format!`.
  Descriptions of fault codes, the replies on the Console and the trip files stay English, as on Android, whose French
  texts (`values-fr`) are used wherever the app says the same: when one side changes, look at the other.
  French is longer: `another_language_shows_at_once` checks that the controls fit into the smallest window.
- Arabic isn't there yet. The kit has a layout direction for it (`gpui_kit::base::LayoutDirection`), which its components
  follow, and which `main.rs` keeps at left to right: it would otherwise come from the computer's language. Lines that
  wrap are still in the wrong order, as GPUI breaks them after it has put the words in the order of the screen.

The time comes from `cx.background_executor().now()`, not `Instant::now()`, so that tests can move it on. Demo adapters
have their own clock in tests (`adapter.rs`), so connecting takes none.

## CI/CD

- `desktop-ci.yml`: fmt; clippy + tests on windows/ubuntu/macos; `obdii` job (independence, MSRV, docs,
  package dry-run); licenses job (cargo-about with `about.toml`/`about.hbs` in `apps/desktop/`: fails on a license not
  accepted, uploads `THIRD_PARTY_LICENSES.html` as artifact `third-party-licenses`).
  `workflow_call`ed by `desktop-build.yml` (which reuses that artifact) and `obdii-release.yml`. Runs only
  for changes to the Rust side.
- `desktop-build.yml` (called or by hand): builds six targets (Windows/Linux x64+Arm, macOS Arm+Intel) and
  uploads, without publishing, one archive per target holding a `car-scanner-<version>-<target>/` folder (app,
  LICENSE, README.md, THIRD_PARTY_LICENSES.html): Windows `.zip` with `car-scanner.exe`, macOS
  `.zip` (ditto) with `Car Scanner.app`, Linux `.tar.gz` with `car-scanner`. That layout is a
  contract with the planned in-app updater (latest release → asset for the target triple → verify
  SHA256SUMS → replace the exe / .app / binary): don't rename assets. What is left to do to
  join the app release is in `CONTRIBUTING.md` ("Desktop builds"). Artifacts named `release-*` are the archives.
- Signing, both off until configured (CONTRIBUTING.md): Windows through SignPath Foundation
  (repository variable `SIGNPATH_PROJECT_SLUG` switches it on; manual approval per request);
  macOS ad-hoc by default, Developer ID + notarization when `APPLE_SIGNING_IDENTITY` is set
  (`packaging/macos/sign.sh`). Packaging: `packaging/macos/{Info.plist,bundle.sh}` (bundle id
  `io.github.al0new0lf.carscanner`, never change it), `packaging/windows/app.rc.in` compiled by
  `build.rs` (product name `Car Scanner` is checked by SignPath: keep it).
- `obdii-release.yml` (tag `obdii-vX.Y.Z` = `version` in `libs/obdii-rust/Cargo.toml`): semver check, publishes to
  crates.io via trusted publishing (environment `crates-io`), then a GitHub Release with
  `--latest=false` so the latest release always stays the app's. Skips publishing a version
  crates.io already has (re-runnable). Published versions are immutable.

## Conventions

- Add tests for behaviour changes; protocol behaviour is tested against the simulator. When fixing
  a clone-adapter quirk, add a test with the adapter's actual reply. UI interactions are tested
  headless with gpui-kit's `test-support` feature.
- In test modules of files that do `use gpui_kit::*;`, don't `use super::*;`: GPUI's `test` macro
  shadows `#[test]` and gives a misleading "recursion limit" error. Import names explicitly.
- Keep the `[profile.dev.package]` opt-level overrides for GPUI crates in the root `Cargo.toml`.
- Keep `Cargo.lock` committed; update one crate at a time and run `cargo test --workspace` after
  (the `test-support` feature only resolves with versions aligned to gpui-kit's lockfile).
- **Write guard:** state-changing requests (clear codes, mode 08, UDS writes/routines/resets/
  security access, unsafe AT commands, raw requests that do so) are refused by the library unless
  writes are explicitly enabled, and the app asks the user before them. Bypasses are security
  issues (`SECURITY.md`).
- Network: the app sends nothing unless the user asks, except the update check, which must have a
  setting to turn it off (a SignPath Foundation condition; README § Privacy). Any new network
  transfer needs the same: documented and switchable.
- New dependencies must have a license accepted in `about.toml` (no GPL family).
- Commit scopes: `desktop` (the app) and `obdii` (the library).
