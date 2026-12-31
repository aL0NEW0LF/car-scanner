package io.github.al0new0lf.carscanner.ui.gauge

import io.github.al0new0lf.carscanner.ui.DistanceUnit
import io.github.al0new0lf.carscanner.ui.Units
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.math.cos
import kotlin.math.sin

/** The text on a round gauge must not overlap, at any size of the dial and of the phone's font. */
class DialLayoutTest {

    /** The theme's sizes: headlineMedium, labelMedium, labelSmall and labelLarge. */
    private val normal = GaugeText(reading = 28f, unit = 12f, scale = 11f, name = 14f)

    /**
     * What Compose makes of [normal] for a font size of 1.0 to 2.0: small text grows more, on every Android version.
     * In the last two, all of it grows alike, which is harder to fit.
     */
    private val fontSizes = mapOf(
        "1.0" to normal,
        "1.3" to GaugeText(reading = 28.8f, unit = 15.6f, scale = 14.3f, name = 18.8f),
        "1.5" to GaugeText(reading = 29.3f, unit = 18f, scale = 16.5f, name = 22f),
        "2.0" to GaugeText(reading = 37.3f, unit = 24f, scale = 22f, name = 26f),
        "1.3, all alike" to normal * 1.3f,
        "2.0, all alike" to normal * 2f,
    )

    private val dials = (50..320 step 2).map { it.toFloat() }

    private data class Box(val name: String, val left: Float, val top: Float, val right: Float, val bottom: Float) {
        fun overlaps(other: Box) = left < other.right && other.left < right && top < other.bottom && other.top < bottom
    }

    // Roboto: digits are 0.562 em wide with 0.035 em free on each side, and 0.711 em high. A line is 16/11 em (scale),
    // 36/28 em (reading) or 16/12 em (unit) high, with the text in its middle.
    private fun ink(name: String, x: Float, y: Float, width: Float, size: Float) =
        Box(name, x - width / 2, y - 0.356f * size, x + width / 2, y + 0.356f * size)

    private fun digits(name: String, x: Float, y: Float, count: Int, size: Float) =
        ink(name, x, y, (count * 0.562f - 0.07f) * size, size)

    /** Everything drawn as text, the way RoundGauge places it. */
    private fun boxes(spec: GaugeSpec, dial: Float, text: GaugeText, digits: Int): List<Box> {
        val readingLine = text.reading * 36 / 28
        val unitLine = text.unit * 16 / 12
        val top = -(readingLine + unitLine) / 2
        val scale = spec.ticks().filter { it.label != null }.map { tick ->
            val label = tick.label!!
            val radius = DialLayout.labelRadius(dial, label.length * 0.607f * text.scale, text.scale * 16 / 11)
            val angle = Math.toRadians(DialLayout.angle(tick.fraction).toDouble())
            digits(label, radius * cos(angle).toFloat(), radius * sin(angle).toFloat(), label.length, text.scale)
        }
        return scale + listOfNotNull(
            digits("reading", 0f, top + readingLine / 2, digits, text.reading),
            ink("unit", 0f, top + readingLine + unitLine / 2, 2.4f * text.unit, text.unit),
            spec.scaleHint?.let { ink("hint", 0f, DialLayout.hintY(dial), 2.9f * text.scale, text.scale) },
            // As wide as the dial at most, since it shrinks to fit. In Android's Arabic font, the tallest letters of the
            // names end 1.36 em above the bottom of the line; Latin ones stay lower.
            Box("name", -dial / 2, dial / 2 - 1.36f * text.name, dial / 2, dial / 2),
        )
    }

    private val dialsInUse = mapOf(
        "rpm" to (GaugeSpec.forPid(0x0C, Units())!! to 4),
        "km/h" to (GaugeSpec.forPid(0x0D, Units())!! to 3),
        "mph" to (GaugeSpec.forPid(0x0D, Units(distance = DistanceUnit.Miles))!! to 3),
    )

    @Test
    fun nothingOverlapsAtAnyFontSize() {
        for ((unit, gauge) in dialsInUse) for ((font, wanted) in fontSizes) for (dial in dials) {
            for (asked in listOf(wanted, DialLayout.enlarge(dial, wanted))) {
                val (spec, digits) = gauge
                val boxes = boxes(spec, dial, DialLayout.fit(dial, asked, digits), digits)
                for ((i, a) in boxes.withIndex()) for (b in boxes.drop(i + 1)) {
                    assertTrue("$unit dial of $dial dp at font size $font: $a and $b", !a.overlaps(b))
                }
            }
        }
    }

    @Test
    fun fiveDigitsStayInsideTheScale() {
        val (rpm, _) = dialsInUse.getValue("rpm")
        for (dial in dials) {
            val boxes = boxes(rpm, dial, DialLayout.fit(dial, normal, digits = 5), digits = 5)
            val reading = boxes.first { it.name == "reading" }
            assertTrue("$dial dp", boxes.none { it !== reading && it.overlaps(reading) })
        }
    }

    @Test
    fun normalTextIsLeftAloneOnPhonesHeldUpright() {
        // Phones 360 to 480 dp wide have dials of 134 to 194 dp.
        for (dial in 134..194) assertEquals(normal, DialLayout.fit(dial.toFloat(), normal, digits = 4))
    }

    @Test
    fun largerTextGrowsTheReadingFirst() {
        val text = DialLayout.fit(164f, normal * 2f, digits = 4)
        assertTrue("$text", text.reading > normal.reading * 1.3f && text.unit > normal.unit * 1.3f)
        assertTrue("$text", text.scale >= normal.scale && text.scale < normal.scale * 1.3f)
    }

    @Test
    fun aLargerDialGetsLargerText() {
        assertEquals(normal, DialLayout.enlarge(120f, normal))
        assertEquals(normal, DialLayout.enlarge(164f, normal))
        assertEquals(38.6f, DialLayout.enlarge(226f, normal).reading, 0.1f)
    }
}
