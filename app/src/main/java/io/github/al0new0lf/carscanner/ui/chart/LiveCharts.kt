package io.github.al0new0lf.carscanner.ui.chart

import android.os.SystemClock
import androidx.annotation.StringRes
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextMeasurer
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextDirection
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import io.github.al0new0lf.carscanner.R
import io.github.al0new0lf.carscanner.ui.ltr
import io.github.al0new0lf.carscanner.ui.screens.sectionTitle
import kotlinx.coroutines.delay
import java.util.Locale
import kotlin.math.abs
import kotlin.math.roundToLong

internal val LINE_WIDTH = 2.dp
internal val DOT_RADIUS = 4.dp
internal val DOT_RING = 2.dp

/** As on a tile without a value. */
private const val NO_VALUE = "—"

/**
 * Tiny trend line for a dashboard tile: de-emphasised line, current value as an accent end-dot.
 * No axes; the tile's big number is the value, this only shows the trend.
 */
@Composable
fun Sparkline(
    samples: List<Sample>,
    /** The last of [samples] is the value now: not if the car no longer gives it. */
    current: Boolean,
    windowMs: Long,
    ringColor: Color,
    modifier: Modifier = Modifier,
) {
    val end = endOfChart(samples, current)
    val lineColor = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.7f)
    val accent = MaterialTheme.colorScheme.primary
    Canvas(modifier) {
        val visible = ChartMath.visible(samples, end, windowMs)
        if (visible.size < 2) return@Canvas
        val minV = visible.minOf { it.value }
        val maxV = visible.maxOf { it.value }
        val range = (maxV - minV).takeIf { it > 1e-6f } ?: 1f
        val inset = DOT_RADIUS.toPx() + DOT_RING.toPx()
        val plot = Rect(0f, inset, size.width - inset, size.height - inset)

        fun x(t: Long) = plot.left + (1 - (end - t).toFloat() / windowMs) * plot.width
        fun y(v: Float) = plot.bottom - (v - minV) / range * plot.height

        drawLines(ChartMath.lines(visible), ::x, ::y, lineColor)
        if (current) drawEndDot(Offset(x(end), y(visible.last().value)), accent, ringColor)
    }
}

/** The time at the right edge of a live chart: that of the latest value, or the present once the car doesn't give it. */
@Composable
private fun endOfChart(samples: List<Sample>, current: Boolean): Long {
    if (current && samples.isNotEmpty()) return samples.last().timeMs
    // Nothing else may change while the car is silent or the app reconnects.
    val present by produceState(SystemClock.elapsedRealtime()) {
        while (true) {
            value = SystemClock.elapsedRealtime()
            delay(1_000)
        }
    }
    return present
}

enum class ChartWindow(@param:StringRes val label: Int, val amount: Int, val ms: Long) {
    S30(R.string.live_duration_seconds, 30, 30_000),
    M1(R.string.live_duration_minutes, 1, 60_000),
    M2(R.string.live_duration_minutes, 2, 120_000),
}

/** Full chart for one live value, with time-[window] chips, touch scrubbing and a stats row. */
@Composable
fun LiveChartCard(
    label: String,
    unit: String,
    samples: List<Sample>,
    /** As for [Sparkline]. */
    current: Boolean,
    window: ChartWindow,
    onWindowChange: (ChartWindow) -> Unit,
    onClose: () -> Unit,
    modifier: Modifier = Modifier,
    plotHeight: Dp = 200.dp,
) {
    val end = endOfChart(samples, current)
    val visible = ChartMath.visible(samples, end, window.ms)
    val decimals = ChartMath.decimalsOf(samples.map { it.value })
    val containerColor = MaterialTheme.colorScheme.surfaceContainerHigh

    Card(modifier = modifier.fillMaxWidth(), colors = CardDefaults.cardColors(containerColor = containerColor)) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(
                    if (unit.isBlank()) label else stringResource(R.string.live_chart_title_with_unit, label, ltr(unit)),
                    style = MaterialTheme.typography.titleMedium,
                    modifier = Modifier.weight(1f).sectionTitle(),
                )
                TextButton(onClick = onClose) { Text(stringResource(R.string.live_chart_close)) }
            }
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                ChartWindow.entries.forEach { option ->
                    FilterChip(
                        selected = window == option,
                        onClick = { onWindowChange(option) },
                        label = { Text(stringResource(option.label, option.amount)) },
                    )
                }
            }
            LiveLineChart(
                samples = visible,
                current = current,
                end = end,
                windowMs = window.ms,
                unit = unit,
                decimals = decimals,
                label = label,
                ringColor = containerColor,
                modifier = Modifier
                    .fillMaxWidth()
                    .height(plotHeight),
            )
            StatsRow(visible, current, unit, decimals)
        }
    }
}

/** "12.5 %" */
internal fun measureText(value: Float, decimals: Int, unit: String = ""): String =
    "${ChartMath.format(value.toDouble(), decimals)} $unit".trim()

@Composable
private fun StatsRow(samples: List<Sample>, current: Boolean, unit: String, decimals: Int) {
    if (samples.isEmpty()) return
    val values = samples.map { it.value }
    val stats = listOf(
        stringResource(R.string.live_stat_now) to values.last().takeIf { current },
        stringResource(R.string.live_stat_min) to values.min(),
        stringResource(R.string.live_stat_avg) to values.average().toFloat(),
        stringResource(R.string.live_stat_max) to values.max(),
    )
    // On two lines when a large font leaves no room for the four.
    FlowRow(
        Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        stats.forEach { stat ->
            val value = stat.second
            Column(Modifier.padding(end = 8.dp)) {
                Text(stat.first, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                Text(
                    value?.let { measureText(it, decimals, unit) } ?: NO_VALUE,
                    // "12.5 %" stays in that order in right-to-left languages.
                    style = MaterialTheme.typography.titleSmall.ltr(),
                    fontWeight = FontWeight.SemiBold,
                )
            }
        }
    }
}

@Composable
private fun LiveLineChart(
    samples: List<Sample>,
    current: Boolean,
    /** The time at the right edge. */
    end: Long,
    windowMs: Long,
    unit: String,
    decimals: Int,
    label: String,
    ringColor: Color,
    modifier: Modifier = Modifier,
) {
    val colors = MaterialTheme.colorScheme
    val lineColor = colors.primary
    val gridColor = colors.outlineVariant
    val crosshairColor = colors.outline
    val tooltipBackground = colors.inverseSurface
    val emptyStyle = MaterialTheme.typography.labelSmall.copy(color = colors.onSurfaceVariant)
    val axisStyle = emptyStyle.ltr() // "-5", "−30 s"
    val tooltipValueStyle = MaterialTheme.typography.labelLarge.copy(
        color = colors.inverseOnSurface,
        fontWeight = FontWeight.SemiBold,
        textDirection = TextDirection.Ltr,
    )
    val tooltipTimeStyle = MaterialTheme.typography.labelSmall.copy(color = colors.inverseOnSurface.copy(alpha = 0.8f))
    val textMeasurer = rememberTextMeasurer()
    // Words drawn on the Canvas are looked up here; the drawing itself stays left to right in every language.
    val collectingText = stringResource(R.string.live_chart_collecting)
    val nowText = stringResource(R.string.live_chart_now)
    val timeLabels = listOf(windowMs, windowMs / 2, 0L).map { ago -> ago to timeLabel(ago) }
    val resources = LocalResources.current

    var scrubX by remember { mutableStateOf<Float?>(null) }

    val description = if (samples.isEmpty()) {
        stringResource(R.string.live_chart_description_empty, label)
    } else {
        val values = samples.map { it.value }
        val seconds = (windowMs / 1000).toInt()
        pluralStringResource(
            R.plurals.live_chart_description,
            seconds,
            label,
            seconds,
            if (current) measureText(values.last(), decimals, unit) else NO_VALUE,
            measureText(values.min(), decimals),
            measureText(values.max(), decimals),
        )
    }

    Canvas(
        modifier
            .semantics { contentDescription = description }
            .pointerInput(Unit) {
                // Touch and drag to scrub; the crosshair snaps to the nearest sample.
                awaitEachGesture {
                    val down = awaitFirstDown()
                    scrubX = down.position.x
                    down.consume()
                    while (true) {
                        val event = awaitPointerEvent()
                        val change = event.changes.firstOrNull() ?: break
                        if (!change.pressed) break
                        scrubX = change.position.x
                        change.consume()
                    }
                    scrubX = null
                }
            },
    ) {
        if (samples.size < 2) {
            val text = textMeasurer.measure(collectingText, emptyStyle)
            drawText(text, topLeft = Offset((size.width - text.size.width) / 2, (size.height - text.size.height) / 2))
            return@Canvas
        }

        val labelHeight = textMeasurer.measure(nowText, axisStyle).size.height
        val gap = 8.dp.toPx()
        val top = labelHeight / 2f
        val bottom = size.height - labelHeight - gap / 2
        val ticks = ChartMath.niceTicks(
            samples.minOf { it.value }.toDouble(),
            samples.maxOf { it.value }.toDouble(),
            targetCount = ChartMath.tickCount(bottom - top, labelHeight),
        )
        val tickDecimals = ChartMath.decimalsFor(ticks.step)
        val tickLayouts = ticks.values.map { textMeasurer.measure(ChartMath.format(it, tickDecimals), axisStyle) }
        val plot = Rect(
            left = tickLayouts.maxOf { it.size.width } + gap,
            top = top,
            right = size.width - DOT_RADIUS.toPx() - DOT_RING.toPx(),
            bottom = bottom,
        )

        fun x(t: Long) = plot.left + (1 - (end - t).toFloat() / windowMs) * plot.width
        fun y(v: Float) = plot.bottom - ((v - ticks.min) / (ticks.max - ticks.min)).toFloat() * plot.height

        // Recessive hairline grid + y labels.
        ticks.values.forEachIndexed { i, tick ->
            val yy = y(tick.toFloat())
            drawLine(gridColor, Offset(plot.left, yy), Offset(plot.right, yy), strokeWidth = 1f)
            val layout = tickLayouts[i]
            drawText(layout, topLeft = Offset(plot.left - gap - layout.size.width, yy - layout.size.height / 2f))
        }

        // Time labels: start, middle, now.
        timeLabels.forEach { (ago, text) ->
            val layout = textMeasurer.measure(text, axisStyle)
            val xx = x(end - ago)
            // In a very narrow window, a label can be wider than the plot.
            val farthest = (size.width - layout.size.width).coerceAtLeast(plot.left)
            val left = (xx - layout.size.width / 2f).coerceIn(plot.left, farthest)
            drawText(layout, topLeft = Offset(left, plot.bottom + gap / 2))
        }

        clipRect(plot.left, 0f, size.width, plot.bottom + DOT_RADIUS.toPx()) {
            drawLines(ChartMath.lines(samples), ::x, ::y, lineColor)
        }
        if (current) drawEndDot(Offset(x(end), y(samples.last().value)), lineColor, ringColor)

        // Crosshair + tooltip while touching.
        scrubX?.let { touchX ->
            val nearest = samples.minBy { abs(x(it.timeMs) - touchX) }
            val point = Offset(x(nearest.timeMs), y(nearest.value))
            drawLine(crosshairColor, Offset(point.x, plot.top), Offset(point.x, plot.bottom), strokeWidth = 1f)
            drawEndDot(point, lineColor, ringColor)
            drawTooltip(
                anchor = point,
                plot = plot,
                value = measureText(nearest.value, decimals, unit),
                time = agoLabel(end - nearest.timeMs, nowText) { seconds ->
                    resources.getString(R.string.live_chart_seconds_ago, seconds)
                },
                background = tooltipBackground,
                valueStyle = tooltipValueStyle,
                timeStyle = tooltipTimeStyle,
                measurer = textMeasurer,
            )
        }
    }
}

internal fun DrawScope.drawTooltip(
    anchor: Offset,
    plot: Rect,
    value: String,
    time: String,
    background: Color,
    valueStyle: TextStyle,
    timeStyle: TextStyle,
    measurer: TextMeasurer,
) {
    val valueLayout = measurer.measure(value, valueStyle)
    val timeLayout = measurer.measure(time, timeStyle)
    val pad = 8.dp.toPx()
    val width = maxOf(valueLayout.size.width, timeLayout.size.width) + pad * 2
    val height = valueLayout.size.height + timeLayout.size.height + pad * 2
    // Place it beside the crosshair, flipping to the left near the right edge.
    val preferredLeft = anchor.x + 12.dp.toPx()
    val left = if (preferredLeft + width <= size.width) preferredLeft else anchor.x - 12.dp.toPx() - width
    val top = plot.top
    drawRoundRect(background, Offset(left, top), Size(width, height), CornerRadius(8.dp.toPx()))
    drawText(valueLayout, topLeft = Offset(left + pad, top + pad))
    drawText(timeLayout, topLeft = Offset(left + pad, top + pad + valueLayout.size.height))
}

internal fun DrawScope.drawLines(lines: List<List<Sample>>, x: (Long) -> Float, y: (Float) -> Float, color: Color) {
    for (line in lines) {
        // A reading between two gaps has nothing to be joined to.
        if (line.size == 1) {
            drawCircle(color, radius = LINE_WIDTH.toPx(), center = Offset(x(line[0].timeMs), y(line[0].value)))
        } else {
            drawLinePath(line, x, y, color)
        }
    }
}

private fun DrawScope.drawLinePath(
    samples: List<Sample>,
    x: (Long) -> Float,
    y: (Float) -> Float,
    color: Color,
) {
    val path = Path()
    samples.forEachIndexed { i, s ->
        if (i == 0) path.moveTo(x(s.timeMs), y(s.value)) else path.lineTo(x(s.timeMs), y(s.value))
    }
    drawPath(path, color, style = Stroke(LINE_WIDTH.toPx(), cap = StrokeCap.Round, join = StrokeJoin.Round))
}

/** Marker with a surface-coloured ring so it stays legible on top of the line. */
internal fun DrawScope.drawEndDot(center: Offset, color: Color, ringColor: Color) {
    drawCircle(ringColor, radius = DOT_RADIUS.toPx() + DOT_RING.toPx(), center = center)
    drawCircle(color, radius = DOT_RADIUS.toPx(), center = center)
}

@Composable
private fun timeLabel(agoMs: Long): String = when {
    agoMs == 0L -> stringResource(R.string.live_chart_now)
    agoMs % 60_000 == 0L -> stringResource(R.string.live_chart_axis_minutes_ago, agoMs / 60_000)
    else -> stringResource(R.string.live_chart_axis_seconds_ago, agoMs / 1000)
}

/** [secondsAgo] gets the seconds already formatted, so they keep a "." decimal in every language. */
private fun agoLabel(agoMs: Long, nowText: String, secondsAgo: (String) -> String): String {
    val seconds = (agoMs / 100.0).roundToLong() / 10.0
    return if (seconds < 0.5) nowText else secondsAgo(String.format(Locale.ROOT, "%.1f", seconds))
}
