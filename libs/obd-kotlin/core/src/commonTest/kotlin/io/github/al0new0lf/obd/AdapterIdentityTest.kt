package io.github.al0new0lf.obd

import io.github.al0new0lf.obd.AdapterCapability.BATTERY_VOLTAGE
import io.github.al0new0lf.obd.AdapterCapability.CUSTOM_FLOW_CONTROL
import io.github.al0new0lf.obd.AdapterCapability.EXTENDED_ADDRESSING
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.currentTime
import kotlinx.coroutines.test.runTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertNull
import kotlin.test.assertTrue

@OptIn(ExperimentalCoroutinesApi::class)
class AdapterIdentityTest {

    /** An ELM327 v2.1, except for the replies in [changes]; null is silence: not even a prompt. */
    private fun adapter(vararg changes: Pair<String, String?>): ScriptedAdapter {
        val answers = mapOf(
            "ATI" to "ELM327 v2.1", "ATRV" to "12.6V", "ATFCSM0" to "OK", "ATCEA" to "OK",
            "AT@1" to "OBDII to RS232 Interpreter", "STI" to "?",
        ) + changes
        return ScriptedAdapter(
            replies = mapOf("010D" to listOf("41 0D 39"), "3E00" to listOf("7E 00")),
            firstReplies = answers.mapValues { (_, reply) -> listOf(reply?.let { listOf(it) }) },
        )
    }

    private suspend fun identityOf(vararg changes: Pair<String, String?>) = ObdClient(adapter(*changes)).identifyAdapter()

    @Test
    fun elm327IsAskedSixHarmlessCommands() = runTest {
        val adapter = adapter()
        val identity = ObdClient(adapter).identifyAdapter()

        assertEquals(AdapterFamily.ELM327, identity.family)
        assertNull(identity.firmware)
        assertEquals("OBDII to RS232 Interpreter", identity.description)
        assertEquals(true, identity.supports(EXTENDED_ADDRESSING))
        assertEquals(true, identity.supports(CUSTOM_FLOW_CONTROL))
        assertEquals(true, identity.supports(BATTERY_VOLTAGE))
        assertNull(identity.supports(AdapterCapability.HEADERS), "only known after connect()")
        assertEquals(listOf("ATI", "ATRV", "ATFCSM0", "ATCEA", "AT@1", "STI"), adapter.sent)
    }

    @Test
    fun stnChipGivesItsFirmwareAndDevice() = runTest {
        // The replies in the FRPM's examples. It claims an old ELM327 version, which must not count against it.
        val adapter = adapter("ATI" to "ELM327 v1.4b", "STI" to "STN2232 v5.10.3", "STDI" to "OBDLink MX+ r3.2.1")
        val identity = ObdClient(adapter).identifyAdapter()

        assertEquals(AdapterFamily.STN, identity.family)
        assertEquals("STN2232 v5.10.3", identity.firmware)
        assertEquals("OBDLink MX+ r3.2.1", identity.description)
        assertEquals(listOf("STI", "STDI"), adapter.sent.takeLast(2))
        assertTrue("STSN" !in adapter.sent && "AT@2" !in adapter.sent, "those hold serial numbers")
    }

    @Test
    fun serialNumbersAreNotKept() = runTest {
        val identity = identityOf("STI" to "STN1110 v4.0.1", "STDI" to "OBD Gizmo 111012345678 r1.0")
        assertEquals("OBD Gizmo r1.0", identity.description)
        assertNull(identityOf("AT@1" to "SN:000123456789").description)
    }

    @Test
    fun cloneIsKnownByWhatItsVersionShouldHave() = runTest {
        val refuses = identityOf("ATCEA" to "?", "ATFCSM0" to "?")
        assertEquals(AdapterFamily.CLONE, refuses.family)
        assertEquals(false, refuses.supports(EXTENDED_ADDRESSING))
        assertEquals(false, refuses.supports(CUSTOM_FLOW_CONTROL))

        // Elm Electronics never made a 1.5, even if this one can do everything.
        val neverMade = identityOf("ATI" to "ELM327 v1.5")
        assertEquals(AdapterFamily.CLONE, neverMade.family)
        assertEquals(true, neverMade.supports(EXTENDED_ADDRESSING))

        // AT CEA came with 1.4: an older one is right to refuse it.
        val old = identityOf("ATI" to "ELM327 v1.3a", "ATCEA" to "?")
        assertEquals(AdapterFamily.ELM327, old.family)
        assertEquals(false, old.supports(EXTENDED_ADDRESSING))
    }

    @Test
    fun okToEverythingProvesNothing() = runTest {
        val identity = identityOf("STI" to "OK", "ATFCSM0" to "?")
        assertEquals(AdapterFamily.CLONE, identity.family)
        assertNull(identity.supports(EXTENDED_ADDRESSING))
        assertEquals(false, identity.supports(CUSTOM_FLOW_CONTROL))
    }

    @Test
    fun silenceEndsTheQuestionsAndTheNextRequestStillWorks() = runTest {
        val adapter = adapter("ATCEA" to null)
        val client = ObdClient(adapter)
        val identity = client.identifyAdapter()

        assertEquals(1_000, currentTime)
        assertEquals(AdapterFamily.UNKNOWN, identity.family)
        assertEquals(mapOf(BATTERY_VOLTAGE to true, CUSTOM_FLOW_CONTROL to true), identity.capabilities)
        assertEquals("ATCEA", adapter.sent.last())
        assertEquals(listOf(0x41, 0x0D, 0x39), client.request(0x01, 0x0D).single().data)
        assertTrue(currentTime <= 2_600, "the next request waited until $currentTime ms")
    }

    @Test
    fun garbageEndsTheQuestionsWithoutAVerdict() = runTest {
        val adapter = adapter("ATFCSM0" to "41 0C 1A F8")
        val client = ObdClient(adapter)
        val identity = client.identifyAdapter()

        assertEquals(AdapterFamily.UNKNOWN, identity.family)
        assertEquals(mapOf(BATTERY_VOLTAGE to true), identity.capabilities)
        assertEquals(listOf("ATI", "ATRV", "ATFCSM0"), adapter.sent)
        assertEquals(listOf(0x41, 0x0D, 0x39), client.request(0x01, 0x0D).single().data)
    }

    @Test
    fun aModuleGetsItsFlowControlBack() = runTest {
        val adapter = adapter()
        val client = ObdClient(adapter)
        val cluster = client.module(ModuleAddress(0x714, 0x77E))
        cluster.testerPresent()
        client.identifyAdapter()
        cluster.testerPresent()

        // Without pointing at all ECUs first, the client would still count on the module's settings.
        assertTrue(adapter.sent.indexOf("ATSH7DF") < adapter.sent.indexOf("ATI"))
        assertEquals(
            listOf("ATSH714", "ATCRA77E", "ATFCSH714", "ATFCSD300000", "ATFCSM1", "3E00"),
            adapter.sent.takeLast(6),
        )
    }

    @Test
    fun typedSettingsAreSetAgain() = runTest {
        val adapter = adapter()
        val client = ObdClient(adapter)
        client.sendRaw("ATCEA12")
        client.identifyAdapter()
        client.sendRaw("010D")

        assertEquals(listOf("ATCEA12", "010D"), adapter.sent.takeLast(2))
    }

    @Test
    fun theWriteGuardStaysOn() = runTest {
        val client = ObdClient(adapter())
        client.identifyAdapter()
        assertFailsWith<WriteNotAllowedException> { client.sendRaw("STPX H:7E0,D:04") }
        assertFailsWith<WriteNotAllowedException> { client.request(0x04) }
    }

    @Test
    fun aLostConnectionIsReported() = runTest {
        val gone = object : ObdTransport {
            override suspend fun write(bytes: ByteArray) = throw ConnectionLostException()
            override suspend fun read(buffer: ByteArray): Int = -1
            override fun close() = Unit
        }
        assertFailsWith<ConnectionLostException> { ObdClient(gone).identifyAdapter() }
    }
}
