# Settings

Settings changes the app's language, theme, units and display. It applies at once and is still there after a restart.

## Sub-features

- `settings-units` converts distance, temperature and pressure wherever they are shown.
- `settings-theme` switches between the system's, a light and a dark theme.
- `settings-language` shows the app in English, French or Arabic.
- `settings-about` shows the versions of the app and the library.

## How to get to it (user POV)

- Tap the `Settings` icon at the top right, on any tab.
- The language is also in Android's own settings for the app.

## Driving it with drive.py

Preconditions:

- Baseline.

- **Open.** Run `drive tap Settings` and `drive wait Appearance`.
- **Theme.** Run `drive tap Dark`. `drive ui Dark` prints `Dark [on]`. Look at `drive shot settings-dark`.
- **Units.** Run `drive scroll-to '°F'`, `drive tap '°F'` and `drive tap 'mi, mph'`. `drive ui '\[on\]'` lists both.
- **Saved.** Run `drive pull shared_prefs/settings.xml`. It has `Fahrenheit`, `Miles` and `Dark`.
- **Used elsewhere.** Run `drive tap Back` and connect. `drive wait 'Vehicle speed: \d+ mph\..*'` and `drive wait ' °F'` succeed.
- **After a restart.** Run `drive start`, `drive tap Settings`, `drive scroll-to '°F'` and `drive ui '\[on\]'`. The choices are the same.
- **Versions.** Run `drive scroll-to 'App version'`. The version below it is `APP_VERSION` in `gradle.properties`.
- **French and Arabic.** Run `drive start --language fr`. `drive wait 'Non connecté'` succeeds. Use `ar` for Arabic, and look at the screenshot: it runs right to left. Go back with `drive start`.
- **Proof.** `drive shot settings-units`, `drive shot live-imperial` and the pulled `settings.xml`.

## Gotchas

- The language list of the debug APK also has two made-up languages, for checking layouts: `[Éñĝļîšĥ one two]` and a reversed Arabic. Users don't get them.
- `shared_prefs/settings.xml` only exists after the first change.
- `drive start --language` sets Android's per-app language, as Android's own settings do. It doesn't prove the app's own language list: tap `App language` for that.
- `drive tab` and the patterns in this map are for English. In another language, read `drive ui` and tap what it prints.
- Every `drive start` without `--language` goes back to English.
- A recorded trip must stay metric: see [Trips](./trips.md).
