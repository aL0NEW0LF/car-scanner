The app talks to ELM327-compatible adapters: small plugs for the car's OBD port, from a few euros up. It is made with the cheap clones in mind.

## Kinds of adapters

| Connection        | Works with the app | Good to know                                |
| ----------------- | ------------------ | ------------------------------------------- |
| Bluetooth Classic | Yes                | Pair it in Android's settings first         |
| Bluetooth LE      | Yes                | Found with a scan, most need no pairing     |
| Wi-Fi             | Yes                | The phone has to join the adapter's network |
| USB               | Not on Android     | Planned for the desktop app                 |

## What has been tested

**So far, the app has mostly been tested with its built-in simulator.** Tests with real cars and adapters are only starting, so there is no list of tested adapters yet.

Your result helps to make that list, even if everything works. On the **Connect** tab, tap **Send diagnostics**, then **Report on GitHub**: it fills in the [report form](https://github.com/aL0NEW0LF/car-scanner/issues/new?template=adapter_report.yml) for you, with the VIN masked.

## Clones and better adapters

Most cheap adapters are clones of the ELM327. Many claim a version whose commands they don't all have. Once connected, the app asks the adapter what it can really do, and shows what it found on the **Connect** tab: an STN chip (as in OBDLink adapters), an ELM327 or compatible, or what looks like a clone.

A clone is enough for live values, fault codes and the used-car check on most cars. A better adapter makes a difference when you read [other modules](/docs/modules/) or [car data](/docs/car-data/):

- **Long replies from some modules** need custom flow control. Without it, some names and long lists of fault codes may be missing.
- **Some cars, such as BMW and Mini**, need extended addressing. Without it, those modules can't be read.

The app warns you on those tabs when your adapter lacks one of these.

## Protocols

| Protocol                   | Cars                                         | Status                               |
| -------------------------- | -------------------------------------------- | ------------------------------------ |
| CAN (ISO 15765-4)          | Most cars from about 2008, many earlier ones | Tested with the simulator            |
| ISO 9141-2, KWP2000, J1850 | Older cars                                   | Written, not tried on a real car yet |

The app finds the protocol by itself.
