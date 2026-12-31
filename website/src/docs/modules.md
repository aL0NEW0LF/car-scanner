A car has many computers, called modules: engine, gearbox, ABS, airbag, instrument cluster and more. The **Modules** tab finds those it can reach, and reads what each says about itself and its fault codes. It never changes or clears anything there.

## Scan

Tap **Scan for modules**. By default, the app asks the standard addresses, where the engine and often the gearbox answer. For each module it shows what it reports: name, part number, software and hardware versions, and fault codes.

The scan only works on cars that use CAN, which is most cars from about 2008.

## Why the ABS and airbag are missing

Car makers choose the addresses of their other modules, and there is no standard list. The app doesn't guess, so it finds those modules only if you add their addresses.

## Add an address

1. Find the addresses for your exact car: in its documentation, or in the [OBDb](https://github.com/OBDb).
2. Under **More addresses**, enter the pair: request first, then reply.
3. Scan again.

| Kind                         | Example             |
| ---------------------------- | ------------------- |
| 11-bit CAN                   | `760/768`           |
| 29-bit CAN                   | `18DA28F1/18DAF128` |
| Extended, as in BMW and Mini | `6F1:12/612`        |

Only add a pair if you know that it belongs to your car.

## When an address doesn't answer

It doesn't mean that the car lacks the module. It may use another address, or be reachable only through another module. The app lists these addresses with the reason.
