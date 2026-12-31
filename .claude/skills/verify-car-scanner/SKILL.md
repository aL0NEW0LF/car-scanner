---
name: verify-car-scanner
description: Drives the Car Scanner Android app (apps/android/app/, Compose) on a throwaway emulator with its simulated demo cars, and captures screenshots, screen texts, trip CSVs and settings as proof. Use to verify a change to the app, or to an obd-* library module the app uses, in the running app, or to reproduce a bug a user sees on a screen. No car, OBD adapter or phone needed.
---

# Verify Car Scanner

The surface is the Android app: eight tabs and a Settings screen. The app has simulated adapters built in
("Demo adapters" on the Connect tab), so everything except real Bluetooth and Wi-Fi hardware can be proven on
an emulator.

One script does the work: `scripts/drive.py` (Python 3.9+, no packages). It boots an emulator of its own,
finds things by the English text on the screen, and saves evidence. From the repository's root:

```shell
drive() { python .claude/skills/verify-car-scanner/scripts/drive.py "$@"; }   # python3 on macOS and Linux
```

Shell functions don't last between tool calls: define it again in each one. `drive --help` lists the
commands. Exit codes: 0 done, 1 what you expected isn't there (it prints what is on the screen), 2 the app
crashed or stopped (it prints the crash).

To change only library code that no screen shows, the unit tests (`:obd-core:jvmTest`…) are the better proof.

## Launch

```shell
drive build   # Gradle: the app and the screen tests. Minutes when cold, seconds when nothing changed
drive up      # boots the emulator, installs the app, starts it. About 1 min 45 s
```

`up` is ready when it prints `Ready after … s on emulator-5580`: the app is on its first screen, in English,
with no data. It creates its own AVD under `build/verify/5580/` from a system image that is already in the
Android SDK (the newest; `--image android-31` picks another). It never uses the user's AVDs.

After a code change: `drive build && drive install`. That keeps the emulator and the app's data.
`drive start` only restarts the app; `drive start --clear` also deletes its data.

**Two at once:** give each run its own even port, `drive --port 5582 up`, and the same `--port` (or
`VERIFY_PORT`) on every later command. Each has its own AVD, app data and evidence. `build` is shared: don't
run two in the same checkout.

**Never drive the user's phone or emulator.** Every command first checks that the emulator behind the port is
the one `up` made, and refuses otherwise. Don't go around that with plain `adb`: the user's phone holds their
trips and settings. Use `drive adb …`, which only reaches this emulator.

## Doctor

```shell
drive doctor
```

Read-only. Run it first when anything looks off. It checks that the emulator is ours and booted, that the
installed app is the APK you built, that this APK comes from the sources as they are now, that the app runs
without a crash, and that it is in front.

| It says WRONG about | Do |
|---|---|
| the sources | `drive build && drive install` |
| the installed app | `drive install` |
| the app runs | that is a finding: save it with `drive adb logcat -d -b crash`, then `drive start` |
| the app is in front | `drive ui` to see what covers it, then `drive adb shell input keyevent KEYCODE_BACK` |

## Drive

Patterns are regular expressions that must match the **whole** text or content description, so escape `.` and
`(`. Quote them.

| Command | What it does |
|---|---|
| `drive ui [regex]` | prints the texts on the screen, with `[selected]`, `[disabled]`, `[on]` |
| `drive tab 'Car data'` | opens a tab, scrolling the row of tabs if needed |
| `drive tap 'Record trip'` | waits until it is there and enabled, then taps. `--nth 1` for the second match |
| `drive type '010C'` | replaces what is in the text field. `--field 1` for the second field |
| `drive wait '\d+ modules found' --timeout 90` | waits for a text and prints it |
| `drive gone 'Recording… · .*'` | waits until it is no longer there |
| `drive scroll-to 'App version'` | scrolls down until it shows, `--up` for up |

Connecting to the demo car comes before most features:

```shell
drive scroll-to 'Demo · Ibiza 1\.2 engine running'
drive tap 'Demo · Ibiza 1\.2 engine running'
drive wait 'Record trip' --timeout 60      # the Live tab opened by itself
```

Then follow the feature's file in [features/](features/README.md). It lists every way in: a proof that goes
through one of them doesn't cover the others.

To check quickly that nothing else broke, run the repository's own walk through all tabs, the one CI runs
(about a minute). It restarts the app and leaves it in English with a short trip:

```shell
eval "$(drive env)"
bash .github/scripts/test-screens.sh apps/android/screen-tests/build/outputs/apk/debug/screen-tests-debug.apk
drive start                                # it changed the app's process: tell the script
```

## Evidence

`up` prints the run's folder: `build/verify-evidence/<time>_<port>/`. Git ignores it.

| Command | Saves there |
|---|---|
| any command that acts or waits | a line in `transcript.log`: time, exit code, command, what it saw |
| `drive shot codes-read` | `codes-read.png` and `codes-read.txt`, the texts of that screen |
| `drive files` | nothing: lists the app's private files |
| `drive pull files/trips/trip_….csv` | a copy of that file |

What counts as proof:

- **The user's path.** Tap what a user taps. Don't write preferences or files, or start the app's services,
  through `adb` to reach a state.
- **The action and its result.** Take a shot before and after, not only of the last screen.
- **The side effect too.** A trip on the Trips tab is also a CSV: pull it and read it. A setting is also in
  `shared_prefs/settings.xml` and survives `drive start`.
- **Look at the screenshot** when the change is visual. Texts can all be right on a broken layout.
- **The demo car is the only mock**, and it stands where the adapter's Bluetooth link would be. It says
  nothing about Bluetooth, Wi-Fi or a real clone adapter: say so in the report.
- **Confirmation dialogs.** The app must ask before anything that changes the car. Show the dialog, and that
  Cancel sent nothing. On a demo car you may also confirm: no real car is behind it.

Report a step you couldn't do as not verified, with the command and what it printed.

## Cleanup

```shell
drive down
```

Stops the emulator this run started and deletes its AVD, with the app and its data. The evidence stays. Run it
after a failed run too: an emulator takes about 3 GB of memory. If `up` failed halfway, `down` still works.
Don't stop `adb`, `qemu` or `emulator` by name: the user's own may be running.

`./gradlew clean` deletes `build/`, evidence included. Copy out what you want to keep.

## Gotchas

- **`./gradlew … | tail` hides a failed build**: the exit code is `tail`'s. An old APK then installs and runs
  without a word. `drive build` checks Gradle's own exit code, and `up` refuses an APK that isn't built from
  the current sources.
- **Git Bash on Windows rewrites arguments that start with `/`.** Put `MSYS_NO_PATHCONV=1` before a
  `drive adb shell cat /sdcard/…`.
- **Each command takes 3 to 7 s**, and on the Live tab the values change in between. Match a pattern, not a
  value you just read. About 15 commands fit in a tool call of two minutes: a longer batch goes on in the
  background, and mixes with the next one on the same emulator.
- **The screen tests can fail at "Trips" with `no selected tab "Trips" after 15 s`** although the screenshot in
  `build/screen-tests/` shows that tab open. It happened in 1 of 3 runs on the same APK: the emulator was slow.
  Run them again, and report both results. The same failure twice is a finding.
- **The screen tests and `drive` can't run at the same time**: Android allows one reader of the screen.
- **`files` and `pull` need the debug APK.** With `up --apk` and a release APK, they fail.
- **The emulator has no paired adapter**, and the Connect tab first asks for the Bluetooth permission. The
  demo adapters need neither.
