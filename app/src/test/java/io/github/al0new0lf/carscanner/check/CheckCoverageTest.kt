package io.github.al0new0lf.carscanner.check

import io.github.al0new0lf.carscanner.ui.English
import io.github.al0new0lf.carscanner.ui.ModulesState
import io.github.al0new0lf.carscanner.ui.XmlStrings
import io.github.al0new0lf.carscanner.ui.inEnglish
import io.github.al0new0lf.carscanner.ui.moduleCandidates
import io.github.al0new0lf.obd.ModuleAddress
import io.github.al0new0lf.obd.ModuleIdentification
import io.github.al0new0lf.obd.ModuleScanResult
import io.github.al0new0lf.obd.ObdClient
import io.github.al0new0lf.obd.ObdTimeoutException
import io.github.al0new0lf.obd.Readiness
import io.github.al0new0lf.obd.TroubleCodes
import io.github.al0new0lf.obd.UnansweredModule
import io.github.al0new0lf.obd.scanModulesWithReport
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

/** What the used-car check says about the modules that it didn't ask, usually the ABS and the airbag. */
@OptIn(ExperimentalCoroutinesApi::class)
class CheckCoverageTest {

    private val abs = ModuleAddress(0x760, 0x768)
    private val airbag = ModuleAddress(0x770, 0x778)

    private fun module(address: ModuleAddress, name: String?) =
        ModuleScanResult(address, name?.let { ModuleIdentification(it, null, null, null, null) }, emptyList())

    private val gearbox = module(ModuleAddress(0x7E1, 0x7E9), "GEARBOX")

    /** Nothing wrong in what was read. */
    private val clean = UsedCarReadings(
        TroubleCodes(stored = emptyList(), pending = emptyList(), permanent = null),
        Readiness.parse(listOf(0x00, 0x07, 0x65, 0x00), warmUps = 200, kmSinceClear = 5000),
        modules = listOf(gearbox),
    )

    private fun check(readings: UsedCarReadings) = UsedCarCheck(readings, LocalDateTime.of(2026, 12, 29, 10, 0))

    private fun UsedCarCheck.detailOf(title: String): String =
        findings.singleOrNull { it.title.inEnglish() == title }?.detail?.inEnglish()
            ?: throw AssertionError("Not one \"$title\" in ${findings.map { it.title.inEnglish() }}")

    private val notChecked = "The ABS and airbag probably weren't checked"
    private val othersNotChecked = "Modules at other addresses weren't checked"

    @Test
    fun aCarWithoutAddedAddressesIsNotGivenAnAllClearForItsAbsAndAirbag() {
        for (modules in listOf(emptyList(), listOf(gearbox))) {
            val result = check(clean.copy(modules = modules))

            // Nearly every car is like this, and checking again doesn't help: that isn't an incomplete check.
            assertEquals(Verdict.NothingReported, result.verdict)
            assertTrue(result.coverage.inEnglish(), result.coverage.inEnglish().endsWith("The ABS and airbag probably weren't checked."))
            val detail = result.detailOf(notChecked)
            assertTrue(detail, detail.contains("they weren't asked, and may have fault codes."))
            assertTrue(detail, detail.endsWith("add them on the Modules tab and check again."))

            val report = usedCarReportText(result, "0.1.0", English)
            assertTrue(report, report.contains("Result: No problems reported\n${result.coverage.inEnglish()}\n"))
            assertTrue(report, report.contains("i $notChecked\n  $detail\n"))
        }
    }

    @Test
    fun theCoverageIsSaidWithEveryVerdict() {
        val worse = check(clean.copy(codes = clean.codes.copy(stored = listOf("P0301"))))

        assertEquals(Verdict.ProblemsFound, worse.verdict)
        assertTrue(usedCarReportText(worse, "0.1.0", English).contains("Result: Problems found\nThis is about the computers that take part in OBD"))
    }

    /** Which one is the ABS is for the modules' names to tell: a module without a name could be any. */
    @Test
    fun addedAddressesAreNamedWithoutGuessingWhatIsThere() {
        val readings = clean.copy(modules = listOf(gearbox, module(abs, null)), addedAddresses = listOf(abs, airbag))
        val result = check(readings)

        assertEquals(
            "This is only about the computers that answered. Look for the ABS and airbag among the modules named below.",
            result.coverage.inEnglish(),
        )
        val detail = result.detailOf(othersNotChecked)
        assertTrue(detail, detail.contains("the check asked these addresses: 760/768, 770/778."))
        assertTrue(detail, detail.contains("Nothing answered at 770/778, so"))
        assertTrue(detail, detail.contains("If you don't see the ABS or the airbag among the modules found, assume it wasn't checked"))
        assertEquals(Verdict.NothingReported, result.verdict)

        val both = check(readings.copy(modules = listOf(module(abs, "ABS ESP"), module(airbag, "AIRBAG"))))
        assertFalse(both.detailOf(othersNotChecked).contains("Nothing answered"))
    }

    /** An address of another car, for example: the user must not believe that it was a module without codes. */
    @Test
    fun anAddedAddressWithoutAnswerLeavesTheAbsUnchecked() {
        val result = check(clean.copy(addedAddresses = listOf(abs)))

        assertTrue(result.coverage.inEnglish().endsWith("The ABS and airbag probably weren't checked."))
        val detail = result.detailOf(notChecked)
        assertTrue(detail, detail.contains("Nothing answered at 760/768, so"))
        assertFalse("it was asked", detail.contains("weren't asked"))
    }

    @Test
    fun whatTheAdapterFailedToAskIsSaidOnce() {
        val failed = UnansweredModule(abs, listOf(ObdTimeoutException("3E00")))
        val result = check(clean.copy(addedAddresses = listOf(abs), uncheckedModules = listOf(failed)))

        assertEquals(Verdict.Incomplete, result.verdict)
        assertTrue(result.detailOf("Some addresses couldn't be checked").contains("760/768"))
        assertFalse(result.detailOf(notChecked).contains("Nothing answered"))
    }

    @Test
    fun addressesForAnotherKindOfBusAreNotSaidToHaveBeenAsked() {
        val detail = check(clean.copy(otherBusAddresses = listOf(ModuleAddress.normalFixed(0x28)))).detailOf(notChecked)

        assertTrue(detail, detail.endsWith("Not checked, because they are for cars with another kind of data bus: 18DA28F1/18DAF128"))
    }

    /** K-line, for example: the finding about the scan says why, and the verdict is Incomplete. */
    @Test
    fun withoutAModuleScanOnlyTheObdDataIsCovered() {
        val result = check(clean.copy(modules = null))

        assertEquals(
            "This is only about the standard OBD data. The ABS, airbag and other modules weren't checked.",
            result.coverage.inEnglish(),
        )
        result.detailOf("Other modules weren't checked")
        assertTrue(result.findings.none { it.title.inEnglish() in listOf(notChecked, othersNotChecked) })
    }

    /** What CarScanner does, for the demo cars on both kinds of bus: the app knows the addresses of their modules. */
    @Test
    fun theDemoCarsOwnModulesAreCovered() = runTest {
        for (scenario in listOf(DemoScenario.IBIZA_RUNNING, DemoScenario.CAN_29_BIT)) {
            val client = ObdClient(SimulatedElm327(scenario, clock = { currentTime })).also { it.connect() }
            val candidates = moduleCandidates(client.obdModules, ModulesState(demoAddresses = scenario.moduleAddresses), client::canReach)
            val scan = client.scanModulesWithReport(candidates.toCheck)
            val result = check(clean.copy(modules = scan.found, addedAddresses = candidates.added))

            assertTrue(result.coverage.inEnglish().startsWith("This is only about the computers that answered."))
            assertFalse(result.detailOf(othersNotChecked).contains("Nothing answered"))
        }
    }

    @Test
    fun theWordsAreThereInEveryLanguage() {
        val all = check(clean.copy(modules = listOf(module(abs, "ABS ESP")), addedAddresses = listOf(abs, airbag), otherBusAddresses = listOf(ModuleAddress.normalFixed(0x28))))
        for ((language, silent) in listOf("fr" to "Rien n’a répondu à 770/778\u00A0:", "ar" to "لم يستجب شيء عند 770/778،")) {
            for (readings in listOf(all.readings, clean, clean.copy(modules = null))) {
                val text = usedCarReportText(check(readings), "0.1.0", XmlStrings(language))
                assertTrue(text, text.contains("ABS"))
                assertFalse(text, text.contains("%"))
            }
            val text = usedCarReportText(all, "0.1.0", XmlStrings(language))
            assertTrue(text, text.contains(silent))
        }
    }
}
