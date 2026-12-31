package io.github.al0new0lf.carscanner.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.math.roundToInt

class LandscapeLayoutTest {

    private fun gaugeSize(width: Float, height: Float, gauges: Int = 2, chartOpen: Boolean = false) =
        LandscapeLayout.gaugeSize(width, height, gauges, chartOpen)

    /** What the gauges leave free beside them. */
    private fun freeWidth(width: Float, height: Float, gauges: Int = 2, chartOpen: Boolean = false): Float =
        width - gauges * (gaugeSize(width, height, gauges, chartOpen) + LandscapeLayout.GAP)

    /** Columns of tiles that the grid beside two gauges makes, in whole pixels as Compose counts them. */
    private fun tileColumns(width: Float, height: Float, density: Float): Int {
        fun px(dp: Float) = (dp * density).roundToInt()
        val gap = px(LandscapeLayout.GAP)
        val free = px(width) - 2 * (px(gaugeSize(width, height)) + gap)
        return (free + gap) / (px(LandscapeLayout.MIN_TILE) + gap)
    }

    @Test
    fun gaugesGoBesideTheTilesInLandscape() {
        assertTrue(LandscapeLayout.isSideBySide(914f, 411f))
        assertTrue(LandscapeLayout.isSideBySide(640f, 360f))
        assertTrue("411 dp high phone with the smallest display size", LandscapeLayout.isSideBySide(1079f, 485f))
        assertTrue("448 dp high phone with the smallest display size", LandscapeLayout.isSideBySide(1173f, 527f))
        assertFalse("portrait", LandscapeLayout.isSideBySide(411f, 914f))
        assertTrue("tablet", LandscapeLayout.isSideBySide(1280f, 800f))
        assertTrue("small tablet", LandscapeLayout.isSideBySide(960f, 600f))
        assertFalse("tablet, portrait", LandscapeLayout.isSideBySide(800f, 1280f))
        assertFalse("half of a tablet's screen", LandscapeLayout.isSideBySide(640f, 800f))
        assertFalse("half of a split screen, portrait", LandscapeLayout.isSideBySide(411f, 440f))
        assertFalse("half of a split screen, landscape", LandscapeLayout.isSideBySide(450f, 411f))
    }

    @Test
    fun aLowWindowHasNoRoomForATitle() {
        assertTrue(LandscapeLayout.isLow(411f))
        assertTrue("half of a split screen", LandscapeLayout.isLow(440f))
        assertFalse(LandscapeLayout.isLow(640f))
    }

    @Test
    fun gaugesAreAsHighAsTheArea() {
        assertEquals(246f, gaugeSize(882f, 246f), 0f)
        assertEquals("a small phone", 200f, gaugeSize(608f, 200f), 0f)
        assertEquals("a lone gauge", 200f, gaugeSize(608f, 200f, gauges = 1), 0f)
    }

    @Test
    fun gaugesMakeRoomForASecondColumnUnlessThatMakesThemSmall() {
        for (density in listOf(2f, 2.625f, 2.75f, 2.8125f, 3f, 3.5f)) {
            assertEquals("411 dp high phone", 2, tileColumns(882f, 246f, density))
            assertEquals("with its camera and buttons on the sides", 2, tileColumns(786f, 274f, density))
            assertEquals("360 dp high phone", 2, tileColumns(715f, 199f, density))
            assertEquals("with buttons on the side", 1, tileColumns(667f, 223f, density))
            assertEquals("small phone", 1, tileColumns(608f, 200f, density))
        }
        assertEquals(178.5f, gaugeSize(702f, 199f), 0f)
    }

    @Test
    fun aTabletsGaugesLeaveRoomForMoreTiles() {
        assertEquals(360f, gaugeSize(1248f, 600f), 0f)
        assertEquals("a large tablet or a desktop window", 360f, gaugeSize(1888f, 900f), 0f)
        assertEquals("small tablet", 291.5f, gaugeSize(928f, 400f), 0f)
        for (density in listOf(1f, 1.5f, 2f, 2.5f)) {
            assertEquals("10 inch tablet", 3, tileColumns(1248f, 600f, density))
            assertEquals("small tablet", 2, tileColumns(928f, 400f, density))
        }
    }

    @Test
    fun anOpenChartGetsRoomBesideTheGauges() {
        assertEquals("already wide enough", 246f, gaugeSize(882f, 246f, chartOpen = true), 0f)
        assertEquals(155.5f, gaugeSize(608f, 200f, chartOpen = true), 0f)
        assertEquals(281f, freeWidth(608f, 200f, chartOpen = true), 0f)
    }

    @Test
    fun gaugesAndTilesStayUsableOnEveryPhone() {
        // From a 560 dp wide window, less the camera, three-button navigation and margins.
        for (width in 440..1160 step 8) for (height in 60..400 step 10) for (gauges in 1..2) {
            for (chartOpen in listOf(false, true)) {
                val size = gaugeSize(width.toFloat(), height.toFloat(), gauges, chartOpen)
                assertTrue("$size in $width x $height", size >= minOf(120, height) && size <= height)
                val free = freeWidth(width.toFloat(), height.toFloat(), gauges, chartOpen)
                assertTrue("$free in $width x $height", free >= LandscapeLayout.MIN_TILE)
            }
        }
    }

    @Test
    fun aChartsPlotFillsTheAreaButKeepsItsScaleReadable() {
        assertEquals(118f, LandscapeLayout.plotHeight(246f, labelHeight = 16f), 0f)
        assertEquals("low", 80f, LandscapeLayout.plotHeight(200f, labelHeight = 16f), 0f)
        assertEquals("large text", 160f, LandscapeLayout.plotHeight(200f, labelHeight = 32f), 0f)
        assertEquals("no higher than in portrait", 200f, LandscapeLayout.plotHeight(400f, labelHeight = 16f), 0f)
    }
}
