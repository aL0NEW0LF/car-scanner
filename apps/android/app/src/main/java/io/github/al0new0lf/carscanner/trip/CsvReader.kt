package io.github.al0new0lf.carscanner.trip

import java.io.Reader

/** A row of a CSV file, filled again for the next one: a long trip has over a million fields, too many to make a String of each. */
class CsvRow {
    private val text = StringBuilder()
    private var ends = IntArray(32)

    var size = 0
        private set

    operator fun get(index: Int): String = if (index < size) text.substring(start(index), ends[index]) else ""

    /** Also for a field that the row is too short to have. */
    fun isEmpty(index: Int): Boolean = index >= size || start(index) == ends[index]

    /**
     * The field if it is a plain decimal number, as the app writes them; NaN if it is anything else. Not
     * `toDouble()`: besides being slower, it takes "1D" or "2F" for numbers, and those can be a gear.
     */
    fun number(index: Int): Double {
        if (isEmpty(index)) return Double.NaN
        var at = start(index)
        val end = ends[index]
        val negative = text[at] == '-'
        if (negative) at++
        var digits = 0
        var value = 0.0
        var scale = 0.0 // 0 until the point
        while (at < end) {
            val c = text[at++]
            when {
                c in '0'..'9' -> {
                    value = value * 10 + (c - '0')
                    scale *= 10
                    digits++
                }
                c == '.' && scale == 0.0 -> scale = 1.0
                else -> return Double.NaN
            }
        }
        if (digits == 0) return Double.NaN
        if (scale > 1) value /= scale
        return if (negative) -value else value
    }

    internal fun clear() {
        text.setLength(0)
        size = 0
    }

    internal fun append(c: Char) {
        // Past it, the file is damaged: a quote that never closes would take in all the rest of it.
        if (text.length < MAX_LENGTH) text.append(c)
    }

    internal fun endField() {
        if (size == ends.size) ends = ends.copyOf(size * 2)
        ends[size++] = text.length
    }

    internal fun isAtFieldStart(): Boolean = text.length == start(size)

    private fun start(index: Int) = if (index == 0) 0 else ends[index - 1]

    private companion object {
        const val MAX_LENGTH = 1_000_000
    }
}

/** Reads what [TripCsv] writes (RFC 4180), one row at a time. */
class CsvReader(private val input: Reader) {
    private val buffer = CharArray(16 * 1024)
    private var position = 0
    private var limit = 0

    /**
     * Reads the next row into [row]; false at the end of the file. A last line without its line end isn't
     * a row: the recording was cut off while writing it, and its last field may be "78" for 782.
     */
    fun read(row: CsvRow): Boolean {
        row.clear()
        var quoted = false
        while (true) {
            val c = peek()
            if (c == END) return false
            position++
            when {
                quoted && c == '"' && peek() == '"' -> {
                    position++
                    row.append(c)
                }
                quoted && c == '"' -> quoted = false
                quoted -> row.append(c)
                c == '"' && row.isAtFieldStart() -> quoted = true
                c == ',' -> row.endField()
                c == '\n' -> {
                    row.endField()
                    return true
                }
                c != '\r' -> row.append(c)
            }
        }
    }

    private fun peek(): Char {
        if (position == limit) {
            limit = input.read(buffer).coerceAtLeast(0)
            position = 0
            if (limit == 0) return END
        }
        return buffer[position]
    }

    private companion object {
        /** Not a character: it can't be in a text. */
        const val END = '\uFFFF'
    }
}
