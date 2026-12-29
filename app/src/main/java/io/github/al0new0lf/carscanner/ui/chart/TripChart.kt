package io.github.al0new0lf.carscanner.ui.chart

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.awaitHorizontalTouchSlopOrCancellation
import androidx.compose.foundation.gestures.horizontalDrag
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextDirection
import androidx.compose.ui.unit.dp
import io.github.al0new0lf.carscanner.R
import io.github.al0new0lf.carscanner.ui.formatDuration
import kotlin.math.roundToLong

/**
 * One value over a whole trip of [durationMs], in the style of the live chart. Time runs left to right in every
 * language. [lines] has one line for each part of the trip without a gap; touching the chart shows a reading.
 */
@Composable
fun TripLineChart(
    lines: List<List<Sample>>,
    durationMs: Long,
    unit: String,
    description: String,
    ringColor: Color,
    modifier: Modifier = Modifier,
) {
    val colors = MaterialTheme.colorScheme
    val axisStyle = MaterialTheme.typography.labelSmall.copy(color = colors.onSurfaceVariant)
    val tooltipValueStyle = MaterialTheme.typography.labelLarge.copy(
        color = colors.inverseOnSurface,
        fontWeight = FontWeight.SemiBold,
        textDirection = TextDirection.Ltr,
    )
    val tooltipTimeStyle = MaterialTheme.typography.labelSmall.copy(color = colors.inverseOnSurface.copy(alpha = 0.8f))
    val textMeasurer = rememberTextMeasurer()
    val noReading = stringResource(R.string.trip_view_no_reading)
    val span = durationMs.coerceAtLeast(1000)
    var scrubX by remember { mutableStateOf<Float?>(null) }

    Canvas(
        modifier
            .semantics { contentDescription = description }
            .pointerInput(Unit) {
                // Unlike the live chart, this one leaves vertical drags to the list it is in: with a few charts
                // open, there may be nothing else on the screen to scroll with.
                awaitEachGesture {
                    val down = awaitFirstDown()
                    scrubX = down.position.x
                    val drag = awaitHorizontalTouchSlopOrCancellation(down.id) { change, _ -> change.consume() }
                    if (drag != null) {
                        scrubX = drag.position.x
                        horizontalDrag(drag.id) {
                            scrubX = it.position.x
                            it.consume()
                        }
                    }
                    scrubX = null
                }
            },
    ) {
        if (lines.isEmpty()) return@Canvas
        val timeSize = textMeasurer.measure(formatDuration(span / 1000), axisStyle).size
        val gap = 8.dp.toPx()
        val top = timeSize.height / 2f
        val bottom = size.height - timeSize.height - gap / 2
        val ticks = ChartMath.niceTicks(
            lines.minOf { line -> line.minOf { it.value } }.toDouble(),
            lines.maxOf { line -> line.maxOf { it.value } }.toDouble(),
            targetCount = ChartMath.tickCount(bottom - top, timeSize.height),
        )
        val decimals = ChartMath.decimalsFor(ticks.step)
        val tickLayouts = ticks.values.map { textMeasurer.measure(ChartMath.format(it, decimals), axisStyle) }
        val plot = Rect(
            left = tickLayouts.maxOf { it.size.width } + gap,
            top = top,
            right = size.width - DOT_RADIUS.toPx() - DOT_RING.toPx(),
            bottom = bottom,
        )

        fun x(t: Long) = plot.left + t.toFloat() / span * plot.width
        fun y(v: Float) = plot.bottom - ((v - ticks.min) / (ticks.max - ticks.min)).toFloat() * plot.height

        ticks.values.forEachIndexed { i, tick ->
            val yy = y(tick.toFloat())
            drawLine(colors.outlineVariant, Offset(plot.left, yy), Offset(plot.right, yy), strokeWidth = 1f)
            val layout = tickLayouts[i]
            drawText(layout, topLeft = Offset(plot.left - gap - layout.size.width, yy - layout.size.height / 2f))
        }

        val step = ChartMath.timeStep(span, maxLabels = (plot.width / (1.75f * timeSize.width)).toInt())
        for (seconds in 0..span / 1000 step step) {
            val layout = textMeasurer.measure(formatDuration(seconds), axisStyle)
            val farthest = (size.width - layout.size.width).coerceAtLeast(plot.left)
            val left = (x(seconds * 1000) - layout.size.width / 2f).coerceIn(plot.left, farthest)
            drawText(layout, topLeft = Offset(left, plot.bottom + gap / 2))
        }

        clipRect(plot.left - DOT_RADIUS.toPx(), 0f, size.width, plot.bottom + DOT_RADIUS.toPx()) {
            for (line in lines) {
                // A reading between two gaps has nothing to be joined to.
                if (line.size == 1) {
                    drawCircle(colors.primary, radius = LINE_WIDTH.toPx(), center = Offset(x(line[0].timeMs), y(line[0].value)))
                } else {
                    drawLinePath(line, ::x, ::y, colors.primary)
                }
            }
        }

        scrubX?.let { touchX ->
            val touched = ((touchX.coerceIn(plot.left, plot.right) - plot.left) / plot.width * span).roundToLong()
            val reach = (12.dp.toPx() / plot.width * span).roundToLong()
            val sample = ChartMath.sampleAt(lines, touched, reach)
            val anchor = Offset(x(sample?.timeMs ?: touched), sample?.let { y(it.value) } ?: plot.top)
            drawLine(colors.outline, Offset(anchor.x, plot.top), Offset(anchor.x, plot.bottom), strokeWidth = 1f)
            if (sample != null) drawEndDot(anchor, colors.primary, ringColor)
            drawTooltip(
                anchor = anchor,
                plot = plot,
                value = sample?.let { "${ChartMath.formatStat(it.value)} $unit".trim() } ?: noReading,
                time = formatDuration((sample?.timeMs ?: touched) / 1000),
                background = colors.inverseSurface,
                valueStyle = tooltipValueStyle,
                timeStyle = tooltipTimeStyle,
                measurer = textMeasurer,
            )
        }
    }
}
