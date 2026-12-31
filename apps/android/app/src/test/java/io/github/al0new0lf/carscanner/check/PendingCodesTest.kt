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

/** Cars also list codes that they have confirmed among the pending ones (service 07). */
@OptIn(ExperimentalCoroutinesApi::class)
class PendingCodesTest {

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

    private val seenOnce = "Seen once, not confirmed yet"

    @Test
    fun aStoredCodeIsNotAlsoCalledUnconfirmed() {
        val result = check(codes(stored = listOf("P0301"), pending = listOf("P0301")))

        assertEquals(listOf("1 stored fault code"), result.about("P0301").map { it.second })
        assertEquals(Verdict.ProblemsFound, result.verdict)
        assertFalse(result.report(), seenOnce in result.report())
        // The lists are what the car says.
        assertTrue(result.report(), "  Stored: P0301 Cylinder 1 misfire detected\n  Pending: P0301 Cylinder 1 misfire detected\n" in result.report())
    }

    @Test
    fun onlyTheOthersAreCounted() {
        val result = check(codes(stored = listOf("P0301"), pending = listOf("P0301", "P0420")))

        val (severity, title, detail) = result.about("P0420").single()
        assertEquals(Severity.Caution to "1 pending fault code", severity to title)
        assertTrue(detail, detail.startsWith(seenOnce))
        assertFalse(detail, "P0301" in detail)
    }

    /** Only a fault that the car had confirmed gets a permanent code, which is a finding of its own. */
    @Test
    fun aPermanentCodeIsNotCalledUnconfirmed() {
        val result = check(codes(pending = listOf("P0301"), permanent = listOf("P0301")))

        assertEquals(1, result.about("P0301").size)
        assertEquals(Verdict.ProblemsFound, result.verdict)
        assertFalse(result.report(), seenOnce in result.report())
    }

    @Test
    fun aCodeThatTheModuleScanSaysIsConfirmedIsNot() {
        for (request in listOf(0x7E0, 0x7E1)) {
            val result = check(codes(pending = listOf("P0720", "P0420")), module(request, "COMPUTER", "P0720" to 0x2C, "P0420" to 0x24))

            val (severity, title, detail) = result.about("P0720").single()
            assertEquals(Severity.Problem to "1 confirmed fault code", severity to title)
            assertTrue(detail, detail.startsWith("Listed as pending, but already confirmed by one of the car's computers: P0720"))
            assertTrue(detail, detail.endsWith("(COMPUTER: Not failing now, Stored, Pending)"))
            assertEquals("1 pending fault code", result.about("P0420").single().second)
        }
    }

    @Test
    fun withoutAllTheStoredCodesNobodyKnows() {
        val result = check(codes(stored = listOf("P0301"), pending = listOf("P0301", "P0420"), missing = storedMissing))

        val (severity, title, detail) = result.about("P0420").single()
        assertEquals(Severity.Caution to "1 pending fault code", severity to title)
        assertTrue(detail, "it may already be confirmed, as not all the stored codes could be read: P0420" in detail)
        assertFalse(result.report(), seenOnce in result.report())
        assertEquals(listOf("1 stored fault code"), result.about("P0301").map { it.second })

        // Another list that is incomplete says nothing about it.
        val permanentMissing = listOf(MissingAnswer("7E9", 0x0A, MissingAnswer.Reason.NoAnswer))
        assertTrue(check(codes(pending = listOf("P0420"), missing = permanentMissing)).about("P0420").single().third.startsWith(seenOnce))
    }

    /** From the car's replies, on 11-bit and 29-bit CAN. */
    @Test
    fun aCarThatListsItsStoredCodeTwice() = runTest {
        for ((scenario, ecu) in listOf(DemoScenario.IBIZA_RUNNING to "7E8", DemoScenario.CAN_29_BIT to "18DAF110")) {
            val adapter = FaultyAdapter(SimulatedElm327(scenario, clock = { currentTime }))
            val client = ObdClient(adapter).also { it.connect() }
            adapter.replies["03"] = "${ecu}0443010301"
            adapter.replies["07"] = "${ecu}0447010301"
            val read = client.readTroubleCodes()

            assertEquals(listOf("P0301"), read.pending)
            assertEquals("$scenario", listOf("1 stored fault code"), check(read).about("P0301").map { it.second })
        }
    }

    @Test
    fun theWordsAreThereInEveryLanguage() {
        val confirmed = check(codes(pending = listOf("P0720")), module(0x7E1, "GEARBOX", "P0720" to 0x2C))
        val unknown = check(codes(pending = listOf("P0720"), missing = storedMissing))

        assertTrue(confirmed.report("fr"), "✕ 1 code défaut confirmé\n" in confirmed.report("fr"))
        assertTrue(confirmed.report("ar"), "✕ رمز عطل مؤكَّد واحد\n" in confirmed.report("ar"))
        for (language in listOf("fr", "ar")) {
            for (result in listOf(confirmed, unknown)) assertFalse(result.report(language), "%" in result.report(language))
        }
    }
}
