# Live values

The Live tab shows the car's values as they change: round gauges for engine and vehicle speed, tiles for the rest, and a chart for each. The user chooses which ones to show.

## Sub-features

- `live-values` updates the gauges and tiles continuously.
- `live-chart` opens a value's chart, with its minimum, average and maximum, over 30 s, 1 min or 2 min.
- `live-choose` hides and shows values, and remembers the choice.
- `live-landscape` puts the gauges beside the tiles in landscape.

## How to get to it (user POV)

- Connect: the Live tab opens by itself.
- Tap the `Live` tab during a session.
- Tap a gauge or a tile for its chart. `Choose values` opens the list.

## Driving it with drive.py

Preconditions:

- Baseline, connected.

- **Values change.** Run `drive ui 'Engine speed'` twice. The rpm differ.
- **Chart.** Run `drive tap 'Engine speed: .*'` and `drive wait 'Engine speed chart over the last .*'`. The text gives now, min and max.
- **Chart range.** Run `drive tap '30 s'`. `drive wait 'Engine speed chart over the last 30 seconds.*'` succeeds.
- **Close it.** Run `drive tap Close` and `drive gone '.* chart over the last .*'`.
- **Hide a value.** Run `drive tap 'Choose values'`, `drive wait Done` and `drive tap 'Intake pressure' --nth 0`. `drive ui 'Intake pressure'` no longer says `[on]`. Run `drive tap Done`. `drive wait '17 of 18 values · .*'` succeeds.
- **It is remembered.** Run `drive start`, connect again, and `drive wait '17 of 18 values · .*'`.
- **Landscape.** Run `drive adb shell settings put system accelerometer_rotation 0` and `drive adb shell settings put system user_rotation 1`, then `drive shot live-landscape`. The gauges are beside the tiles, without the app's title. Turn it back with `drive adb shell settings put system user_rotation 0`.
- **Proof.** `drive shot live-values`, `drive shot live-chart` and `drive shot live-landscape`. Look at the pictures: gauges and charts are drawn, their texts don't prove them.

## Gotchas

- The demo car follows a drive loop: engine and vehicle speed go up and down, and the coolant warms up after connecting. Don't expect fixed values.
- A gauge is one item for the reader (`Engine speed: 941 rpm. Tap for its chart.`). A tile is three: name, value and unit, with a space before the unit (`' °C'`).
- Tiles below the edge of the screen aren't listed. Use `drive scroll-to`.
- Values are read only while this tab is open or a trip is recording.
