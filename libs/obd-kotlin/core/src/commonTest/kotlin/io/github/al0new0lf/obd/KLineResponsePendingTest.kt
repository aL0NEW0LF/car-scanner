package io.github.al0new0lf.obd

import io.github.al0new0lf.obd.MissingAnswer.Reason
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.currentTime
import kotlinx.coroutines.test.runTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertTrue
import kotlin.time.Duration
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.seconds

/**
 * An ECU that needs time, mostly on K-line (KWP2000), first answers `7F xx 78`, "response pending". The frames and the times
 * are made up from the standard and the ELM327 datasheet: no real car has been recorded doing this.
 */
@OptIn(ExperimentalCoroutinesApi::class) // currentTime
class KLineResponsePendingTest {

    private fun read(vararg lines: String, headers: Boolean = true) = FrameParser.read(lines.toList(), Bus.LEGACY, headers)

    private fun bytes(hex: String) = hex.split(" ").map { it.toInt(16) }

    private fun assertRead(answers: Map<String, String>, damaged: Set<String>, reply: FrameParser.Reply) {
        assertEquals(answers.mapValues { bytes(it.value) }, reply.responses.associate { it.ecu to it.data })
        assertEquals(damaged, reply.damaged)
    }

    private val pending = "83 F1 10 7F 03 78 1E"
    private val oneCode = "87 F1 10 43 03 01 00 00 00 00 CF"
    private val refusal = "83 F1 10 7F 03 22 C8"

    @Test
    fun theAnswerAfterIt() {
        val code = mapOf("10" to "43 03 01 00 00 00 00")
        assertRead(code, emptySet(), read(pending, oneCode))
        assertRead(code, emptySet(), read(pending, pending, pending, oneCode))
        assertRead(mapOf("10" to "7F 03 22"), emptySet(), read(pending, refusal))
        assertRead(emptyMap(), setOf("10"), read(pending, pending))
        assertRead(emptyMap(), setOf("10"), read(pending, "NO DATA"))
    }

    @Test
    fun anAnswerOfSeveralFrames() {
        val second = "87 F1 10 43 01 33 00 00 00 00 BB"
        val codes = mapOf("10" to "43 03 01 01 71 04 20 01 33 00 00 00 00")
        assertRead(codes, emptySet(), read(pending, "87 F1 10 43 03 01 01 71 04 20 AA", second))
        assertRead(codes, emptySet(), read("87 F1 10 43 03 01 01 71 04 20 AA", pending, second))

        val vin = listOf("01 00 00 00 54", "02 45 53 54 56", "03 49 4E 30 31", "04 32 33 34 35", "05 36 37 38 39").map { "87 F1 10 49 02 $it 00" }
        val reply = read("83 F1 10 7F 09 78 24", *vin.toTypedArray()).responses.single()
        assertEquals("TESTVIN0123456789", decodeVin(reply.data))

        assertRead(mapOf("10" to "42 02 00 03 01"), emptySet(), read("83 F1 10 7F 02 78 1D", "85 F1 10 42 02 00 03 01 CE"))
    }

    @Test
    fun anotherEcusAnswerDoesNotStandForIt() {
        val gearbox = "87 F1 18 43 07 30 00 00 00 00 0A"
        assertRead(mapOf("18" to "43 07 30 00 00 00 00"), setOf("10"), read(pending, gearbox))
        assertRead(mapOf("18" to "43 07 30 00 00 00 00", "10" to "43 03 01 00 00 00 00"), emptySet(), read(pending, gearbox, oneCode))
    }

    @Test
    fun withADamagedFrame() {
        // It may have held codes.
        assertRead(mapOf("10" to "43 03 01 00 00 00 00"), setOf("10"), read(pending, oneCode, "87 F1 10 43 01 33 <DATA ERROR"))
        assertRead(emptyMap(), setOf("10"), read(pending, "87 F1 10 43 03 01 <DATA ERROR"))
        // These answers have one frame only, and it came.
        assertRead(mapOf("10" to "44"), emptySet(), read("83 F1 10 7F 04 <DATA ERROR", "81 F1 10 44 C6"))
        assertRead(mapOf("10" to "41 01 81 07 65 04"), emptySet(), read("83 F1 10 7F 01 <DATA ERROR", "86 F1 10 41 01 81 07 65 04 BA"))
    }

    /** An adapter that gave up waiting shows the answer after the next request. */
    @Test
    fun theLateAnswerToAnEarlierRequestIsNotPartOfThisOne() {
        val code = mapOf("10" to "43 03 01 00 00 00 00")
        assertRead(code, emptySet(), read("84 F1 10 41 0C 1A F8 E4", oneCode))
        assertRead(code, emptySet(), read("81 F1 10 44 C6", oneCode))
        assertRead(mapOf("10" to "41 0D 39"), emptySet(), read("84 F1 10 41 0C 1A F8 E4", "83 F1 10 41 0D 39 0B"))
        // Asked again while it was still busy with the first one.
        assertRead(code, emptySet(), read(oneCode, "83 F1 10 7F 03 21 C7"))
        assertRead(code, emptySet(), read("83 F1 10 7F 03 21 C7", oneCode))
    }

    @Test
    fun withoutHeadersOnEveryBus() {
        for (bus in Bus.entries) {
            fun read(vararg lines: String) = FrameParser.read(lines.toList(), bus, headers = false)
            assertRead(mapOf("" to "43 03 01 00 00 00 00"), emptySet(), read("7F 03 78", "7F 03 78", "43 03 01 00 00 00 00"))
            assertRead(mapOf("" to "7F 03 22"), emptySet(), read("7F 03 78", "7F 03 22"))
            assertRead(emptyMap(), setOf(""), read("7F 03 78"))
            assertEquals(2, read("7F 03 78", "43 03 01 01 71 04 20", "43 01 33 00 00 00 00").responses.size)
        }
    }

    // ---- The client ----

    private val ecus = listOf("86 F1 10 41 00 BE 3E B8 10 00", "86 F1 18 41 00 98 18 00 00 00")

    private suspend fun car(vararg replies: Pair<String, List<String>>, ecus: List<String> = this.ecus.take(1), first: Map<String, List<List<String>?>> = emptyMap()): Pair<ObdClient, ScriptedAdapter> {
        val adapter = ScriptedAdapter(mapOf("0100" to ecus, *replies), firstReplies = first + ("ATDPN" to listOf(listOf("5"))))
        return ObdClient(adapter, ObdOptions(allowWrites = true)).also { it.connect() } to adapter
    }

    @Test
    fun codesAreReadAndCleared() = runTest {
        val (client, adapter) = car(
            "0101" to listOf("83 F1 10 7F 01 78 1C", "86 F1 10 41 01 81 07 65 04 BA"),
            "03" to listOf(pending, oneCode),
            "07" to listOf("83 F1 10 7F 07 78 22", "87 F1 10 47 01 71 00 00 00 00 41"),
            "04" to listOf("83 F1 10 7F 04 78 1F", "81 F1 10 44 C6"),
        )
        assertEquals(TroubleCodes(listOf("P0301"), listOf("P0171"), null), client.readTroubleCodes())
        client.clearTroubleCodes()
        assertEquals(1, adapter.sent.count { it == "04" })
    }

    @Test
    fun aClearIsNeverSentAgain() = runTest {
        val onlyPending = "83 F1 10 7F 04 78 1F"
        val (client, adapter) = car("04" to listOf(onlyPending))
        assertFailsWith<AdapterErrorException> { client.clearTroubleCodes() }

        val (two, adapterOfTwo) = car("04" to listOf(onlyPending, "81 F1 18 44 CE"), ecus = ecus)
        val error = assertFailsWith<IncompleteClearException> { two.clearTroubleCodes() }
        assertEquals(listOf("18") to listOf(MissingAnswer("10", 0x04, Reason.Damaged)), error.cleared to error.missing)

        val (refusing, adapterOfRefusing) = car("04" to listOf(onlyPending, "83 F1 10 7F 04 22 C9"))
        assertEquals(0x22, assertFailsWith<NegativeResponseException> { refusing.clearTroubleCodes() }.code)

        for (each in listOf(adapter, adapterOfTwo, adapterOfRefusing)) assertEquals(1, each.sent.count { it == "04" })
    }

    /** An adapter older than ELM327 v2.1 stops listening before the answer. */
    @Test
    fun codesAreAskedForAgainIfOnlyThePromiseCame() = runTest {
        val status = "0101" to listOf("86 F1 10 41 01 81 07 65 04 BA")
        val (client, adapter) = car(status, "03" to listOf(oneCode), first = mapOf("03" to listOf(listOf(pending))))
        assertEquals(listOf("P0301"), client.readTroubleCodes().stored)
        assertEquals(2, adapter.sent.count { it == "03" })

        // Never "no codes".
        assertFailsWith<AdapterErrorException> { car(status, "03" to listOf(pending)).first.readTroubleCodes() }
    }

    /** The answer to the clear comes after the next request. */
    @Test
    fun theLateAnswerToAClearDoesNotHideTheCodes() = runTest {
        val (client, _) = car("0101" to listOf("86 F1 10 41 01 81 07 65 04 BA"), "03" to listOf("81 F1 10 44 C6", oneCode))
        assertEquals(TroubleCodes(listOf("P0301"), emptyList(), null), client.readTroubleCodes())
    }

    // ---- Time: an ELM327 v2.1 or later waits up to 5 seconds after each 7F xx 78 ----

    /** Prints what [slow] has for a command piece by piece, each some time after the command. */
    private inner class SlowAdapter(private val scope: TestScope, private val protocol: String, private val slow: Map<String, List<Pair<Duration, String>>>) : ObdTransport {
        private val queue = ArrayDeque<Pair<Long, ByteArray>>()
        val sent = mutableListOf<String>()

        override suspend fun write(bytes: ByteArray) {
            val command = bytes.decodeToString().trimEnd('\r')
            sent += command
            val reply = when {
                command in slow -> slow.getValue(command)
                command == "ATDPN" -> listOf(Duration.ZERO to "$protocol\r\r>")
                command.startsWith("AT") -> listOf(Duration.ZERO to "OK\r\r>")
                command == "0100" -> listOf(Duration.ZERO to (if (protocol == "5") ecus[0] else "7E8 06 41 00 BE 3E B8 10") + "\r\r>")
                command == " " -> return
                else -> listOf(Duration.ZERO to "NO DATA\r\r>")
            }
            for ((after, text) in reply) queue += scope.currentTime + after.inWholeMilliseconds to text.encodeToByteArray()
        }

        override suspend fun read(buffer: ByteArray): Int {
            while (queue.isEmpty() || queue.first().first > scope.currentTime) delay(10.milliseconds)
            val chunk = queue.removeFirst().second
            chunk.copyInto(buffer)
            return chunk.size
        }

        override fun close() = Unit
    }

    private suspend fun TestScope.slowCar(vararg slow: Pair<String, List<Pair<Duration, String>>>, protocol: String = "5"): Pair<ObdClient, SlowAdapter> {
        val adapter = SlowAdapter(this, protocol, mapOf(*slow))
        return ObdClient(adapter, ObdOptions(allowWrites = true)).also { it.connect() } to adapter
    }

    @Test
    fun aSlowAnswerIsWaitedFor() = runTest {
        val (client, adapter) = slowCar(
            // Just in time, but the adapter shows its prompt a little later.
            "03" to listOf(100.milliseconds to "$pending\r", 4_900.milliseconds to "$oneCode\r", 5_100.milliseconds to "\r>"),
            "04" to listOf(
                100.milliseconds to "83 F1 10 7F 04 78 1F\r",
                5.seconds to "83 F1 10 7F 04 78 1F\r",
                9_900.milliseconds to "83 F1 10 7F 04 78 1F\r",
                14_800.milliseconds to "81 F1 10 44 C6\r",
                15.seconds to "\r>",
            ),
        )
        assertEquals(listOf("P0301"), client.request(0x03).flatMap { listOfNotNull(decodeDtc(it.data[1], it.data[2])) })
        client.clearTroubleCodes()
        assertEquals("83 F1 10 7F 04 78 1F\n83 F1 10 7F 04 78 1F\n83 F1 10 7F 04 78 1F\n81 F1 10 44 C6", client.sendRaw("04"))
        assertEquals(2, adapter.sent.count { it == "04" }, "once by the client, once typed")
        assertTrue(" " !in adapter.sent.drop(1), "the adapter was interrupted")
    }

    @Test
    fun anAnswerThatNeverComesEndsTheWait() = runTest {
        // The adapter gives up after 5 seconds, in its own time.
        val (client, _) = slowCar("04" to listOf(8.seconds to "83 F1 10 7F 04 78 1F\r", 13_200.milliseconds to "\r>"))
        assertFailsWith<AdapterErrorException> { client.clearTroubleCodes() }

        // It never shows its prompt, or the ECU never stops asking for more time.
        val (stuck, _) = slowCar("03" to listOf(100.milliseconds to "$pending\r"))
        val forever = (0..100).map { (4 * it + 1).seconds to "$pending\r" }
        val (endless, _) = slowCar("03" to forever)
        for (client in listOf(stuck, endless)) {
            val start = currentTime
            assertFailsWith<ObdTimeoutException> { client.request(0x03) }
            assertTrue(currentTime - start <= 35_000, "${currentTime - start} ms")
        }
    }

    /** The same on CAN, where it is mostly the other modules that need time: reading their codes takes some of them long. */
    @Test
    fun aSlowModuleOnCanIsWaitedForToo() = runTest {
        val (client, adapter) = slowCar(
            "190209" to listOf(100.milliseconds to "768 03 7F 19 78\r", 4_900.milliseconds to "768 03 7F 19 78\r", 9.seconds to "768 07 59 02 09 C0 03 51 08\r\r>"),
            "04" to listOf(100.milliseconds to "7E8 03 7F 04 78\r", 14.seconds to "7E8 01 44\r\r>"),
            "03" to listOf(100.milliseconds to "7E8 03 7F 03 78\r"),
            protocol = "6",
        )
        assertEquals(listOf(0x59, 0x02, 0x09, 0xC0, 0x03, 0x51, 0x08), client.module(ModuleAddress(0x760, 0x768)).request(0x19, 0x02, 0x09))
        client.clearTroubleCodes()
        assertEquals(1, adapter.sent.count { it == "04" })

        val start = currentTime
        assertFailsWith<ObdTimeoutException> { client.request(0x03) }
        assertTrue(currentTime - start <= 12_000, "${currentTime - start} ms")
    }

    @Test
    fun itIsRecognisedInEveryLayout() {
        fun announced(bus: Bus, vararg lines: String, headers: Boolean = true) = FrameParser.announcesAnswer(lines.toList(), bus, headers)
        assertTrue(announced(Bus.CAN_11, "7E9 06 41 00 98 18 00 01", "7E8 03 7F 22 78 AA AA AA AA"))
        assertTrue(announced(Bus.CAN_29, "18 DA F1 10 03 7F 22 78"))
        assertTrue(announced(Bus.CAN_11, "612 F1 03 7F 22 78"), "extended address")
        assertTrue(announced(Bus.CAN_11, "7F 22 78", headers = false))
        assertTrue(announced(Bus.CAN_11, "7F 22 78"), "a clone without the headers it promised")
        for (other in listOf("7E8 03 7F 22 31", "7E8 07 62 F1 03 7F 22 78 01", "7E8 21 03 7F 22 78 00 00 00", "NO DATA")) {
            assertEquals(false, announced(Bus.CAN_11, other), other)
        }
    }

    @Test
    fun othersAreNotWaitedForAnyLonger() = runTest {
        val (kLine, _) = slowCar("010C" to listOf(100.milliseconds to "84 F1 10 41 0C 1A F8 E4\r", 7.seconds to "\r>"))
        val (can, _) = slowCar("03" to listOf(100.milliseconds to "7E8 02 43 00\r", 7.seconds to "\r>"), protocol = "6")
        for (request in listOf<suspend () -> Unit>({ kLine.request(0x01, 0x0C) }, { can.request(0x03) })) {
            val start = currentTime
            assertFailsWith<ObdTimeoutException> { request() }
            assertEquals(5_000, currentTime - start)
        }
    }
}
