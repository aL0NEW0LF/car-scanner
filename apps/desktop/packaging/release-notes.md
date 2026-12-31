<!-- The desktop part of the app's release notes, for when the desktop app joins the release (app-release.yml). -->
Download the archive for your system, extract it and run the app: `car-scanner.exe` on
Windows, `Car Scanner.app` on macOS (move it to Applications), `car-scanner` on Linux.
Check the download against `SHA256SUMS` if you like.

**First launch.** If Windows shows "Windows protected your PC", choose *More info* then
*Run anyway*. If macOS says it can't check the app for malicious software, open System
Settings > Privacy & Security and choose *Open Anyway* (needed once).

**Code signing.** The project uses [SignPath Foundation](https://signpath.org)'s free code
signing for open-source projects for its Windows builds (free code signing provided by
[SignPath.io](https://about.signpath.io), certificate by SignPath Foundation). Until the
project is approved, Windows builds are unsigned. Details:
[code signing policy](https://github.com/aL0NEW0LF/car-scanner/tree/main/apps/desktop#code-signing-policy).

Third-party licenses: `THIRD_PARTY_LICENSES.html` in each archive.
