package io.github.al0new0lf.carscanner.ui

import io.github.al0new0lf.obd.MonitorTest
import io.github.al0new0lf.obd.MonitorTestNames
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class MonitorTestListTest {

    private fun test(
        value: Int, min: Int, max: Int, scaling: Int = COUNT, monitor: Int = 0x21, id: Int = 0x81, ecu: String = "7E8",
    ) = MonitorTest(ecu, monitor, id, scaling, value, min, max)

    private fun close(value: Int, min: Int, max: Int, scaling: Int = COUNT) = isCloseToLimit(test(value, min, max, scaling))

    // ---- Close to a limit ----

    @Test
    fun aTenthOfTheRoomBetweenTheLimitsIsClose() {
        assertTrue(close(value = 110, min = 100, max = 200))
        assertFalse(close(value = 111, min = 100, max = 200))
        assertFalse(close(value = 189, min = 100, max = 200))
        assertTrue(close(value = 190, min = 100, max = 200))
        assertTrue(close(value = 200, min = 100, max = 200))
    }

    @Test
    fun aSingleLimitIsMeasuredByItsSize() {
        assertTrue(close(value = 45, min = 0, max = 50))
        assertFalse(close(value = 44, min = 0, max = 50))
        // No misfire at all: 0 is the best there is, not a limit.
        assertFalse(close(value = 0, min = 0, max = 50))
        assertTrue(close(value = 660, min = 600, max = 0xFFFF))
        assertFalse(close(value = 661, min = 600, max = 0xFFFF))
        // Near the end of the scale without a limit there.
        assertFalse(close(value = 0xFFFE, min = 600, max = 0xFFFF))
    }

    @Test
    fun negativeLimitsWorkTheSameWay() {
        // At most -200: -219 is close, -300 isn't.
        assertTrue(close(value = -219 and 0xFFFF, min = 0x8000, max = -200 and 0xFFFF, scaling = SIGNED_COUNT))
        assertFalse(close(value = -300 and 0xFFFF, min = 0x8000, max = -200 and 0xFFFF, scaling = SIGNED_COUNT))
        // A deviation of 0 in the middle of its limits, and at a limit of 0.
        assertFalse(close(value = 0, min = -100 and 0xFFFF, max = 100, scaling = SIGNED_COUNT))
        assertFalse(close(value = 0, min = 0, max = 100, scaling = SIGNED_COUNT))
        assertFalse(close(value = 32768, min = 32768, max = 33268, scaling = OFFSET_PERCENT))
    }

    @Test
    fun whatCanNotBeJudgedIsNotClose() {
        assertFalse("failed", close(value = 51, min = 0, max = 50))
        assertFalse("not run", close(value = 0, min = 0, max = 0))
        assertFalse("no limits", close(value = 0xFFF0, min = 0, max = 0xFFFF))
        assertFalse("both limits are the value", close(value = 450, min = 450, max = 450))
        assertFalse("a setting", isCloseToLimit(test(value = 450, min = 450, max = 900, scaling = COUNT, id = 0x01)))
        // 10% of a temperature means nothing, 10% of a range does.
        assertFalse(close(value = 1590, min = 0, max = 1600, scaling = CELSIUS))
        assertTrue(close(value = 1590, min = 600, max = 1600, scaling = CELSIUS))
    }

    /** The numbers compare whatever their unit. */
    @Test
    fun anUnknownScalingIsJudgedToo() {
        assertTrue(close(value = 45, min = 0, max = 50, scaling = 0x7E))
    }

    // ---- Order ----

    @Test
    fun failedComesFirstThenCloseThenTheRest() {
        val notRun = test(0, 0, 0)
        val fine = test(1, 0, 50)
        val failed = test(51, 0, 50)
        val close = test(49, 0, 50)
        val noLimits = test(9, 0, 0xFFFF)
        val groups = MonitorTestGroups(listOf(notRun, fine, failed, close, noLimits))

        assertEquals(listOf(failed), groups.failed)
        assertEquals(listOf(close), groups.close)
        assertEquals(listOf(fine, noLimits, notRun), groups.others)
        assertEquals(2, groups.withinLimits)
        assertEquals(1, groups.notRun)
        assertFalse(groups.severalEcus)
        assertTrue(MonitorTestGroups(listOf(fine, fine.copy(ecu = "7E9"))).severalEcus)
    }

    // ---- Words ----

    /** A new name in the library would otherwise show in English in every language. */
    @Test
    fun everyNameOfTheLibraryIsTranslatedAndSaysTheSame() {
        for (id in 0..0xFF) {
            MonitorTestNames.monitor(id)?.let {
                assertTrue("\"$it\" isn't translated", monitorIdLabel(id) !is UiText.Raw)
                assertEquals(it, monitorIdLabel(id).inEnglish())
            }
            MonitorTestNames.test(id)?.let {
                assertTrue("\"$it\" isn't translated", monitorTestLabel(id) !is UiText.Raw)
                assertEquals(it, monitorTestLabel(id).inEnglish())
            }
        }
        assertEquals("System E1 (defined by the car maker)", monitorIdLabel(0xE1).inEnglish())
        assertEquals("Test 81", monitorTestLabel(0x81).inEnglish())
        assertEquals("Test 00", monitorTestLabel(0).inEnglish())
    }

    @Test
    fun namesSayWhichEcuIfThereAreSeveral() {
        assertEquals("Catalyst, bank 1", monitorLabelOf(test(1, 0, 2), severalEcus = false).inEnglish())
        assertEquals("Catalyst, bank 1 (7E8)", monitorLabelOf(test(1, 0, 2), severalEcus = true).inEnglish())
        assertEquals("Catalyst, bank 1", monitorLabelOf(test(1, 0, 2, ecu = ""), severalEcus = true).inEnglish())
    }

    @Test
    fun unreadMonitorsAreNamed() {
        assertEquals("Catalyst, bank 1; systems 41 to 60", unreadMonitorsText(listOf(0x21, 0x40)).inEnglish())
        // The last range has no 0x100.
        assertEquals("systems E1 to FF", unreadMonitorsText(listOf(0xE0)).inEnglish())
    }

    /** Without the invisible characters that keep a value left to right in Arabic. */
    private fun UiText.plain() = inEnglish().filterNot { it in '\u2066'..'\u2069' }

    @Test
    fun valuesAndLimitsHaveTheirUnit() {
        val units = Units()
        val voltage = test(value = 742, min = 600, max = 0xFFFF, scaling = VOLTS)
        assertEquals("\u20660.742 V\u2069", monitorTestValue(voltage, units))
        assertEquals("At least 0.600 V", monitorTestLimits(voltage, units)!!.plain())
        assertEquals("At most 50", monitorTestLimits(test(1, 0, 50), units)!!.plain())
        assertEquals("Allowed: 2 – 30", monitorTestLimits(test(9, 2, 30), units)!!.plain())
        assertEquals("No usable limits", monitorTestLimits(test(9, 0, 0xFFFF), units)!!.plain())
        assertNull(monitorTestLimits(test(0, 0, 0), units))
        assertNull(monitorTestValue(test(0, 0, 0), units))

        val temperature = test(value = 1300, min = 600, max = 1600, scaling = CELSIUS)
        val fahrenheit = Units(temperature = TemperatureUnit.Fahrenheit)
        assertEquals("\u2066194.0 °F\u2069", monitorTestValue(temperature, fahrenheit))
        assertEquals("Allowed: 68.0 – 248.0 °F", monitorTestLimits(temperature, fahrenheit)!!.plain())
    }

    private companion object {
        const val VOLTS = 0x0B
        const val CELSIUS = 0x16
        const val COUNT = 0x24
        const val OFFSET_PERCENT = 0x39
        const val SIGNED_COUNT = 0x81
    }
}
