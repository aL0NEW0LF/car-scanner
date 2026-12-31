package io.github.al0new0lf.obd

import kotlinx.coroutines.test.runTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue

class DiagnosticModuleTest {

    private val abs = ModuleAddress(0x760, 0x768)

    /** A pair that isn't 8 apart, as some manufacturers use. */
    private val cluster = ModuleAddress(0x714, 0x77E)

    private val replies = mapOf(
        "3E00" to listOf("7E 00"),
        "010D" to listOf("41 0D 00"),
        "1902AF" to listOf("00B", "0: 59 02 FF 40 35 00", "1: 28 C1 23 45 09 00 00"),
        "22F187" to listOf("00E", "0: 62 F1 87 53 49 4D", "1: 30 41 42 53 30 30 30", "2: 31 00 00 00 00 00 00"),
        "22F197" to listOf("7F 22 31"),
        "22F189" to listOf("62 F1 89 01 02 0A"),
        "22F191" to listOf("62 F1 91 20 20"),
        "22F18C" to listOf("7F 22 31"),
    )

    @Test
    fun moduleRequestsPointTheAdapterAtTheModuleAndBack() = runTest {
        val adapter = ScriptedAdapter(replies)
        val client = ObdClient(adapter)

        client.module(abs).testerPresent()
        client.module(abs).testerPresent()
        client.request(0x01, 0x0D)

        assertEquals(listOf("ATSH760", "ATCRA768", "3E00", "3E00", "ATSH7DF", "ATAR", "010D"), adapter.sent)
    }

    @Test
    fun pairsThatAreNotEightApartGetTheirOwnFlowControl() = runTest {
        val adapter = ScriptedAdapter(replies)
        val client = ObdClient(adapter)

        client.module(cluster).testerPresent()
        client.module(abs).testerPresent()
        client.request(0x01, 0x0D)

        assertEquals(
            listOf(
                "ATSH714", "ATCRA77E", "ATFCSH714", "ATFCSD300000", "ATFCSM1", "3E00",
                "ATSH760", "ATCRA768", "ATFCSM0", "3E00",
                "ATSH7DF", "ATAR", "010D",
            ),
            adapter.sent,
        )
    }

    @Test
    fun adaptersWithoutFlowControlCommandsStillWork() = runTest {
        val adapter = ScriptedAdapter(replies, rejected = setOf("ATFCSH714", "ATFCSD300000", "ATFCSM1"))

        ObdClient(adapter).module(cluster).testerPresent()

        assertEquals("3E00", adapter.sent.last())
    }

    @Test
    fun aRejectedSetupFailsAndIsRetriedNextTime() = runTest {
        val adapter = ScriptedAdapter(replies, rejected = setOf("ATCRA768"))
        val client = ObdClient(adapter)

        val error = assertFailsWith<AdapterErrorException> { client.module(abs).testerPresent() }
        assertEquals("ATCRA768", error.command)
        assertFalse("3E00" in adapter.sent)

        // The adapter may still have the module's header: OBD requests set everything back.
        client.request(0x01, 0x0D)
        assertEquals(listOf("ATSH760", "ATCRA768", "ATSH7DF", "ATAR", "ATFCSM0", "010D"), adapter.sent)
    }

    @Test
    fun aHeaderSetFromTheConsoleOnlyAppliesToTheConsole() = runTest {
        val adapter = ScriptedAdapter(mapOf("7DF 010D" to listOf("41 0D 00"), "7E1 010D" to listOf("41 0D 01")))
        val client = ObdClient(adapter)

        client.sendRaw("AT SH 7E1")
        assertEquals(listOf(0x41, 0x0D, 0x00), client.request(0x01, 0x0D).single().data)
        assertEquals("41 0D 01", client.sendRaw("010D"))
        client.sendRaw("010D")

        assertEquals(
            listOf("ATSH7E1", "ATSH7DF", "ATAR", "010D", "ATSH7E1", "010D", "010D"),
            adapter.sent,
        )
    }

    @Test
    fun rawRequestsGoToAllEcusAfterAModule() = runTest {
        val adapter = ScriptedAdapter(replies + ("7DF 04" to listOf("44")))
        val client = ObdClient(adapter, ObdOptions(allowWrites = true))

        client.module(abs).testerPresent()
        client.sendRaw("ATRV") // about the adapter itself: nothing to set back for it
        // The worst case: codes cleared on the module contacted last instead of the engine.
        assertEquals("44", client.sendRaw("04"))

        assertEquals(listOf("ATSH760", "ATCRA768", "3E00", "ATRV", "ATSH7DF", "ATAR", "04"), adapter.sent)
    }

    @Test
    fun aHeaderSetFromTheConsoleDoesNotKeepTheModulesFilter() = runTest {
        val adapter = ScriptedAdapter(replies)
        val client = ObdClient(adapter)

        client.module(abs).testerPresent()
        client.sendRaw("ATSH7E0")
        client.sendRaw("010D")

        // Without ATAR, the adapter would still only show replies from 768.
        assertEquals(listOf("ATSH760", "ATCRA768", "3E00", "ATSH7DF", "ATAR", "ATSH7E0", "010D"), adapter.sent)
    }

    @Test
    fun clearingNeedsWritesAllowed() = runTest {
        val adapter = ScriptedAdapter(replies)

        assertFailsWith<WriteNotAllowedException> { ObdClient(adapter).module(abs).clearFaultCodes() }
        assertTrue(adapter.sent.isEmpty())
    }

    @Test
    fun readsFaultCodesWithTheirStatus() = runTest {
        val codes = ObdClient(ScriptedAdapter(replies)).module(abs).readFaultCodes()

        assertEquals(listOf("C0035", "U0123"), codes.map { it.code })
        assertTrue(codes[0].status.confirmed && codes[0].status.testFailedSinceClear && !codes[0].status.testFailed)
        assertEquals(0x45, codes[1].failureType)
        assertTrue(codes[1].status.testFailed && codes[1].status.confirmed)
    }

    private val untested = listOf("00B", "0: 59 02 FF 40 35 00", "1: 50 C1 23 45 40 00 00")

    private suspend fun codes(replies: Map<String, List<String>>, statusMask: Int? = null): List<String> {
        val module = ObdClient(ScriptedAdapter(replies)).module(abs)
        return (if (statusMask == null) module.readFaultCodes() else module.readFaultCodes(statusMask)).map { it.code }
    }

    /** After a clear, a module has 50 (not tested yet) for every code it knows. */
    @Test
    fun codesWhoseTestHasNotRunAreNotFaults() = runTest {
        // A module that doesn't look at the mask, and one that only takes FF.
        assertEquals(emptyList(), codes(mapOf("1902AF" to untested)))
        assertEquals(emptyList(), codes(mapOf("1902AF" to listOf("7F 19 31"), "1902FF" to untested)))
        val oneFailed = listOf("00B", "0: 59 02 FF 40 35 00", "1: 50 C1 23 45 58 00 00")
        assertEquals(listOf("U0123"), codes(mapOf("1902AF" to oneFailed)))
        assertEquals(listOf("U0123"), codes(mapOf("1902AF" to listOf("7F 19 31"), "1902FF" to oneFailed)))
    }

    @Test
    fun aCallerCanStillAskForEveryCode() = runTest {
        assertEquals(listOf("C0035", "U0123"), codes(mapOf("1902FF" to untested), statusMask = 0xFF))
        assertEquals(listOf("C0035", "U0123"), codes(mapOf("190240" to untested), statusMask = 0x40))
        assertEquals(listOf("C0035"), codes(mapOf("190210" to untested), statusMask = 0x10))
    }

    @Test
    fun onlyARefusedMaskIsAskedAgain() = runTest {
        for (refusal in listOf("7F 19 11", "7F 19 12", "7F 19 22")) {
            val adapter = ScriptedAdapter(mapOf("1902AF" to listOf(refusal), "1902FF" to untested))
            assertFailsWith<NegativeResponseException> { ObdClient(adapter).module(abs).readFaultCodes() }
            assertTrue("1902FF" !in adapter.sent, refusal)
        }
        val adapter = ScriptedAdapter(mapOf("1902FF" to listOf("7F 19 31")))
        assertFailsWith<NegativeResponseException> { ObdClient(adapter).module(abs).readFaultCodes(0xFF) }
        assertEquals(1, adapter.sent.count { it == "1902FF" })
    }

    @Test
    fun whichStatusesAreFaults() {
        fun isFault(status: Int, availability: Int = 0xFF) =
            parseUdsFaultCodes(listOf(0x59, 0x02, availability, 0x40, 0x35, 0x00, status), statusMask = 0xAF).isNotEmpty()

        // Never failed: passed, or not tested since the clear, in this cycle, or both.
        for (status in listOf(0x00, 0x10, 0x40, 0x50)) assertFalse(isFault(status), "$status")
        // Any sign of a failure counts, also when the test hasn't run again since.
        for (bit in listOf(0x01, 0x02, 0x04, 0x08, 0x20, 0x80)) assertTrue(isFault(bit) && isFault(bit or 0x50), "$bit")
        // A module that uses no status bits can't say which failed: none is hidden.
        assertTrue(isFault(0x00, availability = 0x00))
    }

    @Test
    fun readsIdentificationOneIdentifierAtATime() = runTest {
        val id = ObdClient(ScriptedAdapter(replies)).module(abs).readIdentification()

        assertEquals("SIM0ABS0001", id.partNumber)
        assertNull(id.systemName) // refused
        assertEquals("01020A", id.softwareVersion) // not text
        assertNull(id.hardwareNumber) // only padding
        assertNull(id.serialNumber)
    }

    @Test
    fun oneErrorOfTheAdapterLosesOneValueOnly() = runTest {
        val adapter = ScriptedAdapter(replies, firstReplies = mapOf("22F197" to listOf(listOf("CAN ERROR"))))
        val id = ObdClient(adapter).module(abs).readIdentification()
        assertNull(id.systemName)
        assertEquals("SIM0ABS0001", id.partNumber)
        assertEquals("01020A", id.softwareVersion)
    }

    @Test
    fun aBusThatKeepsFailingIsNotAskedForEveryValue() = runTest {
        val adapter = ScriptedAdapter(listOf("22F197", "22F187", "22F189", "22F191", "22F18C").associateWith { listOf("CAN ERROR") })
        assertFailsWith<AdapterErrorException> { ObdClient(adapter).module(abs).readIdentification() }
        assertEquals(2, adapter.sent.count { it.startsWith("22") }, "${adapter.sent}")
    }

    @Test
    fun aModuleThatDoesNotAnswerIsNoData() = runTest {
        assertFailsWith<NoDataException> { ObdClient(ScriptedAdapter()).module(abs).readIdentification() }
    }

    /** Renault and Nissan's, Mitsubishi's and KWP2000's standard one: the module repeats the whole number. */
    @Test
    fun sessionsOfKwp2000AreConfirmed() = runTest {
        for (session in listOf("C0", "92", "81", "89")) {
            val adapter = ScriptedAdapter(mapOf("10$session" to listOf("50 $session")))
            assertEquals(listOf(0x50, session.toInt(16)), ObdClient(adapter).module(abs).request(0x10, session.toInt(16)))
        }
        // UDS leaves out bit 80.
        val uds = ScriptedAdapter(mapOf("1081" to listOf("50 01 00 32 01 F4")))
        assertEquals(0x01, ObdClient(uds).module(abs).request(0x10, 0x81)[1])
        val another = ScriptedAdapter(mapOf("10C0" to listOf("50 81")))
        assertFailsWith<AdapterErrorException> { ObdClient(another).module(abs).request(0x10, 0xC0) }
    }

    /** "Tester present" keeps a session open. KWP2000 answers with the service byte alone, UDS repeats the 00. */
    @Test
    fun testerPresentIsConfirmedWithOrWithoutItsParameter() = runTest {
        val adapter = ScriptedAdapter(mapOf("3E01" to listOf("7E"), "3E02" to listOf("7E 01")), firstReplies = mapOf("3E00" to listOf(listOf("7E 00"), listOf("7E"))))
        val module = ObdClient(adapter).module(abs)
        assertEquals(listOf(0x7E), module.request(0x3E, 0x01))
        module.testerPresent()
        module.testerPresent()
        assertFailsWith<AdapterErrorException> { module.request(0x3E, 0x02) }
    }

    @Test
    fun replyToAnotherSubFunctionIsNotTakenAsTheAnswer() = runTest {
        val adapter = ScriptedAdapter(mapOf("1902AF" to listOf("59 01 FF 00 00 02")))
        assertFailsWith<AdapterErrorException> { ObdClient(adapter).module(abs).readFaultCodes() }
    }

    @Test
    fun replyForAnotherLocalIdentifierIsNotTakenAsTheAnswer() = runTest {
        val adapter = ScriptedAdapter(
            mapOf("2102" to listOf("61 01 AA BB"), "1A87" to listOf("5A 90 41 42"), "2103" to listOf("61 03 0C")),
        )
        val module = ObdClient(adapter).module(abs)

        assertFailsWith<AdapterErrorException> { module.request(0x21, 0x02) }
        assertFailsWith<AdapterErrorException> { module.request(0x1A, 0x87) }
        assertEquals(listOf(0x61, 0x03, 0x0C), module.request(0x21, 0x03))
    }

    @Test
    fun addressesAreElevenBitAndNotFunctional() {
        assertFailsWith<IllegalArgumentException> { ModuleAddress(0x800, 0x808) }
        assertFailsWith<IllegalArgumentException> { ModuleAddress(0x7DF, 0x7E8) }
        assertEquals("760/768", abs.toString())
    }

    @Test
    fun parsesFaultCodeReplies() {
        assertEquals(
            listOf(UdsTroubleCode("P0301", 0x00, DtcStatus(0x2F))),
            parseUdsFaultCodes(listOf(0x59, 0x02, 0xFF, 0x03, 0x01, 0x00, 0x2F, 0x00, 0x00, 0x00, 0x00, 0x12)),
        )
        assertEquals(emptyList(), parseUdsFaultCodes(listOf(0x59, 0x02, 0xFF)))
    }

    @Test
    fun decodesIdentifierText() {
        assertEquals("ABS ESP", decodeIdentifierText("ABS ESP".map { it.code } + listOf(0x20, 0x00, 0xFF)))
        assertEquals("01020A", decodeIdentifierText(listOf(0x01, 0x02, 0x0A)))
        assertNull(decodeIdentifierText(listOf(0xFF, 0xFF)))
        assertNull(decodeIdentifierText(emptyList()))
    }
}
