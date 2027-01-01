The **Codes** tab reads the standard OBD-II fault codes from the computers that watch over emissions: the engine and, on some cars, the gearbox. For other computers, see [Modules](/docs/modules/).

## Read the codes

Turn the ignition on and tap **Read**.

| Kind      | What it means                                                                                                            |
| --------- | ------------------------------------------------------------------------------------------------------------------------ |
| Stored    | The car has confirmed the fault. The check-engine light is usually on.                                                   |
| Pending   | Seen once, not confirmed yet. It can turn into a stored code, or go away.                                                |
| Permanent | Can't be cleared by hand. The car erases it once its own tests find the fault gone. Older cars often don't report these. |

Each standard code has a short description, in English for now. Some codes are defined by the car maker, and the app says so.

If one of the car's computers doesn't answer, the app says that something is missing. It doesn't show an empty list as good news.

## Freeze frame

When the car confirms a fault, it saves the conditions at that moment: speed, temperature, load and so on. They show whether the fault appeared cold or hot, at idle or under load.

Some cars save only the code and give 0 for every value. The app then says so instead of showing zeros as real conditions.

## Readiness monitors

These are the car's emissions self-tests, which inspection stations also read. They start again after the codes are cleared or the battery is disconnected.

To complete them, start from cold and drive for 20 to 30 minutes, mixing town driving, a stretch at a steady speed and some idling. Some take several days.

## Detailed test results

Many cars that use CAN also report what they measured in each self-test, with the limits they use. A weak part can show here before there is a fault code. A result close to a limit isn't a fault, and can be normal for your car: read it again after a few weeks to see whether it moves.

## Clear the codes

1. Turn the engine off, and leave the ignition on.
2. Write the codes down first.
3. Tap **Clear codes**. The app asks before it sends anything.

Clearing also erases the freeze frame and restarts the readiness monitors, so you'll have to drive before an emissions inspection. **It doesn't repair anything:** if the fault is still there, the code comes back.
