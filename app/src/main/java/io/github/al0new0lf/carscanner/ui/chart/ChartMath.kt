package io.github.al0new0lf.carscanner.ui.chart

import java.util.Locale
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.floor
import kotlin.math.log10
import kotlin.math.pow
import kotlin.math.roundToInt

/**
 * One live-data point. [timeMs] is a monotonic clock (elapsedRealtime). [afterGap]: the value wasn't read for a while
 * before it, because the car didn't answer or nobody asked; nothing is known about that time.
 */
data class Sample(val timeMs: Long, val value: Float, val afterGap: Boolean = false)

data class AxisTicks(val values: List<Double>, val step: Double) {
    val min: Double get() = values.first()
    val max: Double get() = values.last()
}

object ChartMath {

    /** Clean y-axis ticks (steps of 1, 2 or 5 × 10ⁿ, plus 25/250…) covering [min]..[max]. */
    fun niceTicks(min: Double, max: Double, targetCount: Int = 4): AxisTicks {
        var lo = min
        var hi = max
        if (hi - lo < 1e-9) { // flat line: give it some room
            lo -= 1
            hi += 1
        }
        val step = niceStep((hi - lo) / targetCount)
        val first = floor(lo / step + 1e-9) * step
        val last = ceil(hi / step - 1e-9) * step
        val count = ((last - first) / step).roundToInt()
        return AxisTicks((0..count).map { first + it * step }, step)
    }

    /** The [niceTicks] to aim for in a plot of this height: 4, or fewer if their labels wouldn't have room. */
    fun tickCount(plotHeight: Float, labelHeight: Int): Int = (plotHeight / (1.5f * labelHeight)).toInt().coerceIn(1, 4)

    /**
     * How far to scroll down to show a whole chart that starts at [top] in a [viewport] high list, 0 if it is in
     * view already. One that is higher than the list is shown from its top.
     */
    fun scrollToShow(top: Int, height: Int, viewport: Int): Int =
        if (top < 0) top else (top + height - viewport).coerceIn(0, top)

    fun niceStep(raw: Double): Double {
        val exponent = floor(log10(raw))
        val magnitude = 10.0.pow(exponent)
        val fraction = raw / magnitude
        val nice = when {
            fraction <= 1.0 -> 1.0
            fraction <= 2.0 -> 2.0
            // 25, 250… read well; 0.25 or 2.5 would add an extra decimal to every tick.
            fraction <= 2.5 && magnitude >= 10 -> 2.5
            fraction <= 5.0 -> 5.0
            else -> 10.0
        }
        return nice * magnitude
    }

    /** Number of decimals needed to print every multiple of [step] exactly (2.5 -> 1, 0.25 -> 2, 50 -> 0). */
    fun decimalsFor(step: Double): Int {
        for (decimals in 0..4) {
            val scaled = step * 10.0.pow(decimals)
            if (abs(scaled - scaled.roundToInt()) < 1e-6) return decimals
        }
        return 4
    }

    /**
     * Seconds between the labels of a time axis that starts at 0 and is [durationMs] long: a step that reads
     * well on a clock (30 s, 5 min, 2 h…) and gives [maxLabels] at most, not counting the one at 0.
     */
    fun timeStep(durationMs: Long, maxLabels: Int): Long {
        val shortest = durationMs / 1000.0 / maxLabels.coerceAtLeast(1)
        return TIME_STEPS.firstOrNull { it >= shortest } ?: (ceil(shortest / DAY).toLong() * DAY)
    }

    /** [samples] as the lines to draw, none of them across a gap. */
    fun lines(samples: List<Sample>): List<List<Sample>> {
        val starts = samples.indices.filter { it == 0 || samples[it].afterGap }
        return starts.mapIndexed { i, start -> samples.subList(start, starts.getOrElse(i + 1) { samples.size }) }
    }

    /** The [samples] of the last [windowMs] before [nowMs]. */
    fun visible(samples: List<Sample>, nowMs: Long, windowMs: Long): List<Sample> =
        samples.dropWhile { it.timeMs < nowMs - windowMs }

    /**
     * The sample to show for a touch at [timeMs]: the closest one of the line that is there. Beside the
     * [lines], in a gap, only one within [reachMs]; null if there is none.
     */
    fun sampleAt(lines: List<List<Sample>>, timeMs: Long, reachMs: Long): Sample? {
        val touched = lines.firstOrNull { timeMs in it.first().timeMs..it.last().timeMs }
        if (touched != null) return touched.minBy { abs(it.timeMs - timeMs) }
        return lines.flatMap { listOf(it.first(), it.last()) }
            .minByOrNull { abs(it.timeMs - timeMs) }
            ?.takeIf { abs(it.timeMs - timeMs) <= reachMs }
    }

    // Locale.ROOT: chart numbers keep 0-9 digits and a "." decimal separator in every language.
    fun format(value: Double, decimals: Int): String = String.format(Locale.ROOT, "%.${decimals}f", value)

    /** Display precision for stat values: whole numbers for big values, one decimal otherwise. */
    fun formatStat(value: Float): String =
        String.format(Locale.ROOT, if (abs(value) >= 100) "%.0f" else "%.1f", value)

    private const val DAY = 24 * 3600L
    private val TIME_STEPS = listOf<Long>(
        1, 2, 5, 10, 15, 30, 60, 2 * 60, 5 * 60, 10 * 60, 15 * 60, 30 * 60, 3600, 2 * 3600, 3 * 3600, 6 * 3600, 12 * 3600, DAY,
    )
}
