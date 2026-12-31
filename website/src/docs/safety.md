The app reads. The few things it can change, it asks about first.

## While driving

Use the app while parked, or let a passenger use it. If you record a trip, start it before you drive off.

## What can change something in the car

| Action                    | Where           | What happens first                                           |
| ------------------------- | --------------- | ------------------------------------------------------------ |
| Clearing the fault codes  | **Codes** tab   | The app asks you to confirm                                  |
| A raw request that writes | **Console** tab | The app asks you to confirm, and says where the request goes |
| Everything else           | All other tabs  | Only reads                                                   |

A few [car data](/docs/car-data/) values need a module to be put in a diagnostic session for reading. The module leaves it afterwards.

## The write guard

The library under the app refuses requests that change the car unless an app has explicitly allowed them. That covers clearing codes, writes, routines, resets and security access. Finding a way around this guard counts as a [security issue](https://github.com/aL0NEW0LF/car-scanner/blob/main/SECURITY.md): please report it privately.

## What the app doesn't do

- Code or configure modules
- Reset service intervals, regenerate particulate filters or calibrate sensors
- Anything with immobilisers or keys

The [roadmap](https://github.com/aL0NEW0LF/car-scanner/blob/main/ROADMAP.md) explains why, and what would have to be true before that changes.
