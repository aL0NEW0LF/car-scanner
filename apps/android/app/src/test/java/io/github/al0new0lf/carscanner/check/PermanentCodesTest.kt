package io.github.al0new0lf.carscanner.check

import io.github.al0new0lf.carscanner.ui.DtcActionsTest.FaultyAdapter
import io.github.al0new0lf.carscanner.ui.English
import io.github.al0new0lf.carscanner.ui.XmlStrings
import io.github.al0new0lf.carscanner.ui.inEnglish
import io.github.al0new0lf.obd.DtcStatus
import io.github.al0new0lf.obd.MissingAnswer
import io.github.al0new0lf.obd.ModuleAddress
import io.github.al0new0lf.obd.ModuleIdentification
import io.github.al0new0lf.obd.ModuleScanResult
import io.github.al0new0lf.obd.ObdClient
import io.github.al0new0lf.obd.Readiness
import io.github.al0new0lf.obd.TroubleCodes
import io.github.al0new0lf.obd.UdsTroubleCode
import io.github.al0new0lf.obd.simulator.DemoScenario
import io.github.al0new0lf.obd.simulator.SimulatedElm327
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.currentTime
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.time.LocalDateTime

/** A permanent code (service 0A) says that a fault was confirmed, not whether it has been repaired since. */
@OptIn(ExperimentalCoroutinesApi::class)
class PermanentCodesTest {

    /** Nothing wrong: light off, self-tests complete, codes not cleared recently. */
    private val ready = Readiness.parse(listOf(0x00, 0x07, 0x65, 0x00), warmUps = 200, kmSinceClear = 5000)

    private fun codes(
        stored: List<String> = emptyList(),
        pending: List<String> = emptyList(),
        permanent: List<String>? = null,
        missing: List<MissingAnswer> = emptyList(),
    ) = TroubleCodes(stored, pending, permanent, pendingKnown = true, missing = missing)

    private val storedMissing = listOf(MissingAnswer("7E9", 0x03, MissingAnswer.Reason.NoAnswer))

    private fun module(request: Int, name: String, vararg codes: Pair<String, Int>) = ModuleScanResult(
        ModuleAddress(request, request + 8),
        ModuleIdentification(name, null, null, null, null),
        codes.map { (code, status) -> UdsTroubleCode(code, 0x00, DtcStatus(status)) },
    )

    private fun check(codes: TroubleCodes, vararg modules: ModuleScanResult) =
        UsedCarCheck(UsedCarReadings(codes, ready, modules = modules.toList()), LocalDateTime.of(2026, 12, 30, 10, 0))

    /** What the check says about [code]: severity, title and detail of each finding that names it. */
    private fun UsedCarCheck.about(code: String): List<Triple<Severity, String, String>> =
        findings.map { Triple(it.severity, it.title.inEnglish(), it.detail.inEnglish()) }.filter { code in it.third }

    private fun UsedCarCheck.report(language: String? = null) =
        usedCarReportText(this, "0.1.0", language?.let(::XmlStrings) ?: English)

    private fun UsedCarCheck.single(code: String) = about(code).single { "fixed" in it.second }

    @Test
    fun aFaultThatMayBeRepairedIsWorthACloserLook() {
        val result = check(codes(permanent = listOf("P0301")))

        val (severity, title, detail) = result.single("P0301")
        assertEquals(Severity.Caution to "1 fault may not be fixed", severity to title)
        assertEquals(
            "Confirmed by the car earlier, but no longer among the stored codes, usually because they were cleared. " +
                "It may be repaired: the car hasn't confirmed yet that the fault is gone. Ask the seller, and check again " +
                "after a few days of driving. Only the car can erase this code, once its self-tests find the fault gone: " +
                "P0301 Cylinder 1 misfire detected",
            detail,
        )
        assertEquals(Verdict.WorthACloserLook, result.verdict)
        assertTrue(result.report(), "  Permanent: P0301 Cylinder 1 misfire detected\n" in result.report())
        assertEquals("2 faults may not be fixed", check(codes(permanent = listOf("P0301", "P0420"))).single("P0420").second)
    }

    /** The code may still be stored then, so nothing says that it was cleared. */
    @Test
    fun aClearIsNotSuggestedWithoutProof() {
        val unread = check(codes(permanent = listOf("P0301"), missing = storedMissing))
        val storedInModule = check(codes(permanent = listOf("P0301")), module(0x7E0, "ENGINE", "P0301" to 0x08))

        for (result in listOf(unread, storedInModule)) {
            val (severity, title, detail) = result.single("P0301")
            assertEquals(Severity.Caution to "1 fault may not be fixed", severity to title)
            assertFalse(detail, "cleared" in detail || "no longer" in detail)
            assertTrue(detail, detail.startsWith("Confirmed by the car, which hasn't confirmed yet that the fault is gone. It may be repaired or not."))
        }
        assertTrue(storedInModule.single("P0301").third.endsWith("(ENGINE: Not failing now, Stored)"))
    }

    @Test
    fun aFaultThatTheCarStillSeesIsAProblem() {
        val pending = check(codes(pending = listOf("P0301"), permanent = listOf("P0301", "P0420")))
        val failing = check(codes(permanent = listOf("P0301", "P0420")), module(0x7E0, "ENGINE", "P0301" to 0x01))
        val light = check(codes(permanent = listOf("P0301", "P0420")), module(0x7E0, "ENGINE", "P0301" to 0x80))

        for (result in listOf(pending, failing, light)) {
            val (severity, title, detail) = result.single("P0301")
            assertEquals(Severity.Problem to "1 fault probably isn't fixed", severity to title)
            assertTrue(detail, detail.startsWith("Confirmed by the car earlier, and still reported as pending or active."))
            assertFalse(detail, "P0420" in detail)
            assertEquals(Verdict.ProblemsFound, result.verdict)
            assertEquals(Severity.Caution to "1 fault may not be fixed", result.single("P0420").let { it.first to it.second })
        }
    }

    @Test
    fun aCodeThatIsStoredTooIsOnlyAStoredOne() {
        val result = check(codes(stored = listOf("P0301"), permanent = listOf("P0301")))
        assertEquals(listOf("1 stored fault code"), result.about("P0301").map { it.second })
    }

    /** From the car's replies, on 11-bit and 29-bit CAN. */
    @Test
    fun aRepairedCarWaitingForItsSelfTest() = runTest {
        for ((scenario, ecu) in listOf(DemoScenario.IBIZA_RUNNING to "7E8", DemoScenario.CAN_29_BIT to "18DAF110")) {
            val adapter = FaultyAdapter(SimulatedElm327(scenario, clock = { currentTime }))
            val client = ObdClient(adapter).also { it.connect() }
            adapter.replies["03"] = "${ecu}024300"
            adapter.replies["07"] = "${ecu}024700"
            adapter.replies["0A"] = "${ecu}044A010301"

            assertEquals("$scenario", Verdict.WorthACloserLook, check(client.readTroubleCodes()).verdict)
        }
    }

    @Test
    fun theWordsAreThereInEveryLanguage() {
        val gone = check(codes(permanent = listOf("P0301")))
        val unknown = check(codes(permanent = listOf("P0301"), missing = storedMissing))
        val back = check(codes(pending = listOf("P0301"), permanent = listOf("P0301")))

        assertTrue(gone.report("fr"), "! 1 défaut n’est peut-être pas réparé\n" in gone.report("fr"))
        assertTrue(back.report("fr"), "✕ 1 défaut n’est probablement pas réparé\n" in back.report("fr"))
        assertTrue(gone.report("ar"), "! عطل واحد ربما لم يُصلَح\n" in gone.report("ar"))
        for (language in listOf("fr", "ar")) {
            for (result in listOf(gone, unknown, back)) assertFalse(result.report(language), "%" in result.report(language))
        }
    }
}
