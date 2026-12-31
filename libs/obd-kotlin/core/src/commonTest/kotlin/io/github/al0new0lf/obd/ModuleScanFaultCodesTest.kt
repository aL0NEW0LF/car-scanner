package io.github.al0new0lf.obd

import kotlinx.coroutines.test.runTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertIs
import kotlin.test.assertNull
import kotlin.test.assertTrue

/** A module that a scan finds, but whose fault codes don't arrive: does it have none to give, or did the read fail? */
class ModuleScanFaultCodesTest {

    private lateinit var adapter: ScriptedAdapter

    /** What the engine answers to a request for its fault codes, one reply after the other; null is silence, without a prompt. */
    private suspend fun scan(vararg replies: List<String>?): ModuleScanResult {
        val codes = replies.toList()
        adapter = ScriptedAdapter(
            replies = mapOf("7E0 3E00" to listOf("7E 00")),
            // Whatever the status mask is.
            firstReplies = listOf("7E0 1902FF", "7E0 1902AF").associateWith { codes },
        )
        return ObdClient(adapter).scanModules(listOf(ModuleAddress.ENGINE)).single()
    }

    private val asked: Int get() = adapter.sent.count { it.startsWith("1902") }

    private val oneCode = listOf("59 02 FF 02 34 00 89")

    /** The start of a reply with three codes, as an adapter without headers shows it. */
    private val cutShort = listOf("00F", "0:5902FF023400", "1:89030100080420")
    private val noData = listOf("NO DATA")

    @Test
    fun aReplyLostOnceIsAskedForAgain() = runTest {
        for (lost in listOf(noData, null, cutShort, listOf("CAN ERROR"), listOf("7F 19 21"), listOf("7F 19 78"))) {
            val engine = scan(lost, oneCode)

            assertEquals(listOf("P0234"), engine.faultCodes?.map { it.code }, "$lost")
            assertNull(engine.faultCodesError)
            assertFalse(engine.faultCodesReadFailed)
            assertEquals(2, asked)
        }
    }

    @Test
    fun aReplyLostTwiceIsAFailure() = runTest {
        for (lost in listOf(null, cutShort, listOf("CAN ERROR"), listOf("7F 19 21"), listOf("7F 19 22"), listOf("7F 19 78"))) {
            val engine = scan(lost, lost)

            assertNull(engine.faultCodes, "$lost")
            assertTrue(engine.faultCodesReadFailed, "$lost")
            assertEquals(2, asked, "$lost")
        }
        assertIs<ObdTimeoutException>(scan(null, null).faultCodesError)
        assertEquals(0x22, assertIs<NegativeResponseException>(scan(listOf("7F 19 22"), listOf("7F 19 22")).faultCodesError).code)
    }

    @Test
    fun aModuleThatDoesNotKnowTheServiceHasNotFailed() = runTest {
        for (code in listOf("10", "11", "12", "31", "7E", "7F", "80")) {
            val refusal = listOf("7F 19 $code")
            // With another status mask it may be asked differently first: refuse that too.
            val engine = scan(refusal, refusal)

            assertNull(engine.faultCodes)
            assertFalse(engine.faultCodesReadFailed, code)
            assertIs<NegativeResponseException>(engine.faultCodesError)
        }
        scan(listOf("7F 19 11"))
        assertEquals(1, asked, "no need to ask again")
    }

    /** Some engines answer 3E and never 19. */
    @Test
    fun aModuleThatIgnoresTheServiceHasNotFailed() = runTest {
        val engine = scan(noData, noData)

        assertIs<NoDataException>(engine.faultCodesError)
        assertFalse(engine.faultCodesReadFailed)
        assertEquals(2, asked)
    }

    /** Half a reply shows that there is one: the silence after it doesn't take that back. A refusal does. */
    @Test
    fun ofTwoDifferentFailuresTheOneThatSaysMoreCounts() = runTest {
        assertTrue(scan(cutShort, noData).faultCodesReadFailed)
        assertTrue(scan(noData, cutShort).faultCodesReadFailed)
        assertFalse(scan(cutShort, listOf("7F 19 11")).faultCodesReadFailed)
    }

    @Test
    fun aRefusedAdapterCommandStillStopsTheScan() = runTest {
        val refusing = ScriptedAdapter(mapOf("7E0 3E00" to listOf("7E 00")), rejected = setOf("ATCRA7E8"))
        assertFailsWith<AdapterErrorException> { ObdClient(refusing).scanModules(listOf(ModuleAddress.ENGINE)) }
    }

    @Test
    fun aResultBuiltWithoutTheReasonIsNotAFailure() {
        val old = ModuleScanResult(ModuleAddress.ENGINE, null, null)

        assertNull(old.faultCodesError)
        assertFalse(old.faultCodesReadFailed)
        assertEquals(old, old.copy(faultCodes = null))
    }
}
