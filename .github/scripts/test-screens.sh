#!/usr/bin/env bash
# Goes through the screens of the app that is installed on the connected phone or emulator (start-app.sh
# installs it), with the tests in apps/android/screen-tests/. They work with any APK of the app, whatever key signed it.
# Unlock a phone's screen first. It leaves the app in English, with a short trip of the demo car.
#
# Usage: test-screens.sh <screen-tests.apk>   (needs adb; with several devices connected, set ANDROID_SERIAL)
set -euo pipefail

tests="${1:?Usage: test-screens.sh <screen-tests.apk>}"
package=io.github.al0new0lf.carscanner.screentests
output=build/screen-tests

mkdir -p "$output"
adb install -r "$tests"

# am instrument succeeds even when a test fails: only its output tells.
adb shell am instrument -w "$package/androidx.test.runner.AndroidJUnitRunner" 2>&1 | tee "$output/test.txt" || true

if ! grep -q '^OK (' "$output/test.txt"; then
  # The test stops where it failed, so this is still the screen it failed on.
  adb exec-out screencap -p > "$output/screen.png" || true
  adb logcat -d > "$output/logcat.txt" || true
  echo "The test of the app's screens failed. See $output for a screenshot and the log."
  exit 1
fi
