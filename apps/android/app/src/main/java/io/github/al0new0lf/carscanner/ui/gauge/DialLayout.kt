package io.github.al0new0lf.carscanner.ui.gauge

import kotlin.math.max
import kotlin.math.min

/** Text sizes on a round gauge: the reading, its unit, the numbers of the scale and the name below. */
data class GaugeText(val reading: Float, val unit: Float, val scale: Float, val name: Float) {
    operator fun times(factor: Float) = GaugeText(reading * factor, unit * factor, scale * factor, name * factor)
}

/**
 * Where things go on a round gauge, as distances from the centre of its dial, and how large its text can be.
 * Everything is in dp, the text too: the phone's font size counts only as far as the dial has room for it.
 */
object DialLayout {
    /** The dial covers 240°, open at the bottom (Compose angles: 0° = 3 o'clock, clockwise). */
    private const val START_ANGLE = 150f
    private const val SWEEP_ANGLE = 240f

    const val TRACK_WIDTH = 8f
    const val MAJOR_TICK = 8f
    const val MINOR_TICK = 4f
    private const val TICK_GAP = 4f
    private const val LABEL_GAP = 2f

    fun angle(fraction: Float): Float = START_ANGLE + SWEEP_ANGLE * fraction

    /** Middle of the track on a [dial] of this diameter. */
    fun trackRadius(dial: Float): Float = (dial - TRACK_WIDTH) / 2

    /** Outer end of the ticks. */
    fun tickRadius(dial: Float): Float = dial / 2 - TRACK_WIDTH - TICK_GAP

    /** What is left inside the ticks, for the scale's numbers and the reading. */
    private fun textRadius(dial: Float): Float = tickRadius(dial) - MAJOR_TICK - LABEL_GAP

    /** Centre of a number of the scale. */
    fun labelRadius(dial: Float, width: Float, height: Float): Float = textRadius(dial) - max(width, height) / 2

    /** Centre of the scale hint ("×1000"), in the open bottom of the dial. */
    fun hintY(dial: Float): Float = trackRadius(dial) * 0.62f

    /**
     * The sizes [wanted], or as much of them as a [dial] has room for when the reading has [digits] digits.
     * `DialLayoutTest` checks that nothing overlaps.
     */
    fun fit(dial: Float, wanted: GaugeText, digits: Int): GaugeText {
        // How much larger than on a phone 360 dp wide, held upright: there, text of the normal size just fits.
        val room = textRadius(dial) / 45f
        return GaugeText(
            reading = min(wanted.reading, 28f * room * min(1f, 4f / digits)),
            unit = min(wanted.unit, 12f * room),
            // Grows less than the reading, which needs the room more.
            scale = min(wanted.scale, 11f * if (room < 1f) room else max(1f, room * 0.88f)),
            // Right below the scale hint, where Arabic letters reach higher than Latin ones.
            name = min(wanted.name, 10f * room + 6.5f),
        )
    }

    /** [text] enlarged in proportion to a [dial] that is larger than on most phones held upright (164 dp). */
    fun enlarge(dial: Float, text: GaugeText): GaugeText = text * max(1f, dial / 164f)
}
