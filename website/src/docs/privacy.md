Car Scanner has no account, no ads and no analytics. What it reads from your car stays on your phone, unless you send it somewhere yourself.

## The app

**On your phone:** recorded trips, settings, the car you picked and its definitions. Android's cloud backup skips them. They only move along when you copy your data directly to a new phone. Uninstalling the app deletes them.

**On the network:** the app talks to your adapter. It uses the internet for one thing only, the **Car data** tab: when you open the list of cars, pick a car or update its definitions, the app downloads them from GitHub. GitHub then sees your IP address and which car you picked. Nothing read from the car is sent.

**When you share something:** trips, reports and diagnostics go only where you send them. Diagnostics contain the adapter's name, your phone's model, the Android and app versions, and the session log. They have no Bluetooth address and no location. If you report on GitHub, what you post there is public.

## The VIN

The VIN identifies your car, and through it possibly you. The app shows it, but doesn't store it. It is masked in session logs and diagnostics, where only the manufacturer's code is kept, and left out of the used-car report. Please hide it too when you share screenshots.

## Permissions

| Permission                           | Why                                                                                                        |
| ------------------------------------ | ---------------------------------------------------------------------------------------------------------- |
| Nearby devices                       | To find and talk to Bluetooth adapters. The app declares that it doesn't use it to work out your location. |
| Internet                             | For Wi-Fi adapters, and to download car definitions                                                        |
| Local network (Android 17 and later) | For Wi-Fi adapters                                                                                         |
| Notifications                        | To show that a trip is being recorded                                                                      |
| Foreground service, wake lock        | To keep recording a trip while the screen is off                                                           |
| Change network state                 | To reach a Wi-Fi adapter whose network has no internet                                                     |

## This website

The site has no cookies, no analytics and nothing loaded from other sites. It is hosted on GitHub Pages: GitHub may log visitors' IP addresses for security, as described in [its privacy statement](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement).

## Questions

Open an [issue on GitHub](https://github.com/aL0NEW0LF/car-scanner/issues), or read the [source code](https://github.com/aL0NEW0LF/car-scanner): all of this can be checked there.
