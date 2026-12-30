package io.github.al0new0lf.obd

/** One ECU's answer to a request. */
public data class EcuResponse(
    /**
     * The ECU's address as the adapter shows it: `7E8` (CAN 11-bit), `18DAF110` (CAN 29-bit), `10`
     * (older K-line / J1850 protocols), or an empty string if the adapter can't show headers.
     */
    val ecu: String,
    /** The payload, starting with the response service byte (request service + 0x40, or 0x7F). */
    val data: List<Int>,
)

/** How ECU replies are laid out on the bus the adapter is connected to. */
internal enum class Bus {
    CAN_11,
    CAN_29,
    LEGACY;

    val isCan: Boolean get() = this != LEGACY

    companion object {
        /** From the ELM327 protocol number (ATDPN, without the "A" prefix): '1'..'5' are K-line / J1850. */
        fun fromProtocolNumber(number: Char): Bus = when (number.uppercaseChar()) {
            in '1'..'5' -> LEGACY
            '7', '9', 'A' -> CAN_29
            else -> CAN_11
        }

        /** Guess from a reply line (headers on, spaces off) when the adapter can't say which protocol it uses. */
        fun guess(line: String): Bus = when {
            line.length % 2 == 1 -> CAN_11 // 3-digit header + whole bytes
            line.startsWith("18DA") -> CAN_29
            else -> LEGACY
        }
    }
}

/**
 * Turns ELM327 reply lines into one [EcuResponse] per ECU.
 *
 * - CAN with headers on (`ATH1`): `7E8 03 41 0D 39`. The first byte after the header is the ISO-TP
 *   PCI byte; multi-frame replies (first frame `1x`, consecutive frames `2x`) are reassembled per ECU,
 *   and padding bytes are ignored.
 * - The same with extended addresses: `612 F1 03 62 40 0B`. The frame starts with one more byte, the
 *   address that the reply is for.
 * - K-line / J1850 with headers on: `48 6B 10 41 0D 39 xx`: 3 header bytes (the third is the ECU
 *   address), the data, and a checksum byte.
 * - Headers off (clones that reject `ATH1`): every line is one message, except the numbered frames of mode 09 on
 *   K-line / J1850; CAN multi-frame replies use the ELM327 layout `014` / `0: …` / `1: …`.
 */
internal object FrameParser {

    /**
     * The [responses] in a reply, and the ECUs that sent something else there: an answer cut short or garbled, or only
     * the announcement of one. An empty address stands for one that can't be told, as after `BUFFER FULL`.
     */
    class Reply(val responses: List<EcuResponse>, val damaged: Set<String>)

    private class Message(val ecu: String, val data: List<Int>)

    private class MultiFrame(val length: Int) {
        val data = mutableListOf<Int>()
    }

    private val LENGTH_LINE = Regex("[0-9A-F]{3}")
    private val INDEXED_LINE = Regex("[0-9A-F]:(.*)")

    /** What adapters print, without the spaces, when they lost or gave up a reply. `NO DATA` isn't one: nothing came. */
    private val ERROR_TEXT = Regex("""ERROR|BUFFERFULL|STOPPED|ERR\d\d|LVRESET|ALERT|UNABLETOCONNECT|\?""")

    /** The reply IDs of the ECUs that answer requests for the whole car. */
    private val OBD_ID_11_BIT = Regex("7E[89A-F]")
    private val OBD_ID_29_BIT = Regex("18DAF1[0-9A-F]{2}")

    /** Up to 7 bytes fit in a single frame, so a longer length is the only valid one for a multi-frame message. */
    private const val MIN_MULTI_FRAME_LENGTH = 8

    private const val REFUSAL = 0x7F

    /** The answer to mode 09. */
    private const val VEHICLE_INFO = 0x49

    /** The answers to modes 01, 02, 06 and 09, which repeat the PID that was asked for. */
    private val WITH_PID = setOf(0x41, 0x42, 0x46, 0x49)

    /** The answers that fit in one frame before CAN: modes 01, 02 and 04 (clear codes). */
    private val ONE_LEGACY_FRAME = setOf(0x41, 0x42, 0x44)

    /** [extended] is the address in front of each frame ([ModuleAddress.extendedReplyAddress]); others are left out. */
    fun parse(lines: List<String>, bus: Bus, headers: Boolean, extended: Int? = null): List<EcuResponse> =
        read(lines, bus, headers, extended).responses

    /** The same as [parse], with what was lost. */
    fun read(lines: List<String>, bus: Bus, headers: Boolean, extended: Int? = null): Reply {
        val compact = compact(lines)
        var damaged = mutableSetOf<String>()
        var messages = when {
            !headers -> parseWithoutHeaders(compact, bus, damaged)
            bus == Bus.LEGACY -> parseLegacy(compact, damaged)
            else -> parseCan(compact, bus, extended, damaged)
        }
        if (messages.isEmpty() && headers) {
            // A clone that said OK to ATH1 but doesn't actually show headers.
            val damagedWithoutHeaders = mutableSetOf<String>()
            messages = parseWithoutHeaders(compact, bus, damagedWithoutHeaders)
            if (messages.isNotEmpty()) damaged = damagedWithoutHeaders
        }

        val answered = messages.filterNot { isResponsePending(it.data) }
        val responses = onePerEcu(answered, headers)
        val answering = answered.map { it.ecu }.toSet()
        // On CAN, a complete message is one, whatever else came. Before, each frame may hold other codes.
        val whole = responses.filter { bus.isCan || it.data.firstOrNull() in ONE_LEGACY_FRAME }
        damaged.removeAll(whole.map { it.ecu }.toSet() - "")
        damaged.addAll(messages.map { it.ecu }.filter { it !in answering }) // announced an answer that never came
        if (lines.isEmpty()) damaged.add("")
        return Reply(responses, damaged)
    }

    /** Whether an ECU said in [lines], the start of a reply, that its answer may take longer. */
    fun announcesAnswer(lines: List<String>, bus: Bus, headers: Boolean): Boolean {
        val compact = compact(lines)
        if (headers && bus.isCan && compact.any { isCanResponsePending(it, bus) }) return true
        val messages = if (headers && !bus.isCan) parseLegacy(compact, mutableSetOf()) else emptyList()
        return messages.ifEmpty { parseWithoutHeaders(compact, bus, mutableSetOf()) }.any { isResponsePending(it.data) }
    }

    private fun onePerEcu(answered: List<Message>, headers: Boolean): List<EcuResponse> {
        if (!headers || answered.all { it.ecu.isEmpty() }) return answered.map { EcuResponse(it.ecu, it.data) }

        // One response per ECU (its last complete one), in the order the ECUs answered.
        val byEcu = LinkedHashMap<String, List<Int>>()
        for (message in answered) byEcu[message.ecu] = message.data
        return byEcu.map { EcuResponse(it.key, it.value) }
    }

    /** `7F xx 78`: "request received, response pending". The real answer follows. */
    private fun isResponsePending(data: List<Int>): Boolean =
        data.size >= 3 && data[0] == REFUSAL && data[2] == 0x78

    /** The same in one frame, `7E8 03 7F 22 78`, or with an extended address before the length: `612 F1 03 7F 22 78`. */
    private fun isCanResponsePending(line: String, bus: Bus): Boolean {
        val bytes = canFrame(line, bus, extended = null)?.second ?: return false
        // Up to 3F, the first byte is a length or a frame number, not an address.
        val frame = if (bytes[0] > 0x3F) bytes.drop(1) else bytes
        return frame.firstOrNull() == 0x03 && isResponsePending(frame.drop(1))
    }

    /** Whether [lines] hold the first frame of a longer message. */
    fun hasFirstFrame(lines: List<String>, bus: Bus, headers: Boolean, extended: Int?): Boolean =
        compact(lines).any { line ->
            if (headers) canFrame(line, bus, extended)?.let { (_, bytes) -> bytes[0] shr 4 == 0x1 } == true else LENGTH_LINE.matches(line)
        }

    private fun compact(lines: List<String>) = lines.map { line -> line.filterNot { it == ' ' }.uppercase() }

    /** The CAN ID and the bytes of the ISO-TP frame in [line], without the [extended] address; null if there is none. */
    private fun canFrame(line: String, bus: Bus, extended: Int?): Pair<String, List<Int>>? {
        val headerLength = if (bus == Bus.CAN_11) 3 else 8
        if (line.length <= headerLength || !line.isHex()) return null
        val data = hexBytes(line.substring(headerLength)) ?: return null
        // Several modules can share a reply ID and differ by their address only.
        if (extended != null && data.firstOrNull() != extended) return null
        val bytes = if (extended == null) data else data.drop(1)
        return if (bytes.isEmpty()) null else line.substring(0, headerLength) to bytes
    }

    /** The ECU that sent [line], which can't be read; null if the line isn't a reply, nor says that one was lost. */
    private fun damagedCanEcu(line: String, bus: Bus): String? {
        val id = (if (bus == Bus.CAN_11) OBD_ID_11_BIT else OBD_ID_29_BIT).matchAt(line, 0)?.value
        return id ?: "".takeIf { line.isHex() || ERROR_TEXT.containsMatchIn(line) }
    }

    /** The same before CAN, where the third byte is the address: `87F110430133<DATAERROR`. */
    private fun damagedLegacyEcu(line: String): String? {
        val sent = line.takeWhile { it.isHexDigit() }
        if (sent.length < line.length && !ERROR_TEXT.containsMatchIn(line)) return null
        return if (sent.length >= 8) sent.substring(4, 6) else ""
    }

    private fun parseCan(lines: List<String>, bus: Bus, extended: Int?, damaged: MutableSet<String>): List<Message> {
        val messages = mutableListOf<Message>()
        val partial = HashMap<String, MultiFrame>()
        // The address takes the place of one byte of a single frame.
        val minMultiFrameLength = if (extended == null) MIN_MULTI_FRAME_LENGTH else MIN_MULTI_FRAME_LENGTH - 1
        for (line in lines) {
            val frame = canFrame(line, bus, extended)
            if (frame == null) {
                damagedCanEcu(line, bus)?.let { damaged += it }
                continue
            }
            val (ecu, bytes) = frame
            val pci = bytes[0]
            when (pci shr 4) {
                0x0 -> { // single frame
                    val length = pci and 0x0F
                    if (length in 1 until bytes.size) messages += Message(ecu, bytes.subList(1, 1 + length)) else damaged += ecu
                }
                0x1 -> { // first frame of a multi-frame message
                    val length = if (bytes.size < 2) 0 else ((pci and 0x0F) shl 8) or bytes[1]
                    // A garbled first frame: don't let it swallow the frames that follow it.
                    if (length < minMultiFrameLength) {
                        partial.remove(ecu)
                        damaged += ecu
                        continue
                    }
                    val message = MultiFrame(length)
                    message.data += bytes.drop(2)
                    partial[ecu] = message
                }
                0x2 -> { // consecutive frame
                    val message = partial[ecu]
                    if (message == null) {
                        damaged += ecu // its first frame got lost
                        continue
                    }
                    message.data += bytes.drop(1)
                    if (message.data.size >= message.length) {
                        messages += Message(ecu, message.data.take(message.length))
                        partial.remove(ecu)
                    }
                }
                // 0x3: flow control, sent by the adapter itself. Ignored.
            }
        }
        damaged += partial.keys
        return messages
    }

    private fun parseLegacy(lines: List<String>, damaged: MutableSet<String>): List<Message> {
        val framesByMessage = LinkedHashMap<Pair<String, List<Int>>, MutableList<List<Int>>>()
        for (line in lines) {
            val bytes = hexBytes(line)
            if (bytes == null || bytes.size < 5) { // 3 header bytes, at least 1 data byte, checksum
                damagedLegacyEcu(line)?.let { damaged += it }
                continue
            }
            val data = bytes.subList(3, bytes.size - 1)
            framesByMessage.getOrPut(bytes[2].toHex2() to legacyMessage(data)) { mutableListOf() } += data
        }
        val messages = framesByMessage.map { (key, frames) -> Message(key.first, mergeLegacyFrames(frames)) }
        // Asked again, an ECU may give the answer to the first request, and say that it is too busy for the second.
        return messages.filterNot { refusal ->
            refusal.data[0] == REFUSAL && !isResponsePending(refusal.data) &&
                messages.any { it.ecu == refusal.ecu && it.data[0] == refusal.data.getOrElse(1) { REFUSAL } + 0x40 }
        }
    }

    /**
     * What the frames of one message have in common: nothing in them says which belong together. "Response pending" and
     * the answer that follows it are two messages, and so are the late answer to an earlier request and this one's.
     */
    private fun legacyMessage(data: List<Int>): List<Int> = when (data[0]) {
        REFUSAL -> data
        in WITH_PID -> data.take(2)
        else -> data.take(1)
    }

    /**
     * Joins the frames of one message. Every frame repeats the service byte (and for mode 09 also
     * the PID and a sequence number), which is kept only once.
     */
    private fun mergeLegacyFrames(frames: List<List<Int>>): List<Int> {
        val first = frames.first()
        if (first[0] == REFUSAL) return first
        val repeated = if (first.firstOrNull() == VEHICLE_INFO) 3 else 1
        return first + frames.drop(1).flatMap { it.drop(repeated) }
    }

    private fun parseWithoutHeaders(lines: List<String>, bus: Bus, damaged: MutableSet<String>): List<Message> {
        val messages = mutableListOf<Message>()
        var expected = -1
        val multi = mutableListOf<Int>()
        for (line in lines) {
            if (ERROR_TEXT.containsMatchIn(line)) damaged += ""
            if (LENGTH_LINE.matches(line)) { // "014": a 20-byte multi-frame message follows
                if (expected >= 0) damaged += ""
                expected = line.toInt(16).takeIf { it >= MIN_MULTI_FRAME_LENGTH } ?: -1
                multi.clear()
                continue
            }
            val indexed = INDEXED_LINE.matchEntire(line)
            if (indexed != null && expected >= 0) {
                hexBytes(indexed.groupValues[1])?.let { multi += it }
                if (multi.size >= expected) {
                    messages += Message("", multi.take(expected))
                    expected = -1
                    multi.clear()
                }
                continue
            }
            if (indexed != null) damaged += "" // its length got lost
            hexBytes(line)?.takeIf { it.isNotEmpty() }?.let { messages += Message("", it) }
        }
        if (expected >= 0) damaged += ""
        return if (bus == Bus.LEGACY) joinNumberedFrames(messages) else messages
    }

    /**
     * Before CAN, a long answer to mode 09, such as the VIN, comes in frames numbered from 1: `49 02 01 …`, `49 02 02 …`.
     * Without headers only the numbers tell that they belong together, so they must all be there, once and in order:
     * otherwise frames of two ECUs could be mixed up.
     */
    private fun joinNumberedFrames(messages: List<Message>): List<Message> {
        val frames = messages.filter { it.data.size > 3 && it.data[0] == VEHICLE_INFO }
        val oneAnswer = frames.size > 1 && frames.map { it.data[1] }.distinct().size == 1 &&
            frames.map { it.data[2] } == (1..frames.size).toList()
        if (!oneAnswer) return messages
        val whole = Message("", mergeLegacyFrames(frames.map { it.data }))
        return messages.mapNotNull { if (it === frames[0]) whole else it.takeIf { message -> message !in frames } }
    }
}
