package io.github.al0new0lf.carscanner.ui

import io.github.al0new0lf.carscanner.ui.CarScannerHarness.Spy
import io.github.al0new0lf.carscanner.ui.DtcActionsTest.FaultyAdapter
import io.github.al0new0lf.obd.ObdClient
import io.github.al0new0lf.obd.ObdOptions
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

@OptIn(ExperimentalCoroutinesApi::class)
class ConsoleSettingsTest {

    private val all = "It goes to every computer that takes standard requests: no header (ATSH) is set."

    private fun typed(vararg commands: String) = commands.fold(ConsoleSettings()) { settings, command -> settings.after(command, "OK") }

    private fun ConsoleSettings.where(command: String) = destination(command)?.inEnglish()?.filterNot { it in '\u2066'..'\u2069' }

    private fun set(settings: String) = "It goes where the settings typed before send it: $settings."

    @Test
    fun `a request goes where the confirmed settings point`() {
        assertEquals(all, ConsoleSettings().where("14FFFFFF"))
        assertEquals(set("ATSH7E1"), typed("at sh 7e1").where("14 FF FF FF"))
        assertEquals(set("ATSH7E2"), typed("ATSH7E1", "ATSH7E2").where("04"))
        assertEquals(set("ATSHDA10F1, ATCP17"), typed("ATSHDA10F1", "ATCP17").where("04"))
        assertEquals(set("ATCEAF1"), typed("ATCEAF1").where("04"))
        assertEquals(set("ATSH7E1"), typed("ATSH7E1").where("STPX D:04"))
    }

    @Test
    fun `a filter or a default doesn't point it anywhere else`() {
        assertEquals(all, typed("ATCRA7E9").where("14FFFFFF"))
        assertEquals(all, typed("ATCFC0", "ATFCSH7E1", "ATTAF9").where("04"))
        assertEquals(all, typed("ATCEAF1", "ATCEA").where("04"))
        assertEquals(set("ATSH7E1"), typed("ATCRA7E9", "ATSH7E1").where("04"))
    }

    @Test
    fun `a setting the adapter didn't confirm isn't one`() {
        for (reply in listOf("?", "", null, "NO DATA")) {
            assertEquals(all, ConsoleSettings().after("ATSH7E1", reply).where("04"))
            // The library goes on with the one before.
            assertEquals(set("ATSH7E1"), typed("ATSH7E1").after("ATSH7E2", reply).where("04"))
        }
    }

    @Test
    fun `a command with its own header, or for the adapter, says nothing about the settings`() {
        for (command in listOf("STPX H:7E0, D:04", "STPX D:04,H:7E0", "STPPMA 250, 7DF, 04", "STIFI 25, 25, C133F104E9", "ATWM C133F104", "ATRV")) {
            assertNull(command, typed("ATSH7E1").where(command))
        }
    }

    @Test
    fun `data announced to an OBDLink goes where the announcement said`() {
        val announced = ConsoleSettings().after("STPX H:7E1, L:4", "DATA")
        assertEquals(set("STPXH:7E1,L:4"), announced.where("14FFFFFF"))
        assertEquals(all, announced.after("14FFFFFF", "7E90154").where("14FFFFFF"))
        assertEquals(all, ConsoleSettings().after("STPX H:7E1, L:4", "?").where("14FFFFFF"))
        assertTrue(announced.connectionLost().holdsBack("14FFFFFF"))
    }

    @Test
    fun `after a lost connection only requests are held back`() {
        val lost = typed("ATSH7E1").connectionLost()
        for (request in listOf("14FFFFFF", "0100", "STPX H:7E0, D:04", "STPPMA 250, 7DF, 04", "garbage")) assertTrue(request, lost.holdsBack(request))
        for (command in listOf("ATRV", "at sh 7e1", "STI", "STDI")) assertFalse(command, lost.holdsBack(command))
        assertEquals(all, lost.where("04"))
        assertFalse(ConsoleSettings().connectionLost().holdsBack("04"))
        assertFalse(typed("ATST32", "ATE0").connectionLost().holdsBack("04"))
    }

    @Test
    fun `only what isn't typed again stays lost`() {
        val lost = typed("ATSH7E1", "ATCRA7E9").connectionLost()
        val header = lost.after("ATSH7E1", "OK")
        assertEquals(listOf("ATCRA7E9"), header.lost.values.toList())
        assertTrue(header.holdsBack("04"))
        assertFalse(header.after("ATCRA7E9", "OK").holdsBack("04"))
        assertTrue(lost.after("ATSH7E1", "?").holdsBack("04"))
    }

    @Test
    fun `several lost connections add up`() {
        val lost = typed("ATSH7E1").connectionLost().after("ATCRA7E9", "OK").connectionLost().connectionLost()
        assertEquals(listOf("ATSH7E1", "ATCRA7E9"), lost.lost.values.toList())
        assertTrue(lost.applied.isEmpty())
    }

    @Test
    fun `a setting whose answer was lost with the connection counts as lost`() {
        assertTrue(ConsoleSettings().connectionLost(sending = "ATSH7E1").holdsBack("04"))
        assertFalse(ConsoleSettings().connectionLost(sending = "14FFFFFF").holdsBack("04"))
    }

    /** What the app says about a setting is only true if the library also keeps it. */
    @Test
    fun `the library sets the same settings again for the next typed request`() = runTest {
        val settings = listOf(
            "ATSH7E1", "ATCRA7E9", "ATAR", "ATSR7E9", "ATRA7E9", "ATCFC0", "ATCF7E8", "ATCM7F8", "ATCP18", "ATTAF1",
            "ATFCSH7E1", "ATFCSD300000", "ATFCSM1", "ATCEAF1", "STCAF1,F1",
        )
        for (setting in settings) {
            val car = FaultyAdapter(SimulatedElm327(DemoScenario.IBIZA_RUNNING, clock = { currentTime })).apply { replies[setting] = "OK" }
            val spy = Spy(car)
            val client = ObdClient(spy, ObdOptions(allowWrites = true)).also { it.connect() }
            val reply = client.sendRaw(setting)
            assertEquals(setting, listOf(setting), ConsoleSettings().after(setting, reply).applied.values.toList())
            client.readPid(0x0C)
            val from = spy.sent.size
            client.sendTyped("0100") {}
            assertTrue("$setting: ${spy.sent.drop(from)}", setting in spy.sent.drop(from))
        }
    }
}
