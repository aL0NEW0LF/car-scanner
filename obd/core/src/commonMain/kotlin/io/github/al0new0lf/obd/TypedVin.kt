package io.github.al0new0lf.obd

/** The VIN in a command that was sent, as someone who tries out commands may type it. */
internal object TypedVin {

    private const val LENGTH = 17

    /** Writes of the VIN: UDS identifier F190, and KWP2000 identifier 90. The VIN follows. */
    private val VIN_WRITES = listOf("2EF190", "3B90")

    /** Writes of a serial number. */
    private val SERIAL_WRITES = listOf("2EF18C", "3B8C")

    /** No I, O or Q in a VIN (ISO 3779). A command of hex digits only is a request. */
    private val VIN = Regex("[A-HJ-NPR-Z0-9]{$LENGTH}")

    /** The complete VIN in [sent]; null if there is none. */
    fun of(sent: String): String? {
        val text = Compact(sent).text
        if (VIN.matches(text) && !text.all { it.isHexDigit() }) return text
        val start = writeIn(text, VIN_WRITES) ?: return null
        val characters = text.drop(start).takeWhile { it.isHexDigit() }.chunked(2).filter { it.length == 2 }.map { it.toInt(16).toChar() }
        return characters.joinToString("").take(LENGTH).takeIf { VIN.matches(it) }
    }

    /** [sent] with [vins] masked, and whatever a write puts in the place of a VIN or a serial number. */
    fun mask(sent: String, vins: List<String>): String {
        val stream = sent.toCharArray()
        val compact = Compact(sent)
        writeIn(compact.text, VIN_WRITES)?.let { compact.maskHex(stream, it + 2 * VinRedaction.KEPT) }
        writeIn(compact.text, SERIAL_WRITES)?.let { compact.maskHex(stream, it) }
        for (vin in vins) {
            var at = compact.text.indexOf(vin)
            while (at >= 0) {
                for (i in at + VinRedaction.KEPT until at + LENGTH) stream[compact.offsets[i]] = VinRedaction.MASK.toChar()
                at = compact.text.indexOf(vin, at + LENGTH)
            }
            VinRedaction.mask(stream, vin)
            VinRedaction.maskParts(stream, vin)
        }
        return stream.concatToString()
    }

    /** Where the data of one of [writes] starts in [text]; also in OBDLink's "STPX H:7E0, D:2EF190…". */
    private fun writeIn(text: String, writes: List<String>): Int? {
        val request = text.lastIndexOf("D:").let { if (it < 0) 0 else it + 2 }
        return writes.firstOrNull { text.startsWith(it, request) }?.let { request + it.length }
    }

    /** A command in capitals without its spaces, and where its characters are. */
    private class Compact(sent: String) {
        val offsets = sent.indices.filter { !sent[it].isWhitespace() }
        val text = offsets.map { sent[it].uppercaseChar() }.toCharArray().concatToString()

        fun maskHex(stream: CharArray, from: Int) {
            var i = from
            while (i < text.length && text[i].isHexDigit()) {
                stream[offsets[i]] = VinRedaction.MASK.toHex2()[(i - from) % 2]
                i++
            }
        }
    }
}
