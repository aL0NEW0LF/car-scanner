# Car Scanner verification map

This directory is the maintained source for verifying what users see and do in the Car Scanner app. Read this index before driving the app, then follow the matching feature file.

## Baseline preconditions

- `drive` is the function defined in [SKILL.md](../SKILL.md). `drive build`, `drive up` and `drive doctor` have succeeded.
- The app is in English, on its first screen, not connected. `drive start --clear` returns to this state from anywhere and deletes the app's data.
- Unless a file says otherwise, "connected" means connected to `Demo · Ibiza 1.2 engine running`:

  ```shell
  drive scroll-to 'Demo · Ibiza 1\.2 engine running'
  drive tap 'Demo · Ibiza 1\.2 engine running'
  drive wait 'Record trip' --timeout 60
  ```

- Never drive a device that `drive up` didn't start.

## Driving conventions

- Every pattern is a regular expression for the whole text. Copy the commands as they are.
- Connecting opens the Live tab, disconnecting opens the Connect tab. Open the tab you need with `drive tab` each time.
- Settings is not a tab: `drive tap Settings` opens it, `drive tap Back` closes it.
- A demo car keeps its state for one connection. Connecting again brings its fault codes back.

## Proof and skip reporting

- Capture the action and the state it leads to, with `drive shot <feature>-<state>`.
- For anything saved, add a second view: the file from `drive pull`, or the screen after `drive start`.
- Name the sub-feature ID and the way in you used with every artifact.
- Report a way in you couldn't use with the command and what it printed. Don't count it as verified through another one.

## Feature entry contract

Each file starts with an H1 and one paragraph on what the user sees, then has exactly four H2 sections in this order: `Sub-features` (short IDs), `How to get to it (user POV)` (every way in), `Driving it with drive.py` (`Preconditions:`, then bullets pairing an action with a command and its observable result), and `Gotchas`. Leave implementation details out.

## Features

- [Connect](./connect.md): demo adapters, a car that doesn't answer, disconnecting.
- [Live values](./live.md): gauges, tiles, charts, choosing values, landscape.
- [Trips](./trips.md): recording, also in the background, then saving, sharing and deleting the CSV.
- [Fault codes](./codes.md): reading, freeze frame, readiness, clearing after a confirmation.
- [Console](./console.md): raw commands, and the question before one that changes the car.
- [Settings](./settings.md): language, theme, units and what they change elsewhere.

## Not mapped yet

Modules, Check and Car data have no file here. `.github/scripts/test-screens.sh` (see SKILL.md) scans the demo car's modules, runs the used-car check to its verdict, and only opens Car data. Choosing a car there downloads from GitHub.
