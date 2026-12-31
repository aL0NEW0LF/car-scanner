package io.github.al0new0lf.carscanner.ui

import io.github.al0new0lf.carscanner.check.Severity
import io.github.al0new0lf.carscanner.check.UsedCarCheck
import io.github.al0new0lf.carscanner.check.UsedCarReadings
import io.github.al0new0lf.carscanner.check.Verdict
import io.github.al0new0lf.carscanner.check.usedCarReportText
import io.github.al0new0lf.carscanner.ui.DtcActionsTest.FaultyAdapter
import io.github.al0new0lf.carscanner.ui.screens.readinessVerdict
import io.github.al0new0lf.obd.MissingAnswer
import io.github.al0new0lf.obd.ModuleAddress
import io.github.al0new0lf.obd.ModuleScanResult
import io.github.al0new0lf.obd.ObdClient
import io.github.al0new0lf.obd.ObdException
import io.github.al0new0lf.obd.ObdOptions
import io.github.al0new0lf.obd.Readiness
import io.github.al0new0lf.obd.TroubleCodes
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
import org.junit.Assert.assertTrue
import org.junit.Test
import java.time.LocalDateTime
import kotlin.random.Random

/** A car with two computers, the engine (7E8) and the gearbox (7E9), when the answer of one is missing. */
@OptIn(ExperimentalCoroutinesApi::class)
class MissingAnswersTest {

    private lateinit var adapter: FaultyAdapter
    private var connectionsLost = 0

    private suspend fun TestScope.connected(scenario: DemoScenario = DemoScenario.GEARBOX_FAULT): ObdClient {
        adapter = FaultyAdapter(SimulatedElm327(scenario, Random(1), clock = { currentTime }))
        return ObdClient(adapter, ObdOptions(allowWrites = true)).also { it.connect() }
    }

    private val ready = Readiness.parse(listOf(0x00, 0x07, 0x65, 0x00), warmUps = 200, kmSinceClear = 5000)

    private fun check(codes: TroubleCodes, readiness: Readiness? = ready) = UsedCarCheck(
        UsedCarReadings(codes, readiness, modules = listOf(ModuleScanResult(ModuleAddress(0x760, 0x768), null, emptyList()))),
        LocalDateTime.of(2026, 12, 29, 10, 0),
    )

    private fun UsedCarCheck.report() = usedCarReportText(this, "x", English)

    /** The note and, if it is shown, the list, as on the Codes tab. */
    private fun DtcState.stored() = codeListText(report!!.stored, STORED_CODES, report.missing, unknown = null)

    @Test
    fun theDemoCarsLackNothing() = runTest {
        for (scenario in DemoScenario.entries - DemoScenario.IGNITION_OFF) {
            val client = connected(scenario)
            val state = client.readDiagnostics(message = null)
            assertEquals("$scenario", emptyList<MissingAnswer>(), state.report!!.missing + state.readiness!!.missing + state.freezeFrame!!.missing)
            assertTrue(state.stored().run { showList && note == null })
            assertEquals("Fault codes cleared. The readiness monitors are reset too.", client.clearDiagnostics({}, {}).message!!.inEnglish())
        }
    }

    @Test
    fun aLostListOfStoredCodesIsNotNoCodes() = runTest {
        val client = connected()
        adapter.replies["03"] = "7E8024300"
        adapter.replies["07"] = "7E8024700\r7E9024700"
        val state = client.readDiagnostics(message = null)

        assertFalse(state.stored().showList)
        assertEquals(
            "Stored codes: they couldn't all be read, so there may be some (computer 7E9 didn't answer). " +
                "Leave the ignition ON and tap Read again.",
            state.stored().note!!.inEnglish(),
        )
        val check = check(state.report!!)
        assertEquals(Verdict.Incomplete, check.verdict)
        val finding = check.findings.first()
        assertEquals("Not all stored fault codes could be read", finding.title.inEnglish())
        assertEquals("There may be some that aren't shown here: computer 7E9 didn't answer.", finding.detail.inEnglish())
        assertTrue(check.report(), "Stored: not read" in check.report())
    }

    /** After a clear, they are what is left: without a word about it, the clear would look as if it had failed. */
    @Test
    fun aPermanentCodeSaysThatClearingDoesNotEraseIt() = runTest {
        val client = connected(DemoScenario.IBIZA_RUNNING)
        adapter.replies["0A"] = "7E8044A010420"
        val report = client.clearDiagnostics({}, {}).report!!
        assertEquals(emptyList<String>(), report.stored)
        assertEquals(listOf("P0420"), report.permanent)

        fun permanent(codes: List<String>?, missing: List<MissingAnswer> = emptyList()) = codeListText(codes, PERMANENT_CODES, missing, null)
        val note = "Clearing the codes doesn't erase a permanent one. The car erases it by itself once its self-tests find " +
            "the fault gone, often after a few days of driving."
        val shown = permanent(report.permanent)
        assertTrue(shown.showList)
        assertEquals(note, shown.note!!.inEnglish())

        val lost = listOf(MissingAnswer("7E9", PERMANENT_CODES, MissingAnswer.Reason.NoAnswer))
        assertEquals("There may be more codes: computer 7E9 didn't answer. $note", permanent(report.permanent, lost).note!!.inEnglish())
        assertNull(permanent(emptyList()).note)
    }

    @Test
    fun codesThatCameAreShownWithWhatIsMissing() = runTest {
        val client = connected()
        adapter.replies["03"] = "7E8037F0322\r7E90443010730"
        adapter.replies["0101"] = "7E906410181040000"
        val state = client.readDiagnostics(message = null)

        assertTrue(state.stored().showList)
        assertEquals(
            "There may be more codes: computer 7E8 refused: ${refused("03")}.",
            state.stored().note!!.inEnglish(),
        )
        val check = check(state.report!!, state.readiness)
        assertEquals(Verdict.ProblemsFound, check.verdict)
        assertTrue(check.report(), "Stored: P0730 Incorrect gear ratio (there may be more)" in check.report())
    }

    private fun refused(service: String) = "conditions not correct (service $service, code 22)"

    @Test
    fun theLightAndTheSelfTestsNeedEveryAnswer() = runTest {
        val client = connected()
        adapter.replies["0101"] = "7E906410100040000"
        val readiness = client.readReadiness()!!

        val verdict = readinessVerdict(readiness)
        assertEquals("! Not known for the whole car", "${verdict.symbol} ${verdict.headline.inEnglish()}")
        assertEquals(
            "The check-engine light may be on and self-tests may be incomplete: computer 7E8 didn't answer. " +
                "Leave the ignition ON and tap Read again.",
            verdict.detail.inEnglish(),
        )
        val check = check(TroubleCodes(emptyList(), emptyList(), emptyList()), readiness)
        assertEquals(Verdict.Incomplete, check.verdict)
        assertTrue(check.findings.none { it.severity == Severity.Good && "self-test" in it.title.inEnglish() })
        assertTrue(check.report(), "! The light and the self-tests aren't known for the whole car" in check.report())

        // A light that one of them asks for is on, whatever the other says.
        adapter.replies["0101"] = "7E906410181040000"
        assertEquals("✕", readinessVerdict(client.readReadiness()!!).symbol)
    }

    @Test
    fun aStatusThatNobodyGaveIsToldFromOneTheCarDoesNotHave() = runTest {
        val client = connected(DemoScenario.IBIZA_RUNNING)
        for (reply in listOf("NO DATA", "CAN ERROR", "7E8037F0122", "7E80241")) {
            adapter.replies["0101"] = reply
            val state = client.readDiagnostics(message = null)
            assertNotNull(reply, state.report)
            assertNull(reply, state.readiness)
            assertTrue(reply, state.statusReported)
        }

        // Only 0C and 0D, on a connection of its own.
        adapter.replies["0100"] = "7E806410000180000"
        val without = ObdClient(adapter, ObdOptions(allowWrites = true)).also { it.connect() }
        adapter.replies["0101"] = "NO DATA"
        val state = without.readDiagnostics(message = null)
        assertNull(state.readiness)
        assertFalse(state.statusReported)
    }

    @Test
    fun pendingAndPermanentCodesCanBeMissingToo() = runTest {
        val client = connected(DemoScenario.IBIZA_RUNNING)
        client.clearTroubleCodes()
        adapter.replies["0A"] = "CAN ERROR"
        val permanent = check(client.readTroubleCodes())
        assertEquals(Verdict.Incomplete, permanent.verdict)
        assertEquals("Not all permanent fault codes could be read", permanent.findings.first().title.inEnglish())

        // An older car, which doesn't have them.
        adapter.replies["0A"] = "NO DATA"
        assertEquals(Verdict.NothingReported, check(client.readTroubleCodes()).verdict)

        adapter.replies["07"] = "7E8037F0722"
        val pending = check(client.readTroubleCodes())
        assertEquals(Verdict.Incomplete, pending.verdict)
        assertEquals(
            listOf("Not all pending fault codes could be read"),
            pending.findings.filter { it.incomplete }.map { it.title.inEnglish() },
        )
    }

    /** The gearbox counts a code, but its answer to 0100 got lost, and so does its list. */
    @Test
    fun aCountWithoutItsCodeIsNoticed() = runTest {
        val client = connected(DemoScenario.IBIZA_RUNNING)
        adapter.replies["0101"] = "7E806410100076500\r7E906410101000000"
        adapter.replies["03"] = "7E8024300"
        adapter.replies["07"] = "7E8024700"
        assertEquals(Verdict.Incomplete, check(client.readTroubleCodes(), client.readReadiness()).verdict)
    }

    private suspend fun clear(client: ObdClient, clears: MutableList<TypedClear> = mutableListOf()) =
        client.clearDiagnostics(onClear = { clears += it }, onConnectionLost = { connectionsLost++ })

    @Test
    fun aPartialClearSaysWhoDidNotConfirmIt() = runTest {
        val client = connected()
        adapter.replies["04"] = "7E80144\r7E9037F0422"
        val clears = mutableListOf<TypedClear>()
        val state = clear(client, clears)

        assertEquals(
            "Fault codes cleared, but not all of the car's computers confirmed it: computer 7E9 refused: ${refused("04")}. " +
                "Below is what the car reports now.",
            state.message!!.inEnglish(),
        )
        assertEquals(listOf("P0730"), state.report!!.stored)
        assertTrue(clears.single().confirmed)

        adapter.replies["04"] = "7E80144"
        assertTrue(clear(client).message!!.inEnglish().contains("confirmed it: computer 7E9 didn't answer."))

        adapter.replies["03"] = "CAN ERROR"
        assertTrue(clear(client).message!!.inEnglish().endsWith("They couldn't be read again. Leave the ignition ON and tap Read."))
        adapter.dropsAt = "03"
        assertTrue(clear(client).message!!.inEnglish().endsWith("tap Read once the app has reconnected."))
        assertEquals(1, connectionsLost)
    }

    /** The engine refused, the gearbox's answer got lost: its codes may be gone, so the old ones aren't shown. */
    @Test
    fun aRefusalOfOneIsNotTheCars() = runTest {
        val client = connected()
        adapter.replies["04"] = "7E8037F0422"
        val clears = mutableListOf<TypedClear>()
        val state = clear(client, clears)
        assertFalse(clears.single().confirmed)
        assertEquals(
            "The car didn't confirm that the codes were cleared: computer 7E8 refused: ${refused("04")}; computer 7E9 didn't answer. " +
                "Below is what it reports now.",
            state.message!!.inEnglish(),
        )

        adapter.replies["04"] = "7E8037F0422\r7E9037F0422"
        assertTrue(runCatching { clear(client, clears) }.exceptionOrNull() is ObdException)
        assertEquals(1, clears.size)
    }

    @Test
    fun aClearTypedOnTheConsoleNeedsEveryConfirmation() = runTest {
        val client = connected()
        val codes = client.readDiagnostics(message = null)
        suspend fun typed(reply: String): TypedClear? {
            adapter.replies["04"] = reply
            return client.sendTyped("04", onConnectionLost = { }).clear
        }

        for (reply in listOf("7E80144\r7E9037F0422", "7E80144")) {
            val clear = typed(reply)
            assertNotNull(clear)
            assertTrue(clear!!.confirmed && !clear.everywhere)
            val after = codes.after(clear)
            assertNull(after.report)
            assertEquals(
                "Fault codes were cleared from the Console, but not all of the car's computers confirmed it. Those read before are " +
                    "no longer shown. Leave the ignition ON and tap Read to see what is left.",
                after.message!!.inEnglish(),
            )
        }
        assertTrue(typed("7E80144\r7E90144")!!.everywhere)
        assertEquals("one may have done it", false, typed("7E8037F0422")?.confirmed)
        assertNull(typed("7E8037F0422\r7E9037F0422"))
    }

    @Test
    fun aClearIsMatchedToEachEcuOnEveryBus() {
        assertTrue(clearFromReply(0x04, "18DAF1100144\n18DAF1180144", listOf("18DAF110", "18DAF118"))!!.everywhere)
        assertFalse(clearFromReply(0x04, "18DAF1100144", listOf("18DAF110", "18DAF118"))!!.everywhere)
        assertTrue(clearFromReply(0x04, "81F11044C6\n81F11844CE", listOf("10", "18"))!!.everywhere)
        assertFalse(clearFromReply(0x04, "81F11044C6", listOf("10", "18"))!!.everywhere)
        // Only meant for one module.
        assertTrue(clearFromReply(0x14, "7E90154", listOf("7E8", "7E9"))!!.everywhere)
    }
}
