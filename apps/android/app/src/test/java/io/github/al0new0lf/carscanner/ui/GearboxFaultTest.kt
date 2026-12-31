package io.github.al0new0lf.carscanner.ui

import io.github.al0new0lf.carscanner.check.Severity
import io.github.al0new0lf.carscanner.check.UsedCarCheck
import io.github.al0new0lf.carscanner.check.UsedCarReadings
import io.github.al0new0lf.carscanner.check.Verdict
import io.github.al0new0lf.carscanner.check.usedCarReportText
import io.github.al0new0lf.carscanner.ui.screens.readinessVerdict
import io.github.al0new0lf.obd.ObdClient
import io.github.al0new0lf.obd.ObdOptions
import io.github.al0new0lf.obd.scanModules
import io.github.al0new0lf.obd.simulator.DemoScenario
import io.github.al0new0lf.obd.simulator.SimulatedElm327
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.currentTime
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.time.LocalDateTime

/** What the Codes and Check tabs show for the demo car whose gearbox turned on the light. */
@OptIn(ExperimentalCoroutinesApi::class)
class GearboxFaultTest {

    private suspend fun TestScope.connected() = ObdClient(
        SimulatedElm327(DemoScenario.GEARBOX_FAULT, clock = { currentTime }),
        ObdOptions(allowWrites = true),
    ).also { it.connect() }

    private suspend fun ObdClient.check() = UsedCarCheck(
        UsedCarReadings(
            codes = readTroubleCodes(),
            readiness = readReadiness(),
            kmWithMilOn = readPid(0x21).value?.toInt(),
            supportedPids = supportedPids,
            modules = scanModules(DemoScenario.GEARBOX_FAULT.moduleAddresses),
        ),
        LocalDateTime.of(2026, 12, 29, 10, 0),
    )

    @Test
    fun codesShowTheLightTheCodesAndTheirFreezeFrame() = runTest {
        val state = connected().readDiagnostics(message = null)

        assertEquals(listOf("P0730"), state.report!!.stored)
        assertEquals(listOf("P0720"), state.report.pending)
        assertEquals("Check-engine light ON (1 stored code)", readinessVerdict(state.readiness!!).headline.inEnglish())
        assertEquals("P0730", state.freezeFrame!!.dtc)
    }

    @Test
    fun clearingLeavesNothing() = runTest {
        val client = connected()
        client.clearTroubleCodes()

        val state = client.readDiagnostics(message = null)

        assertEquals(emptyList<String>(), state.report!!.stored + state.report.pending)
        assertEquals(false, state.readiness!!.milOn)
        assertNull(state.freezeFrame!!.dtc)
    }

    @Test
    fun theUsedCarCheckShowsTheLightAndWhoseCodeItIs() = runTest {
        val check = connected().check()

        assertEquals(Verdict.ProblemsFound, check.verdict)
        val problems = check.findings.filter { it.severity == Severity.Problem }.associate { it.title.inEnglish() to it.detail.inEnglish() }
        // Once each, though the module scan finds both codes in the gearbox again.
        assertEquals(listOf("Check-engine light is on", "1 stored fault code"), problems.keys.toList())
        // The engine says 0 km with the light on: that isn't about the gearbox's light.
        assertEquals("One of the car's computers has confirmed a fault.", problems["Check-engine light is on"])
        assertEquals("P0730 Incorrect gear ratio (GEARBOX: Not failing now, Stored, Warning light)", problems["1 stored fault code"])
        val pending = check.findings.single { it.title.inEnglish() == "1 pending fault code" }
        assertEquals(Severity.Caution, pending.severity)
        assertTrue(pending.detail.inEnglish(), pending.detail.inEnglish().endsWith("(GEARBOX: Pending)"))
        val report = usedCarReportText(check, "0.1.0", English)
        assertTrue(report, report.contains("  GEARBOX (7E1/7E9): already listed above: P0730, P0720\n"))
    }

    @Test
    fun theUsedCarCheckSeesThatTheCodesWereCleared() = runTest {
        val client = connected()
        client.clearTroubleCodes()

        val titles = client.check().findings.map { it.title.inEnglish() }

        assertTrue("$titles", titles.none { it.startsWith("Check-engine light is on") || "stored fault code" in it || "GEARBOX" in it })
        assertTrue("$titles", "The codes were cleared recently" in titles)
    }
}
