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
        for (vin in vins) mask(stream, vin)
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

    /** Masks [vin] wherever it stands in [stream] (received text) as hex digits, whole or in part. In place. */
    fun mask(stream: CharArray, vin: String) {
        val slots = byteSlots(stream)
        maskWhole(stream, slots, vin)
        maskParts(stream, slots, vin)
    }

    /**
     * The VIN's bytes are spread over several frames, each with its own header, PCI byte or `N:`
     * index, and possibly a checksum; spaces may be on or off. So a match is a run of hex byte
     * pairs that is contiguous within a line and may skip bytes only at line breaks. It may also skip
     * a few lines, as frames from several ECUs can be interleaved.
     *
     * Where a byte is there twice, one of them by chance, nothing says which one belongs to the VIN.
     * So every byte that is part of any match is masked: rather one too many than one of the VIN left.
     */
    private fun maskWhole(stream: CharArray, slots: List<Slot>, vin: String) {
        // Bit n of a slot: it has character n, and the others can follow.
        val ends = IntArray(slots.size)
        for (at in slots.indices.reversed()) {
            val isHere = vin.foldIndexed(0) { n, bits, c -> if (c.code == slots[at].value) bits or (1 shl n) else bits }
            if (isHere == 0) continue
            var next = 1 shl vin.length // nothing has to follow the last one
            forEachFollower(slots, at) { next = next or ends[it] }
            ends[at] = isHere and (next shr 1)
        }
        // The same, and the others also come before it.
        val matches = IntArray(slots.size) { ends[it] and 1 }
        for (at in slots.indices) {
            if (matches[at] == 0) continue
            forEachFollower(slots, at) { matches[it] = matches[it] or ((matches[at] shl 1) and ends[it]) }
            if (matches[at] shr KEPT != 0) slots[at].mask(stream)
        }
    }

    /** What can come after a byte of the VIN: on the same line only the very next one, on those after it any. */
    private inline fun forEachFollower(slots: List<Slot>, at: Int, action: (Int) -> Unit) {
        val line = slots[at].line
        for (next in at + 1 until slots.size) {
            if (slots[next].line > line + LINES_AHEAD) break
            if (next == at + 1 || slots[next].line > line) action(next)
        }
    }

    /** Masks what is left of [vin] in [stream] where a frame before or after it was lost: a part within one line. */
    private fun maskParts(stream: CharArray, slots: List<Slot>, vin: String) {
        for (start in slots.indices) {
            for (from in 0..vin.length - MIN_PART) {
                var length = 0
                while (
                    from + length < vin.length && start + length < slots.size &&
                    slots[start + length].line == slots[start].line && slots[start + length].value == vin[from + length].code
                ) length++
                // Not a run of zeros: any serial number may have one.
                if (length < MIN_PART || vin.substring(from, from + length).toSet().size < KEPT) continue
                for (i in maxOf(KEPT - from, 0) until length) slots[start + i].mask(stream)
            }
        }
    }

    /** A hex byte pair in the stream: where its two digits are, which line it is on, its value. */
    private class Slot(val offset: Int, val line: Int, val value: Int) {
        fun mask(stream: CharArray) = MASK.toHex2().forEachIndexed { digit, c -> stream[offset + digit] = c }
    }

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
}
