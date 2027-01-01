# Contributing to the desktop app and the Rust library

How to report a problem, commit messages, pull requests and the license are the same for the whole
repository: read [CONTRIBUTING.md](../../CONTRIBUTING.md) first. This page adds what is particular to
the desktop app (`apps/desktop/`) and the `obdii` library (`libs/obdii-rust/`). Run the commands below
from the root of the repository.

## Setting up

1. Fork the repository and clone your fork.
2. Install Rust with [rustup](https://rustup.rs/). The toolchain version is pinned in
   `rust-toolchain.toml`; rustup downloads it, with `rustfmt` and `clippy`, on the first `cargo`
   command.
3. Install your platform's native build tools (the app needs them; the library alone doesn't):
   - **Windows**: Visual Studio Build Tools, workload *Desktop development with C++* (MSVC linker
     and Windows SDK). Most failed first builds come from this.
   - **macOS**: Xcode (GPUI compiles its Metal shaders with it).
   - **Linux** (Debian/Ubuntu): `sh apps/desktop/scripts/install-linux-deps.sh`. On other distributions,
     install the equivalent packages.
4. Run `cargo test --workspace` once to make sure everything builds. The first build takes a few
   minutes. Working only on the library? `cargo test -p obdii` builds just that, in seconds.

You don't need a car or an adapter: the library's simulator stands in for both, in tests and in
the app's demo adapter.

## Making a change

- **Keep `libs/obdii-rust/` independent of `apps/`.** The library must never depend on an app, on GPUI, or on
  anything UI-related; CI checks it. It is released on its own, so it must make sense without the
  app.
- **Add tests** for behaviour changes. Parser and decoder changes need unit tests; protocol
  behaviour can usually be tested against the simulator. If you fix a clone-adapter quirk, add a
  test with the adapter's actual reply. UI interactions can be tested headless with gpui-kit's
  `test-support` harness.
- **Public library API**: document every public item (`missing_docs` is on, and docs.rs is the
  library's documentation). Before 1.0, a breaking change needs a minor version bump (0.3 → 0.4)
  at release, which `cargo-semver-checks` enforces; avoid breaking changes unless they were agreed
  in an issue. Update `libs/obdii-rust/README.md` when behaviour users rely on changes.
- **Library MSRV**: `obdii` supports Rust 1.85 (`rust-version` in `libs/obdii-rust/Cargo.toml`), older than
  the app's toolchain, and CI builds it with that version. Don't use newer language or standard
  library features there; raise the MSRV only when a dependency needs it, and update
  `OBD_MSRV` in `.github/workflows/desktop-ci.yml` with it. Only its feature `bluetooth-le` needs a
  newer one (`OBD_BLE_MSRV`).
- **Style**: `cargo fmt`, and `cargo clippy --workspace --all-targets -- -D warnings` must be
  clean. Follow the existing code. Comments explain why, not what.
- **Dependencies**: keep `Cargo.lock` committed and never delete it to "fix" a build. Update one
  crate at a time (`cargo update -p <crate>`) and run `cargo test --workspace` right after:
  gpui-kit's `test-support` feature only resolves with versions aligned to its own lockfile.
  Keep the library's dependencies few and light: every one is also a dependency of its users.
- **Licenses of dependencies**: every release archive ships `THIRD_PARTY_LICENSES.html`, generated
  by [cargo-about](https://github.com/EmbarkStudios/cargo-about) from `about.toml` and
  `about.hbs`. CI fails if a new dependency uses a license that `about.toml` doesn't accept: check
  that it allows shipping in an Apache-2.0 app before adding it (never a GPL-family license). To
  look at the page locally: `cargo install cargo-about --locked --features cli`, then
  `cargo about generate -c apps/desktop/about.toml -m apps/desktop/Cargo.toml apps/desktop/about.hbs -o
  THIRD_PARTY_LICENSES.html`. Assets that
  aren't crates (fonts, icons) need their license added by hand next to them.
- **Standards**: implement from SAE J1979 / ISO 15031-5 and the ELM327 datasheet, but don't copy
  text or tables from them. Fault code descriptions are written in our own words.
- **Safety**: anything that changes the car's state (clearing codes, mode 08, UDS writes,
  routines, resets, security access) must stay behind the library's write guard and must ask the
  user in the app.
- **Privacy**: don't log the VIN or put it in fixtures or screenshots unredacted. The app sends
  nothing over the network unless the user asks, except the update check, which the user can turn
  off. Any other network transfer must be agreed in an issue first, described in the README's
  Privacy section and possible to turn off (this is also a condition of our code signing).

### Known pitfalls

- **The window renders at the wrong size on a scaled display (Windows).** GPUI doesn't embed a DPI
  manifest in our executable; `window::enable_per_monitor_dpi()` declares the process
  Per-Monitor V2. It must run before any window is opened: keep it at the top of `main`.
- **"recursion limit" error on `#[test]`.** `use gpui_kit::*;` imports GPUI's `test` macro, which
  shadows the standard `#[test]` attribute in a test module that does `use super::*;`. In test
  modules of files that glob-import `gpui_kit`, import names explicitly.
- **GPUI is optimized even in debug builds** (`[profile.dev.package]` in the root `Cargo.toml`):
  unoptimized, it visibly stutters. Don't remove those overrides to "simplify" the manifest.
- **No console in release builds on Windows** (`windows_subsystem = "windows"`): `println!` shows
  nothing there. Debug in a debug build.

## Desktop builds

[`desktop-build.yml`](../../.github/workflows/desktop-build.yml) builds the release binary for each platform
(Windows, Linux and macOS, each on x64 and Arm), signs it where signing is set up (see below), and uploads
one archive per platform. It doesn't publish them. Run it by hand ("Run workflow") to try the builds.

Android and desktop are to share one GitHub release, tagged `app-vX.Y.Z`. The desktop app isn't in it yet:
it has no feature to release. To add it, `app-release.yml` has to call `desktop-build.yml`, check that
`version` in `apps/desktop/Cargo.toml` is the release's version too, publish the archives with a
`SHA256SUMS` file, and add the text of `apps/desktop/packaging/release-notes.md` to the notes.

Each archive holds one folder, `car-scanner-<version>-<target>/`, with the app, `LICENSE`,
`README.md` and `THIRD_PARTY_LICENSES.html`. The app is `car-scanner.exe` on Windows (with its
version information embedded by `build.rs` from `packaging/windows/app.rc.in`),
`Car Scanner.app` on macOS (built by `packaging/macos/bundle.sh` from
`packaging/macos/Info.plist`), and the `car-scanner` binary on Linux.

**This layout is a contract with the planned in-app updater.** It will read the repository's latest
release, pick `car-scanner-<version>-<target>.zip` (Windows, macOS) or `.tar.gz` (Linux) by target
triple, and check it against `SHA256SUMS` before installing. Don't rename the archives, don't mark a
library release as latest, and don't edit or delete a published release's assets: fix mistakes with a
new version.

### Windows signing (SignPath)

Windows executables are signed for free by [SignPath Foundation](https://signpath.org), an offer
for open-source projects. The signing steps in the workflow stay off, and executables ship
unsigned, until the repository variable `SIGNPATH_PROJECT_SLUG` is set. To turn them on:

1. Apply at <https://signpath.org/apply>. The project must already be released in the form to be
   signed, so make a first release with unsigned Windows archives. Everyone with access to the repository and to
   SignPath must use two-factor authentication. The README's
   [code signing policy](README.md#code-signing-policy) is the page SignPath asks for, and every
   release page links to it. Once approved, change the policy's Windows entry, and the "Code
   signing" paragraph of `packaging/release-notes.md`, to say releases are signed.
2. In SignPath, link the predefined trusted build system "GitHub.com" to the project, and create:
   - an artifact configuration whose root is a zip file holding the Authenticode-signed PE file
     `car-scanner.exe`, with its product name restricted to `Car Scanner` (the name
     `app.rc.in` embeds);
   - a release signing policy that requires manual approval.
3. In the repository's Settings → Secrets and variables → Actions, add:

   | Kind | Name | Value |
   | --- | --- | --- |
   | Secret | `SIGNPATH_API_TOKEN` | API token of a SignPath user allowed to submit signing requests |
   | Variable | `SIGNPATH_ORGANIZATION_ID` | Your SignPath organization ID |
   | Variable | `SIGNPATH_PROJECT_SLUG` | The SignPath project's slug |
   | Variable | `SIGNPATH_SIGNING_POLICY_SLUG` | The release signing policy's slug |

From then on, each build sends both Windows executables (x64 and Arm) to SignPath and waits up
to three hours for you to approve the two signing requests there. The workflow checks the signature
before packaging. A signature doesn't silence SmartScreen at once: its warning fades as the
certificate builds reputation with downloads.

### macOS signing (Apple Developer ID)

Without any setup, `packaging/macos/sign.sh` ad-hoc signs the app: free and enough to run, but
users confirm it once in System Settings, and macOS may ask again for Bluetooth and local network
access after each update. With an Apple Developer ID, the app is signed and notarized and opens
without a warning. This needs the [Apple Developer Program](https://developer.apple.com/programs/)
($99 a year). To turn it on:

1. In your Apple Developer account, create a **Developer ID Application** certificate, install it
   on a Mac, and export it with its private key from Keychain Access as a `.p12` file with a
   password.
2. At <https://account.apple.com>, create an app-specific password for notarization.
3. In the repository's Settings → Secrets and variables → Actions, add:

   | Kind | Name | Value |
   | --- | --- | --- |
   | Variable | `APPLE_SIGNING_IDENTITY` | The certificate's name, e.g. `Developer ID Application: Your Name (TEAMID1234)` |
   | Variable | `APPLE_TEAM_ID` | Your team ID (the 10 characters in brackets above) |
   | Secret | `APPLE_CERTIFICATE_BASE64` | The `.p12` file, base64-encoded: `base64 -i cert.p12` |
   | Secret | `APPLE_CERTIFICATE_PASSWORD` | The `.p12` file's password |
   | Secret | `APPLE_ID` | Your Apple Account email |
   | Secret | `APPLE_APP_PASSWORD` | The app-specific password |

The next release is signed, notarized and stapled; the script fails the release if Apple rejects
it. Then update the README's code signing policy and the release notes' first-launch text.

## Releasing the library (maintainers)

`obdii` is published to [crates.io](https://crates.io/crates/obdii) by
[`obdii-release.yml`](../../.github/workflows/obdii-release.yml); docs.rs builds its
documentation by itself. Its tags are `obdii-v*`; `obd-v*` is the Kotlin library. Pushing a tag starts it:

1. On `main`, set `version` in `libs/obdii-rust/Cargo.toml` to the release version (`X.Y.Z`), update the
   version in `libs/obdii-rust/README.md` (for `0.2.0`: its Installation section says that nothing is on
   crates.io yet), and run `cargo check` so `Cargo.lock` follows. Commit:
   `chore(release): set obdii version to X.Y.Z`.
2. Tag that commit and push the tag:

   ```shell
   git tag -a obdii-v0.2.0 -m "obdii 0.2.0"
   git push origin obdii-v0.2.0
   ```

The workflow checks that the tag matches the version in `libs/obdii-rust/Cargo.toml`, runs CI, checks with
`cargo-semver-checks` that the version announces any breaking API change since the last release,
publishes the crate, and creates a GitHub Release for it (never marked latest, see above). If it
fails after publishing, re-run it: it skips a version crates.io already has.

**A version on crates.io can never be changed or deleted** (only yanked, which keeps it available
to existing users). Fix mistakes with a new version. Library and app versions are independent: the
app uses the library from `libs/obdii-rust/` by path, so an app release doesn't need a library release.

### One-time setup

The workflow publishes with crates.io
[trusted publishing](https://crates.io/docs/trusted-publishing): no API token is stored in the
repository. crates.io only allows it for a crate that already exists, so:

1. The first version, 0.1.0, was published by hand.
2. On crates.io, in the crate's Settings → Trusted Publishing, add a GitHub publisher: owner
   `aL0NEW0LF`, repository `car-scanner`, workflow `obdii-release.yml`, environment
   `crates-io`.
   The crate moved here from the `car-scanner-desktop` repository: remove the publisher that names it.

In the repository's Settings → Environments → `crates-io` (created by the first workflow run, or
by hand), you can add a deployment tag rule `obdii-v*` and required reviewers, so only a release tag,
optionally approved, can publish.
