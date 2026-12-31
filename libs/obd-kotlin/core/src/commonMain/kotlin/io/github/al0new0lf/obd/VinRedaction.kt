package io.github.al0new0lf.obd

/** Finds and masks VINs and serial numbers in recorded adapter traffic, for [Transcript.withVinRedacted]. */
internal object VinRedaction {

    /** Characters of the VIN that are kept: the world manufacturer identifier. */
    const val KEPT = 3

    /** `X`, as a byte. */
    const val MASK = 0x58

    /** Bytes that can be a character of a VIN, or of other text. */
    val TEXT = 0x21..0x7E

    private const val LINES_AHEAD = 8

    /** As much of a VIN as fits in one CAN frame, less one: a part of it this long is no coincidence. */
    private const val MIN_PART = 6

    /** The [events] with the VINs and serial numbers masked, each as long as before. */
    fun redact(events: List<TranscriptEvent>): List<TranscriptEvent> {
        // Replies can be split across chunks anywhere, so the received bytes are read as one stream.
        val received = events.filter { it.kind == TranscriptEvent.Kind.RECEIVED }.joinToString("") { it.data }
        val stream = received.toCharArray()
        val replies = VinReplies(stream).apply { mask(events) }
        val typed = events.filter { it.kind == TranscriptEvent.Kind.SENT }.mapNotNull { TypedVin.of(it.data) }
        // Filler characters instead of a VIN could be found anywhere.
        val vins = (replies.vins + typed).filter { vin -> vin.toSet().size >= KEPT && vin.all { it in '0'..'9' || it in 'A'..'Z' } }
        for (vin in vins) {
            mask(stream, vin)
            maskParts(stream, vin)
        }
        var offset = 0
        return events.map { event ->
            when (event.kind) {
                TranscriptEvent.Kind.SENT -> event.copy(data = TypedVin.mask(event.data, vins))
                TranscriptEvent.Kind.CONNECTION_LOST -> event
                TranscriptEvent.Kind.RECEIVED -> {
                    val data = stream.concatToString(offset, offset + event.data.length)
                    offset += data.length
                    event.copy(data = data)
                }
            }
        }
    }

    /**
     * Masks every occurrence of [vin] in [stream] (received text), in place.
     *
     * The VIN's bytes are spread over several frames, each with its own header, PCI byte or `N:`
     * index, and possibly a checksum; spaces may be on or off. So a match is a run of hex byte
     * pairs that is contiguous within a line and may skip bytes only at line breaks.
     */
    fun mask(stream: CharArray, vin: String) {
        val target = vin.map { it.code }
        val replacement = vin.mapIndexed { i, c -> if (i < KEPT) c.code else MASK }.map { it.toHex2() }
        val slots = byteSlots(stream)
        var start = 0
        while (start < slots.size) {
            val matched = matchFrom(slots, target, start)
            if (matched == null) {
                start++
                continue
            }
            matched.forEachIndexed { i, s ->
                stream[slots[s].offset] = replacement[i][0]
                stream[slots[s].offset + 1] = replacement[i][1]
            }
            start = matched.last() + 1
        }
    }

    /** Masks what is left of [vin] in [stream] where a frame before or after it was lost: a part within one line. */
    fun maskParts(stream: CharArray, vin: String) {
        val slots = byteSlots(stream)
        for (start in slots.indices) {
            for (from in 0..vin.length - MIN_PART) {
                var length = 0
                while (
                    from + length < vin.length && start + length < slots.size &&
                    slots[start + length].line == slots[start].line && slots[start + length].value == vin[from + length].code
                ) length++
                // Not a run of zeros: any serial number may have one.
                if (length < MIN_PART || vin.substring(from, from + length).toSet().size < KEPT) continue
                for (i in maxOf(KEPT - from, 0) until length) {
                    val offset = slots[start + i].offset
                    MASK.toHex2().forEachIndexed { digit, c -> stream[offset + digit] = c }
                }
            }
        }
    }

    /** A hex byte pair in the stream: where its two digits are, which line it is on, its value. */
    private class Slot(val offset: Int, val line: Int, val value: Int)

    private fun byteSlots(stream: CharArray): List<Slot> {
        val slots = mutableListOf<Slot>()
        var line = 0
        var i = 0
        while (i < stream.size) {
            val c = stream[i]
            when {
                c.isLineBreak() -> {
                    line++
                    i++
                }
                c == ' ' -> i++
                else -> {
                    var end = i
                    while (end < stream.size && stream[end] != ' ' && !stream[end].isLineBreak()) end++
                    addToken(stream, i, end, line, slots)
                    i = end
                }
            }
        }
        return slots
    }

    /**
     * The stream joins every reply, so the previous reply's `>` prompt directly precedes the next
     * reply's first line. Some clones also send NUL bytes.
     */
    private fun Char.isLineBreak() = this == '\r' || this == '\n' || this == '>' || this == '\u0000'

    /**
     * One space-separated token: `7E8`, `49`, `7E8101449020157` (spaces off), `0:` or
     * `0:490201575657` (headers off). An odd number of hex digits means a 3-digit CAN header (or the
     * `014` length line) comes first.
     */
    private fun addToken(stream: CharArray, from: Int, to: Int, line: Int, slots: MutableList<Slot>) {
        var start = from
        if (to - start >= 2 && stream[start].isHexDigit() && stream[start + 1] == ':') start += 2
        if (start >= to || (start until to).any { !stream[it].isHexDigit() }) return
        if ((to - start) % 2 == 1) start += 3
        while (start + 1 < to) {
            val value = stream.concatToString(start, start + 2).toInt(16)
            slots += Slot(start, line, value)
            start += 2
        }
    }

    /**
     * Indices of the slots holding [target] if it starts at slot [start], else null. Backtracks over
     * line breaks, looking a few lines ahead: frames from several ECUs can be interleaved.
     */
    private fun matchFrom(slots: List<Slot>, target: List<Int>, start: Int): List<Int>? {
        if (slots[start].value != target[0]) return null
        val path = ArrayList<Int>(target.size).apply { add(start) }
        val failed = HashSet<Long>() // (target index, slot) pairs that can't complete a match

        fun extend(): Boolean {
            val next = path.size
            if (next == target.size) return true
            val last = path.last()
            val candidates = buildList {
                // Same line: the very next byte. Another line: any byte after a line break.
                val line = slots[last].line
                if (last + 1 < slots.size && slots[last + 1].line == line) add(last + 1)
                for (s in last + 1 until slots.size) {
                    if (slots[s].line > line + LINES_AHEAD) break
                    if (slots[s].line > line) add(s)
                }
            }
            for (s in candidates) {
                val key = next.toLong() shl 32 or s.toLong()
                if (slots[s].value != target[next] || key in failed) continue
                path += s
                if (extend()) return true
                path.removeAt(path.lastIndex)
                failed += key
            }
            return false
        }

        return if (extend()) path else null
    }
}
