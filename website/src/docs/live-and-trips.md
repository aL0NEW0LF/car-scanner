The **Live** tab shows what the engine is doing right now. A trip records it.

## The dashboard

The dashboard shows the values your car supports, out of these: engine speed, vehicle speed, coolant temperature, engine load, throttle, intake pressure and temperature, air flow, timing advance, fuel trims, voltages, ambient temperature, barometric pressure, fuel level, oil temperature and time since start.

- **Tap a tile** to see its chart, with the lowest, average and highest value.
- **Choose values** picks what is shown and in which order. Fewer values refresh faster.
- **Your car's own values** can be there too, up to 8 of them. Pin them on the [Car data](/docs/car-data/) tab.

The screen stays on while the tab is open. You can turn that off in the settings.

## Record a trip

1. On the **Live** tab, tap **Record trip**.
2. Drive. You can leave the app or turn the screen off: recording continues, with a notification that has a **Stop** button.
3. Tap **Stop**.

If the car stops answering for five minutes, because you parked for example, the trip is saved and the recording ends by itself.

> Set everything up before you drive off, or let a passenger do it.

## Look at a trip

On the **Trips** tab, tap **View** to see a chart of each value over the whole trip. Touch a chart to see one reading. Where the line stops, there was no reading.

## Export a trip

Each trip is a CSV file that opens in Excel, Google Sheets or Python. **Share** sends it to another app, and **Save as** puts it where you want.

There is one row per refresh. The first two columns are `timestamp` and `elapsed_s`, and each value has its own column with its unit in the name. Trip files stay in metric units whatever you chose in the settings, so the columns are always the same.
