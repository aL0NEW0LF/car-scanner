package io.github.al0new0lf.carscanner.ui

import io.github.al0new0lf.carscanner.ui.CarScannerHarness.Companion.SECOND_VIN
import io.github.al0new0lf.carscanner.ui.CarScannerHarness.Companion.car
import io.github.al0new0lf.obd.simulator.DemoScenario
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import java.io.IOException

class CarScannerTest {

    @get:Rule
    internal val harness = CarScannerHarness()

    private val scanner get() = harness.scanner
    private val state get() = harness.state

    @Test
    fun `a trip goes on in the same file after a reconnection`() {
        val cars = listOf(car(DemoScenario.IBIZA_RUNNING), car(DemoScenario.IBIZA_RUNNING))
        var calls = 0
        harness.connect { cars[calls++] }
        startTrip()
        cars[0].close()
        harness.until("drop") { state.connection is ConnectionState.Reconnecting }
        val rows = state.recording!!.rows
        harness.until("more rows") { (state.recording?.rows ?: 0) > rows + 2 }
        harness.main { scanner.stopRecording() }
        assertNull(state.recording)
        harness.until("the trip in the list") { state.trips?.singleOrNull()?.let { it.rows > rows } == true }
    }

    @Test
    fun `a reply lost while reconnecting empties no column of the trip`() {
        // Its values above 20, which come after the engine speed: without this reply they aren't known.
        val second = car(DemoScenario.IBIZA_RUNNING).apply { replies["0120"] = "NO DATA" }
        val cars = listOf(car(DemoScenario.IBIZA_RUNNING), second)
        var calls = 0
        harness.connect { cars[calls++] }
        val before = state.dashboardPids.map { it.pid }
        assertTrue(0x33 in before)
        startTrip()
        cars[0].close()
        harness.until("drop") { state.connection is ConnectionState.Reconnecting }
        harness.until("the car again") { harness.isConnected }
        assertEquals(before, state.dashboardPids.map { it.pid })
        harness.until("its value again") { state.live[0x33]?.available == true }
    }

    @Test
    fun `why a reconnection fails is not Android's English`() {
        var calls = 0
        val first = car(DemoScenario.IBIZA_RUNNING)
        harness.connect { if (calls++ == 0) first else throw IOException("read failed, socket might closed or timeout") }
        startTrip()
        first.close()
        harness.until("a failed attempt") {
            (state.connection as? ConnectionState.Reconnecting)?.step?.inEnglish().orEmpty().startsWith("Attempt 1 failed")
        }
        val step = (state.connection as ConnectionState.Reconnecting).step.resolve(XmlStrings("fr"))
        assertTrue(step, "l’adaptateur est injoignable" in step && "socket" !in step)
    }

    @Test
    fun `disconnecting while it reconnects stops that for good`() {
        val first = car(DemoScenario.IBIZA_RUNNING)
        var calls = 0
        harness.connect { if (calls++ == 0) first else car(DemoScenario.IBIZA_RUNNING) }
        startTrip()
        first.close()
        harness.until("second handshake") { calls == 2 }
        harness.main { scanner.disconnect() }
        Thread.sleep(2_000)
        assertEquals(ConnectionState.Disconnected, state.connection)
        assertNull(state.recording)
        harness.connect { car(DemoScenario.IBIZA_RUNNING) }
    }

    @Test
    fun `a trip outlives the screen, and the adapter is released after it`() {
        harness.connect { car(DemoScenario.IBIZA_RUNNING) }
        startTrip()
        harness.main { scanner.stopPolling(); scanner.onUiDetached() }
        val rows = state.recording!!.rows
        harness.until("more rows") { (state.recording?.rows ?: 0) > rows + 2 }
        assertTrue(harness.isConnected)
        harness.main { scanner.stopRecording() }
        assertEquals(ConnectionState.Disconnected, state.connection)
    }

    @Test
    fun `what was running for one car writes nothing into the next connection`() {
        harness.connect(modules = DemoScenario.FLAKY_CLONE.moduleAddresses) { car(DemoScenario.FLAKY_CLONE) }
        harness.main {
            scanner.startPolling()
            scanner.readTroubleCodes()
            scanner.runUsedCarCheck()
            scanner.scanModules()
            scanner.sendRaw("0902", confirmed = false)
        }
        Thread.sleep(400)
        harness.main { scanner.disconnect() }
        harness.connect { car(DemoScenario.GEARBOX_FAULT, SECOND_VIN) }
        Thread.sleep(1_500)
        assertNull(state.dtc.message)
        assertNull(state.dtc.report)
        assertNull(state.modules.message)
        assertNull(state.check.message)
        assertFalse(state.check.running || state.modules.scanning || state.dtc.loading || state.consoleBusy)
        assertEquals(emptyList<ConsoleLine>(), state.console)
    }

    private fun startTrip() {
        harness.main { scanner.startPolling() }
        harness.until("live values") { state.live[0x0C]?.available == true }
        harness.main { scanner.startRecording() }
        harness.until("rows") { (state.recording?.rows ?: 0) > 1 }
    }
}
