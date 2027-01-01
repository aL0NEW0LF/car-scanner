package io.github.al0new0lf.obd

import io.github.al0new0lf.obd.TranscriptEvent.Kind.CONNECTION_LOST
import io.github.al0new0lf.obd.TranscriptEvent.Kind.RECEIVED
import io.github.al0new0lf.obd.TranscriptEvent.Kind.SENT
import kotlin.random.Random
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertSame
import kotlin.test.fail
import kotlin.time.Duration.Companion.milliseconds

/** Replies to VIN requests that aren't complete: whatever is left of the VIN must be masked too. */
class VinRedactionTest {

    // ---- Examples ----

    @Test
    fun masksWhatIsLeftWhenAFrameIsLost() {
        val first = "7E81014490201544553\r"
        assertEquals(
            first + "7E82258585858585858\r\r>",
            redacted("0902\r", first + "7E82233343536373839\r\r>"),
        )
        assertEquals(
            first + "7E82158585858585858\r\r>",
            redacted("0902\r", first + "7E8215456494E303132\r\r>"),
        )
        // Without the first frame, nothing says which characters are the manufacturer's.
        assertEquals(
            "7E82158585858585858\r7E82258585858585858\r\r>",
            redacted("0902\r", "7E8215456494E303132\r7E82233343536373839\r\r>"),
        )
    }

    @Test
    fun masksAReplyCutByALostConnection() {
        val session = session(
            SENT to "0902\r",
            RECEIVED to "7E8101449020154",
            RECEIVED to "4553\r7E82154564",
            CONNECTION_LOST to "",
            SENT to "ATZ\r",
            RECEIVED to "\r\rELM327 v1.5\r\r>",
        )
        assertEquals("7E8101449020154|4553\r7E82158585|\r\rELM327 v1.5\r\r>", received(session.withVinRedacted()))
    }

    @Test
    fun masksKLineRepliesWithoutHeaders() {
        val reply = "49 02 01 00 00 00 54\r49 02 02 45 53 54 56\r49 02 03 49 4E 30 31\r49 02 04 32 33 34 35\r49 02 05 36 37 38 39\r\r>"
        val masked = "49 02 01 00 00 00 54\r49 02 02 45 53 58 58\r49 02 03 58 58 58 58\r49 02 04 58 58 58 58\r49 02 05 58 58 58 58\r\r>"
        assertEquals(masked, redacted("0902\r", reply))
    }

    @Test
    fun masksAPartialCopyInAnotherReplyOnceTheVinIsKnown() {
        val session = session(
            SENT to "221234\r",
            RECEIVED to "7E8101462123454455 3\r7E82233343536373839\r\r>".replace(" ", ""),
            SENT to "0902\r",
            RECEIVED to "7E81014490201544553\r7E8215456494E303132\r7E82233343536373839\r\r>",
        )
        assertEquals(
            "7E8101462123454455 3\r7E82258585858585858\r\r>".replace(" ", "") +
                "|7E81014490201544553\r7E82158585858585858\r7E82258585858585858\r\r>",
            received(session.withVinRedacted()),
        )
    }

    /**
     * A byte between two frames of the VIN that is its next character by chance. It can't be told apart, so it is
     * masked too, whichever of the two comes first.
     */
    @Test
    fun nothingOfACopyIsLeftIfAPartIsAmbiguous() {
        val session = session(
            SENT to "0902\r",
            RECEIVED to "7E81014490201544553\r7E8215456494E303132\r7E82233343536373839\r\r>",
            SENT to "221234\r",
            RECEIVED to "7E81014621234544553\r7E904620254335433\r7E8215456494E303132\r7E904620254335433\r" +
                "7E82233343536373839\r\r>",
        )
        assertEquals(
            // The start that is kept of the first reply also fits the rest of the second.
            "7E81014621234584553\r7E904620258335833\r7E82158585858585858\r7E904620254585458\r" +
                "7E82258585858585858\r\r>",
            received(session.withVinRedacted()).substringAfter("|"),
        )
    }

    /** Whatever other modules send between the frames of a copy, in any number of them. */
    @Test
    fun nothingOfACopyIsLeftBetweenOtherReplies() {
        val random = Random(1)
        val characters = VIN.map { it.code.toHex2() }
        repeat(2_000) {
            fun noise() = List(random.nextInt(3)) { "7E904620" + List(3) { characters.random(random) }.joinToString("") + "\r" }
            // The characters' places, to look only at those of the copy.
            val frames = listOf("7E810146212" to 0..1, "7E821" to 2..8, "7E822" to 9..15, "7E823" to 16..16)
            val reply = StringBuilder()
            val places = mutableListOf<Int>()
            for ((start, part) in frames) {
                noise().forEach(reply::append)
                reply.append(start)
                for (i in part) {
                    places += reply.length
                    reply.append(characters[i])
                }
                reply.append('\r')
            }
            val session = session(
                SENT to "0902\r",
                RECEIVED to "7E81014490201544553\r7E8215456494E303132\r7E82233343536373839\r\r>",
                SENT to "221234\r",
                RECEIVED to "$reply\r>",
            )
            val after = received(session.withVinRedacted()).substringAfter("|")
            for (i in 3 until VIN.length) assertEquals("58", after.substring(places[i], places[i] + 2), "character $i: $reply became $after")
        }
    }

    /** Zeros instead of a VIN, or a few of them in it, are also in other answers. */
    @Test
    fun fillerIsNotLookedForElsewhere() {
        val other = "7E81017621234303030\r7E82130303030303030\r7E82230303030303030\r7E82330303000000000\r\r>"
        for (vin in listOf(
            "7E81014490201303030\r7E82130303030303030\r7E82230303030303030\r\r>",
            "7E81014490201544553\r7E82130303030303030\r7E82230303030303039\r\r>",
        )) {
            val session = session(SENT to "0902\r", RECEIVED to vin, SENT to "221234\r", RECEIVED to other)
            assertEquals(other, received(session.withVinRedacted()).substringAfter("|"))
        }
    }

    /** Its frames would otherwise be told apart only by the first one, which may be lost. */
    @Test
    fun masksALateReplyToAnEarlierVinRequest() {
        val late = session(
            SENT to "0902\r",
            RECEIVED to "SEARCHING...",
            SENT to Elm327.INTERRUPT,
            SENT to "010C\r",
            RECEIVED to "\r7E8215456494E303132\r\r>7E804410C150C\r\r>",
        )
        assertEquals("SEARCHING...|\r7E82158585858585858\r\r>7E804410C150C\r\r>", received(late.withVinRedacted()))

        // The other way round: the request before it is answered first.
        val shifted = session(
            SENT to "0105\r",
            SENT to "0902\r",
            RECEIVED to "7E803410580\r\r>",
            SENT to "010C\r",
            RECEIVED to "7E82233343536373839\r\r>7E804410C150C\r\r>",
        )
        assertEquals("7E803410580\r\r>|7E82258585858585858\r\r>7E804410C150C\r\r>", received(shifted.withVinRedacted()))
    }

    /** The checksum of the real bytes would say what the masked ones add up to. */
    @Test
    fun aValidChecksumIsAdaptedToTheMaskedBytes() {
        val iso = listOf(0x48, 0x6B, 0x10, 0x49, 0x02, 0x03, 0x49, 0x4E, 0x30, 0x31)
        val masked = iso.take(6) + List(4) { 0x58 }
        fun line(bytes: List<Int>, checksum: Int) = (bytes + checksum).joinToString(" ") { it.toHex2() } + "\r\r>"

        assertEquals(line(masked, sum(masked)), redacted("0902\r", line(iso, sum(iso))))
        assertEquals(line(masked, crc(masked)), redacted("0902\r", line(iso, crc(iso))))
        // Cut before the end of the line.
        assertEquals(line(masked, sum(masked)).trimEnd('\r', '>'), redacted("0902\r", line(iso, sum(iso)).trimEnd('\r', '>')))
    }

    // ---- Serial numbers and typed VINs ----

    @Test
    fun masksSerialNumbersWhole() {
        // As text over several frames, and as digits two to a byte.
        assertEquals(
            "76810 0E 62F18C585858\r7682158585858585858\r7682258\r\r>".replace(" ", ""),
            redacted("22F18C\r", "768100E62F18C53494D\r7682130303030343241\r7682242\r\r>"),
        )
        assertEquals("7680762F18C58585858\r\r>", redacted("22F18C\r", "7680762F18C20123456\r\r>"))
        assertEquals("768065A8C58585858\r\r>", redacted("1A8C\r", "768065A8C20123456\r\r>"))
        assertEquals("7682158585858585858\r\r>", redacted("22F18C\r", "7682120123456789012\r\r>"))
        assertEquals("XXXXXXXXXXXX\r\r>", redacted("STSN\r", "110010112345\r\r>"))
        assertEquals("STSN\r?\r\r>", redacted("STSN\r", "STSN\r?\r\r>"))
        assertEquals("7E8037F2231\r\r>", redacted("22F18C\r", "7E8037F2231\r\r>"))
    }

    @Test
    fun masksATypedVin() {
        val vin = "TESTVIN0123456789"
        val hex = vin.map { it.code.toHex2() }
        val masked = hex.take(3) + List(14) { "58" }
        fun sent(command: String) = session(SENT to command, RECEIVED to "?\r\r>").withVinRedacted().events.first().data

        assertEquals("2EF190${masked.joinToString("")}\r", sent("2EF190${hex.joinToString("")}\r"))
        assertEquals("2e f1 90 ${masked.joinToString(" ")}\r", sent("2e f1 90 ${hex.joinToString(" ")}\r"))
        assertEquals("3B90${masked.joinToString("")}\r", sent("3B90${hex.joinToString("")}\r"))
        assertEquals("STPX H:7E0, D:2EF190${masked.joinToString("")}, R:1\r", sent("STPX H:7E0, D:2EF190${hex.joinToString("")}, R:1\r"))
        assertEquals("2EF190${masked.take(16).joinToString("")}\r", sent("2EF190${hex.take(16).joinToString("")}\r"), "a character short")
        assertEquals("TESXXXXXXXXXXXXXX\r", sent("TESTVAN0123456789\r"))
        assertEquals("2EF18C5858\r", sent("2EF18C2012\r"))

        // By hand in frames, once the car said it; and where the adapter repeats what it is sent.
        val known = session(
            SENT to "0902\r",
            RECEIVED to "7E81014490201544553\r7E8215456494E303132\r7E82233343536373839\r\r>",
            SENT to "2154 56 49 4E 30 31 32\r",
            SENT to "2EF190${hex.joinToString("")}\r",
            RECEIVED to "2EF190${hex.joinToString("")}\r?\r\r>",
        ).withVinRedacted().events.map { it.data }
        assertEquals("2158 58 58 58 58 58 58\r", known[2])
        assertEquals("2EF190${masked.joinToString("")}\r?\r\r>", known[4])
    }

    @Test
    fun otherCommandsAreUnchanged() {
        for (command in listOf("010C\r", "22F187F18A\r", "2EF1871234\r", "STPX H:7E0, D:010C, R:1\r", "0123456789ABCDEF0\r", "ATSH7E0\r", " ")) {
            val session = session(SENT to command, RECEIVED to "OK\r\r>")
            assertSame(session, session.withVinRedacted(), command)
        }
    }

    // ---- What must stay ----

    @Test
    fun repliesToOtherRequestsAreUnchanged() {
        val vin = arrayOf(SENT to "0902\r", RECEIVED to "7E8101449020154455 3\r7E8215456494E303132\r7E82233343536373839\r\r>".replace(" ", ""))
        val others = arrayOf(
            SENT to "010C\r", RECEIVED to "7E804410C150C\r7E904410C1504\r\r>",
            SENT to "22F187\r", RECEIVED to "7E8100E62F187364A30\r7E82139303633303147\r7E822410000000000\r\r>",
            // The same reply without its first frame, and cut.
            SENT to "22F187\r", RECEIVED to "7E82139303633303147\r7E822410000000000\r\r>",
            SENT to "0904\r", RECEIVED to "7E81013490401364A30\r7E82139303633303147\r7E822414141414141\r\r>",
            SENT to "03\r", RECEIVED to "NO DATA\r\r>",
            SENT to "ATDPN\r", RECEIVED to "A6\r\r>",
            // A module whose address, 490, makes the start look like a mode 09 reply.
            SENT to "22F187\r", RECEIVED to "4902154565749303132\r\r>",
            SENT to "ATRV\r", RECEIVED to "14.2V\r\r>",
            SENT to "0105\r", RECEIVED to "7E803410",
        )
        val redacted = session(*vin, *others).withVinRedacted()
        assertEquals(others.filter { it.first == RECEIVED }.map { it.second }, redacted.events.filter { it.kind == RECEIVED }.drop(1).map { it.data })
    }

    @Test
    fun whatIsNotAVinIsUnchanged() {
        for (reply in listOf(
            "NO DATA", "STOPPED", "?", "CAN ERROR", "BUFFER FULL", "SEARCHING...\rUNABLE TO CONNECT", "BUS INIT: ...ERROR",
            "7E8037F0912", "7E8037F0978\r7E8037F0912", "7F 09 12", "48 6B 10 7F 09 02 00 00 00 12 2F",
            "7E803410580", // the reply to the request before it
            "7E81014490201000000\r7E82100000000000000\r7E82200000000000000", // BAIC capture, masked by hand
            "0902\r7E8037F0912", // echo on
        )) {
            for (end in listOf("\r\r>", "")) {
                val session = session(SENT to "0105\r", RECEIVED to "7E803410580\r\r>", SENT to "0902\r", RECEIVED to reply + end)
                assertSame(session, session.withVinRedacted(), "$reply$end")
            }
        }
    }

    @Test
    fun maskingTwiceChangesNothingMore() {
        for (layout in layouts) {
            val once = session(*layout.setUp, SENT to layout.request + "\r", RECEIVED to layout.lines(VIN).text() + "\r>").withVinRedacted()
            assertSame(once, once.withVinRedacted(), layout.name)
        }
    }

    // ---- Every way to lose a part of the reply, in every layout ----

    @Test
    fun aCompleteReplyKeepsOnlyTheManufacturer() {
        for (layout in layouts.filterNot { it.hidesMore }) {
            for (echo in listOf("", layout.request + "\r")) {
                val reply = RECEIVED to echo + layout.lines(VIN).text() + "\r>"
                assertEquals(
                    echo + layout.lines(MASKED).text() + "\r>",
                    session(*layout.setUp, SENT to layout.request + "\r", reply).withVinRedacted().events.last().data,
                    layout.name,
                )
            }
        }
    }

    @Test
    fun noPartOfTheVinIsLeftWhateverIsLost() {
        val random = Random(1)
        val failures = layouts.mapNotNull { layout -> runCatching { checkLosses(layout, layout.hardVin, random) }.exceptionOrNull()?.message }
        assertEquals("", failures.joinToString("\n"))
    }

    private fun checkLosses(layout: Layout, vin: String, random: Random) {
        val lines = layout.lines(vin)
        for (kept in 1 until (1 shl lines.size)) {
            val reply = lines.filterIndexed { i, _ -> kept shr i and 1 == 1 }.flatten()
            val text = reply.map { it.char }.joinToString("")
            for (cut in 0..text.length) {
                val (before, after) = text.take(cut) to text.drop(cut)
                val request = SENT to layout.request + "\r"
                check(layout, reply.take(cut), random, request, RECEIVED to before) // the recording stops here
                check(layout, reply.take(cut), random, request, RECEIVED to before, CONNECTION_LOST to "", SENT to "ATZ\r", RECEIVED to "\r\rELM327 v1.5\r\r>")
                check(
                    layout, reply, random, request, RECEIVED to before, SENT to Elm327.INTERRUPT, SENT to layout.other.first + "\r",
                    RECEIVED to after + "\r>" + layout.other.second + "\r\r>",
                )
            }
            // The adapter gave up in the middle, and the next reply is that of the next request.
            check(layout, reply, random, SENT to layout.request + "\r", RECEIVED to "$text\r>", SENT to "ATRV\r", RECEIVED to "14.2V\r\r>")
        }
    }

    private fun check(layout: Layout, reply: List<Cell>, random: Random, vararg events: Pair<TranscriptEvent.Kind, String>) {
        // [reply] is what was received first, after the adapter was set up. Bluetooth splits it anywhere.
        val chunked = events.flatMap { (kind, data) ->
            if (kind != RECEIVED || data.length < 2) return@flatMap listOf(kind to data)
            val at = random.nextInt(1, data.length)
            listOf(kind to data.take(at), kind to data.drop(at))
        }
        val session = session(*layout.setUp, *chunked.toTypedArray())
        val redacted = session.withVinRedacted()
        val before = received(session).replace("|", "")
        val after = received(redacted).replace("|", "")
        assertEquals(session.events.map { Triple(it.at, it.kind, it.data.length) }, redacted.events.map { Triple(it.at, it.kind, it.data.length) })
        val start = layout.setUp.filter { it.first == RECEIVED }.sumOf { it.second.length }
        for ((at, cell) in reply.withIndex()) {
            val i = start + at
            if (cell.masked != null && after[i] != cell.masked) fail("${layout.name}: \"$before\" became \"$after\": position $i")
        }
        val other = layout.other.second
        if (before.endsWith("$other\r\r>") && !after.endsWith("$other\r\r>")) fail("${layout.name}: \"$before\" became \"$after\"")
    }

    /** A character of a reply. [masked]: what it must become, if it is part of a VIN character that must not stay. */
    private class Cell(val char: Char, val masked: Char? = null)

    private class Byte(val value: Int, val secret: Boolean = false)

    private class Layout(
        val name: String,
        val request: String,
        /** Another request and its reply on the same bus, neither to be changed. */
        val other: Pair<String, String>,
        /** Other data in the same reply is masked too. */
        val hidesMore: Boolean = false,
        /** The VIN most likely to be taken for something else. */
        val hardVin: String = VIN,
        /** Commands sent before, with their replies. */
        val setUp: Array<Pair<TranscriptEvent.Kind, String>> = emptyArray(),
        val lines: (vin: String) -> List<List<Cell>>,
    )

    private companion object {
        const val VIN = "TESTVIN0123456789"
        const val MASKED = "TESXXXXXXXXXXXXXX"

        fun session(vararg events: Pair<TranscriptEvent.Kind, String>) =
            Transcript(events.mapIndexed { i, (kind, data) -> TranscriptEvent((i * 10).milliseconds, kind, data) })

        fun received(transcript: Transcript) = transcript.events.filter { it.kind == RECEIVED }.joinToString("|") { it.data }

        fun redacted(request: String, reply: String) =
            received(session(SENT to "ATRV\r", RECEIVED to "14.2V\r\r>", SENT to request, RECEIVED to reply).withVinRedacted())
                .substringAfter("|")

        fun List<List<Cell>>.text() = flatten().map { it.char }.joinToString("")

        fun bytes(vararg values: Int) = values.map { Byte(it) }
        fun vin(vin: String) = vin.mapIndexed { i, c -> Byte(c.code, secret = i >= 3) }
        fun text(text: String) = text.map { Byte(it.code) }

        fun sum(bytes: List<Int>) = bytes.sum() and 0xFF

        /** SAE J1850. */
        fun crc(bytes: List<Int>): Int = bytes.fold(0xFF) { start, byte ->
            (0 until 8).fold(start xor byte) { crc, _ -> if (crc and 0x80 != 0) (crc shl 1 xor 0x1D) and 0xFF else crc shl 1 }
        } xor 0xFF

        fun line(prefix: String, bytes: List<Byte>, spaces: Boolean): List<Cell> {
            val separator = if (spaces) listOf(Cell(' ')) else emptyList()
            val start = prefix.map { Cell(it) } + if (prefix.isEmpty()) emptyList() else separator
            return start + bytes.flatMapIndexed { i, byte ->
                val hex = byte.value.toHex2()
                (if (i > 0) separator else emptyList()) +
                    Cell(hex[0], '5'.takeIf { byte.secret }) + Cell(hex[1], '8'.takeIf { byte.secret })
            } + Cell('\r')
        }

        /** ISO-TP frames, padded with 00; of 7 bytes if [header] ends with an extended address. */
        fun can(header: String, payload: List<Byte>, spaces: Boolean, frameBytes: Int = 8): List<List<Cell>> {
            val rest = payload.drop(frameBytes - 2).chunked(frameBytes - 1).mapIndexed { i, chunk ->
                bytes(0x20 or (i + 1 and 0x0F)) + chunk + List(frameBytes - 1 - chunk.size) { Byte(0) }
            }
            return (listOf(bytes(0x10, payload.size) + payload.take(frameBytes - 2)) + rest).map { line(header, it, spaces) }
        }

        /** A module that is reached, and answers, with an extended address, as on a BMW. */
        fun extended(id: String, address: String, setting: String, spaces: Boolean) = Layout(
            name = "UDS from $id $address after $setting, spaces ${if (spaces) "on" else "off"}",
            request = "22F190",
            other = "22F187" to "$id${address}0562F1873435",
            // The reply to 03, stored codes, starts with 43, which is also a C.
            hardVin = "TESCCCCCCCCCCCCCC",
            setUp = arrayOf(SENT to "03\r", RECEIVED to "NO DATA\r\r>", SENT to "$setting\r", RECEIVED to "OK\r\r>"),
        ) { can(if (spaces) "$id $address" else id + address, bytes(0x62, 0xF1, 0x90) + vin(it), spaces, frameBytes = 7) }

        /** The same without headers, as the adapter then numbers them. */
        fun numbered(payload: List<Byte>, spaces: Boolean): List<List<Cell>> =
            listOf(line("0" + payload.size.toHex2(), emptyList(), false)) +
                (listOf(payload.take(6)) + payload.drop(6).chunked(7)).mapIndexed { i, chunk -> line("${i.toString(16).uppercase()}:", chunk, spaces) }

        /** K-line and J1850: messages of four characters, numbered, the first padded in front. */
        fun kLine(vin: String, header: List<Int>, spaces: Boolean, checksum: ((List<Int>) -> Int)?): List<List<Cell>> =
            (bytes(0, 0, 0) + vin(vin)).chunked(4).mapIndexed { i, chunk -> message(header, bytes(0x49, 0x02, i + 1) + chunk, spaces, checksum) }

        fun message(header: List<Int>, data: List<Byte>, spaces: Boolean, checksum: ((List<Int>) -> Int)?): List<Cell> {
            val all = header.map { Byte(it) } + data
            return line("", all + listOfNotNull(checksum?.let { Byte(it(all.map { byte -> byte.value })) }), spaces)
        }

        fun obd(vin: String) = bytes(0x49, 0x02, 0x01) + vin(vin)

        fun interleaved(vararg replies: List<List<Cell>>): List<List<Cell>> =
            replies.maxOf { it.size }.let { count -> (0 until count).flatMap { i -> replies.mapNotNull { it.getOrNull(i) } } }

        val layouts: List<Layout> = listOf(true, false).flatMap { spaces ->
            val can11 = "010C" to "7E804410C150C"
            val can29 = "010C" to "18 DA F1 10 04 41 0C 15 0C"
            val bare = "010C" to "41 0C 15 0C"
            val iso = "010C" to "48 6B 10 41 0C 15 0C 31"
            fun name(name: String) = "$name, spaces ${if (spaces) "on" else "off"}"
            listOf(
                Layout(name("CAN 11"), "0902", can11) { can("7E8", obd(it), spaces) },
                Layout(name("CAN 11, padded in front"), "0902", can11) { can("7E8", bytes(0x49, 0x02, 0x01, 0, 0, 0) + vin(it), spaces) },
                Layout(name("CAN 11, two ECUs"), "0902", can11) { interleaved(can("7E8", obd(it), spaces), can("7E9", obd(it), spaces)) },
                Layout(name("CAN 11, the other ECU refuses"), "0902", can11) {
                    val frames = can("7E8", obd(it), spaces)
                    listOf(frames[0], line("7E9", bytes(0x03, 0x7F, 0x09, 0x78), spaces)) + frames.drop(1)
                },
                Layout(name("CAN 11, with the calibration"), "090204", can11, hidesMore = true) {
                    can("7E8", obd(it) + bytes(0x04, 0x01) + text("6J0906301A"), spaces)
                },
                Layout(name("CAN 11, after the calibration"), "0904021", can11, hidesMore = true) {
                    can("7E8", bytes(0x49, 0x04, 0x01) + text("6J0906301A") + bytes(0x02, 0x01) + vin(it), spaces)
                },
                Layout(name("CAN 29"), "0902", can29) { can(if (spaces) "18 DA F1 10" else "18DAF110", obd(it), spaces) },
                Layout(name("CAN, no headers"), "0902", bare) { numbered(obd(it), spaces) },
                Layout(name("CAN, no headers, two ECUs"), "0902", bare) { interleaved(numbered(obd(it), spaces), numbered(obd(it), spaces)) },
                Layout(name("UDS"), "22F190", can11) { can("768", bytes(0x62, 0xF1, 0x90) + vin(it), spaces) },
                Layout(name("UDS, no headers"), "22F190", bare) { numbered(bytes(0x62, 0xF1, 0x90) + vin(it), spaces) },
                Layout(name("UDS, OBD identifier"), "22F802", can11) { can("7E8", bytes(0x62, 0xF8, 0x02) + vin(it), spaces) },
                Layout(name("UDS, after a part number"), "22F187F190", can11) {
                    can("7E8", bytes(0x62, 0xF1, 0x87) + text("6J0906301AB") + bytes(0xF1, 0x90) + vin(it), spaces)
                },
                Layout(name("KWP on CAN"), "1A90", can11) { can("7E8", bytes(0x5A, 0x90) + vin(it), spaces) },
                Layout(name("KWP on K-line"), "1A90", iso) { listOf(message(listOf(0x93, 0xF1, 0x10), bytes(0x5A, 0x90) + vin(it), spaces, ::sum)) },
                Layout(name("KWP on K-line, length byte"), "1A90", iso) {
                    listOf(message(listOf(0x80, 0xF1, 0x10, 0x13), bytes(0x5A, 0x90) + vin(it), spaces, ::sum))
                },
                Layout(name("ISO 9141"), "0902", iso) { kLine(it, listOf(0x48, 0x6B, 0x10), spaces, ::sum) },
                Layout(name("KWP"), "0902", iso) { kLine(it, listOf(0x87, 0xF1, 0x10), spaces, ::sum) },
                Layout(name("J1850"), "0902", iso) { kLine(it, listOf(0x41, 0x6B, 0x10), spaces, ::crc) },
                Layout(name("K-line, no headers"), "0902", bare) { kLine(it, emptyList(), spaces, null) },
                Layout(name("one line, no headers"), "0902", bare) { listOf(message(emptyList(), obd(it), spaces, null)) },
            ) + listOf("F1", "00", "07", "10", "1F", "20", "21", "22").map { extended("612", it, "ATCER$it", spaces) } +
                extended("612", "10", "ATCEA12", spaces) + extended("612", "10", "ATTA10", spaces) +
                extended("612", "10", "STCAF1,12", spaces) + extended("18DAF110", "10", "ATCEA12", spaces)
        }
    }
}
