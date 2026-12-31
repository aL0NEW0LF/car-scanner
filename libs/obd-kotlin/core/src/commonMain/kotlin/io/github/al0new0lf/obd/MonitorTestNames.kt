package io.github.al0new0lf.obd

/** English names for what a [MonitorTest] is about, in this project's own words. */
public object MonitorTestNames {

    /**
     * The system behind a monitor ID ([MonitorTest.monitorId]), e.g. "Catalyst, bank 1". Null if the standard
     * leaves the ID to the car maker, or this library doesn't know it. Bank 1 is the side of cylinder 1, and
     * sensor 1 the one closest to the engine.
     */
    public fun monitor(id: Int): String? = when (id) {
        in 0x01..0x10 -> "Oxygen sensor, ${bankAndSensor(id - 0x01)}"
        in 0x21..0x24 -> "Catalyst, ${bank(id - 0x21)}"
        in 0x31..0x34 -> "EGR, ${bank(id - 0x31)}"
        in 0x35..0x38 -> "Valve timing (VVT), ${bank(id - 0x35)}"
        0x39 -> "Fuel vapour leak (EVAP), cap off or 3.8 mm"
        0x3A -> "Fuel vapour leak (EVAP), 2.3 mm"
        0x3B -> "Fuel vapour leak (EVAP), 1 mm"
        0x3C -> "Fuel vapour leak (EVAP), 0.5 mm"
        0x3D -> "Fuel vapour purge flow"
        in 0x41..0x50 -> "Oxygen sensor heater, ${bankAndSensor(id - 0x41)}"
        in 0x61..0x64 -> "Heated catalyst, ${bank(id - 0x61)}"
        in 0x71..0x74 -> "Secondary air ${id - 0x70}"
        in 0x81..0x84 -> "Fuel system, ${bank(id - 0x81)}"
        in 0x85..0x86 -> "Boost pressure, ${bank(id - 0x85)}"
        in 0x90..0x91 -> "NOx trap, ${bank(id - 0x90)}"
        in 0x98..0x99 -> "NOx catalyst, ${bank(id - 0x98)}"
        0xA1 -> "Misfires, all cylinders"
        in 0xA2..0xAD -> "Misfires, cylinder ${id - 0xA1}"
        in 0xB0..0xB1 -> "Particulate filter, ${bank(id - 0xB0)}"
        else -> null
    }

    /**
     * What a test ID ([MonitorTest.testId]) measures; null from `80` on, where the car maker decides, and for
     * IDs the standard doesn't use.
     */
    public fun test(id: Int): String? = TESTS.getOrNull(id - 1)

    private fun bank(index: Int) = "bank ${index + 1}"

    /** The IDs go through the 4 sensors of a bank, then the next bank. */
    private fun bankAndSensor(index: Int) = "${bank(index / 4)}, sensor ${index % 4 + 1}"

    private val TESTS = listOf(
        "Voltage taken as the change from rich to lean",
        "Voltage taken as the change from lean to rich",
        "Low voltage the switching time is measured from",
        "High voltage the switching time is measured from",
        "Switching time, rich to lean",
        "Switching time, lean to rich",
        "Lowest voltage",
        "Highest voltage",
        "Time between two switches",
        "Length of a full cycle",
        "Average over the last 10 trips",
        "This trip or the last one",
    )
}
