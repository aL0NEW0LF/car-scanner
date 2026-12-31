package io.github.al0new0lf.carscanner.ui

import io.github.al0new0lf.carscanner.obd.SessionOutcome
import io.github.al0new0lf.carscanner.ui.CarScannerHarness.Companion.car
import io.github.al0new0lf.carscanner.ui.CarScannerHarness.Spy
import io.github.al0new0lf.carscanner.ui.chart.ChartMath
import io.github.al0new0lf.obd.ObdTransport
import io.github.al0new0lf.obd.simulator.DemoScenario
import kotlinx.coroutines.awaitCancellation
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import java.io.IOException

/** Connecting, and what is read while the Live tab is open. */
class CarScannerConnectionTest {

    @get:Rule
    internal val harness = CarScannerHarness()

    private val scanner get() = harness.scanner
    private val state get() = harness.state

    /** The app's language can change while it is connected. The report for the maintainer is in English. */
    @Test
    fun `a demo adapter's name follows the language`() {
        harness.main { scanner.connectDemo(DemoScenario.IGNITION_OFF) }
        harness.until("the attempt") { state.connection is ConnectionState.Connecting }
        val name = (state.connection as ConnectionState.Connecting).deviceName
        assertEquals("Demo · ignition off", name.inEnglish())
        assertEquals(demoName(DemoScenario.IGNITION_OFF).resolve(XmlStrings("fr")), name.resolve(XmlStrings("fr")))
        assertNotEquals(name.inEnglish(), name.resolve(XmlStrings("fr")))
        assertEquals("Demo · ignition off", state.diagnostics!!.info.adapter)
    }

    @Test
    fun `an adapter that can't be reached is said, and the next one can be tried`() {
        harness.main { scanner.connect(rawText("OBDII"), "Bluetooth Classic") { throw IOException("read failed") } }
        harness.until("failure") { state.connection is ConnectionState.Failed }

        assertTrue((state.connection as ConnectionState.Failed).message.inEnglish().contains("OBDII"))
        assertNotNull("to report", state.diagnostics)
        assertFalse("nothing was exchanged", state.sessionLogAvailable)
        harness.connect { car(DemoScenario.IBIZA_RUNNING) }
    }

    @Test
    fun `the report of an adapter without a name doesn't hold its address`() {
        val address = "00:11:22:33:44:55" // what the phone shows for it
        harness.main { scanner.connect(rawText(address), "Bluetooth Classic") { throw IOException("read failed") } }
        harness.until("failure") { state.connection is ConnectionState.Failed }

        val report = state.diagnostics!!
        assertFalse(report.text(), address in report.text() || address in report.subject)
        assertFalse(report.issueUrl(), "00%3A11" in report.issueUrl())
    }

    @Test
    fun `a car with the ignition off is not a connection`() {
        harness.main { scanner.connect(rawText("OBDII"), "Bluetooth Classic") { car(DemoScenario.IGNITION_OFF) } }
        harness.until("failure", seconds = 90) { state.connection is ConnectionState.Failed }

        assertTrue("the log shows why", state.sessionLogAvailable)
        assertTrue(state.dashboardPids.isEmpty())
        harness.connect { car(DemoScenario.IBIZA_RUNNING) }
    }

    @Test
    fun `an adapter that never answers is given up within seconds, and not taken for a silent car`() {
        val dead = object : ObdTransport {
            override suspend fun write(bytes: ByteArray) = Unit
            override suspend fun read(buffer: ByteArray): Int = awaitCancellation()
            override fun close() = Unit
        }
        harness.main { scanner.connect(rawText("Headset"), "Bluetooth Classic") { dead } }
        harness.until("failure", seconds = 25) { state.connection is ConnectionState.Failed }

        val message = (state.connection as ConnectionState.Failed).message.inEnglish()
        assertTrue(message, message.startsWith("Headset doesn't answer."))
    }

    @Test
    fun `cancelling while it connects lets the user try another adapter at once`() {
        harness.main {
            scanner.connect(rawText("Asleep"), "Bluetooth Classic") { awaitCancellation() }
            assertTrue(state.connection is ConnectionState.Connecting)
            scanner.disconnect()
        }
        assertEquals(ConnectionState.Disconnected, state.connection)
        harness.connect("OBDII") { car(DemoScenario.IBIZA_RUNNING) }
        assertEquals("OBDII", (state.connection as ConnectionState.Connected).deviceName.inEnglish())
    }

    @Test
    fun `a second tap on an adapter doesn't open a second connection`() {
        var opened = 0
        harness.connect { opened++; car(DemoScenario.IBIZA_RUNNING) }
        harness.main { scanner.connect(rawText("Other"), "Bluetooth Classic") { opened++; car(DemoScenario.IBIZA_RUNNING) } }
        Thread.sleep(300)
        assertEquals(1, opened)
        assertEquals("OBDII", (state.connection as ConnectionState.Connected).deviceName.inEnglish())
    }

    @Test
    fun `only what is on screen is asked, and nothing once the Live tab is left`() {
        val adapter = Spy(car(DemoScenario.IBIZA_RUNNING))
        harness.connect { adapter }
        harness.main { scanner.startPolling() }
        harness.until("live values") { state.live[RPM]?.available == true && state.adapter != null }
        assertTrue(RPM in adapter.pidsAsked())

        harness.main { scanner.setPidVisible(RPM, false) }
        assertFalse("no old number when it is shown again", RPM in state.live)
        Thread.sleep(300) // the request on its way
        adapter.sent.clear()
        harness.until("more requests") { adapter.pidsAsked().size > 10 }
        assertFalse(RPM in adapter.pidsAsked())

        harness.main { scanner.stopPolling() }
        Thread.sleep(500)
        adapter.sent.clear()
        Thread.sleep(500)
        assertEquals(emptyList<String>(), adapter.sent.toList())

        harness.main { scanner.showAllPids(); scanner.startPolling() }
        harness.until("the value again") { state.live[RPM]?.available == true }
    }

    @Test
    fun `back on the Live tab, nothing old is shown as current, and the chart has a gap`() {
        harness.connect { car(DemoScenario.IBIZA_RUNNING) }
        harness.main { scanner.startPolling() }
        harness.until("live values") { (state.history[RPM]?.size ?: 0) > 3 }
        harness.main { scanner.stopPolling() }
        Thread.sleep(500)
        val before = state.history.getValue(RPM).size
        val shown = harness.main { scanner.startPolling(); state.live }
        assertTrue("$shown", shown.values.none { it.available })
        harness.until("live values") { state.history.getValue(RPM).size > before + 3 }
        val gaps = state.history.getValue(RPM).withIndex().filter { it.value.afterGap }.map { it.index }
        assertEquals(listOf(0, before), gaps)
    }

    @Test
    fun `the chart has the numbers of the tile`() {
        harness.connect { car(DemoScenario.IBIZA_RUNNING) }
        harness.main { scanner.startPolling() }
        harness.until("live values") { (state.history[RPM]?.size ?: 0) > 8 }
        // The car gives quarters of a revolution, which the tile doesn't show.
        val shown = state.history.getValue(RPM).map { it.value }
        assertEquals("$shown", 0, ChartMath.decimalsOf(shown))
    }

    @Test
    fun `the user's order and hidden values are kept for the next time`() {
        harness.connect { car(DemoScenario.IBIZA_RUNNING) }
        val last = state.dashboardPids.last().pid
        val first = state.dashboardPids.first().pid
        harness.main {
            scanner.movePid(last, first)
            scanner.setPidVisible(first, false)
            scanner.setRoundGauges(false)
        }
        val order = state.dashboardPids.map { it.pid }
        assertEquals(last, order.first())

        harness.restart()
        harness.connect { car(DemoScenario.IBIZA_RUNNING) }

        assertEquals(order, state.dashboardPids.map { it.pid })
        assertEquals(setOf(first), state.hiddenPids)
        assertFalse(first in state.visiblePids.map { it.pid })
        assertFalse(state.roundGauges)
    }

    @Test
    fun `what the adapter can do is asked once`() {
        val adapter = Spy(car(DemoScenario.IBIZA_RUNNING))
        harness.connect { adapter }
        assertNull("after connecting, not before", state.adapter)
        harness.until("the adapter's identity") { state.adapter != null }
        assertEquals(state.adapter, (state.diagnostics!!.outcome as SessionOutcome.Connected).identity)
    }

    /** The mode 01 PIDs in the requests sent: `010C0D05` asks for three. */
    private fun Spy.pidsAsked(): List<Int> = synchronized(sent) { sent.toList() }
        .filter { it.startsWith("01") && it.length % 2 == 0 }
        .flatMap { it.drop(2).chunked(2) }
        .mapNotNull { it.toIntOrNull(16) }

    private companion object {
        const val RPM = 0x0C
    }
}
