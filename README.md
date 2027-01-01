# Car Scanner

An OBD-II scanner for cheap ELM327-compatible adapters: an Android app, a desktop app in the making, and the
open-source libraries they are built on.

> Work in progress. Developed against the built-in simulator; real-car testing is next.

## What's in this repository

| Path | What it is |
|---|---|
| [`libs/obd-kotlin/`](libs/obd-kotlin/) | The Kotlin OBD library: `obd-core` (ELM327 driver, client, decoders, Wi-Fi transport; Kotlin Multiplatform), `obd-android` (Bluetooth Classic and LE transports), `obd-simulator` (an in-process ELM327 + engine ECU) and `obd-signalsets` (manufacturer values from OBDb signal sets). See [libs/obd-kotlin/README.md](libs/obd-kotlin/README.md). |
| [`apps/android/app/`](apps/android/app/) | The Android app (Jetpack Compose, Material 3), a client of the library. |
| [`apps/desktop/`](apps/desktop/) | The desktop app for Windows, Linux and macOS, in Rust. Set up, but without any feature yet. See [its README](apps/desktop/README.md). |
| [`libs/obdii-rust/`](libs/obdii-rust/) | The Rust OBD library, `obdii` on crates.io, that the desktop app is built on. A port of the Kotlin library in progress: so far connecting, live values, reading and clearing fault codes (of single modules too), readiness, requests to modules, USB, Bluetooth and Wi-Fi adapters, recording and replaying sessions, and the simulator. |
| [`website/`](website/) | The website (SvelteKit), <https://obd.fakhreeddine.dev>: the app, the download and the docs. See [its README](website/README.md). |

The libraries are self-contained: they never depend on anything in `apps/`, so each can be split into its
own repository later. The rest of this page is about the Android app and the Kotlin library.

## The Android app

- **Connect**: paired Bluetooth Classic adapters, a scan for Bluetooth LE adapters, Wi-Fi adapters
  (192.168.0.10:35000 by default, editable), and demo adapters backed by the simulator, so you can
  try everything without a car. Every connection's adapter traffic is recorded. "Send diagnostics"
  shares it (VIN masked) with the result, adapter and phone details, through the share sheet or as
  a pre-filled adapter report on GitHub, also after a failed connection. "Save session log" saves
  just the log, which replays as a test with the library's `ReplayTransport`.
  Once connected, it says what kind of adapter it is (an STN chip as in OBDLink, an ELM327, or what looks
  like a clone); the Modules and Car data tabs warn when that adapter lacks something they need.
  If the connection drops, the app reconnects by itself, retrying for up to two minutes; a trip
  being recorded continues in the same file, unless the adapter was moved to another car meanwhile.
- **Live**: a dashboard of live values with round gauges and live charts. Choose and reorder the
  tiles. Up to 8 values from the Car data tab can be there too.
- **Codes**: stored, pending and permanent fault codes, with descriptions; clearing asks for
  confirmation first. On CAN cars that report them, also the detailed self-test results (what the car
  measured, with its limits), which can show a part getting weak before there is a code.
- **Modules**: scans for the car's modules at the standard OBD addresses (engine, often the gearbox) and
  any address pairs you add, and shows what each one says about itself and its fault codes. The ABS, airbag
  and most others have addresses chosen by the car maker, so they are found only if you add theirs.
  Reading only.
- **Check**: a used-car check for buyers: fault codes, self-tests, signs that the codes were cleared
  recently and the codes of the modules that the Modules tab would find, with a verdict and a report to
  share (VIN left out). Both say what wasn't asked, usually the ABS and airbag. If you clear the codes
  afterwards, the check stays, marked as made before that.
- **Car data**: values beyond the OBD standard (oil temperature, gear, battery state…), read with the
  definitions of the [OBDb](https://github.com/OBDb). Pick your car and its definitions are
  downloaded from GitHub; nothing is bundled with the app. Reading only. The pin next to a value the
  car answered puts it on the Live tab, and in the trips recorded from there, unless reading it needs a
  diagnostic session: those aren't switched while driving.
- **Trips**: record a trip in the background (foreground service with a Stop button in the
  notification), look at it later with a chart of each value over the whole trip, and share it as CSV.
  If the car stops answering for five minutes (parked with the engine off, for example), the trip is
  saved and the recording ends by itself, unless it only records the battery voltage, which comes from
  the adapter.
- **Console**: send raw ELM327 / OBD requests (e.g. `010C`). One that changes the car, such as `04`,
  or that the app doesn't know, asks for confirmation first, and says where it goes. If the connection drops, the app says which of
  your settings, such as a module's header (`ATSH7E1`), no longer apply before it sends a request without them.
- **Settings** (the gear in the top bar): language (Android 13 or later), theme and wallpaper
  colours, units (km or miles, °C or °F, kPa, bar or psi), keeping the screen on, the downloaded car
  data and the versions. Trip files stay in metric units whatever you choose.

The app is in English, French and Arabic. It follows the phone's language; from Android 13 on, the
Settings screen, or Android's per-app language setting, can choose another. Fault code descriptions
and the OBDb's value names are in English for now.

Requirements: Android 12 (API 31) or later and an ELM327-compatible adapter, Bluetooth or Wi-Fi (or
a demo adapter).

### Installing

<!-- Not /releases/latest: that can be a release of the library, which has no APK. -->
Download `carscanner-X.Y.Z.apk` from the newest
[Car Scanner release](https://github.com/aL0NEW0LF/car-scanner/releases?q=%22Car+Scanner%22&expanded=true)
on the phone and open it; Android asks you to allow installs from your browser or file manager
first. Updates install over the previous version. The release notes give the signing certificate's
SHA-256 digest, so you can check the APK comes from this project (`apksigner verify --print-certs`).
To be notified of new versions, you can follow the repository's releases, or add it to an app such
as Obtainium.

## Building

You need a recent Android Studio. The Gradle daemon runs on JDK 25; Gradle downloads it
automatically if it is missing (`gradle/gradle-daemon-jvm.properties`).

```shell
./gradlew :app:installDebug   # build and install the app on a connected device
./gradlew check               # unit tests, Android lint, public API check of the library
```

How to use the app and the library: <https://obd.fakhreeddine.dev/docs/>. The API reference of the
latest library release: <https://obd.fakhreeddine.dev/docs/kotlin/api/>.

On Windows, use `gradlew.bat`. CI (GitHub Actions) runs `check`, builds the debug APK,
and goes through the tabs of the release build on Android 12 and 17 emulators, on every push to
`main` and on every pull request.

## Safety

Use the app while parked, or let a passenger use it. Requests that change the car's state (such as
clearing fault codes) are refused by the library unless explicitly enabled; the app asks before
clearing codes.

## Privacy

Nothing is sent anywhere on its own: the app talks to the adapter, and diagnostics go only where you
send them. The one exception is the Car data tab: when you open the car list, pick a car or update
its definitions, the app downloads them from GitHub (github.com/OBDb), which sees your IP address and
which car you picked. Nothing read from the car is sent.

Android's cloud backup skips the app, so recorded trips and settings stay on the phone. They only move
along when you copy your data directly to a new phone.

The VIN is personal data in the EU, so redact it when you share logs, screenshots or trip files. Session
logs and diagnostics already have it masked (only the manufacturer code is kept); they hold no Bluetooth
address.

## Contributing

Contributions are welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md) first, and see the
[roadmap](ROADMAP.md) for what's planned and where help is most useful. Everyone taking part is
expected to follow the [code of conduct](CODE_OF_CONDUCT.md).

Found a way to bypass the write guard, or another security issue? Report it privately, as
described in [SECURITY.md](SECURITY.md).

## License

[Apache License 2.0](LICENSE), for the apps and the libraries. Each library keeps its own copy, so it
stays licensed if it is moved to its own repository.
