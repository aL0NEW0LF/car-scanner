# Security policy

This project talks to cars. Besides ordinary software vulnerabilities, a "security" issue here is
anything that could change a car's state without the user meaning to.

## What to report privately

- A way to bypass the library's write guard: a request that changes the car's state (clearing
  codes, mode 08, UDS writes, routines, resets, security access, authentication, response on event, secured
  requests, GM device control)
  that gets sent without `ObdOptions(allowWrites = true)` (`allow_writes` in Rust), for example through
  `sendRaw`, `request` or the client's adapter driver (`client.elm`, Kotlin only). An `Elm327` created
  without a client has no guard, so that isn't a bypass.
- An app sending a state-changing request without asking the user first, including from the console.
- An OBDb file (`obd-signalsets`) that makes the library send anything but a harmless read, even with
  `allowWrites = true`: a write, or a switch to a programming session.
- A way for another app on the phone to reach the adapter connection, the trip files or other
  data through this app's components.
- An app or library sending data off the phone or computer (other than the desktop app checking GitHub for new
  releases), or leaking the VIN, trip files or logs where other apps or users can read them.
- The desktop app's updater installing anything other than an official release of this repository: for example
  a download that isn't checked against the release's `SHA256SUMS`, or that comes from somewhere else than
  this repository's GitHub Releases.

Ordinary bugs (wrong values, crashes, adapters that don't connect) are not security issues: open a
normal issue.

## How to report

Use GitHub's private vulnerability reporting: on the repository page, go to **Security and quality** >
**Report a vulnerability**. Don't open a public issue for these.

Please include the affected part (the Android app, the desktop app, `obd-core`, `obd-android`, `obd-simulator`,
`obd-signalsets` or `obdii`), the version or commit, your phone or operating system, and steps to reproduce. Reproducing with the simulator (`SimulatedElm327`) is preferred;
don't test write-guard bypasses on a car you depend on. Redact your VIN.

You'll get an answer as soon as possible. This is a spare-time project, so there's no fixed
response time. Once a fix is released, the report can be published with credit to you if you want.

## Supported versions

The project is before 1.0. Only the latest release of each app and library, and `main`, get fixes.
