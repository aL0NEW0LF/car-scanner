package io.github.al0new0lf.carscanner.ui

import io.github.al0new0lf.carscanner.ui.CarScannerHarness.Companion.car
import io.github.al0new0lf.carscanner.ui.CarScannerHarness.Spy
import io.github.al0new0lf.obd.simulator.DemoScenario
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

/** What was typed, or asked, on one connection must not go to the next one as if nothing had happened. */
class ConsoleReconnectTest {

    @get:Rule
    internal val harness = CarScannerHarness()

    private val scanner get() = harness.scanner
    private val state get() = harness.state

    private val cars = List(3) { car(DemoScenario.IBIZA_RUNNING) }
    private val spies = cars.map { Spy(it) }
    private var opened = 0

    private fun connect() = harness.connect { spies[opened++] }

    private fun send(command: String, confirmed: Boolean = false): SendResult {
        val result = harness.main { scanner.sendRaw(command, confirmed) }
        harness.until("the reply to $command") { !state.consoleBusy }
        return result
    }

    /** As the Live tab or a trip notices it. */
    private fun loseConnection() {
        val current = opened - 1
        cars[current].close()
        harness.main { scanner.startPolling() }
        harness.until("drop") { state.connection is ConnectionState.Reconnecting }
        harness.main { scanner.stopPolling() }
    }

    private fun reconnect() = harness.until("reconnection") { harness.isConnected }

    private fun String.plain() = filterNot { it in '\u2066'..'\u2069' }

    private val console get() = state.console.map { it.text.inEnglish().plain() }

    private val destination get() = (state.confirming as PendingWrite.Typed).destination!!.inEnglish().plain()

    private val toAll = "It goes to every computer that takes standard requests: no header (ATSH) is set."

    private fun assertNotSent(command: String, car: Int) = assertFalse("$command in ${spies[car].sent}", command in spies[car].sent)

    @Test
    fun `a command that the app doesn't know is only sent once confirmed`() {
        connect()
        for (command in listOf("B00102", "VTSET")) {
            assertEquals(SendResult.NeedsConfirmation, send(command))
            assertFalse((state.confirming as PendingWrite.Typed).known)
            assertNotSent(command, car = 0)
            assertEquals(SendResult.Sent, send(command, confirmed = true))
            assertTrue(command in spies[0].sent)
        }
        assertEquals(SendResult.Sent, send("ATRV"))
        assertEquals(SendResult.NeedsConfirmation, send("04"))
        assertTrue((state.confirming as PendingWrite.Typed).known)
    }

    @Test
    fun `a clear meant for one module isn't sent to every computer after a reconnection`() {
        connect()
        send("ATSH7E1")
        loseConnection()
        val notice = "The connection was lost. These settings typed before no longer apply: ATSH7E1. " +
            "Type them again once the app has reconnected, if you still need them."
        assertEquals(notice, console.last())
        reconnect()
        assertEquals(notice, console.last())

        assertEquals(SendResult.HeldBack, send("14FFFFFF", confirmed = true))
        assertEquals(
            "14FFFFFF was not sent: these settings, typed before the connection was lost, no longer apply: ATSH7E1. " +
                "Type them again first, or send 14FFFFFF again to send it without them. $toAll",
            console.last(),
        )
        assertNull(state.confirming)

        assertEquals(SendResult.NeedsConfirmation, send("14FFFFFF"))
        assertEquals(toAll, destination)
        assertNotSent("14FFFFFF", car = 1)
        assertEquals(SendResult.Sent, send("14FFFFFF", confirmed = true))
        assertTrue("14FFFFFF" in spies[1].sent)
    }

    @Test
    fun `a read is held back once, and commands for the adapter aren't`() {
        connect()
        send("ATSH7E1")
        loseConnection()
        reconnect()
        assertEquals(SendResult.Sent, send("ATRV"))
        assertEquals(SendResult.HeldBack, send("0902"))
        assertEquals(SendResult.Sent, send("0902"))
    }

    @Test
    fun `the setting typed again applies as before`() {
        connect()
        send("ATSH7E1")
        loseConnection()
        reconnect()
        send("ATSH7E1")
        assertEquals(SendResult.NeedsConfirmation, send("14FFFFFF"))
        assertEquals("It goes where the settings typed before send it: ATSH7E1.", destination)
        send("14FFFFFF", confirmed = true)
        val sent = spies[1].sent
        assertTrue(sent.toString(), sent.lastIndexOf("ATSH7E1") in 0 until sent.lastIndexOf("14FFFFFF"))
    }

    @Test
    fun `two reconnections in a row are still told`() {
        connect()
        send("ATSH7E1")
        loseConnection()
        reconnect()
        loseConnection()
        reconnect()
        assertEquals(SendResult.HeldBack, send("14FFFFFF"))
        assertTrue(console.last(), "ATSH7E1" in console.last())
    }

    @Test
    fun `a setting lost with the connection is told too`() {
        connect()
        cars[0].dropsAt = "ATSH7E1"
        cars[0].replies["ATSH7E1"] = "OK"
        send("ATSH7E1")
        assertEquals("Connection lost.", console.last())
        reconnect()
        assertEquals(SendResult.HeldBack, send("14FFFFFF"))
        assertTrue(console.last(), "ATSH7E1" in console.last())
    }

    @Test
    fun `without settings nothing is held back`() {
        connect()
        send("0100")
        loseConnection()
        reconnect()
        assertEquals(SendResult.Sent, send("0100"))
        assertEquals(SendResult.NeedsConfirmation, send("04"))
        assertEquals(toAll, destination)
    }

    @Test
    fun `a question on the Console ends with its connection`() {
        connect()
        assertEquals(SendResult.NeedsConfirmation, send("04"))
        loseConnection()
        assertNull(state.confirming)
        assertEquals("04 was not sent: the connection was lost before you confirmed it.", console.last())
        reconnect()
        // A tap on a dialog that hasn't gone yet.
        assertEquals(SendResult.NeedsConfirmation, send("04", confirmed = true))
        assertNotSent("04", car = 0)
        assertNotSent("04", car = 1)
    }

    @Test
    fun `the question about the fault codes ends with its connection`() {
        connect()
        harness.main { scanner.askToClearCodes() }
        assertEquals(PendingWrite.ClearCodes, state.confirming)
        loseConnection()
        assertNull(state.confirming)
        assertEquals(
            "The fault codes were not cleared: the connection was lost before you confirmed. " +
                "To clear them, tap Clear codes again once the app has reconnected.",
            state.dtc.message!!.inEnglish(),
        )
        reconnect()
        assertFalse(harness.main { scanner.clearTroubleCodes() })
        assertNotSent("04", car = 1)

        harness.main { scanner.askToClearCodes() }
        assertTrue(harness.main { scanner.clearTroubleCodes() })
        assertNull(state.confirming)
        harness.until("the clear") { !state.dtc.loading }
        assertTrue("04" in spies[1].sent)
    }

    @Test
    fun `a question doesn't outlive a disconnection or the screen`() {
        connect()
        send("ATSH7E1")
        send("04")
        harness.main { scanner.disconnect() }
        assertNull(state.confirming)
        assertFalse(harness.main { scanner.askToClearCodes(); scanner.clearTroubleCodes() })

        connect()
        assertEquals(emptyList<ConsoleLine>(), state.console)
        assertEquals(SendResult.NeedsConfirmation, send("04"))
        assertEquals(toAll, destination)
        harness.main { scanner.startPolling() }
        harness.until("live values") { state.live[0x0C]?.available == true }
        harness.main { scanner.startRecording() }
        harness.until("trip") { state.recording != null }
        harness.main { scanner.onUiDetached() }
        assertNull(state.confirming)
        assertTrue(harness.isConnected)
        harness.main { scanner.onUiAttached() }
    }

    @Test
    fun `cancelling sends nothing, and another command needs its own confirmation`() {
        connect()
        send("04")
        harness.main { scanner.cancelWrite() }
        assertEquals(SendResult.NeedsConfirmation, send("04", confirmed = true))
        assertEquals(SendResult.NeedsConfirmation, send("14FFFFFF", confirmed = true))
        assertNotSent("04", car = 0)
        assertNotSent("14FFFFFF", car = 0)
    }
}
