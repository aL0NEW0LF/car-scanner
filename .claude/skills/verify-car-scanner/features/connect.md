# Connect

Connect lets a user pick an adapter, see what was found out about it and the car, get a reason when it fails, and disconnect.

## Sub-features

- `connect-demo` connects to a simulated adapter and opens the Live tab.
- `connect-info` shows the adapter, protocol, battery voltage, VIN and number of supported values.
- `connect-failed` explains why the car can't be reached, and offers diagnostics.
- `connect-flaky` works with a slow adapter that drops replies.
- `connect-disconnect` ends the session and disables the tabs that need one.

## How to get to it (user POV)

- Tap a demo adapter at the bottom of the Connect tab.
- Tap a paired Bluetooth device, or one found by the Bluetooth LE scan. Not possible on the emulator.
- Enter an address and tap `Connect over Wi-Fi`. Needs an adapter that answers.

## Driving it with drive.py

Preconditions:

- Baseline, not connected.

- **Tabs before connecting.** Run `drive ui disabled`. Live, Codes, Modules and Check are listed as `[disabled]`.
- **Demo car.** Run `drive scroll-to 'Demo · Ibiza 1\.2 engine running'` and `drive tap 'Demo · Ibiza 1\.2 engine running'`. `drive wait 'Record trip' --timeout 60` succeeds: the Live tab opened by itself.
- **What was found out.** Run `drive tab Connect` and `drive wait 'Connected to .*'`. `drive ui '^(Adapter|Protocol|Battery|VIN|Supported)'` prints `Adapter: ELM327 v2.1`, `Protocol: ISO 15765-4 (CAN 11/500)`, a voltage, `VIN: DEMO0ELM327SIM001` and `Supported live PIDs: 23`.
- **Disconnect.** Run `drive tap Disconnect`. `drive wait 'Not connected'` succeeds.
- **A car that doesn't answer.** Run `drive scroll-to 'Demo · ignition off'`, `drive tap 'Demo · ignition off'` and `drive scroll-to 'Connection failed' --up`. Below it: `The adapter works, but the car didn't answer. Turn the ignition ON (or start the engine) and retry.`
- **Flaky adapter.** Run `drive scroll-to 'Demo · flaky clone adapter'`, `drive tap 'Demo · flaky clone adapter'` and `drive wait 'Record trip' --timeout 90`. `drive wait '\d+ of \d+ values · updates every .*' --timeout 30` succeeds: values arrive although replies get lost.
- **Proof.** Run `drive shot connect-failed` with the reason on screen, and `drive shot connect-info` with the car's details.

## Gotchas

- The result of a connection is in a card at the top of the screen. After tapping a demo adapter at the bottom it is out of view: `drive wait 'Connection failed'` times out although it is there. Scroll up.
- Real Bluetooth, Bluetooth LE and Wi-Fi adapters can't be proven here. Neither can the automatic reconnection: no demo adapter drops its connection. `AdapterLinkTest` covers it. Report them as not verified on a device.
- `Send diagnostics` and `Save session log` appear once there was a connection attempt.
