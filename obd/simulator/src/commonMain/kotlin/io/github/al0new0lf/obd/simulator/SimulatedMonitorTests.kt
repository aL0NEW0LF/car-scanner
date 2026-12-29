package io.github.al0new0lf.obd.simulator

import io.github.al0new0lf.obd.simulator.SimulatedEcu.Reply

/**
 * The engine's detailed self-test results (mode 06), which agree with its fault codes and readiness monitors:
 * the test behind a code is outside its limits, and one that hasn't run since the codes were cleared reports
 * zeros. The catalyst is weak: with its code cleared, it ends up close to its limit, without a code. So is the
 * heater of the second oxygen sensor, from the start.
 */
internal object SimulatedMonitorTests {

    /** Unit and scaling IDs. */
    private const val COUNT = 0x24
    private const val MILLISECONDS = 0x10
    private const val VOLTS = 0x0B
    private const val OHMS = 0x14
    private const val RATIO = 0x05 // 1/32768 a step
    private const val PASCALS = 0xFE // signed, 0.25 a step
    private const val PERCENT = 0xAF // signed, 0.01 a step

    private const val NO_MIN = 0
    private const val NO_MAX = 0xFFFF
    private const val NO_MIN_SIGNED = -0x8000

    private const val AVERAGE_TEST = 0x0B
    private const val TRIP_TEST = 0x0C

    /** The readiness monitors' bits in PID 01: continuous ones in byte B, the others in byte D. */
    private const val MISFIRE_INCOMPLETE = 0x10
    private const val FUEL_INCOMPLETE = 0x20
    private const val CATALYST_INCOMPLETE = 0x01
    private const val EVAP_INCOMPLETE = 0x04
    private const val SENSOR_INCOMPLETE = 0x20
    private const val HEATER_INCOMPLETE = 0x40

    private class Test(val id: Int, val scaling: Int, val value: Int, val min: Int, val max: Int)

    private val MONITORS = setOf(0x01, 0x02, 0x21, 0x3B, 0x3C, 0x41, 0x42, 0x81, 0xA1, 0xA2, 0xA3, 0xA4)

    /** [parameters] of the request: one monitor ID. [status]: the 4 bytes of PID 01. [codes]: stored or pending. */
    fun reply(parameters: List<Int>, status: List<Int>, codes: Set<String>): Reply {
        val id = parameters.singleOrNull() ?: return Reply.NoData
        if (id % 0x20 == 0) {
            if (id != 0 && MONITORS.none { it > id }) return Reply.NoData
            return Reply.Positive(listOf(0x46, id) + supportMask(id))
        }
        if (id !in MONITORS) return Reply.NoData
        val hasRun = hasRun(id, status)
        val records = tests(id, codes).flatMap { test ->
            val numbers = if (hasRun) listOf(test.value, test.min, test.max) else listOf(0, 0, 0)
            listOf(id, test.id, test.scaling) + numbers.flatMap { listOf((it shr 8) and 0xFF, it and 0xFF) }
        }
        return Reply.Positive(listOf(0x46) + records)
    }

    private fun hasRun(id: Int, status: List<Int>): Boolean = when (id) {
        0x01, 0x02 -> status[3] and SENSOR_INCOMPLETE
        0x21 -> status[3] and CATALYST_INCOMPLETE
        0x3B, 0x3C -> status[3] and EVAP_INCOMPLETE
        0x41, 0x42 -> status[3] and HEATER_INCOMPLETE
        0x81 -> status[1] and FUEL_INCOMPLETE
        else -> status[1] and MISFIRE_INCOMPLETE
    } == 0

    private fun tests(id: Int, codes: Set<String>): List<Test> = when (id) {
        0x01 -> listOf(
            Test(0x05, MILLISECONDS, value = 48, NO_MIN, max = 120),
            Test(0x06, MILLISECONDS, value = 55, NO_MIN, max = 120),
        )
        0x02 -> listOf(
            Test(0x07, VOLTS, value = 95, NO_MIN, max = 250),
            Test(0x08, VOLTS, value = 742, min = 600, NO_MAX),
        )
        // How well the catalyst stores oxygen, from 0 to 1.
        0x21 -> listOf(Test(0x80, RATIO, value = if ("P0420" in codes) 18_350 else 23_900, min = 22_938, NO_MAX))
        0x3B -> listOf(Test(0x81, PASCALS, value = -312, NO_MIN_SIGNED, max = -200))
        0x3C -> listOf(Test(0x82, PASCALS, value = -284, NO_MIN_SIGNED, max = -240))
        0x41 -> listOf(Test(0x81, OHMS, value = 9, min = 2, max = 30))
        0x42 -> listOf(Test(0x81, OHMS, value = 28, min = 2, max = 30))
        // The long-term correction, in %: the engine runs lean.
        0x81 -> listOf(Test(0x82, PERCENT, value = if ("P0171" in codes) 860 else 610, min = -800, max = 800))
        0xA1 -> misfires(average = if ("P0301" in codes) 67 else 13, trip = if ("P0301" in codes) 74 else 15, NO_MAX)
        0xA2 -> misfires(average = if ("P0301" in codes) 66 else 12, trip = if ("P0301" in codes) 71 else 14, max = 50)
        0xA3 -> misfires(average = 1, trip = 0, max = 50)
        else -> misfires(average = 0, trip = 3, max = 50)
    }

    private fun misfires(average: Int, trip: Int, max: Int) = listOf(
        Test(AVERAGE_TEST, COUNT, average, NO_MIN, max),
        Test(TRIP_TEST, COUNT, trip, NO_MIN, max),
    )

    private fun supportMask(base: Int): List<Int> {
        val supported = MONITORS.filter { it in base + 1..base + 0x1F } +
            listOfNotNull((base + 0x20).takeIf { next -> MONITORS.any { it > next } })
        val bits = supported.fold(0L) { bits, id -> bits or (1L shl (base + 0x20 - id)) }
        return listOf(24, 16, 8, 0).map { ((bits shr it) and 0xFF).toInt() }
    }
}
