package io.github.al0new0lf.carscanner.ui.chart

import io.github.al0new0lf.carscanner.ui.PressureUnit
import io.github.al0new0lf.carscanner.ui.Units
import org.junit.Assert.assertEquals
import org.junit.Test

class ChartMathTest {

    private fun ticks(min: Double, max: Double) = ChartMath.niceTicks(min, max).values

    @Test
    fun percentRange() {
        assertEquals(listOf(0.0, 25.0, 50.0, 75.0, 100.0), ticks(0.0, 100.0))
    }

    @Test
    fun rpmRange() {
        assertEquals(listOf(0.0, 1000.0, 2000.0, 3000.0, 4000.0), ticks(752.0, 3480.0))
    }

    @Test
    fun lowPlotsGetFewerTicks() {
        assertEquals("portrait", 4, ChartMath.tickCount(plotHeight = 172f, labelHeight = 16))
        assertEquals("landscape", 2, ChartMath.tickCount(plotHeight = 52f, labelHeight = 16))
        assertEquals("very low", 1, ChartMath.tickCount(plotHeight = 10f, labelHeight = 16))
        assertEquals(listOf(0.0, 1000.0, 2000.0, 3000.0), ChartMath.niceTicks(780.0, 2600.0, targetCount = 2).values)
    }

    @Test
    fun narrowVoltageRange() {
        val t = ChartMath.niceTicks(14.1, 14.2)
        assertEquals(14.1, t.min, 1e-9)
        assertEquals(14.2, t.max, 1e-9)
        assertEquals(2, ChartMath.decimalsFor(t.step))
    }

    @Test
    fun flatLineGetsRoom() {
        assertEquals(listOf(88.0, 89.0, 90.0, 91.0, 92.0), ticks(90.0, 90.0))
        assertEquals(listOf(-1.0, -0.5, 0.0, 0.5, 1.0), ticks(0.0, 0.0))
    }

    @Test
    fun statsHaveTheDecimalsOfTheirTile() {
        fun shown(vararg texts: String) = ChartMath.decimalsOf(texts.map { it.toFloat() })
        assertEquals(2, shown("0.35", "1", "0.4"))
        assertEquals(0, shown("90", "1342", "-5"))
        assertEquals(1, shown("12.5", "3000"))
        assertEquals(3, shown("0.987"))
        assertEquals(0, ChartMath.decimalsOf(emptyList()))

        val bar = Units(pressure = PressureUnit.Bar)
        for (kPa in listOf("35", "96", "101")) {
            val value = bar.convert(kPa.toDouble(), "kPa")
            assertEquals(bar.show(kPa, "kPa").text, ChartMath.format(value, ChartMath.decimalsOf(listOf(value.toFloat()))))
        }
        // Digits that only come from the conversion.
        fun mph(vararg kmh: Int) = ChartMath.decimalsOf(kmh.map { (it / 1.609344).toFloat() })
        assertEquals(1, mph(57, 10))
        assertEquals(0, mph(218, 10))
        assertEquals(2, mph(1))
    }

    @Test
    fun noMinusZero() {
        assertEquals("0.0", ChartMath.format(-0.04, 1))
        assertEquals("-0.1", ChartMath.format(-0.06, 1))
    }

    @Test
    fun negativeValuesLikeFuelTrim() {
        val t = ticks(-4.0, 4.0)
        assertEquals(-4.0, t.first(), 1e-9)
        assertEquals(4.0, t.last(), 1e-9)
    }

    @Test
    fun anOpenedChartIsScrolledIntoView() {
        assertEquals("in view", 0, ChartMath.scrollToShow(top = 300, height = 400, viewport = 800))
        assertEquals("just fits", 0, ChartMath.scrollToShow(top = 400, height = 400, viewport = 800))
        assertEquals("cut at the bottom", 150, ChartMath.scrollToShow(top = 550, height = 400, viewport = 800))
        assertEquals("cut at the top", -50, ChartMath.scrollToShow(top = -50, height = 400, viewport = 800))
        assertEquals("higher than the list: its top", 100, ChartMath.scrollToShow(top = 100, height = 900, viewport = 800))
    }

    @Test
    fun decimals() {
        assertEquals(0, ChartMath.decimalsFor(1000.0))
        assertEquals(0, ChartMath.decimalsFor(25.0))
        assertEquals(1, ChartMath.decimalsFor(2.5))
        assertEquals(1, ChartMath.decimalsFor(0.5))
        assertEquals(2, ChartMath.decimalsFor(0.25))
    }

    @Test
    fun timeAxisStepsReadWellOnAClock() {
        assertEquals(15L, ChartMath.timeStep(durationMs = 60_000, maxLabels = 4))
        assertEquals(5 * 60L, ChartMath.timeStep(durationMs = 18 * 60_000, maxLabels = 4))
        assertEquals(3 * 3600L, ChartMath.timeStep(durationMs = 10 * 3_600_000, maxLabels = 4))
        assertEquals("very narrow", 12 * 3600L, ChartMath.timeStep(durationMs = 10 * 3_600_000, maxLabels = 0))
        assertEquals("days", 3 * 24 * 3600L, ChartMath.timeStep(durationMs = 10 * 24 * 3_600_000L, maxLabels = 4))
        assertEquals(1L, ChartMath.timeStep(durationMs = 1_000, maxLabels = 4))
    }

    @Test
    fun noLineIsDrawnAcrossAGap() {
        val samples = listOf(Sample(0, 1f, afterGap = true), Sample(100, 2f), Sample(9_000, 3f, afterGap = true), Sample(9_100, 4f), Sample(20_000, 5f, afterGap = true))
        assertEquals(listOf(listOf(1f, 2f), listOf(3f, 4f), listOf(5f)), ChartMath.lines(samples).map { line -> line.map { it.value } })
        assertEquals(emptyList<List<Sample>>(), ChartMath.lines(emptyList()))
        // The start of the window can be in the middle of a line.
        val visible = ChartMath.visible(samples, nowMs = 21_000, windowMs = 11_950)
        assertEquals(listOf(listOf(4f), listOf(5f)), ChartMath.lines(visible).map { line -> line.map { it.value } })
        // A car that went silent: the window goes on without it.
        assertEquals(emptyList<Sample>(), ChartMath.visible(samples, nowMs = 60_000, windowMs = 30_000))
    }

    @Test
    fun aTouchFindsTheReadingThereButNotAcrossAGap() {
        val a = Sample(0, 1f)
        val b = Sample(10_000, 2f)
        val c = Sample(60_000, 3f)
        val lines = listOf(listOf(a, b), listOf(c))
        assertEquals(a, ChartMath.sampleAt(lines, timeMs = 4_000, reachMs = 1_000))
        assertEquals(b, ChartMath.sampleAt(lines, timeMs = 6_000, reachMs = 1_000))
        assertEquals(b, ChartMath.sampleAt(lines, timeMs = 10_900, reachMs = 1_000))
        assertEquals(null, ChartMath.sampleAt(lines, timeMs = 30_000, reachMs = 1_000))
        assertEquals("a single reading", c, ChartMath.sampleAt(lines, timeMs = 59_500, reachMs = 1_000))
        assertEquals(null, ChartMath.sampleAt(emptyList(), timeMs = 0, reachMs = 1_000))
    }
}
