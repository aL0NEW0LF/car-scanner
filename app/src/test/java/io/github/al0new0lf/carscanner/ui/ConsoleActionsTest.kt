package io.github.al0new0lf.carscanner.ui

import io.github.al0new0lf.carscanner.ui.DtcActionsTest.FaultyAdapter
import io.github.al0new0lf.obd.ModuleAddress
import io.github.al0new0lf.obd.ObdClient
import io.github.al0new0lf.obd.ObdOptions
import io.github.al0new0lf.obd.scanModulesWithReport
import io.github.al0new0lf.obd.simulator.DemoScenario
import io.github.al0new0lf.obd.simulator.SimulatedElm327
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.currentTime
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class ConsoleActionsTest {

    private lateinit var adapter: FaultyAdapter
    private var connectionsLost = 0

    private suspend fun ObdClient.sendTyped(command: String) = sendTyped(command, onConnectionLost = { connectionsLost++ })

    private suspend fun TestScope.connected(): ObdClient {
        adapter = FaultyAdapter(SimulatedElm327(DemoScenario.IBIZA_RUNNING, clock = { currentTime }))
        return ObdClient(adapter, ObdOptions(allowWrites = true)).also { it.connect() }
    }

    private val gearbox = ModuleAddress(0x7E1, 0x7E9)

    private val maybeCleared = "A command sent from the Console may have cleared the fault codes, so those read before are " +
        "no longer shown. Leave the ignition ON and tap Read to see."

    private fun assertNoCodes(message: String, state: DtcState) {
        assertNull(state.report)
        assertNull(state.freezeFrame)
        assertNull(state.readiness)
        assertEquals(message, state.message!!.inEnglish())
    }

    @Test
    fun codesClearedFromTheConsoleLeaveTheCodesTab() = runTest {
        val client = connected()
        val before = client.readDiagnostics(message = null)
        assertTrue(before.report!!.stored.isNotEmpty())

        val result = client.sendTyped(" 0 4 ")

        assertEquals(ConsoleLine.Kind.Reply, result.line.kind)
        assertNoCodes(
            "The fault codes were cleared from the Console, so those read before are no longer shown. " +
                "Leave the ignition ON and tap Read to see what the car reports now.",
            before.after(result.clear),
        )
        assertEquals(emptyList<String>(), client.readTroubleCodes().stored)
    }

    @Test
    fun aRefusalKeepsTheCodes() = runTest {
        val client = connected()
        val before = client.readDiagnostics(message = null)
        adapter.replies["04"] = "7E8037F0422"

        val result = client.sendTyped("04")

        assertEquals("7E8037F0422", result.line.text.inEnglish())
        assertSame(before, before.after(result.clear))
    }

    @Test
    fun aClearWithoutAnswerMayHaveWorked() = runTest {
        val client = connected()
        val before = client.readDiagnostics(message = null)
        adapter.replies["04"] = null
        adapter.carried += "04"

        val result = client.sendTyped("04")

        assertEquals(
            "The car didn't confirm the command: the adapter didn't finish its reply. It isn't known whether the car carried it out.",
            result.line.text.inEnglish(),
        )
        assertEquals(ConsoleLine.Kind.Error, result.line.kind)
        assertNoCodes(maybeCleared, before.after(result.clear))
        assertEquals(0, connectionsLost)
    }

    @Test
    fun aConnectionLostDuringAClearMayHaveClearedThem() = runTest {
        val client = connected()
        val before = client.readDiagnostics(message = null)
        adapter.dropsAt = "04"

        val result = client.sendTyped("04")

        assertEquals("Connection lost. It isn't known whether the car carried out the command.", result.line.text.inEnglish())
        assertNoCodes(maybeCleared, before.after(result.clear))
        assertEquals(1, connectionsLost)
    }

    /** The setting that points the adapter back at all ECUs got no reply: the 04 itself was never sent. */
    @Test
    fun aClearThatWasNeverSentKeepsTheCodes() = runTest {
        val client = connected()
        client.module(gearbox).readFaultCodes()
        adapter.replies["ATSH7DF"] = null

        val result = client.sendTyped("04")

        assertEquals("The command failed: the adapter didn't finish its reply", result.line.text.inEnglish())
        assertNull(result.clear)
    }

    @Test
    fun otherCommandsClearNothing() = runTest {
        val client = connected()
        assertNull(client.sendTyped("03").clear)
        assertNull(client.sendTyped("ATRV").clear)
        assertNull(client.sendTyped("ATZ").clear) // not sent
        adapter.replies["010C"] = null
        val result = client.sendTyped("010C")
        assertNull(result.clear)
        assertEquals("The command failed: the adapter didn't finish its reply", result.line.text.inEnglish())
    }

    @Test
    fun aModulesCodesClearedFromTheConsoleLeaveTheModulesTab() = runTest {
        val client = connected()
        val report = client.scanModulesWithReport(listOf(ModuleAddress.ENGINE, gearbox))
        val modules = ModulesState(checked = 2, total = 2, results = report.found, unanswered = report.unanswered)
        assertEquals(2, report.found.size)
        val codes = client.readDiagnostics(message = null)

        client.sendTyped("ATSH7E1")
        val result = client.sendTyped("14 ff ff ff")

        val after = modules.after(result.clear)
        assertNull(after.results)
        assertEquals(
            "Fault codes were cleared from the Console, so the last scan is no longer shown. " +
                "Scan again to see what the modules report now.",
            after.message!!.inEnglish(),
        )
        // The Codes tab can't tell whether the engine was among the modules it went to.
        assertNoCodes(maybeCleared, codes.after(result.clear))
        // A 04 clears the engine's, which are in the scan too.
        val afterObdClear = modules.after(TypedClear(0x04, confirmed = false))
        assertNull(afterObdClear.results)
        assertEquals(
            "A command sent from the Console may have cleared fault codes, so the last scan is no longer shown. Scan again to see.",
            afterObdClear.message!!.inEnglish(),
        )
    }

    @Test
    fun nothingIsSaidWhereNothingWasRead() {
        val clear = TypedClear(0x14, confirmed = true)
        assertEquals(DtcState(loading = true), DtcState(loading = true).after(clear))
        assertEquals(ModulesState(scanning = true), ModulesState(scanning = true).after(clear))
    }

    @Test
    fun findsTheClearInEveryCommandThatCanCarryOne() {
        val clears = mapOf(
            // The digit after the request is how many replies the adapter waits for.
            0x04 to listOf(
                "04", "041", "STPXD:04", "STPXH:7DF,D:04,R:1", "STPXD:04,H:7DF", "STPXH:686AF1,D:04,T:50,R:0", "STPXH:7E0,X:F1,D:04",
                "ATWMC133F104", "ATWM686AF104", "ATWM8033F10104", // the last with the length in a byte of its own
                "STIFI25,25,C133F104E9", "STPPMA250,7DF,04", "STPPMA250,7DF,0104", "ATFCSD0104",
            ),
            0x14 to listOf(
                "14FFFFFF", "14FFFFFF1", "14FF00", "STPXH:7E0,D:14FFFFFF", "STPXD:14FF00,H:8410F1",
                "ATWM8310F114FF00", "STIFI25,25,8310F114FF0097", "STPPMA2000,7E0,14FFFFFF", "STPPMA2000,7E0,0414FFFFFF", "ATFCSD0414FFFFFF",
            ),
        )
        for ((service, commands) in clears) {
            for (command in commands) assertEquals(command, service, clearingCommand(command)?.service)
        }

        val others = listOf(
            "03", "0104", "0114", "0204001", "220414", "190214", "ATRV", "ATST14", "ATSH714", "ATCRA414", "ATCEA14", "ATSW04", "STI", "STP14", "STPTO14",
            "STPXH:7E0,D:0104", "STPXH:7E0,D:0114", "STPXH:714,D:03", "STPXH:04,D:03,T:14", "STPXD:03,X:04,R:14", "STPXH:7E0,D:220414", "STPXH:7E0,D:",
            "STPXH:7DF,L:04", "STPXL:14,R:1", // the adapter then asks for the data, typed as the next command
            "ATWM686AF10104", "ATWM1404F13E", "ATWM8014F1013E", "STIFI25,25,C133F18166", "STIFI04,14,C133F18166",
            "STPPMA2000,7E0,3E00", "STPPMA2000,7E0,023E00", "STPPMA14,414,0114", "STPPMC", "STPPMD14",
            "ATFCSD300000", "ATFCSD300104", "ATFCSH714",
        )
        for (command in others) assertNull(command, clearingCommand(command))
    }

    @Test
    fun aClearSentWithAnObdLinkCommandLeavesTheTabs() = runTest {
        val client = connected()
        val codes = client.readDiagnostics(message = null)
        val report = client.scanModulesWithReport(listOf(ModuleAddress.ENGINE, gearbox))
        val modules = ModulesState(checked = 2, total = 2, results = report.found, unanswered = report.unanswered)

        adapter.replies["STPXH:7DF,D:04,R:1"] = "7E80144"
        val obd = client.sendTyped("STPX H:7DF, D:04, R:1").clear
        assertEquals(true, obd!!.confirmed)
        assertNull(codes.after(obd).report)

        adapter.replies["STPXH:7E1,D:14FFFFFF"] = "7E90154"
        val module = client.sendTyped("stpx h:7e1, d:14 ff ff ff").clear
        assertEquals(true, module!!.confirmed)
        assertNull(modules.after(module).results)

        // Not waited for.
        adapter.replies["STPXH:7DF,D:04,R:0"] = ""
        assertEquals(false, client.sendTyped("STPX H:7DF, D:04, R:0").clear?.confirmed)

        for (reply in listOf("7E8037F0422", "?")) { // refused, and an adapter that isn't an OBDLink
            adapter.replies["STPXD:04"] = reply
            assertNull(reply, client.sendTyped("STPX D:04").clear)
        }
    }

    @Test
    fun anObdLinkClearWithoutAnswerMayHaveWorked() = runTest {
        val client = connected()
        adapter.replies["STPXH:7DF,D:04"] = null
        assertEquals(false, client.sendTyped("STPX H:7DF, D:04").clear?.confirmed)

        adapter.dropsAt = "STPXH:7DF,D:14FFFFFF"
        assertEquals(false, client.sendTyped("STPX H:7DF, D:14FFFFFF").clear?.confirmed)
        assertEquals(1, connectionsLost)
    }

    /** The adapter sends these by itself, later: what it says now isn't the car's answer. */
    @Test
    fun aMessageForLaterIsNeverAConfirmedClear() = runTest {
        val client = connected()
        val replies = mapOf(
            "ATWMC133F104" to "OK",
            "STPPMA250,7DF,04" to "44", // the message's number, not a positive reply
            "STIFI25,25,C133F104E9" to "83F11144C9",
        )
        for ((command, reply) in replies) {
            adapter.replies[command] = reply
            assertEquals(command, false, client.sendTyped(command).clear?.confirmed)
            adapter.replies[command] = "?"
            assertNull(command, client.sendTyped(command).clear)
        }
    }

    /** true: cleared, false: maybe, null: not. */
    private fun outcome(service: Int, reply: String): Boolean? = clearFromReply(service, reply)?.confirmed

    @Test
    fun readsTheReplyOnEveryBus() {
        val cleared = listOf(
            "7E80144", "7E8 01 44", "7E8 01 44 AA AA AA AA AA AA", // CAN, 11-bit
            "18DAF1100144", "18 DA F1 10 01 44 00 00 00 00 00 00", // 29-bit
            "17FE007B0144", "17 FE 00 7B 01 44 55 55 55 55 55 55", // 29-bit, the maker's own header
            "612F10144", // with an address after the header
            "486B10440D", "83 F1 11 44 C9", // J1850 or ISO 9141, KWP2000
            "44", // without headers
            "7E8037F0478\n7E80144", // after "response pending"
            "7E80144\n7E9037F0411", // one ECU did, another one didn't
        )
        for (reply in cleared) assertEquals(reply, true, outcome(0x04, reply))

        val refused = listOf(
            "7E8037F0422", "7E8 03 7F 04 22 44 44 44 44", "18DAF110037F0422", "486B107F04220D", "7F0422",
            "7E8037F0422\n7E9037F0411",
            "?", // the adapter's: the car never got it
        )
        for (reply in refused) assertNull(reply, outcome(0x04, reply))

        val unknown = listOf("", "NO DATA", "CAN ERROR", "7E8037F0478", "7E8037F0422\nBUFFER FULL", "7E803410C1A", "44A037F0478")
        for (reply in unknown) assertEquals(reply, false, outcome(0x04, reply))

        assertEquals(true, outcome(0x14, "7E90154"))
        // The reply address starts with 54, which isn't the positive answer.
        assertNull(outcome(0x14, "54A037F1422"))
        for (reply in listOf("17FE007B037F1422", "17FE0054037F1422AAAAAAAA", "612F1037F1422")) assertNull(reply, outcome(0x14, reply))
        // K-line, though its data could be a length.
        assertEquals(true, outcome(0x14, "82F1105401D8"))
    }
}
