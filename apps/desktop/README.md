# Car Scanner (desktop)

A desktop OBD-II scanner for Windows, Linux and macOS, and the open-source Rust library it is
built on, for cheap ELM327-compatible adapters (USB, Bluetooth and Wi-Fi). It is the desktop
sibling of the Android app and Kotlin library in the [same repository](https://github.com/aL0NEW0LF/car-scanner).

> Work in progress: it connects to adapters, shows live values, records trips, reads and clears fault codes, and sends
> the commands that you type. The rest comes next, and there is no release yet.

## Where things are

| Path | What it is |
| --- | --- |
| [`libs/obdii-rust/`](../../libs/obdii-rust/) | The OBD library, published on crates.io as [`obdii`](https://crates.io/crates/obdii): a port of the Kotlin library. See [its README](../../libs/obdii-rust/README.md). |
| [`apps/desktop/`](.) | The desktop app, written with [GPUI](https://www.gpui.rs/) (through `gpui-kit`), a client of the library. |

The library is self-contained: it never depends on anything in `apps/`, and is released on its own, so
you can use it in your own projects.

## The app

What it does so far:

- **Connection**: USB and Bluetooth adapters (serial / COM ports), Wi-Fi adapters (192.168.0.10:35000 by
  default), and simulated adapters and cars, so you can try everything without a car. It says what it is
  doing while it connects, what to do when that fails, and what it found out about the car and the adapter.
  A connection that drops comes back by itself: the app tries again for two minutes, and says so if the adapter
  is in another car afterwards.
- **Live values**: the standard values that the car has, each with a small chart, and a large chart of one of
  them with its minimum, average and maximum. Hide those that you don't need: the others then refresh faster.
- **Fault codes**: stored, pending and permanent codes with what they mean, the engine conditions saved with a
  fault (freeze frame), and whether the car is ready for an emissions inspection. If one of the car's computers
  doesn't answer, it says so instead of "No codes". Clearing asks for confirmation first, then reads the codes
  again and says what the car confirmed. Nothing else in the app changes something in the car, except what you type on
  the Console yourself.
- **Detailed test results** (mode 06), on the same page: what the car last measured in its self-tests, next to its own
  limits. Results outside the limits, or close to one, come first: a weak part can show there before there is a fault
  code.
- **Trips**: records the live values that are shown while you drive, whatever page is open, and keeps the computer from falling asleep
  meanwhile. Each trip is a CSV file with the same columns as those of the Android app, which you can save where you
  want. A trip goes on after a lost connection comes back, and ends by itself once the car hasn't answered for five
  minutes. Each row is written at once, so closing the app, or a crash, loses at most the last one.
- **Viewing a trip**: a chart of each value over the whole drive, with its minimum, average and maximum. Point at one to
  see what every value was at that moment. A line stops where the car gave no reading. It says about how far you drove,
  too, if the vehicle speed was recorded.
- **Console**: type ELM327 and OBD commands, such as `ATRV` or `010C`, and see exactly what the adapter and the car
  reply. Before a command that changes something in the car, or that the app doesn't know, it asks, and says where the
  command goes. Commands that would break the connection, such as `ATZ`, are refused. The up arrow brings back what you
  sent before, and a button copies everything.

- **Settings**: kilometres or miles, °C or °F, and kPa, bar or psi, in the whole app except on the Console. Trip files
  stay metric, so that every tool can read them. The app is light or dark, or as your system is.
- **Languages**: English and French, chosen in the settings; until you choose one, it is your computer's. The
  descriptions of the fault codes, what the Console shows and the columns of the trip files stay in English.

Ctrl+B (Cmd+B on macOS) hides the sidebar, and Ctrl+, (Cmd+,) opens the settings.

Planned, following the Android app:

- **Bluetooth LE** adapters.
- **Arabic**, with the whole window from right to left.
- **Updates**: the app tells you when a new version is released and installs it in one click.

### Installing

There is no desktop release yet. The archives will be in the
[app's releases](https://github.com/aL0NEW0LF/car-scanner/releases), next to the Android APK. Download the one for your
system and extract it:

| System | Archive | Run |
| --- | --- | --- |
| Windows (x64 / Arm) | `car-scanner-X.Y.Z-x86_64-pc-windows-msvc.zip` / `…-aarch64-pc-windows-msvc.zip` | `car-scanner.exe` |
| macOS (Apple silicon / Intel) | `car-scanner-X.Y.Z-aarch64-apple-darwin.zip` / `…-x86_64-apple-darwin.zip` | `Car Scanner.app` (move it to Applications) |
| Linux (x64 / Arm) | `car-scanner-X.Y.Z-x86_64-unknown-linux-gnu.tar.gz` / `…-aarch64-unknown-linux-gnu.tar.gz` | `car-scanner` |

Each release has a `SHA256SUMS` file to check the download.

**First launch.** The app isn't signed by a recognised publisher yet (see the
[code signing policy](#code-signing-policy)), so your system asks you to confirm once:

- **Windows**: on "Windows protected your PC", choose *More info*, then *Run anyway*.
- **macOS**: on "Apple could not verify…", choose *Done*, then open System Settings > Privacy &
  Security and choose *Open Anyway* next to Car Scanner.

Each archive includes `THIRD_PARTY_LICENSES.html`, the licenses of the open-source projects the app
is built with.

## The library

```toml
[dependencies]
obdii = "0.2"
```

API documentation: <https://docs.rs/obdii>. See [the library's README](../../libs/obdii-rust/README.md).

## Building

You need Rust (through [rustup](https://rustup.rs/): it installs the version pinned in
`rust-toolchain.toml` by itself) and, for the app, your platform's native toolchain: on Windows,
Visual Studio Build Tools with the *Desktop development with C++* workload; on macOS, Xcode; on
Linux, the libraries listed in [`scripts/install-linux-deps.sh`](scripts/install-linux-deps.sh). Run these from the root of the
repository:

```shell
cargo run                  # the app, debug build
cargo run --release        # the app, optimized, what releases ship
cargo test --workspace     # tests of the library and the app
cargo doc -p obdii --open  # library API docs
```

The first build of the app compiles the whole GPUI stack and takes a few minutes. CI (GitHub
Actions) runs format, lint and tests on Windows, Linux and macOS, and the library's release checks,
on every push to `main` and every pull request that changes them.

## Safety

Use the app while parked, or let a passenger use it. Requests that change the car's state (such as
clearing fault codes) are refused by the library unless explicitly enabled; the app asks before
clearing codes, and before it sends a command from the Console that changes something or may.

## Privacy

The app doesn't send any information over the network unless you ask it to. The one exception,
once in-app updates are added, is the update check: it asks this repository's GitHub Releases for
new versions, which gives GitHub the usual request data (your IP address, the app version), and it
can be turned off in the settings. Everything else stays between the app and your adapter.

Recorded trips stay on your computer until you save or delete them: in `%LOCALAPPDATA%\Car Scanner\trips` on Windows,
`~/Library/Application Support/Car Scanner/trips` on macOS and `~/.local/share/car-scanner/trips` on Linux. They don't
contain the VIN.

Your settings are in a small file, `settings.json`: in `%LOCALAPPDATA%\Car Scanner` on Windows, `~/Library/Application
Support/Car Scanner` on macOS and `~/.config/car-scanner` on Linux.

The VIN is personal data in the EU, so redact it when you share logs, screenshots, trip files or what you copied from
the Console: the reply to `0902` is the VIN.

## Code signing policy

- **Windows**: the project is applying for free code signing for open-source projects from
  [SignPath Foundation](https://signpath.org). Until then, Windows releases are unsigned. Once
  approved, Windows releases will carry: *Free code signing provided by
  [SignPath.io](https://about.signpath.io), certificate by
  [SignPath Foundation](https://signpath.org)*.
- **macOS**: releases are ad-hoc signed, not yet signed with an Apple Developer ID or notarized.
- Only release builds made by this repository's GitHub Actions workflow from a tagged commit are
  signed, and every signing is approved by hand.
- Committers and reviewers: [aL0NEW0LF](https://github.com/aL0NEW0LF). Approvers:
  [aL0NEW0LF](https://github.com/aL0NEW0LF).
- Privacy: see [Privacy](#privacy) above.

## Credits

The look of the app, its colours and the layout of its pages, follows [T3 Code](https://github.com/pingdotgg/t3code)
(MIT). The font is [Inter](https://rsms.me/inter/) (SIL Open Font License 1.1) and the icons are
[Lucide](https://lucide.dev)'s (ISC).

## Contributing

Contributions are welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md) first. Everyone taking part is
expected to follow the [code of conduct](../../CODE_OF_CONDUCT.md).

Found a way to bypass the write guard, or another security issue? Report it privately, as
described in [SECURITY.md](../../SECURITY.md).

## License

[Apache License 2.0](../../LICENSE), for the app and the library. The library keeps its own copy in
[libs/obdii-rust/LICENSE](../../libs/obdii-rust/LICENSE), so the published crate carries it.
