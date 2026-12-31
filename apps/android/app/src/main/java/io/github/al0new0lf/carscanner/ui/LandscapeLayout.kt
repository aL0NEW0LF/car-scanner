package io.github.al0new0lf.carscanner.ui

import kotlin.math.max
import kotlin.math.min

/**
 * Layout in landscape: of a phone, as in a car mount, where height is scarce, and of a tablet. Sizes are in dp.
 */
object LandscapeLayout {
    /** Space between the round gauges and the tiles. */
    const val GAP = 8f

    /** Width that the tile of a value needs. */
    const val MIN_TILE = 160f

    /** Width that a chart needs. */
    private const val MIN_CHART = 280f

    /** Below this, the reading on a round gauge would be too small to be of use. */
    private const val MIN_GAUGE = 120f

    /** On a tablet, a larger one would only take the room of the tiles. */
    private const val MAX_GAUGE = 360f

    /** About the size of a round gauge on a phone held upright. */
    private const val USUAL_GAUGE = 170f

    /**
     * Too low to spare room for a title: a phone in landscape, or half of a split screen. With the smallest display
     * size, large phones are about 530 dp high in landscape; tablets start around 600.
     */
    fun isLow(windowHeight: Float): Boolean = windowHeight < 560f

    /**
     * Whether the Live tab puts the round gauges beside the tiles, so that both are visible without scrolling:
     * above them, they would fill most of a window that is wider than high.
     */
    fun isSideBySide(windowWidth: Float, windowHeight: Float): Boolean =
        windowWidth >= 560f && (isLow(windowHeight) || windowWidth > windowHeight)

    /**
     * Size of each of [gauges] round gauges in a [width] × [height] area that they share with the tiles, or with an
     * open chart: as large as fits, up to [MAX_GAUGE], but smaller if that makes room for a second column of tiles.
     */
    fun gaugeSize(width: Float, height: Float, gauges: Int, chartOpen: Boolean): Float {
        // 1 dp is for rounding to pixels: the grid drops a column that lacks a single one.
        fun beside(others: Float) = min(height, (width - others - 1f) / gauges - GAP)
        val besideTwoColumns = beside(2 * MIN_TILE + GAP)
        if (besideTwoColumns >= min(height, USUAL_GAUGE)) return min(besideTwoColumns, MAX_GAUGE)
        return max(beside(if (chartOpen) MIN_CHART else MIN_TILE), min(height, MIN_GAUGE))
    }

    /**
     * Height of the plot in a chart that opens in a [height] high area: what the chart's title and time windows
     * leave, but enough for its scale, whose labels are [labelHeight] high.
     */
    fun plotHeight(height: Float, labelHeight: Float): Float = max(5 * labelHeight, min(height - 128f, 200f))
}
