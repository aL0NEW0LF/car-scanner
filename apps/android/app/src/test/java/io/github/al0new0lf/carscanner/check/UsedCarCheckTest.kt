package io.github.al0new0lf.carscanner.check

import io.github.al0new0lf.carscanner.R
import io.github.al0new0lf.carscanner.ui.DistanceUnit
import io.github.al0new0lf.carscanner.ui.DtcActionsTest.FaultyAdapter
import io.github.al0new0lf.carscanner.ui.English
import io.github.al0new0lf.carscanner.ui.XmlStrings
import io.github.al0new0lf.carscanner.ui.inEnglish
import io.github.al0new0lf.obd.DtcStatus
import io.github.al0new0lf.obd.ModuleAddress
import io.github.al0new0lf.obd.ModuleIdentification
import io.github.al0new0lf.obd.ModuleScanResult
import io.github.al0new0lf.obd.ObdClient
import io.github.al0new0lf.obd.ObdTimeoutException
import io.github.al0new0lf.obd.Readiness
import io.github.al0new0lf.obd.TroubleCodes
import io.github.al0new0lf.obd.UdsTroubleCode
import io.github.al0new0lf.obd.UnansweredModule
import io.github.al0new0lf.obd.UnsupportedAddressException
import io.github.al0new0lf.obd.simulator.DemoScenario
import io.github.al0new0lf.obd.simulator.SimulatedElm327
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.currentTime
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.time.LocalDateTime

@OptIn(ExperimentalCoroutinesApi::class) // currentTime
class UsedCarCheckTest {

    private val noCodes = TroubleCodes(stored = emptyList(), pending = emptyList(), permanent = null)

    /** Spark ignition; catalyst, EVAP, O2 sensor and heater fitted. [incomplete]: bits of byte D. */
    private fun readiness(
        milOn: Boolean = false,
        stored: Int = 0,
        continuousIncomplete: Boolean = false,
        incomplete: Int = 0x00,
        warmUps: Int? = 200,
        km: Int? = 5000,
    ) = Readiness.parse(
        listOf((if (milOn) 0x80 else 0) or stored, if (continuousIncomplete) 0x77 else 0x07, 0x65, incomplete),
        warmUps = warmUps,
        kmSinceClear = km,
    )

    private fun module(request: Int, name: String, vararg codes: Pair<String, Int>) = ModuleScanResult(
        address = ModuleAddress(request, request + 8),
        identification = ModuleIdentification(name, null, null, null, null),
        faultCodes = codes.map { (code, status) -> UdsTroubleCode(code, 0x00, DtcStatus(status)) },
    )

    private val gearbox = module(0x7E1, "GEARBOX")

    private fun check(readings: UsedCarReadings) = UsedCarCheck(readings, LocalDateTime.of(2026, 12, 20, 15, 46))

    /** The finding whose English title starts with [title]. */
    private fun UsedCarCheck.finding(title: String): Finding =
        findings.firstOrNull { it.title.inEnglish().startsWith(title) }
            ?: throw AssertionError("No \"$title\" in ${findings.map { it.title.inEnglish() }}")

    @Test
    fun aCleanCarReportsNothingWrong() {
        val result = check(UsedCarReadings(noCodes, readiness(), modules = listOf(gearbox)))

        assertEquals(Verdict.NothingReported, result.verdict)
        // Apart from what it says about the modules it didn't ask: see CheckCoverageTest.
        assertEquals(1, result.findings.count { it.severity != Severity.Good })
        assertEquals(Severity.Good, result.finding("All 7 self-tests have completed").severity)
        assertEquals(Severity.Good, result.finding("The codes weren't cleared recently").severity)
        assertEquals("GEARBOX", result.finding("1 other module without fault codes").detail.inEnglish())
    }

    @Test
    fun aLitLightAndStoredCodesAreProblems() {
        val codes = TroubleCodes(stored = listOf("P0301", "P0171"), pending = listOf("P0420"), permanent = null)
        val result = check(UsedCarReadings(codes, readiness(milOn = true, stored = 2, incomplete = 0x04), kmWithMilOn = 37))

        assertEquals(Verdict.ProblemsFound, result.verdict)
        assertEquals("Check-engine light is on", result.findings.first().title.inEnglish())
        assertTrue(result.findings.first().detail.inEnglish().contains("37 km"))
        assertTrue(result.finding("2 stored fault codes").detail.inEnglish().startsWith("P0301 Cylinder 1 misfire detected; P0171"))
        assertEquals(Severity.Caution, result.finding("1 pending fault code").severity)
        // EVAP alone is common: worth mentioning, not worrying about.
        assertEquals(Severity.Info, result.finding("One self-test hasn't finished").severity)
    }

    @Test
    fun justClearedCodesAreWorthACloserLook() {
        val result = check(
            UsedCarReadings(noCodes, readiness(continuousIncomplete = true, incomplete = 0x65, warmUps = 0, km = 0)),
        )

        assertEquals(Verdict.WorthACloserLook, result.verdict)
        val cleared = result.finding("The codes were cleared recently")
        assertEquals(Severity.Caution, cleared.severity)
        assertTrue(cleared.detail.inEnglish(), cleared.detail.inEnglish().startsWith("Since then: 0 km, 0 warm-ups."))
        assertEquals(Severity.Caution, result.finding("7 of 7 self-tests haven't finished").severity)
    }

    @Test
    fun anyCounterUnderItsThresholdMeansRecentlyCleared() {
        fun cleared(km: Int?, warmUps: Int?, minutes: Int? = null) = check(
            UsedCarReadings(noCodes, readiness(km = km, warmUps = warmUps), minutesSinceClear = minutes),
        ).findings.any { it.title.inEnglish() == "The codes were cleared recently" }

        assertTrue(cleared(km = RECENT_CLEAR_KM - 1, warmUps = 100))
        assertTrue(cleared(km = 5000, warmUps = RECENT_CLEAR_WARM_UPS - 1))
        assertTrue(cleared(km = null, warmUps = null, minutes = 30))
        assertFalse(cleared(km = RECENT_CLEAR_KM, warmUps = RECENT_CLEAR_WARM_UPS, minutes = RECENT_CLEAR_ENGINE_MINUTES))
    }

    @Test
    fun withoutCountersTheCheckSaysSo() {
        val result = check(UsedCarReadings(noCodes, readiness(km = null, warmUps = null)))
        assertEquals(Severity.Info, result.finding("The car doesn't say when the codes were last cleared").severity)
    }

    /** PID 01 answered 00 00 00 00: that every one of no self-tests has completed means nothing. */
    @Test
    fun aCarWithoutSelfTestsIsNotSaidToHaveCompletedThem() {
        val none = Readiness.parse(listOf(0x00, 0x00, 0x00, 0x00), warmUps = 200, kmSinceClear = 5000)
        val result = check(UsedCarReadings(noCodes, none, modules = listOf(gearbox)))

        val finding = result.finding("The car reports no self-tests")
        assertEquals(Severity.Info, finding.severity)
        assertFalse(result.findings.any { it.title.inEnglish().contains("completed") })
        // Nothing failed to be read.
        assertEquals(Verdict.NothingReported, result.verdict)

        val text = usedCarReportText(result, "0.1.0", English)
        assertTrue(text, text.contains("i The car reports no self-tests\n"))
        assertFalse(text, text.contains("Self-tests:"))
    }

    @Test
    fun aLightThatWentOutByItselfIsMentioned() {
        val result = check(UsedCarReadings(noCodes, readiness(), kmWithMilOn = 12))
        val finding = result.finding("The check-engine light was on recently")
        assertEquals(Severity.Caution, finding.severity)
        assertTrue(finding.detail.inEnglish().contains("12 km"))
    }

    @Test
    fun moduleCodesFailingNowAreProblemsAndTheEngineIsNotCountedTwice() {
        val modules = listOf(
            module(0x7E0, "ENGINE", "P0301" to 0x08),
            module(0x760, "ABS ESP", "C0035" to 0x08),
            module(0x770, "AIRBAG", "B0001" to 0x89),
            gearbox,
        )
        val result = check(UsedCarReadings(noCodes.copy(stored = listOf("P0301")), readiness(), modules = modules))

        assertEquals(Severity.Caution, result.finding("ABS ESP: 1 fault code").severity)
        assertEquals(Severity.Problem, result.finding("AIRBAG: 1 fault code").severity)
        assertTrue(result.finding("ABS ESP").detail.inEnglish().contains("C0035"))
        assertFalse(result.findings.any { it.title.inEnglish().startsWith("ENGINE") })
        assertEquals("GEARBOX", result.finding("1 other module without fault codes").detail.inEnglish())
    }

    @Test
    fun addressesTheAdapterFailedToCheckAreMentioned() {
        val failed = listOf(0x7E0, 0x7E2).map {
            UnansweredModule(ModuleAddress(it, it + 8), listOf(ObdTimeoutException("3E00")))
        }
        for (found in listOf(emptyList(), listOf(gearbox))) {
            val result = check(UsedCarReadings(noCodes, readiness(), modules = found, uncheckedModules = failed))
            val finding = result.finding("Some addresses couldn't be checked")
            assertEquals(Severity.Info, finding.severity)
            // The engine answered the OBD requests, but the scan can find codes there that those don't list.
            assertTrue(finding.detail.inEnglish().contains("at 7E0/7E8, 7E2/7EA."))
        }
    }

    @Test
    fun anAddressTheAdapterCantReachIsNotToTryAgain() {
        val bmw = ModuleAddress(0x6F1, 0x612, 0x12)
        val unsupported = UnansweredModule(bmw, listOf(UnsupportedAddressException(bmw, "ATCEA12", "?")))
        val failed = UnansweredModule(ModuleAddress(0x7E2, 0x7EA), listOf(ObdTimeoutException("3E00")))
        fun detail(vararg unchecked: UnansweredModule) =
            check(UsedCarReadings(noCodes, readiness(), modules = listOf(gearbox), uncheckedModules = unchecked.toList()))
                .finding("Some addresses couldn't be checked").detail.inEnglish()

        val only = detail(unsupported)
        assertTrue(only, only.startsWith("This adapter can't send requests to 6F1:12/612:F1.") && "run it again" !in only)
        val both = detail(unsupported, failed)
        assertTrue(both, "at 7E2/7EA." in both && "requests to 6F1:12/612:F1." in both)
    }

    @Test
    fun theEngineOfA29BitCarIsNotAnotherModule() {
        val engine = module(0x7E0, "ENGINE", "P0301" to 0x2F).copy(address = ModuleAddress.normalFixed(0x10))
        val codes = noCodes.copy(stored = listOf("P0301"))
        val result = check(UsedCarReadings(codes, readiness(), modules = listOf(engine, gearbox), engine = engine.address))

        assertEquals("GEARBOX", result.finding("1 other module without fault codes").detail.inEnglish())
        assertFalse(usedCarReportText(result, appVersion = "0.1.0", English).contains("ENGINE (18DA10F1"))
    }

    @Test
    fun pendingCodesThatCouldNotBeReadAreMentioned() {
        val codes = noCodes.copy(pendingKnown = false)
        val result = check(UsedCarReadings(codes, readiness()))

        assertEquals(Severity.Info, result.finding("Pending fault codes couldn't be read").severity)
        val text = usedCarReportText(result, appVersion = "0.1.0", English)
        assertTrue(text, text.contains("  Stored: none\n  Pending: not read\n"))
    }

    @Test
    fun modulesWhoseCodesCouldNotBeReadAreNamed() {
        val abs = module(0x760, "ABS ESP").copy(faultCodes = null)
        val unnamed = module(0x770, "").copy(identification = null, faultCodes = null)
        val engine = module(0x7E0, "ENGINE").copy(faultCodes = null)
        val result = check(UsedCarReadings(noCodes, readiness(), modules = listOf(engine, abs, unnamed, gearbox)))

        val finding = result.finding("Some modules' fault codes couldn't be read")
        assertEquals(Severity.Info, finding.severity)
        assertTrue(finding.detail.inEnglish(), finding.detail.inEnglish().contains("read: ABS ESP, Module at 770/778."))
        assertEquals("GEARBOX", result.finding("1 other module without fault codes").detail.inEnglish())
    }

    /** Whatever couldn't be read may hide a problem: the headline must not sound like the all-clear. */
    @Test
    fun aCheckThatCouldNotReadEverythingIsIncomplete() {
        val complete = UsedCarReadings(noCodes, readiness(), modules = listOf(gearbox))
        val unanswered = UnansweredModule(ModuleAddress(0x7E2, 0x7EA), listOf(ObdTimeoutException("3E00")))
        val causes = mapOf(
            "Pending fault codes couldn't be read" to complete.copy(codes = noCodes.copy(pendingKnown = false)),
            "The check-engine light and the self-tests couldn't be read" to complete.copy(readiness = null),
            "Some modules' fault codes couldn't be read" to complete.copy(modules = listOf(gearbox.copy(faultCodes = null))),
            "Some addresses couldn't be checked" to complete.copy(uncheckedModules = listOf(unanswered)),
            "Other modules weren't checked" to complete.copy(modules = null),
        )

        assertEquals(Verdict.NothingReported, check(complete).verdict)
        for ((title, readings) in causes) {
            val result = check(readings)
            assertEquals(title, Verdict.Incomplete, result.verdict)
            assertEquals("the reason comes first", title, result.findings.first().title.inEnglish())
            assertEquals(title, listOf(title), result.findings.filter { it.incomplete }.map { it.title.inEnglish() })
        }
    }

    @Test
    fun whatIsUsuallyNotReportedDoesNotMakeTheCheckIncomplete() {
        val result = check(UsedCarReadings(noCodes, readiness(km = null, warmUps = null), modules = emptyList()))

        result.finding("The car doesn't say when the codes were last cleared")
        result.finding("No other module answered")
        assertEquals(Verdict.NothingReported, result.verdict)
    }

    /** A counter that the car has but that couldn't be read may hide a recent clear. */
    @Test
    fun aSupportedCounterThatCouldNotBeReadMakesTheCheckIncomplete() {
        val none = UsedCarReadings(noCodes, readiness(km = null, warmUps = null), modules = listOf(gearbox))
        for (pid in listOf(WARM_UPS_SINCE_CLEAR_PID, KM_SINCE_CLEAR_PID, MINUTES_SINCE_CLEAR_PID)) {
            val result = check(none.copy(supportedPids = setOf(0x0C, pid)))
            assertEquals(Verdict.Incomplete, result.verdict)
            assertEquals("When the codes were last cleared couldn't be read", result.findings.first().title.inEnglish())
        }

        val light = check(none.copy(readiness = readiness(), supportedPids = setOf(KM_WITH_MIL_ON_PID)))
        assertEquals(Verdict.Incomplete, light.verdict)
        light.finding("The distance driven with the check-engine light on couldn't be read")
    }

    /** They stay at the highest number that fits. */
    @Test
    fun aCounterAtItsMaximumIsNotExact() {
        fun since(km: Int?, warmUps: Int?, minutes: Int? = null) =
            sinceClear(km, warmUps, minutes, DistanceUnit.Kilometers)?.inEnglish()

        assertEquals("7071 km, 255 warm-ups or more", since(7071, 255))
        assertEquals("65535 km or more, 254 warm-ups", since(65535, 254))
        assertEquals("1092 h 15 min of engine running or more", since(null, null, 65535))
        assertNull(since(null, null))
    }

    /** Distance and warm-ups come with the car's status, but a status that doesn't come says nothing about them. */
    @Test
    fun countersAreReadWithoutTheStatus() = runTest {
        val adapter = FaultyAdapter(SimulatedElm327(DemoScenario.CODES_CLEARED, clock = { currentTime }))
        val client = ObdClient(adapter).also { it.connect() }
        val whole = client.readReadiness()!!
        assertFalse(client.readCounters(whole).keys.any { it == KM_SINCE_CLEAR_PID || it == WARM_UPS_SINCE_CLEAR_PID })

        adapter.replies["0101"] = "NO DATA"
        assertNull(client.readReadiness())
        val counters = client.readCounters(null)
        assertEquals(whole.kmSinceClear, counters[KM_SINCE_CLEAR_PID])
        assertEquals(whole.warmUpsSinceClear, counters[WARM_UPS_SINCE_CLEAR_PID])

        // An adapter that doesn't finish its replies ends the reading of the counters, not the check.
        val pids = client.supportedPids
        for (request in adapter.sent.filter { it.startsWith("01") } + pids.map { "01%02X".format(it) }) adapter.replies[request] = null
        assertEquals(emptyMap<Int, Int?>(), client.readCounters(null))

        val readings = UsedCarReadings(noCodes, readiness = null, kmReadAlone = 12, warmUpsReadAlone = 3)
        assertEquals(Severity.Caution, check(readings).finding("The codes were cleared recently").severity)
        assertTrue(usedCarReportText(check(readings), "0.1.0", English).contains("12 km, 3 warm-ups"))
    }

    /** One counter is enough, as on the many cars that only have one; so is a distance of 0 km. */
    @Test
    fun aCounterThatWasReadIsEnough() {
        val all = setOf(KM_WITH_MIL_ON_PID, WARM_UPS_SINCE_CLEAR_PID, KM_SINCE_CLEAR_PID, MINUTES_SINCE_CLEAR_PID)
        val readings = UsedCarReadings(
            noCodes, readiness(km = null), kmWithMilOn = 0, modules = listOf(gearbox), supportedPids = all,
        )

        assertEquals(Verdict.NothingReported, check(readings).verdict)
        assertEquals(Verdict.WorthACloserLook, check(readings.copy(readiness = readiness(km = null, warmUps = 3))).verdict)
    }

    @Test
    fun problemsAndCautionsMatterMoreThanWhatWasNotRead() {
        val unread = UsedCarReadings(noCodes.copy(pendingKnown = false), readiness(), modules = null)

        val caution = check(unread.copy(readiness = readiness(km = 10)))
        assertEquals(Verdict.WorthACloserLook, caution.verdict)
        assertEquals("The codes were cleared recently", caution.findings.first().title.inEnglish())
        assertEquals(Verdict.ProblemsFound, check(unread.copy(readiness = readiness(milOn = true))).verdict)
    }

    @Test
    fun aModuleScanThatCouldNotRunIsExplained() {
        val result = check(UsedCarReadings(noCodes, readiness(), modules = null, moduleScanProblem = io.github.al0new0lf.carscanner.ui.rawText("Not on CAN.")))
        val finding = result.finding("Other modules weren't checked")
        assertEquals(Severity.Info, finding.severity)
        assertEquals("Not on CAN.", finding.detail.inEnglish())
    }

    @Test
    fun theReportListsFindingsAndReadings() {
        val codes = TroubleCodes(stored = emptyList(), pending = listOf("P0301"), permanent = null)
        val readings = UsedCarReadings(
            codes,
            readiness(continuousIncomplete = true, incomplete = 0x65, warmUps = 0, km = 0),
            modules = listOf(module(0x760, "ABS ESP", "C0035" to 0x28), gearbox),
        )
        val text = usedCarReportText(check(readings), appVersion = "0.1.0", English)

        assertTrue(text.startsWith("Used-car check, 2026-12-20 15:46\n\nResult: Worth a closer look\n"))
        assertTrue(text.contains("! The codes were cleared recently\n"))
        assertTrue(text.contains("  Pending: P0301 Cylinder 1 misfire detected\n"))
        assertTrue(text.contains("  Permanent: not read\n"))
        assertTrue(text.contains("Self-tests: 0 of 7 complete\n"))
        assertTrue(text.contains("Since the codes were last cleared: 0 km, 0 warm-ups\n"))
        assertTrue(text.contains("  ABS ESP (760/768): C0035 (Not failing now, Stored)\n"))
        assertTrue(text.contains("  GEARBOX (7E1/7E9): no fault codes\n"))
        assertTrue(text.endsWith("${English.string(R.string.check_limits)}\nMade with Car Scanner 0.1.0"))
    }

    @Test
    fun distancesFollowTheChosenUnitButThresholdsStayInKm() {
        val readings = UsedCarReadings(noCodes, readiness(milOn = true, km = 150, warmUps = 100), kmWithMilOn = 37)
        val result = UsedCarCheck(readings, LocalDateTime.of(2026, 12, 20, 15, 46), DistanceUnit.Miles)

        assertTrue(result.findings.first().detail.inEnglish().contains("driven 23 mi with the light on"))
        // 150 km is under the 200 km threshold, though 93 mi isn't under 200.
        val cleared = result.finding("The codes were cleared recently")
        assertTrue(cleared.detail.inEnglish(), cleared.detail.inEnglish().startsWith("Since then: 93 mi, 100 warm-ups."))
        assertTrue(usedCarReportText(result, "0.1.0", English).contains("Since the codes were last cleared: 93 mi, 100 warm-ups\n"))
        // Changing the unit afterwards writes the findings again.
        assertTrue(result.copy(distanceUnit = DistanceUnit.Kilometers).findings.first().detail.inEnglish().contains("37 km"))
    }

    /** Every finding and the report put into words in each language, without a missing argument. */
    @Test
    fun theReportReadsInEveryLanguage() {
        val codes = TroubleCodes(stored = listOf("P0301"), pending = listOf("P0420"), permanent = listOf("P0171"))
        val readings = UsedCarReadings(
            codes,
            readiness(milOn = true, continuousIncomplete = true, incomplete = 0x65, warmUps = 3, km = 12),
            kmWithMilOn = 37,
            minutesSinceClear = 75,
            modules = listOf(module(0x760, "ABS ESP", "C0035" to 0x28), module(0x770, "AIRBAG", "B0001" to 0x89), gearbox),
        )
        val french = usedCarReportText(check(readings), "0.1.0", XmlStrings("fr"))
        assertTrue(french, french.startsWith("Contrôle véhicule d’occasion, 2026-12-20 15:46\n\nRésultat\u00A0: Problèmes détectés\n"))
        assertTrue(french, french.contains("12 km, 3 cycles de chauffe, 1 h 15 min de fonctionnement moteur"))
        val arabic = usedCarReportText(check(readings), "0.1.0", XmlStrings("ar"))
        assertTrue(arabic, arabic.contains("النتيجة: وُجدت مشكلات"))
        assertTrue(arabic, arabic.contains("12 كم، 3 دورات تسخين"))
        // What couldn't be read, too.
        val unread = check(
            UsedCarReadings(
                noCodes.copy(pendingKnown = false),
                readiness(),
                modules = listOf(module(0x760, "ABS ESP").copy(faultCodes = null)),
            ),
        )
        assertTrue(usedCarReportText(unread, "0.1.0", English).contains("Result: No problems reported, but the check is incomplete\n"))
        val frenchUnread = usedCarReportText(unread, "0.1.0", XmlStrings("fr"))
        assertTrue(frenchUnread, frenchUnread.contains("Résultat\u00A0: Aucun problème signalé, mais le contrôle est incomplet\n"))
        assertTrue(frenchUnread, frenchUnread.contains("leurs codes défaut n’ont pas pu être lus\u00A0: ABS ESP."))
        val arabicUnread = usedCarReportText(unread, "0.1.0", XmlStrings("ar"))
        assertTrue(arabicUnread, arabicUnread.contains("النتيجة: لم يُبلَّغ عن أي مشكلة، لكن الفحص غير مكتمل\n"))
        assertTrue(arabicUnread, arabicUnread.contains("تعذّرت قراءة رموز أعطالها: ABS ESP."))
        for (text in listOf(french, arabic, frenchUnread, arabicUnread)) assertFalse(text, text.contains("%"))
    }
}
