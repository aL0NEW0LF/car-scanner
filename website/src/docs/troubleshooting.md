Start with the plain causes: the ignition is on, the adapter sits firmly in the port, and no other app is connected to it.

## The adapter isn't in the list

- **Bluetooth:** pair it in Android's settings first, with **Pair new**. The PIN is usually `1234` or `0000`.
- **Bluetooth LE:** these don't show up under **Paired devices**. Use **Scan** under **Bluetooth LE adapters**.
- **Nothing at all:** the app needs the "Nearby devices" permission. If Android no longer asks for it, allow it in the app's settings, under Permissions.

## The Wi-Fi adapter doesn't answer

- Check that the phone is still on the adapter's network. Android likes to leave a network that has no internet.
- On Android 17 or later, tap **Connect over Wi-Fi** again and allow access to the local network.
- A few adapters use another address or port: look in the adapter's manual and change them on the **Connect** tab.

## The adapter answers, but the car doesn't

- Turn the ignition on. In many cars, the engine's computer sleeps without it.
- Unplug the adapter, wait a few seconds and plug it back in.
- On an older car, connecting can take longer, because the app tries several protocols.

## Values are slow

The adapter reads values one after another. Under **Choose values** on the **Live** tab, keep only those you need. Older cars that don't use CAN are slower.

## Values or modules are missing

The app only shows the values that the car says it has. For values beyond the standard ones, see [Car data](/docs/car-data/). For the ABS, the airbag and others, see [Modules](/docs/modules/).

## Send diagnostics

If your adapter or car should work and doesn't, tap **Send diagnostics** on the **Connect** tab. It also works after a failed connection. It contains:

- the session log: everything the adapter sent and received, with the VIN masked
- the result, and any error
- the adapter's name, your phone's model, and the Android and app versions

There is no Bluetooth address and no location in it, and nothing is sent until you choose where it goes. **Report on GitHub** saves the log and opens the report form with the details filled in: add your car, and attach the log.

A log like this can be replayed as a test, so a problem with your adapter can be fixed without having it here.
