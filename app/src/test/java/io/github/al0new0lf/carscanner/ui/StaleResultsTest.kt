package io.github.al0new0lf.carscanner.ui

import io.github.al0new0lf.carscanner.check.UsedCarCheck
import io.github.al0new0lf.carscanner.check.UsedCarReadings
import io.github.al0new0lf.carscanner.check.usedCarReportText
import io.github.al0new0lf.carscanner.ui.DtcActionsTest.FaultyAdapter
import io.github.al0new0lf.obd.ModuleAddress
import io.github.al0new0lf.obd.NegativeResponseException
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
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test
import java.time.LocalDateTime

/** Codes, a module scan and a used-car check read before the fault codes are cleared, then the clear. */
@OptIn(ExperimentalCoroutinesApi::class)
class StaleResultsTest {

    private lateinit var adapter: FaultyAdapter
    private lateinit var client: ObdClient

    /** As in CarScanner. */
    private var state = UiState()
    private val onClear: (TypedClear) -> Unit = { state = state.after(it) }

    private suspend fun ObdClient.clearFromTheCodesTab() = clearDiagnostics(onClear, onConnectionLost = {})

    private suspend fun ObdClient.clearFromTheConsole(command: String) = sendTyped(command, onConnectionLost = {}).clear?.let(onClear)

    private suspend fun TestScope.everythingRead() {
        adapter = FaultyAdapter(SimulatedElm327(DemoScenario.IBIZA_RUNNING, clock = { currentTime }))
        client = ObdClient(adapter, ObdOptions(allowWrites = true)).also { it.connect() }
        val dtc = client.readDiagnostics(message = null)
        val scan = client.scanModulesWithReport(listOf(ModuleAddress.ENGINE, ModuleAddress(0x7E1, 0x7E9)))
        assertEquals(2, scan.found.size)
        val check = UsedCarCheck(UsedCarReadings(dtc.report!!, dtc.readiness, modules = scan.found), LocalDateTime.of(2026, 12, 20, 15, 46))
        state = UiState(
            dtc = dtc,
            modules = ModulesState(checked = 2, total = 2, results = scan.found, unanswered = scan.unanswered),
            check = CheckState(result = check),
        )
    }

    private fun report() = usedCarReportText(state.check.result!!, "0.1.0", English)

    private val clearedAfter = "Fault codes were cleared after this check: it shows what the car reported before that."
    private val maybeClearedAfter = "Fault codes may have been cleared after this check: it may not show what the car reports now."

    @Test
    fun aClearFromTheCodesTabLeavesNothingOlderAsCurrent() = runTest {
        everythingRead()
        val before = report()
        assertTrue(before, before.startsWith("Used-car check, 2026-12-20 15:46\n\nResult: "))
        assertTrue(before, before.contains("P0301"))

        client.clearFromTheCodesTab()

        assertNull(state.dtc.report)
        assertNull("the clear itself says what became of them", state.dtc.message)
        assertNull(state.modules.results)
        assertEquals(
            "Fault codes were cleared, so the last scan is no longer shown. Scan again to see what the modules report now.",
            state.modules.message!!.inEnglish(),
        )
        // The check keeps what it found, but says that it is from before.
        assertEquals(clearedAfter, state.check.result!!.clearedAfter!!.inEnglish())
        assertEquals(before.replaceFirst("\n\n", "\n\n! $clearedAfter\n\n"), report())
    }

    @Test
    fun soDoesA04FromTheConsole() = runTest {
        everythingRead()
        client.clearFromTheConsole("04")

        assertNull(state.dtc.report)
        assertNull(state.modules.results)
        assertTrue(state.modules.message!!.inEnglish().startsWith("Fault codes were cleared from the Console, so the last scan"))
        assertEquals(clearedAfter, state.check.result!!.clearedAfter!!.inEnglish())
    }

    @Test
    fun soDoesAModulesClearFromTheConsole() = runTest {
        everythingRead()
        client.sendTyped("ATSH7E1", onConnectionLost = {})
        client.clearFromTheConsole("14FFFFFF")

        assertNull(state.modules.results)
        assertEquals(clearedAfter, state.check.result!!.clearedAfter!!.inEnglish())
    }

    @Test
    fun aClearWithoutConfirmationIsNotCalledOne() = runTest {
        everythingRead()
        adapter.replies["04"] = "CAN ERROR"
        client.clearFromTheCodesTab()

        assertNull(state.modules.results)
        assertEquals("Fault codes may have been cleared, so the last scan is no longer shown. Scan again to see.", state.modules.message!!.inEnglish())
        assertEquals(maybeClearedAfter, state.check.result!!.clearedAfter!!.inEnglish())
        assertTrue(report().contains("\n\n! $maybeClearedAfter\n\nResult: "))

        adapter.replies.clear()
        client.clearFromTheCodesTab()
        assertEquals("now confirmed", clearedAfter, state.check.result!!.clearedAfter!!.inEnglish())
        adapter.replies["04"] = "CAN ERROR"
        client.clearFromTheCodesTab()
        assertEquals("the one before still was", clearedAfter, state.check.result!!.clearedAfter!!.inEnglish())
    }

    @Test
    fun aRefusedClearLeavesEverything() = runTest {
        everythingRead()
        val before = state
        adapter.replies["04"] = "7E8037F0422"
        client.clearFromTheConsole("04")
        assertSame(before, state)
        try {
            client.clearFromTheCodesTab()
            fail("Refused")
        } catch (_: NegativeResponseException) {
        }
        assertSame(before, state)
    }

    /** Part of such a check is from before the clear and part from after: it is no evidence of either. */
    @Test
    fun aCheckRunningDuringAClearHasNoResult() = runTest {
        everythingRead()
        val finishing = state.check.copy(running = true)

        val cleared = finishing.after(TypedClear(0x04, confirmed = true, typed = false))
        assertNull(cleared.result)
        assertEquals(
            "Fault codes were cleared during the check, so its result isn't shown: part of it was from before. Check again.",
            cleared.message!!.inEnglish(),
        )
        val maybe = finishing.after(TypedClear(0x14, confirmed = false))
        assertNull(maybe.result)
        assertEquals(
            "Fault codes may have been cleared during the check, so its result isn't shown: part of it may be from before. Check again.",
            maybe.message!!.inEnglish(),
        )
        assertSame("none since it started", finishing, finishing.after(null))
    }

    @Test
    fun nothingIsSaidWhereNothingWasRead() {
        val clear = TypedClear(0x04, confirmed = true, typed = false)
        assertEquals(UiState(), UiState().after(clear))
        val busy = UiState(dtc = DtcState(loading = true), modules = ModulesState(scanning = true), check = CheckState(running = true))
        assertEquals(busy, busy.after(clear))
    }

    @Test
    fun theDistanceUnitCanStillChange() = runTest {
        everythingRead()
        client.clearFromTheCodesTab()
        val inMiles = state.check.result!!.copy(distanceUnit = DistanceUnit.Miles)
        assertNotNull(inMiles.clearedAfter)
        assertFalse(usedCarReportText(inMiles, "0.1.0", English) == report())
    }
}
