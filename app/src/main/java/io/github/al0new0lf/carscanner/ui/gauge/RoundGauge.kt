package io.github.al0new0lf.carscanner.ui.gauge

import androidx.compose.animation.core.LinearOutSlowInEasing
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import io.github.al0new0lf.carscanner.R
import io.github.al0new0lf.carscanner.ui.LiveReading
import io.github.al0new0lf.carscanner.ui.OneLineText
import kotlin.math.cos
import kotlin.math.max
import kotlin.math.min
import kotlin.math.sin

private val MARKER_RADIUS = 6.dp
private val MARKER_RING = 2.dp

/**
 * Round gauge card: 240° dial with ticks, the value as a filled arc, and the number in the middle.
 * The arc animates between polls so it moves smoothly even at ~1 refresh per second.
 * With [enlargeText], the text of a large gauge grows with it, to be read from further away.
 */
@Composable
fun RoundGaugeCard(
    label: String,
    spec: GaugeSpec,
    reading: LiveReading?,
    selected: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enlargeText: Boolean = false,
) {
    val containerColor = if (selected) {
        MaterialTheme.colorScheme.secondaryContainer
    } else {
        MaterialTheme.colorScheme.surfaceContainerHighest
    }
    val value = reading?.takeIf { it.available }?.value?.replace(',', '.')?.toFloatOrNull()
    val shownValue = when {
        reading == null -> "…"
        value == null -> "—"
        else -> reading.value
    }
    val description = stringResource(R.string.live_gauge_description, label, shownValue, spec.unit)

    Card(
        onClick = onClick,
        modifier = modifier,
        colors = CardDefaults.cardColors(containerColor = containerColor),
    ) {
        BoxWithConstraints(
            // On the content, not on the card: screen readers would lose the card's click action with its text.
            Modifier
                .clearAndSetSemantics { contentDescription = description }
                .fillMaxWidth()
                .aspectRatio(1f)
                .padding(12.dp),
        ) {
            // The dial's largest value counts too, so that the size stays the same from one reading to the next.
            val digits = max(shownValue.length, spec.max.toInt().toString().length)
            val styles = gaugeStyles(maxWidth.value, digits, enlargeText)
            GaugeDial(
                spec = spec,
                value = value,
                ringColor = containerColor,
                scaleStyle = styles.scale,
                modifier = Modifier.fillMaxSize(),
            )
            Column(Modifier.align(Alignment.Center), horizontalAlignment = Alignment.CenterHorizontally) {
                Text(
                    shownValue,
                    style = styles.reading,
                    color = if (value == null) MaterialTheme.colorScheme.outline else MaterialTheme.colorScheme.onSurface,
                )
                Text(
                    spec.unit,
                    style = styles.unit,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            OneLineText(label, style = styles.name, modifier = Modifier.align(Alignment.BottomCenter))
        }
    }
}

private class GaugeStyles(val reading: TextStyle, val unit: TextStyle, val scale: TextStyle, val name: TextStyle)

/** The theme's text styles in the sizes that a [dial] (in dp) has room for. */
@Composable
private fun gaugeStyles(dial: Float, digits: Int, enlarge: Boolean): GaugeStyles {
    val typography = MaterialTheme.typography
    return with(LocalDensity.current) {
        val wanted = GaugeText(
            reading = typography.headlineMedium.fontSize.toDp().value,
            unit = typography.labelMedium.fontSize.toDp().value,
            scale = typography.labelSmall.fontSize.toDp().value,
            name = typography.labelLarge.fontSize.toDp().value,
        )
        val text = DialLayout.fit(dial, if (enlarge) DialLayout.enlarge(dial, wanted) else wanted, digits)
        GaugeStyles(
            reading = typography.headlineMedium.sized(text.reading, this),
            unit = typography.labelMedium.sized(text.unit, this),
            scale = typography.labelSmall.sized(text.scale, this),
            name = typography.labelLarge.sized(text.name, this),
        )
    }
}

/** This style with its text [size] dp high, whatever the phone's font size, and its spacing in proportion. */
private fun TextStyle.sized(size: Float, density: Density): TextStyle = copy(
    fontSize = with(density) { size.dp.toSp() },
    lineHeight = (lineHeight.value / fontSize.value).em,
    letterSpacing = (letterSpacing.value / fontSize.value).em,
)

@Composable
private fun GaugeDial(
    spec: GaugeSpec,
    value: Float?,
    ringColor: Color,
    scaleStyle: TextStyle,
    modifier: Modifier = Modifier,
) {
    val fraction by animateFloatAsState(
        targetValue = value?.let(spec::fraction) ?: 0f,
        animationSpec = tween(durationMillis = 400, easing = LinearOutSlowInEasing),
        label = "gauge",
    )
    val ticks = remember(spec) { spec.ticks() }
    val textMeasurer = rememberTextMeasurer()

    val trackColor = MaterialTheme.colorScheme.outlineVariant
    val tickColor = MaterialTheme.colorScheme.outline
    val valueColor = MaterialTheme.colorScheme.primary
    val redColor = MaterialTheme.colorScheme.error
    val labelStyle = scaleStyle.copy(color = MaterialTheme.colorScheme.onSurfaceVariant)
    val hintStyle = scaleStyle.copy(color = MaterialTheme.colorScheme.outline)

    Canvas(modifier) {
        val dial = min(size.width, size.height).toDp().value
        val track = DialLayout.TRACK_WIDTH.dp.toPx()
        val radius = DialLayout.trackRadius(dial).dp.toPx()
        val center = Offset(size.width / 2f, size.height / 2f)
        val arcTopLeft = Offset(center.x - radius, center.y - radius)
        val arcSize = Size(radius * 2, radius * 2)

        fun arc(color: Color, fromFraction: Float, toFraction: Float, cap: StrokeCap) {
            drawArc(
                color = color,
                startAngle = DialLayout.angle(fromFraction),
                sweepAngle = DialLayout.angle(toFraction) - DialLayout.angle(fromFraction),
                useCenter = false,
                topLeft = arcTopLeft,
                size = arcSize,
                style = Stroke(width = track, cap = cap),
            )
        }

        // Track, then the red zone on top of it (butt cap on the inner end so it starts exactly at redFrom).
        arc(trackColor, 0f, 1f, StrokeCap.Round)
        spec.redFrom?.let { arc(redColor.copy(alpha = 0.45f), spec.fraction(it), 1f, StrokeCap.Butt) }

        // Ticks and labels inside the track.
        val tickOuter = DialLayout.tickRadius(dial).dp.toPx()
        for (tick in ticks) {
            val dir = direction(tick.fraction)
            val length = (if (tick.label != null) DialLayout.MAJOR_TICK else DialLayout.MINOR_TICK).dp.toPx()
            drawLine(
                color = tickColor,
                start = center + dir * tickOuter,
                end = center + dir * (tickOuter - length),
                strokeWidth = 1.dp.toPx(),
            )
            if (tick.label != null) {
                val layout = textMeasurer.measure(tick.label, labelStyle)
                val labelRadius =
                    DialLayout.labelRadius(dial, layout.size.width.toDp().value, layout.size.height.toDp().value).dp.toPx()
                val c = center + dir * labelRadius
                drawText(layout, topLeft = Offset(c.x - layout.size.width / 2f, c.y - layout.size.height / 2f))
            }
        }

        // Scale hint in the open bottom of the dial, between the "0" and max labels.
        spec.scaleHint?.let { hint ->
            val layout = textMeasurer.measure(hint, hintStyle)
            val y = center.y + DialLayout.hintY(dial).dp.toPx()
            drawText(layout, topLeft = Offset(center.x - layout.size.width / 2f, y - layout.size.height / 2f))
        }

        // Value arc + end marker (accent dot with a ring in the card colour, like the charts).
        if (value != null) {
            val color = if (spec.isInRedZone(value)) redColor else valueColor
            if (fraction > 0f) arc(color, 0f, fraction, StrokeCap.Round)
            drawMarker(center, radius, fraction, color, ringColor)
        }
    }
}

/** Unit vector from the centre to [fraction] of the dial. */
private fun direction(fraction: Float): Offset {
    val angle = Math.toRadians(DialLayout.angle(fraction).toDouble())
    return Offset(cos(angle).toFloat(), sin(angle).toFloat())
}

private fun DrawScope.drawMarker(center: Offset, radius: Float, fraction: Float, color: Color, ringColor: Color) {
    val p = center + direction(fraction) * radius
    drawCircle(ringColor, radius = MARKER_RADIUS.toPx() + MARKER_RING.toPx(), center = p)
    drawCircle(color, radius = MARKER_RADIUS.toPx(), center = p)
}
