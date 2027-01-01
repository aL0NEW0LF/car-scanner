package io.github.al0new0lf.carscanner.check

import io.github.al0new0lf.carscanner.ui.English
import io.github.al0new0lf.carscanner.ui.PressureUnit
import io.github.al0new0lf.carscanner.ui.Units
import io.github.al0new0lf.carscanner.ui.XmlStrings
import io.github.al0new0lf.carscanner.ui.inEnglish
import io.github.al0new0lf.carscanner.ui.rawText
import io.github.al0new0lf.obd.ConnectionLostException
import io.github.al0new0lf.obd.ModuleAddress
import io.github.al0new0lf.obd.ModuleScanResult
import io.github.al0new0lf.obd.MonitorTest
import io.github.al0new0lf.obd.MonitorTests
import io.github.al0new0lf.obd.ObdClient
import io.github.al0new0lf.obd.ObdTransport
import io.github.al0new0lf.obd.Readiness
import io.github.al0new0lf.obd.TroubleCodes
import io.github.al0new0lf.obd.simulator.DemoScenario
import io.github.al0new0lf.obd.simulator.SimulatedElm327
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.currentTime
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test
import java.time.LocalDateTime

@OptIn(ExperimentalCoroutinesApi::class)
class DetailedTestsTest {

    private val fine = MonitorTest("7E8", 0xA3, 0x0B, 0x24, 1, 0, 50)
    private val failed = MonitorTest("7E8", 0xA2, 0x0B, 0x24, 66, 0, 50)
    private val close = MonitorTest("7E8", 0x42, 0x81, 0x14, 28, 2, 30)
    private val notRun = MonitorTest("7E8", 0x3C, 0x82, 0xFE, 0, 0, 0)

    /** A car with nothing else to say about it. */
    private fun check(
        tests: DetailedTests?,
        codes: TroubleCodes = TroubleCodes(stored = emptyList(), pending = emptyList(), permanent = null),
        km: Int? = 5000,
        warmUps: Int? = 200,
    ) = UsedCarCheck(
        UsedCarReadings(
            codes,
            Readiness.parse(listOf(0x00, 0x07, 0x65, 0x00), warmUps = warmUps, kmSinceClear = km),
            modules = listOf(ModuleScanResult(ModuleAddress(0x7E1, 0x7E9), identification = null, faultCodes = emptyList())),
            detailedTests = tests,
        ),
        LocalDateTime.of(2026, 12, 29, 10, 0),
    )

    private fun check(vararg tests: MonitorTest, unread: List<Int> = emptyList()) = check(DetailedTests(MonitorTests(tests.toList(), unread)))

    private fun UsedCarCheck.finding(title: String): Finding = findings.firstOrNull { it.title.inEnglish() == title }
        ?: throw AssertionError("No \"$title\" in ${findings.map { it.title.inEnglish() }}")

    @Test
    fun aFailedTestIsWorthACloserLookWithoutAnyCode() {
        val result = check(fine, failed, failed.copy(testId = 0x0C))

        assertEquals(Verdict.WorthACloserLook, result.verdict)
        val finding = result.finding("2 detailed test results are outside their limits")
        assertEquals(Severity.Caution, finding.severity)
        assertTrue(finding.detail.inEnglish(), finding.detail.inEnglish().startsWith("Misfires, cylinder 1. This can mean"))
        assertFalse(result.findings.any { "within" in it.title.inEnglish() })
    }

    /** What a failed test can mean depends on what else the check found. */
    @Test
    fun aFailedTestIsExplainedByTheCodesAndTheirAge() {
        val catalyst = DetailedTests(MonitorTests(listOf(MonitorTest("7E8", 0x21, 0x84, 0x05, 0x9B00, 0, 0x8000))))
        fun detail(stored: List<String>, pending: List<String> = stored, km: Int?, warmUps: Int?) =
            check(catalyst, TroubleCodes(stored, pending, permanent = null), km, warmUps)
                .finding("1 detailed test result is outside its limits").detail.inEnglish()

        val noCode = "Catalyst, bank 1. This can mean a fault that doesn't have a code yet, or no longer has one."
        val withCode = "Catalyst, bank 1. This can be the same fault as one of the codes found, or one that doesn't have a code yet."
        val cleared = "If the codes were just cleared, it can also be a test that hasn't run again."
        val advice = "Have it looked into."

        assertEquals("$withCode $advice", detail(listOf("P0420"), km = 7071, warmUps = 255))
        assertEquals("$noCode $advice", detail(emptyList(), km = 7071, warmUps = 255))
        assertEquals("$withCode $cleared $advice", detail(emptyList(), pending = listOf("P0420"), km = 12, warmUps = 3))
        // The car may not say when they were cleared.
        assertEquals("$noCode $cleared $advice", detail(emptyList(), km = null, warmUps = null))
    }

    @Test
    fun resultsWithinTheirLimitsAreGood() {
        val result = check(fine, notRun)
        assertEquals(Verdict.NothingReported, result.verdict)
        assertEquals(Severity.Good, result.finding("1 detailed test result is within its limits").severity)
    }

    @Test
    fun aResultCloseToALimitIsOnlyMentioned() {
        val result = check(fine, close)
        assertEquals(Verdict.NothingReported, result.verdict)
        val finding = result.finding("1 detailed test result is close to a limit")
        assertEquals(Severity.Info, finding.severity)
        assertTrue(finding.detail.inEnglish().startsWith("Oxygen sensor heater, bank 1, sensor 2. Within the limits, so not a fault"))
    }

    /** Neither an alarm nor good news, nor something the check failed to do. */
    @Test
    fun nothingToReportIsNeutral() {
        val titles = mapOf(
            "The car reports no detailed test results" to listOf(DetailedTests(null), DetailedTests(MonitorTests(emptyList()))),
            "The detailed tests have no result yet" to listOf(DetailedTests(MonitorTests(listOf(notRun)))),
        )
        for ((title, cases) in titles) for (tests in cases) {
            val result = check(tests)
            assertEquals(Severity.Info, result.finding(title).severity)
            assertEquals(Verdict.NothingReported, result.verdict)
        }
        assertFalse(check(null as DetailedTests?).findings.any { "detailed" in it.title.inEnglish() })
    }

    @Test
    fun whatCouldNotBeReadMakesTheCheckIncomplete() {
        val whole = check(DetailedTests(null, problem = rawText("no answer")))
        val part = check(fine, unread = listOf(0x21))
        val all = check(unread = listOf(0x21))
        for (result in listOf(whole, part, all)) {
            assertEquals(Verdict.Incomplete, result.verdict)
            assertTrue(result.finding("Some detailed test results couldn't be read").incomplete)
        }
        assertEquals("Reading them failed: no answer. Run the check again.", whole.findings.first().detail.inEnglish())
        assertTrue(part.findings.first().detail.inEnglish().contains("its limits: Catalyst, bank 1."))
        // A failed one still matters more.
        assertEquals(Verdict.WorthACloserLook, check(failed, unread = listOf(0x21)).verdict)
    }

    /** Without the invisible characters that keep a value left to right in Arabic. */
    private fun report(check: UsedCarCheck, language: XmlStrings = English, units: Units = Units()) =
        usedCarReportText(check, "0.1.0", language, units).filterNot { it in '\u2066'..'\u2069' }

    @Test
    fun theReportHasTheNumbersToLookAt() {
        val pressure = MonitorTest("7E8", 0x85, 0x80, 0x1A, 250, 0, 200)
        val result = check(fine, failed, close, pressure)
        val text = report(result)
        assertTrue(text, text.contains(
            "\nDetailed test results to look at\n" +
                "  Misfires, cylinder 1, Average over the last 10 trips: 66 (At most 50)\n" +
                "  Boost pressure, bank 1, Test 80: 250 kPa (At most 200 kPa)\n" +
                "  Oxygen sensor heater, bank 1, sensor 2, Test 81: 28 Ω (Allowed: 2 – 30 Ω)\n",
        ))
        assertTrue(report(result, units = Units(pressure = PressureUnit.Bar)).contains("2.50 bar (At most 2.00 bar)"))
        assertFalse(report(check(fine)).contains("to look at"))
    }

    @Test
    fun everyLanguageHasTheWords() {
        val checks = listOf(
            check(fine, failed, close, unread = listOf(0x21, 0x40)), check(fine, close), check(notRun), check(DetailedTests(null)),
            check(DetailedTests(null, problem = rawText("x"))),
        )
        for (language in listOf(English, XmlStrings("fr"), XmlStrings("ar"))) {
            for (check in checks) report(check, language).let { assertFalse(it, "%" in it) }
        }
        val french = report(checks.first(), XmlStrings("fr"))
        assertTrue(french, french.contains("! 1 résultat de test détaillé est hors limites\n"))
        val arabic = report(checks.first(), XmlStrings("ar"))
        assertTrue(arabic, arabic.contains("! نتيجة اختبار مفصَّل واحدة خارج حدودها\n"))
    }

    // ---- Reading ----

    private class Adapter(private val car: ObdTransport, private val onWrite: (String) -> String?) : ObdTransport by car {
        private var reply: String? = null

        override suspend fun write(bytes: ByteArray) {
            reply = onWrite(bytes.decodeToString().trimEnd('\r'))?.let { "$it\r\r>" }
            if (reply == null) car.write(bytes)
        }

        override suspend fun read(buffer: ByteArray): Int {
            val text = reply ?: return car.read(buffer)
            reply = null
            return text.encodeToByteArray().copyInto(buffer).let { text.length }
        }
    }

    @Test
    fun theDemoCarHasFailedTests() = runTest {
        val client = ObdClient(SimulatedElm327(DemoScenario.IBIZA_RUNNING, clock = { currentTime })).also { it.connect() }
        val tests = client.readDetailedTests { _, _ -> }
        assertNull(tests.problem)
        // The two misfire counts of cylinder 1, the catalyst and the fuel system.
        check(tests).finding("4 detailed test results are outside their limits")
    }

    @Test
    fun onlyALostConnectionEndsTheCheck() = runTest {
        var reply: () -> String = { "CAN ERROR" }
        val adapter = Adapter(SimulatedElm327(DemoScenario.IBIZA_RUNNING, clock = { currentTime })) { if (it == "0600") reply() else null }
        val client = ObdClient(adapter).also { it.connect() }

        assertTrue(client.readDetailedTests { _, _ -> }.problem!!.inEnglish().contains("CAN ERROR"))
        reply = { "7E8037F0611" }
        assertEquals(DetailedTests(null), client.readDetailedTests { _, _ -> })
        reply = { throw ConnectionLostException() }
        try {
            client.readDetailedTests { _, _ -> }
            fail("The connection was lost")
        } catch (_: ConnectionLostException) {
        }
    }
}
