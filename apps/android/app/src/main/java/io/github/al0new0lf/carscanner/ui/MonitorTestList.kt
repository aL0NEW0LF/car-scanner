package io.github.al0new0lf.carscanner.ui

import io.github.al0new0lf.carscanner.R
import io.github.al0new0lf.obd.MonitorTest
import io.github.al0new0lf.obd.MonitorTestNames
import io.github.al0new0lf.obd.MonitorTestStatus
import java.util.Locale
import kotlin.math.abs

/*
 * The detailed self-test results (mode 06) put in order and into words, for the Codes tab and the
 * used-car check.
 */

/** How near to a limit counts as close: this part of the room between the limits, or of the only limit. */
private const val CLOSE = 0.10

/** Test IDs of voltages that the car only uses to tell rich from lean: settings, not measurements. */
private val SETTINGS = 0x01..0x04

/**
 * Whether a result within its limits is close to one. There is no standard for this, so it leaves out
 * whatever it can't judge:
 * - A limit of 0 is usually where a scale starts or a deviation is ideal: being near it says nothing.
 * - With a single limit, "10% of it" needs a scale that starts at 0, which °C doesn't.
 */
internal fun isCloseToLimit(test: MonitorTest): Boolean {
    if (test.status != MonitorTestStatus.Passed || test.testId in SETTINGS) return false
    val min = test.min?.takeIf { it.isNotZero() }
    val max = test.max?.takeIf { it.isNotZero() }
    val room = when {
        min != null && max != null -> max - min
        test.unit == "°C" -> return false
        else -> abs(min ?: max ?: return false)
    }
    // No room at all: both limits are the value itself.
    if (room <= 0) return false
    return (min != null && test.value - min <= room * CLOSE) || (max != null && max - test.value <= room * CLOSE)
}

// Some scales reach 0 through an offset, so rounding can leave a trace.
private fun Double.isNotZero() = abs(this) > 1e-9

/** The results in the order that matters, each group in the car's own order. */
internal class MonitorTestGroups(results: List<MonitorTest>) {
    val failed: List<MonitorTest> = results.filter { it.status == MonitorTestStatus.Failed }
    val close: List<MonitorTest> = results.filter { isCloseToLimit(it) }

    /** With a result first, then those that haven't run. */
    val others: List<MonitorTest> = (results - (failed + close).toSet()).sortedBy { it.status == MonitorTestStatus.NotRun }

    val withinLimits: Int = results.count { it.status == MonitorTestStatus.Passed }
    val notRun: Int = results.count { it.status == MonitorTestStatus.NotRun }

    /** More than one ECU answered, so the names need to say which. */
    val severalEcus: Boolean = results.map { it.ecu }.distinct().size > 1
}

/** A monitor ID's name in the user's language; its number if the car maker defined it. */
internal fun monitorIdLabel(id: Int): UiText = when (id) {
    in 0x01..0x10 -> bankAndSensor(R.string.detailed_tests_o2_sensor, id - 0x01)
    in 0x21..0x24 -> uiText(R.string.detailed_tests_catalyst, id - 0x20)
    in 0x31..0x34 -> uiText(R.string.detailed_tests_egr, id - 0x30)
    in 0x35..0x38 -> uiText(R.string.detailed_tests_vvt, id - 0x34)
    0x39 -> uiText(R.string.detailed_tests_evap_cap)
    0x3A -> uiText(R.string.detailed_tests_evap_leak, "2.3")
    0x3B -> uiText(R.string.detailed_tests_evap_leak, "1")
    0x3C -> uiText(R.string.detailed_tests_evap_leak, "0.5")
    0x3D -> uiText(R.string.detailed_tests_purge_flow)
    in 0x41..0x50 -> bankAndSensor(R.string.detailed_tests_o2_heater, id - 0x41)
    in 0x61..0x64 -> uiText(R.string.detailed_tests_heated_catalyst, id - 0x60)
    in 0x71..0x74 -> uiText(R.string.detailed_tests_secondary_air, id - 0x70)
    in 0x81..0x84 -> uiText(R.string.detailed_tests_fuel_system, id - 0x80)
    in 0x85..0x86 -> uiText(R.string.detailed_tests_boost, id - 0x84)
    in 0x90..0x91 -> uiText(R.string.detailed_tests_nox_trap, id - 0x8F)
    in 0x98..0x99 -> uiText(R.string.detailed_tests_nox_catalyst, id - 0x97)
    0xA1 -> uiText(R.string.detailed_tests_misfires_all)
    in 0xA2..0xAD -> uiText(R.string.detailed_tests_misfires_cylinder, id - 0xA1)
    in 0xB0..0xB1 -> uiText(R.string.detailed_tests_particulate_filter, id - 0xAF)
    // A newer library may know more names, in English.
    else -> MonitorTestNames.monitor(id)?.let(::rawText) ?: uiText(R.string.detailed_tests_monitor_number, hex2(id))
}

private fun bankAndSensor(name: Int, index: Int): UiText = uiText(name, index / 4 + 1, index % 4 + 1)

private val TEST_NAMES = listOf(
    R.string.detailed_tests_test_rich_lean_voltage,
    R.string.detailed_tests_test_lean_rich_voltage,
    R.string.detailed_tests_test_low_switch_voltage,
    R.string.detailed_tests_test_high_switch_voltage,
    R.string.detailed_tests_test_rich_lean_time,
    R.string.detailed_tests_test_lean_rich_time,
    R.string.detailed_tests_test_lowest_voltage,
    R.string.detailed_tests_test_highest_voltage,
    R.string.detailed_tests_test_between_switches,
    R.string.detailed_tests_test_period,
    R.string.detailed_tests_test_misfire_average,
    R.string.detailed_tests_test_misfire_trip,
)

/** What a test measures; its number if the car maker defined it. */
internal fun monitorTestLabel(testId: Int): UiText = TEST_NAMES.getOrNull(testId - 1)?.let { uiText(it) }
    ?: MonitorTestNames.test(testId)?.let(::rawText)
    ?: uiText(R.string.detailed_tests_test_number, hex2(testId))

/** The monitor's name, with its ECU's address if [severalEcus] answered. */
internal fun monitorLabelOf(test: MonitorTest, severalEcus: Boolean): UiText {
    val name = monitorIdLabel(test.monitorId)
    return if (severalEcus && test.ecu.isNotEmpty()) uiText(R.string.detailed_tests_name_with_ecu, name, test.ecu) else name
}

/** Monitors that couldn't be read; `20`, `40`… stand for the list of the 32 after them. */
internal fun unreadMonitorsText(ids: List<Int>): UiText = UiText.Joined(
    ids.map { id ->
        if (id % 0x20 == 0) {
            uiText(R.string.detailed_tests_range, hex2(id + 1), hex2((id + 0x20).coerceAtMost(0xFF)))
        } else {
            monitorIdLabel(id)
        }
    },
    uiText(R.string.code_list_separator),
)

/** "0.745 V", in the user's units; null if the test hasn't run. */
internal fun monitorTestValue(test: MonitorTest, units: Units): String? =
    if (test.status == MonitorTestStatus.NotRun) null else measure(test.valueText, test, units)

/** What the car allows: "At least 0.60 V", "At most 50", "2 to 30 Ω". Null if the test hasn't run. */
internal fun monitorTestLimits(test: MonitorTest, units: Units): UiText? {
    val min = test.minText
    val max = test.maxText
    return when {
        test.status == MonitorTestStatus.NotRun -> null
        test.status == MonitorTestStatus.NoLimits -> uiText(R.string.detailed_tests_no_limits)
        min != null && max != null ->
            uiText(R.string.detailed_tests_between, ltr("${units.show(min, test.unit).text} – ${plainMeasure(max, test, units)}"))
        min != null -> uiText(R.string.detailed_tests_at_least, measure(min, test, units))
        max != null -> uiText(R.string.detailed_tests_at_most, measure(max, test, units))
        else -> null
    }
}

// Kept left to right: in Arabic, the unit would change sides and a range would read backwards.
private fun measure(text: String, test: MonitorTest, units: Units): String = ltr(plainMeasure(text, test, units))

private fun plainMeasure(text: String, test: MonitorTest, units: Units): String {
    val (value, unit) = units.show(text, test.unit)
    return "$value $unit".trim()
}

private fun hex2(id: Int): String = "%02X".format(Locale.ROOT, id)
