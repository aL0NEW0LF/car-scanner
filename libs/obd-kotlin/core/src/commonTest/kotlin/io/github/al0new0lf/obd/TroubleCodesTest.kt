package io.github.al0new0lf.obd

import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.runTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertTrue
import kotlin.time.Duration.Companion.milliseconds

/** No answer to a request for fault codes must not read as "no codes". */
class TroubleCodesTest {

    /** Two codes, light on; and the same car without any. */
    private val twoCodes = "0101" to listOf("41 01 82 07 65 04")
    private val zeroCodes = "0101" to listOf("41 01 00 07 65 04")

    private fun can(vararg replies: Pair<String, List<String>>) = ObdClient(ScriptedAdapter(mapOf(*replies)))

    /** Connected over K-line (ISO 9141-2). */
    private suspend fun kLine(vararg replies: Pair<String, List<String>>): ObdClient {
        val adapter = ScriptedAdapter(
            replies = mapOf("0100" to listOf("41 00 BE 3E B8 10"), *replies),
            rejected = setOf("ATH1"),
            firstReplies = mapOf("ATDPN" to listOf(listOf("3"))),
        )
        return ObdClient(adapter).also { it.connect() }
    }

    @Test
    fun anAnswerIsTakenAsItIs() = runTest {
        val codes = can("03" to listOf("43 02 03 01 01 71"), "07" to listOf("47 00"), "0A" to listOf("4A 00")).readTroubleCodes()

        assertEquals(TroubleCodes(listOf("P0301", "P0171"), emptyList(), emptyList(), pendingKnown = true), codes)
    }

    @Test
    fun aSilentCarIsAnError() = runTest {
        assertEquals("03", assertFailsWith<NoDataException> { can().readTroubleCodes() }.command)
        assertFailsWith<NoDataException> { kLine().readTroubleCodes() }
    }

    @Test
    fun aLostReplyIsAnErrorWhenTheCarCountsCodes() = runTest {
        assertFailsWith<NoDataException> { can(twoCodes, "07" to listOf("47 00")).readTroubleCodes() }
        assertFailsWith<NoDataException> { kLine(twoCodes).readTroubleCodes() }
    }

    @Test
    fun aRefusalIsAnErrorWhenTheCarCountsCodes() = runTest {
        val refusal = "03" to listOf("7F 03 22")

        assertEquals(0x22, assertFailsWith<NegativeResponseException> { can(refusal, twoCodes).readTroubleCodes() }.code)
        assertFailsWith<NegativeResponseException> { can(refusal).readTroubleCodes() }
        assertTrue(can(refusal, zeroCodes, "07" to listOf("47 00")).readTroubleCodes().stored.isEmpty())
    }

    @Test
    fun everyEcuMustCountZeroCodes() = runTest {
        assertFailsWith<NoDataException> { can("0101" to zeroCodes.second + "41 01 01 00 00 00").readTroubleCodes() }
    }

    /** Before CAN, a car without codes doesn't have to answer. */
    @Test
    fun onKLineSilenceMeansNoCodesIfTheCarConfirmsIt() = runTest {
        assertEquals(TroubleCodes(emptyList(), emptyList(), null, pendingKnown = true), kLine(zeroCodes).readTroubleCodes())
    }

    @Test
    fun pendingCodesThatCouldNotBeReadAreUnknown() = runTest {
        val stored = "03" to listOf("43 01 03 01")

        for (client in listOf(can(stored), can(stored, "07" to listOf("7F 07 11")))) {
            val codes = client.readTroubleCodes()
            assertEquals(listOf("P0301"), codes.stored)
            assertTrue(codes.pending.isEmpty())
            assertFalse(codes.pendingKnown)
        }
        assertFalse(kLine(zeroCodes, "07" to listOf("7F 07 11")).readTroubleCodes().pendingKnown)
    }

    private val storedCode = "03" to listOf("43 01 03 01")
    private val pendingCode = "07" to listOf("47 01 01 71")
    private val permanentCode = "0A" to listOf("4A 01 04 20")

    /** A null [reply] is silence: the adapter doesn't even finish. */
    private fun failing(command: String, reply: List<String>?) = ObdClient(
        ScriptedAdapter(
            replies = mapOf(storedCode, pendingCode, permanentCode, zeroCodes),
            firstReplies = mapOf(command to listOf(reply)),
        ),
    )

    /** Nobody knows whose answer the adapter lost. */
    private fun unfinished(service: Int) = MissingAnswer("", service, MissingAnswer.Reason.Damaged)

    private val adapterFailures = listOf(listOf("CAN ERROR"), listOf("STOPPED"), null)

    @Test
    fun aFailureOnThePendingCodesKeepsTheOthers() = runTest {
        for (reply in adapterFailures) {
            val expected = TroubleCodes(listOf("P0301"), emptyList(), listOf("P0420"), pendingKnown = false, missing = listOf(unfinished(0x07)))
            assertEquals(expected, failing("07", reply).readTroubleCodes(), "$reply")
        }
    }

    /** Silence means "no codes" on K-line; an error or an unfinished reply doesn't. */
    @Test
    fun onKLineAnAdapterErrorIsNotSilence() = runTest {
        assertFalse(kLine(zeroCodes, "07" to listOf("BUS ERROR")).readTroubleCodes().pendingKnown)
    }

    @Test
    fun aFailureOnThePermanentCodesKeepsTheOthers() = runTest {
        for (reply in adapterFailures) {
            val expected = TroubleCodes(listOf("P0301"), listOf("P0171"), permanent = null, pendingKnown = true, missing = listOf(unfinished(0x0A)))
            assertEquals(expected, failing("0A", reply).readTroubleCodes(), "$reply")
        }
    }

    /** Even if the car counts no codes: that only stands in for a car that stays silent or refuses. */
    @Test
    fun aFailureOnTheStoredCodesIsAnError() = runTest {
        assertFailsWith<AdapterErrorException> { failing("03", listOf("CAN ERROR")).readTroubleCodes() }
        assertFailsWith<ObdTimeoutException> { failing("03", null).readTroubleCodes() }
    }

    @Test
    fun aConnectionLostHalfwayIsAnError() = runTest {
        for (lostAt in listOf("07", "0A")) {
            val adapter = ScriptedAdapter(mapOf(storedCode, pendingCode, permanentCode))
            val dropping = object : ObdTransport by adapter {
                override suspend fun write(bytes: ByteArray) {
                    if (bytes.decodeToString().trimEnd('\r') == lostAt) throw ConnectionLostException()
                    adapter.write(bytes)
                }
            }
            assertFailsWith<ConnectionLostException>(lostAt) { ObdClient(dropping).readTroubleCodes() }
        }
    }

    /** The reply to 07 comes after its timeout: it must not be read as the permanent codes. */
    @OptIn(ExperimentalCoroutinesApi::class) // TestCoroutineScheduler.currentTime
    @Test
    fun aLateReplyIsNotTakenForTheNextOne() = runTest {
        val replies = mapOf(storedCode, pendingCode, permanentCode)
        val late = ObdOptions().commandTimeout + 500.milliseconds
        val transport = ScriptedTransport({ testScheduler.currentTime }) { command ->
            val lines = replies[command] ?: listOf("OK")
            lines.joinToString("") { "$it\r" } + "\r>" to if (command == "07") late else 50.milliseconds
        }

        val codes = ObdClient(transport).readTroubleCodes()

        assertEquals(listOf("P0301"), codes.stored)
        assertFalse(codes.pendingKnown)
        assertEquals(listOf("P0420"), codes.permanent)
        assertEquals(listOf("03", "07", "0A"), transport.sent.filterNot { it.startsWith("AT") })
    }
}
