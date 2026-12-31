package io.github.al0new0lf.obd

import kotlinx.coroutines.test.runTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertTrue
import kotlin.time.Duration.Companion.seconds

/** Adapter settings typed for [ObdClient.sendRaw] apply to its requests, not to the client's others. */
class TypedSettingsTest {

    private val abs = ModuleAddress(0x760, 0x768)
    private val replies = mapOf(
        "010D" to listOf("41 0D 00"),
        "3E00" to listOf("7E 00"),
        "STCAF1,12" to listOf("OK"), // an OBDLink adapter
        "STCAF0" to listOf("OK"),
    )

    /** What the adapter gets for an OBD request after [typed]. */
    private suspend fun sentAfter(vararg typed: String): List<String> {
        val adapter = ScriptedAdapter(replies)
        val client = ObdClient(adapter)
        for (command in typed) client.sendRaw(command)
        adapter.sent.clear()
        client.request(0x01, 0x0D)
        return adapter.sent
    }

    @Test
    fun obdRequestsUndoWhatWasTyped() = runTest {
        val undo = mapOf(
            "ATSH7E1" to null, "ATCRA7E9" to null, "ATAR" to null, "ATSRF1" to null, "ATRAF1" to null,
            "ATCEA12" to "ATCEA", "STCAF1,12" to "STCAF0", "ATCFC0" to "ATCFC1", "ATCF7E8" to "ATCRA",
            "ATCM7F8" to "ATCRA", "ATCP10" to "ATCP18", "ATTAF9" to "ATTAF1", "ATFCSH7E1" to "ATFCSM0",
            "ATFCSD300000" to "ATFCSM0", "ATFCSM1" to "ATFCSM0",
        )
        for ((typed, undone) in undo) {
            assertEquals(listOfNotNull(undone, "ATSH7DF", "ATAR", "010D"), sentAfter(typed), typed)
        }
        assertEquals(listOf("ATCEA", "ATCRA", "ATSH7DF", "ATAR", "010D"), sentAfter("ATCEA12", "ATCF7E8", "ATCM7F8"))
    }

    @Test
    fun otherAdapterCommandsUndoNothing() = runTest {
        assertEquals(listOf("010D"), sentAfter("ATRV", "ATST32", "ATDP", "0100"))
    }

    @Test
    fun moduleRequestsUndoItTooAndTheConsoleGetsItBack() = runTest {
        val adapter = ScriptedAdapter(replies)
        val client = ObdClient(adapter)

        client.sendRaw("ATCEA 12")
        client.sendRaw("ATSH 7E1")
        client.module(abs).testerPresent()
        client.sendRaw("010D")

        assertEquals(
            listOf(
                "ATCEA12", "ATSH7E1",
                "ATCEA", "ATSH760", "ATCRA768", "3E00",
                "ATSH7DF", "ATAR", "ATCEA12", "ATSH7E1", "010D",
            ),
            adapter.sent,
        )
    }

    /** The user confirmed it for one module: it must never go to all of them. */
    @Test
    fun aWriteTypedForAModuleIsNotSentToTheOthers() = runTest {
        val adapter = ScriptedAdapter(replies + ("7E1 2F010003" to listOf("6F 01 00 03")))
        val client = ObdClient(adapter, ObdOptions(allowWrites = true))

        client.sendRaw("ATSH7E1")
        client.request(0x01, 0x0D) // a trip being recorded, for example

        assertEquals("6F 01 00 03", client.sendRaw("2F 01 00 03"))
    }

    @Test
    fun ofEachSettingTheLatestIsSetAgainInTheOrderTyped() = runTest {
        val adapter = ScriptedAdapter(replies)
        val client = ObdClient(adapter)
        for (command in listOf("ATCRA7E8", "ATSH7E1", "ATAR", "ATCRA7E9", "ATSH7E2")) client.sendRaw(command)
        client.request(0x01, 0x0D)
        adapter.sent.clear()

        client.sendRaw("010D")

        assertEquals(listOf("ATAR", "ATCRA7E9", "ATSH7E2", "010D"), adapter.sent)
    }

    @Test
    fun aRejectedSettingIsNotSetAgain() = runTest {
        val adapter = ScriptedAdapter(replies, rejected = setOf("ATCEA12", "ATCEA"))
        val client = ObdClient(adapter)

        assertEquals("?", client.sendRaw("ATCEA12"))
        client.request(0x01, 0x0D) // the adapter doesn't know ATCEA at all: no reason to fail
        client.sendRaw("010D")

        assertEquals(listOf("ATCEA12", "ATCEA", "ATSH7DF", "ATAR", "ATFCSM0", "010D", "010D"), adapter.sent)
    }

    @Test
    fun aRequestIsNotSentUntilTheSettingsAreUndone() = runTest {
        val adapter = ScriptedAdapter(replies, firstReplies = mapOf("ATCEA" to listOf(null)))
        val client = ObdClient(adapter, ObdOptions(commandTimeout = 1.seconds))
        client.sendRaw("ATCEA12")

        assertFailsWith<ObdTimeoutException> { client.request(0x01, 0x0D) }
        assertFalse("010D" in adapter.sent)

        adapter.sent.clear()
        client.request(0x01, 0x0D)
        assertEquals(listOf("ATCEA", "ATSH7DF", "ATAR", "ATFCSM0", "010D"), adapter.sent.filter { it.isNotBlank() })
    }

    @Test
    fun aSettingWithoutAnAnswerIsUndone() = runTest {
        val adapter = ScriptedAdapter(replies, firstReplies = mapOf("ATCEA12" to listOf(null)))
        val client = ObdClient(adapter)

        assertFailsWith<ObdTimeoutException> { client.sendRaw("ATCEA12", 1.seconds) }
        client.request(0x01, 0x0D)

        assertTrue("ATCEA" in adapter.sent)
    }

    @Test
    fun connectForgetsWhatWasTyped() = runTest {
        val adapter = ScriptedAdapter(replies + ("0100" to listOf("41 00 80 00 00 00")), rejected = setOf("ATH1"))
        val client = ObdClient(adapter)
        client.sendRaw("ATCEA12")
        client.connect()
        adapter.sent.clear()

        client.request(0x01, 0x0D)
        client.sendRaw("010D")

        assertEquals(listOf("010D", "010D"), adapter.sent)
    }

    @Test
    fun theDefaultHeaderIsTheOneOfTheProtocol() = runTest {
        val headers = mapOf(
            "A1" to listOf("ATSH616AF1"), "A2" to listOf("ATSH686AF1"), "3" to listOf("ATSH686AF1"),
            "A4" to listOf("ATSHC133F1"), "5" to listOf("ATSHC133F1"), "A6" to listOf("ATSH7DF"),
            "A7" to listOf("ATCP18", "ATSHDB33F1"), "8" to listOf("ATSH7DF"), "A9" to listOf("ATCP18", "ATSHDB33F1"),
        )
        for ((protocol, header) in headers) {
            assertEquals(header + listOf("ATAR", "010D"), sentOn(protocol), protocol)
        }
    }

    /** A guessed header might reach no ECU at all: the typed one stays. */
    @Test
    fun anUnknownProtocolKeepsTheHeader() = runTest {
        assertEquals(listOf("ATAR", "010D"), sentOn("?", ObdProtocol.AUTO, headersOn = true))
    }

    /** What an OBD request sends after `ATSH123456`, on the protocol that the adapter reports as [number]. */
    private suspend fun sentOn(
        number: String,
        protocol: ObdProtocol = ObdProtocol.AUTO,
        headersOn: Boolean = false,
    ): List<String> {
        val prefix = if (headersOn) "48 6B 10 " else ""
        val suffix = if (headersOn) " 00" else ""
        val adapter = ScriptedAdapter(
            mapOf(
                "0100" to listOf("${prefix}41 00 80 00 00 00$suffix"),
                "010D" to listOf("${prefix}41 0D 00$suffix"),
            ),
            rejected = if (headersOn) emptySet() else setOf("ATH1"),
            firstReplies = mapOf("ATDPN" to listOf(listOf(number))),
        )
        val client = ObdClient(adapter, ObdOptions(protocols = listOf(protocol)))
        client.connect()
        client.sendRaw("ATSH 12 34 56")
        adapter.sent.clear()
        client.request(0x01, 0x0D)
        return adapter.sent
    }
}
