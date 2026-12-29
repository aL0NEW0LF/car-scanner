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

    /** true: cleared, false: maybe, null: not. */
    private fun outcome(service: Int, reply: String): Boolean? = clearFromReply(service, reply)?.confirmed

    @Test
    fun readsTheReplyOnEveryBus() {
        val cleared = listOf(
            "7E80144", "7E8 01 44", "7E8 01 44 AA AA AA AA AA AA", // CAN, 11-bit
            "18DAF1100144", "18 DA F1 10 01 44 00 00 00 00 00 00", // 29-bit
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
    }
}
