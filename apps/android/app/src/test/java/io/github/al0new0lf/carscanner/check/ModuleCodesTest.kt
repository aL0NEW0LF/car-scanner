package io.github.al0new0lf.carscanner.check

import io.github.al0new0lf.carscanner.ui.DtcActionsTest.FaultyAdapter
import io.github.al0new0lf.carscanner.ui.English
import io.github.al0new0lf.carscanner.ui.XmlStrings
import io.github.al0new0lf.carscanner.ui.engineAddress
import io.github.al0new0lf.carscanner.ui.inEnglish
import io.github.al0new0lf.obd.AdapterErrorException
import io.github.al0new0lf.obd.DtcStatus
import io.github.al0new0lf.obd.ModuleAddress
import io.github.al0new0lf.obd.ModuleIdentification
import io.github.al0new0lf.obd.ModuleScanResult
import io.github.al0new0lf.obd.NegativeResponseException
import io.github.al0new0lf.obd.NoDataException
import io.github.al0new0lf.obd.ObdClient
import io.github.al0new0lf.obd.ObdException
import io.github.al0new0lf.obd.ObdTimeoutException
import io.github.al0new0lf.obd.Readiness
import io.github.al0new0lf.obd.TroubleCodes
import io.github.al0new0lf.obd.UdsTroubleCode
import io.github.al0new0lf.obd.UnansweredModule
import io.github.al0new0lf.obd.scanModules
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

/** The used-car check when the OBD requests and the module scan list some of the same codes, or not. */
@OptIn(ExperimentalCoroutinesApi::class)
class ModuleCodesTest {

    private val noCodes = TroubleCodes(stored = emptyList(), pending = emptyList(), permanent = null)

    /** Nothing wrong: light off, self-tests complete, codes not cleared recently. */
    private val ready = Readiness.parse(listOf(0x00, 0x07, 0x65, 0x00), warmUps = 200, kmSinceClear = 5000)

    private fun code(code: String, status: Int, failureType: Int = 0x00) = UdsTroubleCode(code, failureType, DtcStatus(status))

    private fun module(request: Int, name: String?, vararg codes: UdsTroubleCode) = ModuleScanResult(
        ModuleAddress(request, request + 8),
        name?.let { ModuleIdentification(it, null, null, null, null) },
        codes.toList(),
    )

    private val cleanGearbox = module(0x7E1, "GEARBOX")

    private fun check(codes: TroubleCodes, vararg modules: ModuleScanResult, engine: ModuleAddress = ModuleAddress.ENGINE) =
        UsedCarCheck(UsedCarReadings(codes, ready, modules = modules.toList(), engine = engine), LocalDateTime.of(2026, 12, 29, 10, 0))

    private fun UsedCarCheck.titles() = findings.map { it.title.inEnglish() }

    private fun UsedCarCheck.finding(title: String): Finding =
        findings.singleOrNull { it.title.inEnglish() == title } ?: throw AssertionError("Not one \"$title\" in ${titles()}")

    private fun UsedCarCheck.report() = usedCarReportText(this, "0.1.0", English)

    private fun String.count(part: String) = split(part).size - 1

    @Test
    fun anEngineCodeThatOnlyTheModuleScanFindsIsAProblem() {
        val result = check(noCodes, module(0x7E0, "ENGINE", code("P0234", 0x89, failureType = 0x13)), cleanGearbox)

        assertEquals(Verdict.ProblemsFound, result.verdict)
        val finding = result.finding("ENGINE: 1 fault code")
        assertEquals(Severity.Problem, finding.severity)
        assertTrue(finding.detail.inEnglish(), finding.detail.inEnglish().endsWith("(Failure type 13, Failing now, Stored, Warning light)"))
        val report = result.report()
        assertTrue(report, report.contains("\nModules\n  ENGINE (7E0/7E8): P0234"))
        assertTrue(report, report.contains("  GEARBOX (7E1/7E9): no fault codes\n"))
    }

    @Test
    fun anOlderOneIsWorthACloserLook() {
        val result = check(noCodes, module(0x7E0, null, code("P0234", 0x28)))

        assertEquals(Verdict.WorthACloserLook, result.verdict)
        assertEquals(Severity.Caution, result.finding("Module at 7E0/7E8: 1 fault code").severity)
        result.finding("No other module answered")
    }

    @Test
    fun soIsOneAtA29BitAddress() {
        val address = ModuleAddress.normalFixed(0x0E)
        val result = check(noCodes, module(0x7E0, "ENGINE", code("P0234", 0x89)).copy(address = address), engine = address)

        assertEquals(Verdict.ProblemsFound, result.verdict)
        result.finding("ENGINE: 1 fault code")
    }

    @Test
    fun aCodeInBothListsIsShownOnceWithItsModule() {
        val codes = TroubleCodes(stored = listOf("P0730"), pending = emptyList(), permanent = null)
        // The scan also knows what kind of failure it is.
        val result = check(codes, module(0x7E0, "ENGINE"), module(0x7E1, "GEARBOX", code("P0730", 0x09, failureType = 0x64)))

        assertEquals("P0730 Incorrect gear ratio (GEARBOX: Failing now, Stored)", result.finding("1 stored fault code").detail.inEnglish())
        assertTrue("${result.titles()}", result.titles().none { "GEARBOX" in it || "module" in it })
        val report = result.report()
        assertTrue(report, report.contains("  GEARBOX (7E1/7E9): already listed above: P0730\n"))
        assertEquals("in the finding and the list of codes", 2, report.count("P0730 Incorrect gear ratio"))
    }

    @Test
    fun onlyWhatOBDDidNotListIsCountedForTheModule() {
        val codes = TroubleCodes(stored = listOf("P0730"), pending = emptyList(), permanent = null)
        val result = check(codes, module(0x7E1, "GEARBOX", code("P0730", 0x08), code("P0741", 0x08)))

        val finding = result.finding("GEARBOX: 1 more fault code")
        assertTrue(finding.detail.inEnglish(), finding.detail.inEnglish().startsWith("P0741"))
        assertFalse(finding.detail.inEnglish().contains("P0730"))
        val line = result.report().lines().single { it.startsWith("  GEARBOX (7E1/7E9): ") }
        assertTrue(line, line.contains("P0741") && line.endsWith("; already listed above: P0730"))
    }

    /** What the scan says about a pending code still counts: before, it was a finding of the module. */
    @Test
    fun aPendingCodeThatIsFailingNowIsAProblem() {
        val pending = TroubleCodes(stored = emptyList(), pending = listOf("P0720"), permanent = null)
        for ((status, severity) in listOf(0x24 to Severity.Caution, 0x05 to Severity.Problem, 0x84 to Severity.Problem)) {
            for (request in listOf(0x7E0, 0x7E1)) {
                val result = check(pending, module(request, "COMPUTER", code("P0720", status)))
                assertEquals("$status", severity, result.finding("1 pending fault code").severity)
                assertEquals("$status", if (severity == Severity.Problem) Verdict.ProblemsFound else Verdict.WorthACloserLook, result.verdict)
            }
        }
        // Twice in the module, with two kinds of failure: the one failing now counts.
        val twice = check(pending, module(0x7E1, "GEARBOX", code("P0720", 0x24, 0x11), code("P0720", 0x05, 0x13)))
        assertEquals(Severity.Problem, twice.finding("1 pending fault code").severity)
        assertTrue(twice.finding("1 pending fault code").detail.inEnglish().endsWith("(GEARBOX: Failing now, Pending)"))
    }

    @Test
    fun aPermanentCodeIsShownWithItsModuleToo() {
        val permanent = TroubleCodes(stored = emptyList(), pending = emptyList(), permanent = listOf("P0301"))
        val result = check(permanent, module(0x7E0, "ENGINE", code("P0301", 0x08)))

        assertTrue(result.finding("1 fault may not be fixed").detail.inEnglish().endsWith("P0301 Cylinder 1 misfire detected (ENGINE: Not failing now, Stored)"))
        assertTrue("${result.titles()}", result.titles().none { it.startsWith("ENGINE") })
    }

    /** Not OBD codes: the ABS and the body module each lost the engine, and each says so. */
    @Test
    fun theSameCodeInTwoOtherModulesIsTwoFindings() {
        val result = check(noCodes, module(0x760, "ABS ESP", code("U0100", 0x08)), module(0x750, "BODY", code("U0100", 0x09)))

        assertEquals(Severity.Caution, result.finding("ABS ESP: 1 fault code").severity)
        assertEquals(Severity.Problem, result.finding("BODY: 1 fault code").severity)

        val withObd = check(noCodes.copy(stored = listOf("U0100")), *result.readings.modules!!.toTypedArray())
        val detail = withObd.finding("1 stored fault code").detail.inEnglish()
        assertTrue(detail, detail.endsWith("(ABS ESP: Not failing now, Stored; BODY: Failing now, Stored)"))
    }

    /** Pending codes that OBD couldn't list, but the scan could. */
    @Test
    fun aCodeMissingFromAnUnreadListIsFound() {
        val result = check(noCodes.copy(pendingKnown = false), module(0x7E1, "GEARBOX", code("P0720", 0x24)))

        assertEquals(Verdict.WorthACloserLook, result.verdict)
        result.finding("GEARBOX: 1 fault code")
        result.finding("Pending fault codes couldn't be read")
    }

    @Test
    fun anEngineThatOnlyKnowsTheObdRequestsIsNotIncomplete() {
        val result = check(noCodes, module(0x7E0, "ENGINE").copy(faultCodes = null), cleanGearbox)

        assertEquals(Verdict.NothingReported, result.verdict)
        assertFalse(result.report(), result.report().contains("ENGINE"))
    }

    /** The scan has asked twice, and the same adapter will stop waiting again. */
    @Test
    fun anAnswerThatNeverCameIsNotWorthAnotherCheck() {
        val error = AdapterErrorException("1902AF", "7E8037F1978AAAAAAAA")
        val lost = check(noCodes, module(0x7E0, "SIMOS11.1").copy(faultCodes = null, faultCodesError = error), cleanGearbox)

        assertEquals(Verdict.Incomplete, lost.verdict)
        val detail = lost.finding("The engine's full list of fault codes couldn't be read").detail.inEnglish()
        assertFalse(detail, detail.contains("Run the check again") || detail.contains("7F"))
        assertTrue(detail, detail.contains("another adapter may"))
    }

    /** Only what may have hidden codes: an engine that doesn't know the service, or ignores it, is an ordinary one. */
    @Test
    fun anEngineWhoseListOfCodesWasLostIsIncomplete() {
        fun result(error: ObdException) =
            check(noCodes, module(0x7E0, "ENGINE").copy(faultCodes = null, faultCodesError = error), cleanGearbox)

        val title = "The engine's full list of fault codes couldn't be read"
        val reasons = mapOf(
            ObdTimeoutException("1902FF") to "the adapter didn't finish its reply",
            AdapterErrorException("1902FF", "CAN ERROR") to "the adapter replied \"CAN ERROR\"",
            NegativeResponseException(0x19, 0x21) to "busy",
        )
        for ((error, reason) in reasons) {
            val lost = result(error)
            assertEquals(Verdict.Incomplete, lost.verdict)
            assertEquals(title, lost.findings.first().title.inEnglish())
            val detail = lost.finding(title).detail.inEnglish()
            assertTrue(detail, detail.contains("asking the engine for them failed: ") && detail.contains(reason))
            assertTrue(lost.report(), lost.report().contains("  ENGINE (7E0/7E8): fault codes not read\n"))
            for (language in listOf("fr", "ar")) assertFalse(usedCarReportText(lost, "0.1.0", XmlStrings(language)).contains("%"))
        }
        for (error in listOf(NoDataException("1902FF"), NegativeResponseException(0x19, 0x11), NegativeResponseException(0x19, 0x7F))) {
            val ordinary = result(error)
            assertEquals("$error", Verdict.NothingReported, ordinary.verdict)
            assertFalse(ordinary.report(), ordinary.report().contains("ENGINE"))
        }
    }

    /** From the adapter's reply to the verdict, and that the healthy demo cars have nothing unread. */
    @Test
    fun aCutReplyFromTheEngineReachesTheVerdict() = runTest {
        for (scenario in listOf(DemoScenario.IBIZA_RUNNING, DemoScenario.GEARBOX_FAULT, DemoScenario.CAN_29_BIT)) {
            val adapter = FaultyAdapter(SimulatedElm327(scenario, clock = { currentTime }))
            val client = ObdClient(adapter).also { it.connect() }
            val engine = engineAddress(client.obdModules)
            suspend fun scanned() = check(noCodes, client.scanModules(listOf(engine)).single(), engine = engine)

            assertTrue("$scenario", scanned().findings.none { it.incomplete })
            // Three codes were on their way, whatever the status mask in the request.
            val start = if (scenario == DemoScenario.CAN_29_BIT) "18DAF110" else "7E8"
            for (request in listOf("1902FF", "1902AF")) adapter.replies[request] = "${start}100F5902FF023400"
            assertEquals("$scenario", Verdict.Incomplete, scanned().verdict)
        }
    }

    /** The adapter's fault, not the engine's: nobody knows whether the scan would have found more. */
    @Test
    fun anEngineThatTheAdapterFailedToScanIsIncomplete() {
        val engine = UnansweredModule(ModuleAddress.ENGINE, listOf(ObdTimeoutException("3E00")))
        val result = UsedCarCheck(
            UsedCarReadings(noCodes, ready, modules = listOf(cleanGearbox), uncheckedModules = listOf(engine)),
            LocalDateTime.of(2026, 12, 29, 10, 0),
        )

        assertEquals(Verdict.Incomplete, result.verdict)
        assertTrue(result.finding("Some addresses couldn't be checked").detail.inEnglish().contains("at 7E0/7E8."))
    }

    @Test
    fun theWordsAreThereInEveryLanguage() {
        val codes = TroubleCodes(stored = listOf("P0730"), pending = emptyList(), permanent = null)
        val result = check(codes, module(0x7E1, "GEARBOX", code("P0730", 0x08), code("P0741", 0x08)))

        val french = usedCarReportText(result, "0.1.0", XmlStrings("fr"))
        assertTrue(french, french.contains("GEARBOX\u00A0: 1 autre code défaut\n"))
        assertTrue(french, french.contains("déjà indiqués ci-dessus\u00A0: P0730\n"))
        val arabic = usedCarReportText(result, "0.1.0", XmlStrings("ar"))
        assertTrue(arabic, arabic.contains("GEARBOX: رمز عطل آخر\n"))
        assertTrue(arabic, arabic.contains("مذكورة أعلاه: P0730\n"))
        for (text in listOf(french, arabic)) assertFalse(text, text.contains("%"))
    }
}
