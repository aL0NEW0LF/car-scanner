package io.github.al0new0lf.carscanner.trip

import io.github.al0new0lf.carscanner.ui.chart.Sample
import java.io.File
import java.io.IOException
import java.io.Reader
import kotlin.math.roundToLong

/** A recorded trip, reduced to what a screen can show. In the file's units. */
class TripDetails(
    /** Up to the last row. */
    val durationMs: Long,
    val rows: Int,
    /** Estimated from the vehicle speed; null if it wasn't recorded. */
    val distanceKm: Double?,
    val values: List<TripValue>,
)

/** One column of the file. */
class TripValue(
    /** As in the file, e.g. "Coolant temp (degC)". */
    val header: String,
    /** The readings, as one line for each part of the trip without a gap. */
    val lines: List<List<Sample>>,
    /** Null if there is no number in the column. */
    val stats: TripStats?,
    /**
     * What the column has besides numbers, such as "Closed loop": the first [MAX_TEXTS] different ones. In a column of
     * codes ("12", "1A", "P0420"), that is everything: the ones without a letter aren't numbers either.
     */
    val texts: List<String>,
    val moreTexts: Boolean,
) {
    companion object {
        const val MAX_TEXTS = 6
    }
}

/** [average] is that of the readings. */
data class TripStats(val min: Float, val average: Float, val max: Float)

/** When the rows of a trip file were written. Rows without a usable time, in a damaged file, don't count. */
internal class RowClock private constructor(val column: Int) {
    private var lastMs = 0L

    /** Milliseconds from the start of the trip; null if [row] isn't one, or is from before the one before. */
    fun read(row: CsvRow): Long? {
        val seconds = row.number(column)
        if (seconds.isNaN() || seconds > MAX_SECONDS) return null
        val timeMs = (seconds * 1000).roundToLong()
        if (timeMs < lastMs) return null
        lastMs = timeMs
        return timeMs
    }

    companion object {
        /** 24 days, as many milliseconds as an Int holds: more isn't a trip but a damaged row. */
        private const val MAX_SECONDS = 2_000_000.0

        /** Null if [header] isn't that of a trip. */
        fun of(header: CsvRow): RowClock? =
            (0 until header.size).firstOrNull { header[it].removePrefix("\uFEFF") == "elapsed_s" }?.let(::RowClock)
    }
}

/**
 * Reads a trip file whatever its length, in one go and without keeping its rows. It takes any columns,
 * and skips rows without a usable time, so that files from other versions of the app, or damaged by a
 * dead battery, still show what they have.
 */
object TripReader {

    /**
     * [onProgress] is called now and then; it may throw to stop reading.
     *
     * @throws IOException if the file can't be read or isn't a trip.
     */
    fun read(file: File, onProgress: () -> Unit = {}): TripDetails = file.reader().use { read(it, onProgress) }

    fun read(input: Reader, onProgress: () -> Unit = {}): TripDetails {
        val csv = CsvReader(input)
        val row = CsvRow()
        // Not even a whole header: the recording ended right at its start.
        if (!csv.read(row)) return TripDetails(0, 0, null, emptyList())
        val headers = List(row.size) { row[it].removePrefix("\uFEFF") }
        val clock = RowClock.of(row) ?: throw IOException("No elapsed_s column")

        val columns = headers.indices
            .filter { it != clock.column && headers[it] != "timestamp" }
            .map { Column(it, headers[it]) }
        val speedIndex = headers.indexOfFirst { it.equals(SPEED_HEADER, ignoreCase = true) }
        val times = RowTimes()
        while (csv.read(row)) {
            val timeMs = clock.read(row) ?: continue
            times.add(timeMs, if (speedIndex < 0) Float.NaN else row.number(speedIndex).toFloat())
            for (column in columns) column.add(timeMs, row)
            if (times.count % 1000 == 0) onProgress()
        }

        val maxGapMs = times.maxGapMs()
        return TripDetails(
            durationMs = times.lastMs,
            rows = times.count,
            distanceKm = times.distanceKm(maxGapMs),
            values = columns.map { it.build(maxGapMs) },
        )
    }

    private class Column(private val index: Int, private val header: String) {
        private val series = SeriesBuilder()
        private val texts = FirstTexts()

        /** With the numbers, as they are in the file, in case the column turns out to hold codes. */
        private val everything = FirstTexts()
        private var numbers = 0
        private var codes = 0
        private var missing = false

        fun add(timeMs: Long, row: CsvRow) {
            val number = row.number(index)
            if (!row.isEmpty(index)) everything.add(row, index)
            if (!number.isNaN()) {
                numbers++
                series.add(timeMs, number.toFloat(), afterMissing = missing)
                missing = false
                return
            }
            missing = true
            if (row.isEmpty(index)) return
            texts.add(row, index)
            if (isCode(row[index])) codes++
        }

        fun build(maxGapMs: Long): TripValue {
            // One such text among many numbers is a damaged row.
            if (codes > 0 && codes >= numbers * MIN_CODES) {
                return TripValue(header, emptyList(), null, everything.list, everything.more)
            }
            return TripValue(header, series.lines(maxGapMs), series.stats(), texts.list, texts.more)
        }

        /** Letters and digits in one word: "1A", "P0420", "2D". Not a state such as "Closed loop" or "N". */
        private fun isCode(text: String) = text.any { it.isDigit() } && text.any { it.isLetter() } && text.all { it.isLetterOrDigit() }
    }

    /** The first [TripValue.MAX_TEXTS] different texts of a column. */
    private class FirstTexts {
        private val texts = LinkedHashSet<String>()
        val list: List<String> get() = texts.toList()
        var more = false
            private set

        fun add(row: CsvRow, index: Int) {
            if (more) return
            val text = row[index]
            if (text in texts) return
            if (texts.size < TripValue.MAX_TEXTS) texts += text else more = true
        }
    }

    /** When each row was written, and the speed in it: small enough to keep for every row. */
    private class RowTimes {
        private var times = IntArray(1024)
        private var speeds = FloatArray(1024)

        var count = 0
            private set
        val lastMs: Long get() = if (count == 0) 0 else times[count - 1].toLong()

        fun add(timeMs: Long, speed: Float) {
            if (count == times.size) {
                times = times.copyOf(count * 2)
                speeds = speeds.copyOf(count * 2)
            }
            times[count] = timeMs.toInt()
            speeds[count++] = speed
        }

        /**
         * The longest time between two rows that isn't a gap. Cars and adapters differ a lot in how long a
         * round takes, from a few tenths of a second to several seconds, so it goes by this trip's usual one.
         */
        fun maxGapMs(): Long {
            if (count < 2) return MIN_GAP_MS
            val intervals = IntArray(count - 1) { times[it + 1] - times[it] }
            intervals.sort()
            return maxOf(MIN_GAP_MS, 3L * intervals[intervals.size / 2])
        }

        /** Only counts the time between two readings of the speed: what the car did in a gap isn't known. */
        fun distanceKm(maxGapMs: Long): Double? {
            var km = 0.0
            var known = false
            for (i in 1 until count) {
                val ms = times[i] - times[i - 1]
                val speed = (speeds[i - 1] + speeds[i]) / 2.0
                if (ms > maxGapMs || speed.isNaN()) continue
                km += speed * ms / 3_600_000
                known = true
            }
            return if (known) km else null
        }
    }

    private const val MIN_GAP_MS = 3_000L

    /** For each number in a column, how many codes make it one of codes. */
    private const val MIN_CODES = 0.05

    private val SPEED_HEADER = TripCsv.header("Vehicle speed", "km/h")
}
