package io.github.al0new0lf.carscanner.check

import io.github.al0new0lf.carscanner.ui.English
import io.github.al0new0lf.carscanner.ui.XmlStrings
import io.github.al0new0lf.carscanner.ui.inEnglish
import io.github.al0new0lf.obd.MissingAnswer
import io.github.al0new0lf.obd.ModuleAddress
import io.github.al0new0lf.obd.ModuleScanResult
import io.github.al0new0lf.obd.Readiness
import io.github.al0new0lf.obd.TroubleCodes
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.time.LocalDateTime

/** What the used-car check says about the check-engine light when the car's answer about it is missing. */
class EngineLightTest {

    private val noCodes = TroubleCodes(emptyList(), emptyList(), emptyList())
    private val modules = listOf(ModuleScanResult(ModuleAddress(0x7E1, 0x7E9), null, emptyList()))
    private val gearboxSilent = listOf(MissingAnswer("7E9", 0x01, MissingAnswer.Reason.NoAnswer))

    /** The light as the engine reports it, with the gearbox's answer missing. */
    private fun withoutGearbox(milOn: Boolean) =
        Readiness.parse(listOf(if (milOn) 0x81 else 0x00, 0x07, 0x65, 0x00), warmUps = 200, kmSinceClear = 5000).copy(missing = gearboxSilent)

    private fun check(
        readiness: Readiness?,
        kmWithMilOn: Int? = null,
        supportedPids: Set<Int> = setOf(0x01, KM_WITH_MIL_ON_PID),
        codes: TroubleCodes = noCodes,
    ) = UsedCarCheck(
        UsedCarReadings(codes, readiness, kmWithMilOn, supportedPids = supportedPids, modules = modules),
        LocalDateTime.of(2026, 12, 30, 10, 0),
    )

    private fun UsedCarCheck.titles() = findings.map { it.title.inEnglish() }

    private fun UsedCarCheck.detail(title: String) =
        findings.single { it.title.inEnglish() == title }.detail.inEnglish()

    private fun UsedCarCheck.report() = usedCarReportText(this, "x", English)

    @Test
    fun anUnreadLightIsSaidToBeUnknown() {
        val result = check(readiness = null, kmWithMilOn = 0)

        assertEquals(Verdict.Incomplete, result.verdict)
        assertEquals(
            "The light may be on. Run the check again. Look at the dashboard: the light should come on with the ignition " +
                "and go out once the engine is running.",
            result.detail("The check-engine light and the self-tests couldn't be read"),
        )
        assertFalse("said once", "The car's self-tests couldn't be read" in result.titles())
        assertTrue(result.report(), "i The check-engine light and the self-tests couldn't be read\n" in result.report())
    }

    @Test
    fun aCarThatDoesNotReportItsLightIsNotAskedAgain() {
        val result = check(readiness = null, supportedPids = setOf(0x0C))

        assertEquals(Verdict.Incomplete, result.verdict)
        val detail = result.detail("The car doesn't report its check-engine light or its self-tests")
        assertTrue(detail, detail.startsWith("The light may be on") && "again" !in detail)
        assertFalse(result.report(), "couldn't be read" in result.titles().first())
    }

    /** The distance is also counted while the light is on: it isn't proof that the light went out. */
    @Test
    fun aDistanceWithTheLightOnDoesNotMeanThatItWentOut() {
        for (pids in listOf(setOf(0x01, KM_WITH_MIL_ON_PID), setOf(KM_WITH_MIL_ON_PID))) {
            val result = check(readiness = null, kmWithMilOn = 50, supportedPids = pids)

            assertEquals(Verdict.WorthACloserLook, result.verdict)
            assertEquals("The check-engine light may be on", result.titles().first())
            assertTrue(result.findings.first().incomplete)
            assertTrue(result.findings.first().detail.inEnglish().startsWith("The car was driven 50 km with it on, and this check couldn't tell"))
            assertFalse("The check-engine light was on recently" in result.titles())
            assertEquals("the light, once", 1, result.titles().count { "light" in it })
            assertEquals("the self-tests, once", 1, result.titles().count { "self-tests" in it })
        }
    }

    @Test
    fun anUnreadDistanceDoesNotMeanThatTheLightIsOff() {
        for (readiness in listOf(null, withoutGearbox(milOn = false))) {
            val result = check(readiness)
            assertEquals(Verdict.Incomplete, result.verdict)
            assertEquals(
                "The light may have been on for a while.",
                result.detail("The distance driven with the check-engine light on couldn't be read"),
            )
        }
    }

    @Test
    fun oneComputerDoesNotSpeakForTheOthersLight() {
        val result = check(withoutGearbox(milOn = false), kmWithMilOn = 50)

        assertEquals(Verdict.WorthACloserLook, result.verdict)
        assertEquals("The check-engine light may be on", result.titles().first())
        assertEquals("Some self-tests may be incomplete: computer 7E9 didn't answer.", result.detail("Not all self-tests could be read"))
        assertFalse("The check-engine light was on recently" in result.titles())
    }

    @Test
    fun aLightThatOneComputerAsksForIsOn() {
        val result = check(withoutGearbox(milOn = true), kmWithMilOn = 50)

        assertEquals(Verdict.ProblemsFound, result.verdict)
        assertEquals("Check-engine light is on", result.titles().first())
        assertEquals("Some self-tests may be incomplete: computer 7E9 didn't answer.", result.detail("Not all self-tests could be read"))
        assertFalse(result.report(), "may be on" in result.report() || "aren't known for the whole car" in result.report())
        assertTrue(result.report(), "  ! Not all self-tests could be read\n" in result.report())
    }

    @Test
    fun storedCodesDoNotHideThatTheLightIsUnknown() {
        val result = check(readiness = null, kmWithMilOn = 0, codes = TroubleCodes(listOf("P0301"), emptyList(), emptyList()))

        assertEquals(Verdict.ProblemsFound, result.verdict)
        assertTrue("${result.titles()}", "The check-engine light and the self-tests couldn't be read" in result.titles())
    }

    @Test
    fun aLightThatWasReadIsNotUnknown() {
        val read = withoutGearbox(milOn = false).copy(missing = emptyList())

        assertEquals(Verdict.NothingReported, check(read, kmWithMilOn = 0).verdict)
        assertTrue("The check-engine light was on recently" in check(read, kmWithMilOn = 50).titles())
        assertEquals(
            "The light may have been on recently and gone out by itself.",
            check(read).detail("The distance driven with the check-engine light on couldn't be read"),
        )
    }

    @Test
    fun itReadsInEveryLanguage() {
        val checks = listOf(null, withoutGearbox(milOn = false), withoutGearbox(milOn = true)).flatMap { readiness ->
            listOf(null, 0, 50).flatMap { km -> listOf(setOf(0x01, KM_WITH_MIL_ON_PID), setOf(0x0C)).map { check(readiness, km, it) } }
        }
        for (language in listOf("fr", "ar")) {
            for (text in checks.map { usedCarReportText(it, "x", XmlStrings(language)) }) assertFalse(text, "%" in text)
        }
    }
}
