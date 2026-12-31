You need a phone with Android 12 or later, and an ELM327-compatible adapter that speaks Bluetooth or Wi-Fi. No adapter yet? Install the app anyway: its [demo cars](#try-it-without-a-car) work without one.

## Install the app

1. On your phone, open the [latest release](https://github.com/aL0NEW0LF/car-scanner/releases/latest) and download `carscanner-X.Y.Z.apk`.
2. Open the file. Android asks you to allow installs from your browser or file manager first.
3. Open **Car Scanner**.

Updates install over the version you have, and keep your trips and settings. To hear about new versions, follow the releases on GitHub, or add the repository to an app such as [Obtainium](https://github.com/ImranR98/Obtainium).

## Plug in the adapter

1. Plug the adapter into the car's OBD port. It is usually under the dashboard, near the steering column.
2. Turn the ignition on. The engine can run, but doesn't have to.

Most petrol cars sold in the EU since 2001 and diesels since 2004 have a port that the app can read, and so do most cars sold in the US since 1996.

## Connect

How you connect depends on the adapter. If you don't know which kind you have, see [Adapters](/docs/adapters/).

### Bluetooth

1. On the **Connect** tab, tap **Pair new** and pair the adapter in Android's settings. It is often called "OBDII", and its PIN is usually `1234` or `0000`.
2. Back in the app, pick it under **Paired devices**.

### Bluetooth LE

These adapters are often sold as iPhone-compatible, and most don't need pairing. Tap **Scan** under **Bluetooth LE adapters**, then pick yours. A few only talk to a paired phone: Android then asks you to pair while the app connects.

### Wi-Fi

1. Join the adapter's Wi-Fi network, often called "WiFi_OBDII" or "V-LINK". Android may warn that it has no internet: stay connected anyway.
2. Tap **Connect over Wi-Fi**. The address is nearly always `192.168.0.10`, port `35000`, which is already filled in.

On Android 17 or later, the app asks for permission to reach devices on the local network. It can't reach the adapter without it.

## Try it without a car

At the bottom of the **Connect** tab are demo adapters, each with a simulated car behind it. Every tab works with them.

| Demo                     | What it shows                                                                                   |
| ------------------------ | ----------------------------------------------------------------------------------------------- |
| Ibiza 1.2 engine running | Live values on a drive, fault codes, and several modules                                        |
| Codes just cleared       | What the [used-car check](/docs/used-car-check/) finds when a seller has just cleared the codes |
| Gearbox fault            | A check-engine light that comes from the gearbox                                                |
| Car on 29-bit CAN        | A car with longer module addresses, as many Hondas, Fiats and Volvos have                       |
| Flaky clone adapter      | A slow adapter that drops replies                                                               |
| Ignition off             | An adapter that answers while the car doesn't                                                   |

## If the connection drops

The app reconnects by itself, and keeps trying for up to two minutes. A trip that is being recorded continues in the same file, unless the adapter was moved to another car meanwhile.

If it doesn't connect at all, see [Troubleshooting](/docs/troubleshooting/).
