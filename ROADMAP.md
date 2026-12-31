# Roadmap

Where the project is going and where help is most useful. This is a plan, not a promise: priorities
change with what contributors bring and what real cars teach us. Each item gets a tracking issue
before work starts; comment there if you want to take it on.

## Principles

- **Read first.** New features read from the car. Anything that changes the car's state stays
  behind the library's write guard and asks the user in the app (see [SECURITY.md](SECURITY.md)).
- **Real adapters, real cars.** Cheap clone adapters are the main target. Every quirk fixed gets a
  test built from the adapter's actual replies.
- **The library stays independent.** `libs/obd-kotlin/` never depends on anything in `apps/`, and
  `obd-core` stays Kotlin Multiplatform.
- **Privacy.** Nothing read from the car leaves the phone unless the user sends it, and the VIN is
  always redacted in logs and shared files. Downloads (OBDb definitions) happen only when the user
  asks for them.

## Already there

Library `0.10.0`, app `0.4.2`: Bluetooth Classic, Bluetooth LE and Wi-Fi adapters; protocol
detection; live data with multi-PID requests; stored, pending and permanent fault codes with
descriptions; freeze frame; readiness monitors; battery voltage; automatic reconnection; trip
recording to CSV, with charts of a saved trip; a raw console; session recording and replay; and a
simulator, so everything works without a car.

New in library `0.4.0` and app `0.2.0`:

- **UDS building blocks** (`obd-core`): diagnostic session control, tester present, read data by
  identifier (`22`) and read DTC information (`19`). Read-only.
- **Multi-module simulator** (`obd-simulator`): simulated gearbox, ABS and body modules answering UDS
  requests, and a demo whose engine codes were just cleared.
- **Module scan** (library and app): finds the modules that answer, shows their part and software
  numbers and reads their fault codes.
- **Used-car check** (app): fault codes, readiness monitors and signs of a recent clear, with a
  verdict and a report to share.
- **Manufacturer values from the [OBDb](https://github.com/OBDb)** (`obd-signalsets` and app): the
  app downloads the signal definitions of the car the user picks and reads them, once or live on the
  dashboard. No OBDb data is bundled; the app credits it.

New in library `0.7.0` and app `0.3.0`:

- **Detailed self-test results** (mode 06, library and app): what the car measured in each test and its
  limits, on the Codes tab and in the used-car check.
- **More kinds of module addresses** (library and app): the module scan and the OBDb values also reach
  modules on 29-bit CAN and those with extended addresses, as in BMW and Mini cars.
- **Adapter identification** (library and app): recognises STN-based adapters such as OBDLink, finds out
  what the connected adapter accepts, and warns where a feature needs a better one.

## Known problems

All of them are rare. A session log from a car or an adapter that shows one helps the most.

| Problem | What is known |
|---|---|
| **Some clones never connect to older K-line cars** | They answer `OK` to `ATH1` (show the sender's address) but leave the address out, so the reply is misread. To fix. |
| **A CAN error may be blamed on the ignition** | In the detailed self-tests (mode 06). Not confirmed yet: to check, then fix. |
| **A slow module's answer can get lost on CAN** | With adapters older than ELM327 v2.1, which stop listening too early. This comes from the adapter, so no fix is planned; see the [library's README](libs/obd-kotlin/README.md). |

## Now: real-world testing and reach

| Item | What it involves | Good for a first contribution? |
|---|---|---|
| **Real-car validation** | Run the app on as many car and adapter combinations as possible and turn the session logs into test fixtures. Every report helps, including "it works". | Yes: use the adapter report template |
| **Adapter compatibility list** | A table in the docs of tested adapters (clones, vLinker, OBDLink…) and cars, with what works, built from those reports. | Yes |
| **More translations** | The app speaks English, French and Arabic. Next: corrections from native speakers, and any other language, through a translation platform. | Yes |
| **Distribution** | Publish the app on IzzyOnDroid, then F-Droid. The APK is about 4 MB, well under IzzyOnDroid's 30 MB limit. | |
| **Wider phone support** | The app runs on Android 12 and later, but has only been tried on emulators below Android 16: reports from real phones with Android 12 to 15 help. Android 8 to 11 would also need the older Bluetooth and location permissions. | Yes: use the adapter report template |

## Next: more useful every day

| Item | What it involves |
|---|---|
| **Live warnings** | Warn while driving, for example when the coolant is too hot or the battery voltage too low. |
| **History per car** | Keep past fault codes, checks and trips together for each car, on the phone only. |
| **OBDb on real cars** | Check the OBDb definitions on real cars, and send discoveries and test cases back to the OBDb. |

## Also possible

Not planned in any order yet. An issue that says how you would use one helps to choose.

| Item | What it involves |
|---|---|
| **Fuel use and cost per trip** | Work it out from the values that the car reports, which differ from car to car. |
| **More standard live values** | Such as the oxygen sensors: decoding them in the library, then offering them on the dashboard. |
| **Fault code descriptions in French and Arabic** | They are only in English today, and have to be written in the project's own words. |
| **Trips on a map** | Optional, as it needs the phone's location. The location must stay on the phone like the rest of the trip. |
| **BMW i3 and plug-in hybrid battery values** | Still to be decided. The app leaves this module out for safety: on some cars, another module could misread a request to it as a command that changes something. |

## Later

| Item | What it involves |
|---|---|
| **Module scan on K-line cars** | The scan and the OBDb values only reach modules on CAN. It would mostly help the scan, as hardly any OBDb definitions use K-line. |
| **Desktop app** | A separate app in Rust, with its own OBD library written from scratch: [car-scanner-desktop](https://github.com/aL0NEW0LF/car-scanner-desktop). Features are ported to it once they have settled here. |
| **USB adapters on Android** | A USB serial transport in its own module, so the published library doesn't gain extra dependencies. |
| **Long requests and bus monitoring** | ISO-TP requests longer than 7 bytes and filtered bus monitoring, on adapters that support them (STN chips). |
| **More Kotlin Multiplatform targets** | iOS or native targets for `obd-core`, if someone needs them and can test them. |

## Research: workshop functions

These functions change the car's state. Manufacturers don't publish how to trigger them, so each
one has to be worked out per car: which module, which request, which session, whether it needs a
security unlock, and which conditions must hold first. For now this is **research and documentation
only**. Code for them isn't accepted yet (see [When they can become code](#when-they-can-become-code)).

Research means recording what a professional diagnostic tool sends while it performs the function
on a real car, documenting the sequence for that module's part and software number, and checking
it on a bench module. It never means guessing write requests on a car.

Ordered from lowest to highest risk:

| Function | What it does | Risk |
|---|---|---|
| **Service interval reset** | Resets the oil or inspection reminder in the instrument cluster. | Low |
| **Battery registration** | Tells the car a new battery was fitted, so charging adapts (mostly VAG and BMW). | Low to medium |
| **Throttle and EGR adaptation** | Relearns the throttle body or EGR valve end positions after cleaning or replacement. | Medium |
| **Steering angle calibration** | Sets the steering angle sensor's zero after alignment or replacement. A wrong value makes the stability control misbehave. | Medium |
| **Actuator tests** | Switches a fan, pump, relay or injector on and off to test it. Running an injector can flood a cylinder; a fan can catch hands. | Medium |
| **Electric parking brake service mode** | Retracts the rear calipers to change brake pads. They move while someone works on them. | High |
| **DPF regeneration** | Burns off soot in the diesel particulate filter. The exhaust gets very hot, so it needs strict conditions and monitoring. | High |
| **Injector coding** | Enters each injector's calibration code after replacement. Usually needs a security unlock. Wrong codes make the engine run badly. | Medium to high |
| **Comfort coding** | Changes options such as lights, locks or chimes. Usually needs a security unlock, and a failed write can disable a module. | Medium |

A function that needs a security unlock is only implemented if the unlock can be implemented
legally, without leaked manufacturer material.

### When they can become code

A function can move from research to code when:

1. The multi-module simulator can test the function (the UDS building blocks and module scan it
   builds on are done).
2. Its sequence was recorded from a real tool, checked on a bench module, and confirmed on at
   least two real cars, for each module part and software number it will run on. The app refuses
   it on any other version.
3. It runs behind the write guard, only on adapters that can do it reliably (a wired or STN-based
   adapter, not a Bluetooth clone), and only after the app shows its conditions (engine off, battery
   charger connected, and so on) and the user confirms.
4. Every write is logged in the session log.

Moving the first function to code also needs [CONTRIBUTING.md](CONTRIBUTING.md) and
[SECURITY.md](SECURITY.md) updated to match.

## Not planned

These are out of scope. Proposals to change that need an issue and agreement first.

- **Workshop functions as code, until the conditions above are met.**
- **Flashing or replacing modules.** ELM327-class adapters aren't reliable enough for it.
- **Immobiliser, key programming or security bypasses.** Never: these are for authorised workshops
  only.
- **Data from manufacturers' proprietary or leaked diagnostic databases.** Only data we may
  legally redistribute goes in.

## How to help

- **Have a car and an adapter?** Run the app, then use "Send diagnostics" on the Connect screen to
  file an adapter report. VINs are masked automatically.
- **Work with a professional diagnostic tool and a CAN logger?** Recordings of workshop functions
  on real cars help the research track. Redact the VIN, and note the car and the module's part and
  software numbers.
- **Speak another language?** Correct the French or Arabic texts, or add a language.
- **Want to code?** Pick an item above, comment on its issue, and read
  [CONTRIBUTING.md](CONTRIBUTING.md) first.
