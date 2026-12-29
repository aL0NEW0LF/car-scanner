package io.github.al0new0lf.obd.simulator

import io.github.al0new0lf.obd.MonitorTest
import io.github.al0new0lf.obd.MonitorTestStatus
import io.github.al0new0lf.obd.MonitorTests
import io.github.al0new0lf.obd.ObdClient
import io.github.al0new0lf.obd.ObdOptions
import io.github.al0new0lf.obd.readMonitorTests
import kotlinx.coroutines.runBlocking
import kotlin.random.Random
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

/** The demo car's detailed test results agree with its fault codes and its readiness monitors. */
class SimulatedMonitorTestsTest {

    private fun client(scenario: DemoScenario) =
        ObdClient(SimulatedElm327(scenario, Random(42)), ObdOptions(allowWrites = true))

    private fun MonitorTests.ids(status: MonitorTestStatus) =
        results.filter { it.status == status }.map(MonitorTest::monitorId).distinct()

    @Test
    fun theTestsBehindTheCodesHaveFailed() = runBlocking {
        val client = client(DemoScenario.IBIZA_RUNNING).also { it.connect() }
        val tests = client.readMonitorTests()!!

        assertEquals(emptyList(), tests.unread)
        // P0420, P0171 and P0301.
        assertEquals(listOf(0x21, 0x81, 0xA2), tests.ids(MonitorTestStatus.Failed))
        // As in the readiness monitors, only EVAP hasn't run.
        assertEquals(listOf(0x3B, 0x3C), tests.ids(MonitorTestStatus.NotRun))
        assertEquals(listOf("Evaporative system (EVAP)"), client.readReadiness()!!.incomplete.map { it.name })
        assertTrue(tests.results.all { it.scalingKnown })
    }

    @Test
    fun clearingTheCodesResetsThem() = runBlocking {
        val client = client(DemoScenario.CODES_CLEARED).also { it.connect() }
        assertTrue(client.readMonitorTests()!!.results.all { it.status == MonitorTestStatus.NotRun })
    }

    /** Once the self-tests are done again, only the misfire has come back: the rest is within its limits. */
    @Test
    fun afterDrivingOnlyTheFaultThatCameBackFails() {
        val ecu = SimulatedEcu(startMs = 0, random = Random(1))
        ecu.handle(listOf(0x04), 0)
        fun failed(atMs: Long) = listOf(0x21, 0x3B, 0x81, 0xA2).filter { id ->
            val bytes = (ecu.handle(listOf(0x06, id), atMs) as SimulatedEcu.Reply.Positive).bytes
            bytes.drop(1).chunked(9).any { r ->
                MonitorTest("", r[0], r[1], r[2], r[3] * 256 + r[4], r[5] * 256 + r[6], r[7] * 256 + r[8]).status == MonitorTestStatus.Failed
            }
        }
        assertEquals(emptyList(), failed(60_000))
        assertEquals(listOf(0xA2), failed(300_000))
    }

    @Test
    fun aSlowCloneReadsThemToo() = runBlocking {
        val tests = client(DemoScenario.FLAKY_CLONE).also { it.connect() }.readMonitorTests()!!
        assertEquals(emptyList(), tests.unread)
        assertTrue(tests.results.size > 10)
    }
}
