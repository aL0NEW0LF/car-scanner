package io.github.al0new0lf.obd

/**
 * Masks the VIN and the serial numbers in the replies to requests for them, by their place in them: a reply that lost a
 * frame, was cut, or came late holds parts of the VIN that can't be recognised as one.
 *
 * The transcript doesn't say which protocol or header setting was in use, so every layout described on
 * [FrameParser] is tried on each line, and a line that fits none is masked whole. What isn't part of a
 * reply to such a request stays as it is.
 */
internal class VinReplies(
    /** All received text, one char per byte. Changed in place. */
    private val stream: CharArray,
) {
    /** The complete VINs that were masked: there may be copies of them in other replies. */
    val vins = mutableSetOf<String>()

    /** Commands without a prompt yet, oldest first. A late reply belongs to one of them. */
    private val pending = ArrayDeque<Command>()

    /** The latest commands, answered or not: some clones repeat an earlier reply. */
    private val recent = ArrayDeque<Command>()

    /** The latest message of several lines from each ECU, by what its lines start with. */
    private val messages = HashMap<String, Message>()

    /** From the ELM327's `014` line, which comes before the first line of a message when headers are off. */
    private var announcedLength: Int? = null

    /**
     * The adapter was set to use CAN extended addresses. The one in front of a frame can look like the
     * frame's type (0x, 1x or 2x), so only what is certain is then told apart from a part of a VIN.
     */
    private var usesExtendedAddresses = false

    /** Where the characters of the current line are in [stream], without spaces. */
    private var line = mutableListOf<Int>()

    private val privatePending: Boolean get() = pending.any { it.isPrivate }
    private val serialPending: Boolean get() = pending.any { it.asksForSerial }

    fun mask(events: List<TranscriptEvent>) {
        var offset = 0
        for (event in events) {
            when (event.kind) {
                TranscriptEvent.Kind.SENT -> sent(event.data)
                // What was requested before may still arrive first on the new connection.
                TranscriptEvent.Kind.CONNECTION_LOST -> endLine(cut = true)
                TranscriptEvent.Kind.RECEIVED -> repeat(event.data.length) { received(offset++) }
            }
        }
        endLine(cut = true)
    }

    private fun sent(data: String) {
        if (data == Elm327.INTERRUPT || data.isEmpty()) return
        // An empty line repeats the last command.
        val command = Command.of(data) ?: recent.lastOrNull() ?: return
        if (EXTENDED_ADDRESS.matchesAt(command.text, 0)) {
            usesExtendedAddresses = true
            messages.clear() // from other addresses
        }
        for (commands in listOf(pending, recent)) {
            commands.addLast(command)
            if (commands.size > MAX_COMMANDS) commands.removeFirst()
        }
    }

    private fun received(offset: Int) {
        when (stream[offset]) {
            '\r', '\n' -> endLine(cut = false)
            '>' -> {
                endLine(cut = true)
                pending.removeFirstOrNull()
                messages.values.removeAll { it.isComplete }
                announcedLength = null
            }
            ' ', '\t', '\u0000' -> Unit // the client skips them too
            else -> line += offset
        }
    }

    /** [cut]: the line may go on, so its length says nothing about its layout. */
    private fun endLine(cut: Boolean) {
        if (line.isEmpty()) return
        val offsets = line
        line = mutableListOf()
        val text = CharArray(offsets.size) { stream[offsets[it]].uppercaseChar() }.concatToString()
        if (pending.any { it.text in ADAPTER_SERIALS } && text != "?" && recent.none { it.text == text }) {
            offsets.forEach { stream[it] = MASK.toChar() }
            return
        }
        var start = PROGRESS.matchAt(text, 0)?.value?.length ?: 0
        val number = text[start.coerceAtMost(text.lastIndex)].takeIf { it.isHexDigit() && text.getOrNull(start + 1) == ':' }
        if (number != null) start += 2
        var end = start
        while (end < text.length && text[end].isHexDigit()) end++
        if (end == start) return
        val digits = Digits(text.substring(start, end), offsets.subList(start, end))

        val marker = text.getOrNull(end) // the adapter's "<RX ERROR" after what it received
        val cutHere = cut || marker != null
        when {
            number != null -> readNumbered(digits, number.digitToInt(16), cutHere)
            !read(digits, cutHere) && privatePending && (marker == null || marker == '<') -> readUnknown(digits, cutHere)
        }
    }

    // ---- Layouts ----

    /** One line of a multi-frame message with headers off: `0:490201575657`. */
    private fun readNumbered(line: Digits, number: Int, cut: Boolean) {
        val going = messages[NUMBERED]
        if (number == 0 && going?.expectsNumber(0) != true) {
            val length = announcedLength
            announcedLength = null
            startMessage(NUMBERED, line, 0, length ?: UNKNOWN_LENGTH, whole = cut || line.size == 2 * FIRST_FRAME_BYTES, cut)
        } else {
            continueMessage(NUMBERED, line, 0, number, cut)
        }
    }

    /** Whether [line] has a known layout. If so, what it holds of a VIN is masked. */
    private fun read(line: Digits, cut: Boolean): Boolean {
        val text = line.text
        if (recent.any { if (cut) it.text.startsWith(text) else it.text == text }) return true // the echo
        if (!cut && text.length == 3 && text[0] == '0') {
            announcedLength = text.toInt(16)
            return true
        }

        val layouts = FRAMED.filter { fitsHeader(text, it) && (cut || text.length % 2 == it % 2) }
        val unframed = UNFRAMED.filter { text.length > it && (cut || text.length % 2 == 0) }
        // The start of a VIN is looked for first: nothing else looks like it.
        for (header in layouts) {
            val payload = payloadStart(text, header) ?: continue
            if (isPrivateReply(text.substring(payload))) return readFrame(line, header, cut)
        }
        val isOther = 0 in unframed && isOtherReply(text)
        for (header in unframed) {
            if (isOther || !isPrivateReply(text.substring(header))) continue
            readMessage(line, header, header, cut)
            return true
        }
        // A cut line can look like several layouts: rather take it for a part of a VIN.
        val known = messages.entries
            .filter { it.value.isFramed && (it.value.isVin || !usesExtendedAddresses) }
            .filter { text.startsWith(it.key) && text.getOrNull(it.key.length) == '2' }
            .maxByOrNull { it.key.length }
        if (usesExtendedAddresses && privatePending && known == null) {
            return layouts.any { text[it] == '0' && isOtherReply(text.substring(minOf(it + 2, text.length))) }
        }
        val header = known?.key?.length ?: layouts.firstOrNull { text[it] in '0'..'2' }
        if (header != null && text[header] == '2' && (known != null || !isOther)) return readFrame(line, header, cut)
        if (isOther || unframed.any { isOtherReply(text.substring(it), cut) }) return true
        return header != null && readFrame(line, header, cut)
    }

    /** An ISO-TP frame behind [header] digits. */
    private fun readFrame(line: Digits, header: Int, cut: Boolean): Boolean {
        val text = line.text
        val ecu = text.take(header)
        if (text[header] == '2') {
            val number = text.getOrNull(header + 1)?.digitToInt(16) ?: return true
            continueMessage(ecu, line, header + 2, number, cut)
            return true
        }
        val payload = payloadStart(text, header) ?: return true // cut before any data
        if (text[header] == '1') {
            val length = text.substring(header + 1, payload).toInt(16)
            startMessage(ecu, line, payload, length, whole = cut || text.length == header + 2 * frameBytes(header), cut)
            return true
        }
        if (isPrivateReply(text.substring(payload))) {
            readMessage(line, header, payload, cut, isCan = true)
            return true
        }
        messages.remove(ecu)
        return !privatePending || isOtherReply(text.substring(payload), cut)
    }

    /** What fits no layout, in a reply that should hold a VIN. */
    private fun readUnknown(line: Digits, cut: Boolean) {
        val text = line.text
        // Where a line can be cut without anything of a VIN in it.
        if (cut && (text.length <= 6 || text.startsWith("18DA") && text.length <= 8)) return
        // ATDPN answers "6" or "A6".
        if (text.length <= 2 && pending.any { it.text.startsWith("AT") }) return
        // Behind an 11-bit address, for the bytes to stay whole.
        maskAll(line, if (usesExtendedAddresses && text[0] in '2'..'7') 3 else 0)
    }

    // ---- Messages ----

    private fun startMessage(ecu: String, line: Digits, payload: Int, length: Int, whole: Boolean, cut: Boolean) {
        val text = line.text.substring(payload)
        val message = if (ecu == NUMBERED) Message(length, isFramed = false) else Message(length, isFramed = true, frameBytes(ecu.length))
        if (isPrivateReply(text) || (privatePending && !isOtherReply(text))) {
            readStart(line, payload, line.size, message, whole)
            if (cut) message.losePlace()
        } else {
            message.isVin = false
        }
        messages[ecu] = message
    }

    /** Consecutive frame [number] (0..15) of [ecu]'s message. */
    private fun continueMessage(ecu: String, line: Digits, payload: Int, number: Int, cut: Boolean) {
        val message = messages[ecu]
        if (message == null || (!message.isVin && !message.expectsNumber(number))) {
            // Its first frame is missing.
            val isAligned = line.size <= payload + 2 * (FRAME_BYTES - 1) && (cut || (line.size - payload) % 2 == 0)
            if (privatePending) maskAll(line, payload, onlyText = isAligned && !serialPending)
            return
        }
        message.moveTo(number)
        if (!message.isVin) return
        val bytes = (line.size - payload) / 2
        if (bytes > message.frameBytes - 1 || (!cut && (line.size - payload) % 2 == 1)) { // two lines run together
            message.losePlace()
            maskAll(line, payload)
            return
        }
        maskVin(line, payload, line.size, message)
        if (cut || (bytes < message.frameBytes - 1 && !message.isComplete)) message.losePlace()
    }

    /**
     * A message in one line: all of the reply, or one of the numbered messages that K-line and J1850 use,
     * as each of theirs only fits four characters.
     */
    private fun readMessage(line: Digits, header: Int, payload: Int, cut: Boolean, isCan: Boolean = false) {
        val text = line.text
        val ecu = "$UNFRAMED_PREFIX${text.take(header)}"
        // K-line and J1850 messages end with a checksum when headers are on. It must change with the rest:
        // it would say what the masked bytes add up to.
        val hasChecksum = header > 0 && !isCan
        val function = if (hasChecksum) line.checksumFunction() else null
        val end = if (function != null || (hasChecksum && !cut)) line.size - 2 else line.size

        val number = text.substring(payload).takeIf { it.startsWith(OBD_VIN_REPLY) && it.length >= 6 }?.substring(4, 6)?.toInt(16)
        val bytes = (end - payload) / 2
        val whole = cut || bytes >= VIN_LENGTH + 2 || (number != null && bytes == NUMBERED_MESSAGE_BYTES)
        val going = messages[ecu]
        if (number != null && number > 1 && number < FIRST_CHARACTER) {
            val message = going?.takeIf { it.last + 1 == number } ?: Message(UNKNOWN_LENGTH, isFramed = false).apply { losePlace() }
            if (!whole) message.losePlace()
            message.last = number
            messages[ecu] = message
            maskVin(line, payload + 6, end, message)
        } else {
            val message = Message(UNKNOWN_LENGTH, isFramed = false).apply { last = 1 }
            messages[ecu] = message
            readStart(line, payload, end, message, whole)
        }
        if (cut) messages.getValue(ecu).losePlace()

        if (function != null) {
            line.set(end, function(line.bytes(end)))
        } else if (end < line.size && !whole) {
            maskAll(line, end) // not a checksum, or a damaged line
        }
    }

    /** The first line of a reply to a VIN request, whose data starts at [payload]. */
    private fun readStart(line: Digits, payload: Int, end: Int, message: Message, whole: Boolean) {
        val text = line.text.substring(payload)
        val identifier = PRIVATE_REPLIES.firstOrNull { text.startsWith(it) }
        // "62 F1 87 …", asked for together with the VIN, which follows somewhere.
        message.isSearching = identifier == null && whole && text.startsWith(UDS_REPLY)
        message.isSerial = identifier in SERIAL_REPLIES || serialPending && identifier == null
        if (identifier == null && !message.isSearching || !whole) message.losePlace()
        maskVin(line, payload + (identifier?.length ?: if (message.isSearching) 2 else 0), end, message)
    }

    /** Masks the text from digit [from] on, except for the first [KEPT] characters of the VIN if it is certain which they are. */
    private fun maskVin(line: Digits, from: Int, end: Int, message: Message) {
        // A serial number may as well be a plain number, or digits two to a byte: nothing of it is text then.
        if (message.isSerial && !message.isSearching) return maskAll(line, from, end)
        var i = from
        while (i + 1 < end) {
            val value = line.byte(i)
            when {
                message.isSearching -> message.search(value)
                value !in VinRedaction.TEXT -> Unit // padding, or the number of values
                else -> {
                    if (message.addCharacter(value.toChar())) line.set(i, MASK)
                    message.vin?.let { vins += it }
                }
            }
            i += 2
        }
        if (i < end && !message.isSearching && message.kept == 0) line.setHalf(i) // cut in the middle of a byte
    }

    private fun maskAll(line: Digits, from: Int, end: Int = line.size, onlyText: Boolean = false) {
        var i = from
        while (i + 1 < end) {
            if (!onlyText || line.byte(i) in VinRedaction.TEXT) line.set(i, MASK)
            i += 2
        }
        if (i < end) line.setHalf(i)
    }

    // ---- What a line is ----

    /** 11-bit CAN addresses go up to 7FF, 29-bit ones to 1FFFFFFF. */
    private fun fitsHeader(text: String, header: Int): Boolean =
        text.length > header && text[0] <= (if (header >= HEADER_29) '1' else '7')

    /** The extended address takes one of the 8 bytes. */
    private fun frameBytes(header: Int): Int = if (header == 5 || header == HEADER_29 + 2) FRAME_BYTES - 1 else FRAME_BYTES

    /** Where the data of a single or first ISO-TP frame starts; null for other frames, or if it was cut before. */
    private fun payloadStart(text: String, header: Int): Int? = when (text.getOrNull(header)) {
        '0' -> header + 2
        '1' -> header + 4
        else -> null
    }?.takeIf { it <= text.length }

    private fun isPrivateReply(payload: String): Boolean =
        PRIVATE_REPLIES.any { payload.startsWith(it) } || pending.any { it.isPrivate && payload.startsWith(it.reply) }

    private fun isOtherReply(payload: String, cut: Boolean = false): Boolean {
        fun fits(start: String) = payload.startsWith(start) || (cut && start.startsWith(payload))
        return payload.startsWith(REFUSAL) || recent.any { !it.isPrivate && it.reply.isNotEmpty() && fits(it.reply) }
    }

    /** A command, and what a reply to it starts with (empty for one to the adapter itself). */
    private class Command(val text: String, val reply: String, val isPrivate: Boolean, val asksForSerial: Boolean = false) {
        companion object {
            /** Null for an empty line. */
            fun of(sent: String): Command? {
                val text = sent.filterNot { it.isWhitespace() || it == '\u0000' }.uppercase().ifEmpty { return null }
                // OBDLink's "STPX H:7E0, D:22F190".
                val request = text.substringAfter("D:").takeWhile { it.isHexDigit() }
                if (text.startsWith("AT") || request.length < 2) return Command(text, "", isPrivate = false)
                val identifiers = when (request.take(2)) {
                    "09" -> request.drop(2).chunked(2)
                    "22" -> request.drop(2).chunked(4)
                    "1A" -> request.drop(2).chunked(2)
                    else -> emptyList()
                }
                val service = (request.take(2).toInt(16) + 0x40 and 0xFF).toHex2()
                val isPrivate = identifiers.any { service + it in PRIVATE_REPLIES }
                val asksForSerial = identifiers.any { service + it in SERIAL_REPLIES }
                val echoed = when (service) {
                    "41", "42", OBD_REPLY, "5A" -> request.drop(2).take(2)
                    UDS_REPLY -> request.drop(2).take(4)
                    else -> ""
                }
                return Command(text, service + echoed, isPrivate, asksForSerial)
            }
        }
    }

    /** A reply of several lines, as far as it was received. */
    private class Message(val length: Int, val isFramed: Boolean, val frameBytes: Int = FRAME_BYTES) {
        var isVin = true

        /** It is, or it also holds, a serial number: nothing of it is kept. */
        var isSerial = false

        /** The number of the last line, from 0; it doesn't start again after 15 as the frames' own do. */
        var last = 0

        /** Characters that may still be kept. */
        var kept = VinRedaction.KEPT
            private set

        /** The VIN's identifier hasn't come yet. */
        var isSearching = false
        private var previous = 0

        /** The VIN so far; null once a part is missing. */
        private var characters: StringBuilder? = StringBuilder()
        var vin: String? = null
            private set

        val isComplete: Boolean get() = frameBytes - 2 + last * (frameBytes - 1) >= length

        fun expectsNumber(number: Int): Boolean = !isComplete && (last + 1) % 16 == number

        fun moveTo(number: Int) {
            val lost = !expectsNumber(number)
            do last++ while (last % 16 != number)
            if (lost) losePlace()
        }

        /** From here on, nothing says which characters of the VIN come next. */
        fun losePlace() {
            kept = 0
            isSearching = false
            characters = null
        }

        fun search(value: Int) {
            if (UDS_REPLY + previous.toHex2() + value.toHex2() in PRIVATE_REPLIES) isSearching = false
            previous = value
        }

        /** Adds the next character of the VIN; whether it must be masked. */
        fun addCharacter(character: Char): Boolean {
            characters?.let {
                it.append(character)
                if (it.length == VIN_LENGTH) {
                    vin = it.toString()
                    characters = null
                }
            }
            if (kept == 0) return true
            kept--
            return false
        }
    }

    /** The hex digits of a line, and where they are in the stream. */
    private inner class Digits(val text: String, private val offsets: List<Int>) {
        val size: Int get() = text.length

        fun byte(at: Int): Int = text.substring(at, at + 2).toInt(16)

        fun set(at: Int, value: Int) {
            val hex = value.toHex2()
            stream[offsets[at]] = hex[0]
            stream[offsets[at + 1]] = hex[1]
        }

        /** Masks the first digit of a byte whose second one wasn't received. */
        fun setHalf(at: Int) {
            stream[offsets[at]] = MASK.toHex2()[0]
        }

        /** The bytes before digit [end], as they are now. */
        fun bytes(end: Int): List<Int> = (0 until end step 2).map { i ->
            stream[offsets[i]].digitToInt(16) * 16 + stream[offsets[i + 1]].digitToInt(16)
        }

        /** What made the checksum in the last byte; null if that isn't one. */
        fun checksumFunction(): ((List<Int>) -> Int)? {
            val end = size - 2
            return if (size % 2 == 1) null else CHECKSUMS.firstOrNull { it(bytes(end)) == byte(end) }
        }
    }

    private companion object {
        const val VIN_LENGTH = 17
        const val MASK = VinRedaction.MASK

        const val OBD_REPLY = "49"
        const val UDS_REPLY = "62"
        const val REFUSAL = "7F"
        const val OBD_VIN_REPLY = "4902"

        /**
         * What a reply with the VIN starts with: mode 09 PID 02, UDS identifier F190, or F802, which is that
         * PID in OBD over UDS, and KWP2000 identification 90.
         */
        val VIN_REPLIES = listOf(OBD_VIN_REPLY, "62F190", "62F802", "5A90")

        /** A module's serial number: UDS identifier F18C, and KWP2000 identification 8C. */
        val SERIAL_REPLIES = listOf("62F18C", "5A8C")
        val PRIVATE_REPLIES = VIN_REPLIES + SERIAL_REPLIES

        /** OBDLink's serial number, and the identifier an ELM327 can be given. */
        val ADAPTER_SERIALS = listOf("STSN", "AT@2")

        /** Bytes of an ISO-TP frame, with its number, and data bytes in the first one. */
        const val FRAME_BYTES = 8
        const val FIRST_FRAME_BYTES = 6

        /** In each numbered message on K-line and J1850: `49 02`, the number and four characters. */
        const val NUMBERED_MESSAGE_BYTES = 7

        /** The first character that is text: a lower value in its place is a message's number. */
        const val FIRST_CHARACTER = 0x21

        const val UNKNOWN_LENGTH = Int.MAX_VALUE

        /**
         * Digits in front of an ISO-TP frame: 29-bit CAN, the same with an extended address, 11-bit CAN, the same
         * with an extended address. In this order, as a cut `18DAF11021…` could be taken for the last one.
         */
        val FRAMED = listOf(HEADER_29, HEADER_29 + 2, 3, 5)
        const val HEADER_29 = 8

        /** Digits in front of the data elsewhere: headers off, K-line and J1850, KWP2000 with a length byte. */
        val UNFRAMED = listOf(0, 6, 8)

        /** Keys of messages that no line with a CAN header starts with. */
        const val NUMBERED = "N:"
        const val UNFRAMED_PREFIX = "H:"

        /** Commands to remember. The client has one or two without an answer, after timeouts. */
        const val MAX_COMMANDS = 4

        /** Set the extended address of requests or of replies; the last one is OBDLink's. */
        val EXTENDED_ADDRESS = Regex("ATCEA[0-9A-F]|ATCER|ATTA|STCAF")

        /** Some clones don't end this line before the reply. */
        val PROGRESS = Regex("""SEARCHING\.*|BUSINIT:?\.*(OK)?""")

        /** The sum of all bytes (ISO 9141, KWP2000) and the CRC of SAE J1850. */
        val CHECKSUMS: List<(List<Int>) -> Int> = listOf(
            { bytes -> bytes.sum() and 0xFF },
            { bytes ->
                val crc = bytes.fold(0xFF) { start, byte ->
                    (0 until 8).fold(start xor byte) { crc, _ -> if (crc and 0x80 != 0) (crc shl 1 xor 0x1D) and 0xFF else crc shl 1 }
                }
                crc xor 0xFF
            },
        )
    }
}
