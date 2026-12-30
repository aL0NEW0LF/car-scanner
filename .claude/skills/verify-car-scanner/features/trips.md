# Trips

A user records the live values during a drive, with the app in the background if they like, and gets a CSV file to save, share or delete.

## Sub-features

- `trip-record` starts and stops a recording from the Live tab.
- `trip-background` goes on recording when the app isn't in front, with a notification.
- `trip-list` lists each trip with its duration, rows and size.
- `trip-view` shows a trip: duration, distance, and a chart of one value with its minimum, average and maximum.
- `trip-save` writes a copy where the user chooses.
- `trip-share` opens Android's share sheet with the file.
- `trip-delete` deletes a trip after a confirmation.

## How to get to it (user POV)

- `Record trip` and `Stop` on the Live tab.
- The notification `Recording trip`, which opens the app when tapped and has a `Stop` button.
- The `Trips` tab, also without a connection, for `View`, `Share`, `Save as…` and `Delete`.

## Driving it with drive.py

Preconditions:

- Baseline, connected.

- **Record.** Run `drive tap 'Record trip'` and `drive wait 'Recording · .* · ([5-9]|\d\d+) rows' --timeout 30`.
- **In the background.** Run `drive adb shell input keyevent KEYCODE_HOME`, wait 5 s, then `drive adb shell dumpsys notification --noredact | grep 'rows saved'`. It prints `… rows saved · tap to open`, with more rows than before.
- **Back to the app.** Run `drive adb shell am start -n io.github.al0new0lf.carscanner/.MainActivity`. `drive wait 'Recording · .*'` shows still more rows.
- **Stop from the notification.** Run `drive adb shell cmd statusbar expand-notifications`, `drive tap Stop` and `drive adb shell cmd statusbar collapse`. `drive wait 'Record trip'` succeeds: the recording ended. Record again for the next steps.
- **While recording.** Run `drive tab Trips` and `drive wait 'Recording… · .* rows · .*'`. This trip has no buttons.
- **Stop.** Run `drive tab Live`, `drive tap Stop` and `drive wait 'Record trip'`. Then `drive tab Trips`, `drive gone 'Recording… · .*'` and `drive wait '.* · \d+ rows · .*'`.
- **The file.** Run `drive files`, then `drive pull files/trips/trip_<time>.csv`. Its number of lines, less the header, is the number of rows on the screen. The header has the units (`Coolant temp (degC)`), and `elapsed_s` only goes up.
- **View.** Run `drive tap View`, then `drive ui`: the minimum, average and maximum of a value are those of its column in the CSV. Touching the chart shows one reading. `drive adb shell input keyevent KEYCODE_BACK` goes back to the list.
- **Save as.** Run `drive tap 'Save as…'` and `drive tap SAVE`. `drive adb shell ls -l /sdcard/Download` lists the file, with the size of the pulled one.
- **Share.** Run `drive tap Share` and `drive wait 'Sharing 1 file'`. Close it with `drive adb shell input keyevent KEYCODE_BACK`.
- **Delete, cancelled.** Run `drive tap Delete`, `drive wait 'Delete this trip\?'` and `drive tap Cancel`. `drive files` still lists the trip.
- **Delete.** Run `drive tap Delete`, `drive wait 'Delete this trip\?'`, `drive tap Delete` and `drive gone 'Delete this trip\?'`. `drive files` no longer lists it.
- **Proof.** `drive shot trip-recording`, `drive shot trip-list` and the pulled CSV.

## Gotchas

- The CSV stays metric whatever the units in Settings. Miles or °F in it would be a bug.
- The rows go on while you look: compare the screen with the file only after stopping.
- `drive up` and `drive start` grant the notification permission. The question a new user gets at the first recording is therefore not verified.
- In Git Bash on Windows, put `MSYS_NO_PATHCONV=1` before `python …/drive.py adb shell ls -l /sdcard/Download`.
- Reading the screen takes up to 40 s while the notification shade is open over a recording: its text keeps changing.
- With several trips, `Delete` and `Share` match once per trip, newest first: use `--nth`.
