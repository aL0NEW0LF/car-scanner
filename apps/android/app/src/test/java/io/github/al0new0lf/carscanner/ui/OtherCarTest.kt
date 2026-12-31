package io.github.al0new0lf.carscanner.ui

import io.github.al0new0lf.carscanner.ui.CarScannerHarness.Companion.SECOND_VIN
import io.github.al0new0lf.carscanner.ui.CarScannerHarness.Companion.car
import io.github.al0new0lf.obd.AdapterInfo
import io.github.al0new0lf.obd.ModuleAddress
import io.github.al0new0lf.obd.ObdTransport
import io.github.al0new0lf.obd.simulator.DemoScenario
import io.github.al0new0lf.obd.simulator.SimulatedEcu
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

/** The adapter drops, and is in another car, or maybe, when it comes back. */
class OtherCarTest {

    @get:Rule
    internal val harness = CarScannerHarness()

    private val scanner get() = harness.scanner
    private val state get() = harness.state
    private val vin get() = (state.connection as? ConnectionState.Connected)?.info?.vin

    @Test
    fun `nothing of the first car is shown as the second one's`() {
        val first = car(DemoScenario.IBIZA_RUNNING)
        connect(first, car(DemoScenario.GEARBOX_FAULT, SECOND_VIN))
        val year = state.carData.modelYear
        harness.main { scanner.readTroubleCodes() }
        harness.until("codes") { state.dtc.report != null && !state.dtc.loading }
        harness.main { scanner.readMonitorTests() }
        harness.until("self-tests") { state.monitorTests.results != null && !state.monitorTests.reading }
        harness.main { scanner.scanModules() }
        harness.until("scan", 90) { state.modules.results != null && !state.modules.scanning }
        harness.main { scanner.runUsedCarCheck() }
        harness.until("check", 90) { state.check.result != null && !state.check.running }
        harness.main { scanner.sendRaw("010C", confirmed = false) }
        harness.until("reply") { state.console.size == 2 }
        harness.main { scanner.startPolling() }
        harness.until("live values") { state.live[0x0C]?.available == true }
        harness.main { scanner.stopPolling() }

        first.close()
        harness.main { scanner.readTroubleCodes() }
        harness.until("the second car") { vin == SECOND_VIN }

        assertEquals(DtcState(), state.dtc)
        assertEquals(MonitorTestsState(), state.monitorTests)
        assertNull(state.modules.results)
        assertNull(state.modules.message)
        assertEquals(CheckState(), state.check)
        assertEquals(emptyList<ConsoleLine>(), state.console)
        assertTrue(state.live.isEmpty() && state.history.isEmpty())
        assertEquals(otherCarNotice(tripEnded = false, carChosen = false), state.carNotice)
        assertNotNull(year)
        assertTrue("the year from the first car's VIN: $year", state.carData.modelYear != year)
        harness.main { scanner.readTroubleCodes() }
        harness.until("its own codes") { state.dtc.report != null && !state.dtc.loading }
    }

    @Test
    fun `a trip ends with the first car's values`() {
        val first = car(DemoScenario.IBIZA_RUNNING)
        connect(first, car(DemoScenario.IBIZA_RUNNING, SECOND_VIN))
        startTrip()
        first.close()
        harness.until("drop") { state.connection is ConnectionState.Reconnecting }
        val rows = state.recording!!.rows
        harness.until("the second car") { vin == SECOND_VIN }
        assertNull(state.recording)
        assertEquals("The adapter is now in another car, so the recording ended.", state.tripMessage!!.inEnglish())
        assertEquals(otherCarNotice(tripEnded = true, carChosen = false), state.carNotice)
        harness.until("live values") { state.live[0x0C]?.available == true }
        Thread.sleep(500)
        harness.main { scanner.refreshTrips() }
        harness.until("the trip in the list") { !state.trips.isNullOrEmpty() }
        // A row being written at the drop isn't counted yet.
        assertTrue("${state.trips!![0].rows} rows, $rows at the drop", state.trips!![0].rows in rows..rows + 1)
        harness.main { scanner.startRecording() }
        harness.until("a trip of its own") { (state.recording?.rows ?: 0) > 1 }
    }

    @Test
    fun `a trip in the pocket ends and releases the adapter`() {
        val first = car(DemoScenario.IBIZA_RUNNING)
        val second = CarScannerHarness.Spy(car(DemoScenario.IBIZA_RUNNING, SECOND_VIN))
        connect(first, second)
        startTrip()
        harness.main { scanner.stopPolling(); scanner.onUiDetached() }
        first.close()
        harness.until("the end of the trip") { state.recording == null }
        Thread.sleep(500)
        assertEquals(ConnectionState.Disconnected, state.connection)
        assertTrue("0902" in second.sent)
        assertFalse(second.sent.any { it.startsWith("010C") })
    }

    @Test
    fun `a VIN that got lost or garbled doesn't end the trip`() {
        val first = car(DemoScenario.IBIZA_RUNNING)
        val garbled = car(DemoScenario.IBIZA_RUNNING, SECOND_VIN)
        val lost = car(DemoScenario.IBIZA_RUNNING).apply { replies["0902"] = "NO DATA" }
        connect(first, onceWrong(garbled), lost)
        startTrip()
        first.close()
        harness.until("drop") { state.connection is ConnectionState.Reconnecting }
        harness.until("the car again") { harness.isConnected }
        moreRows()
        assertEquals(SimulatedEcu.VIN, vin)
        garbled.close()
        harness.until("second drop") { state.connection is ConnectionState.Reconnecting }
        harness.until("the car again") { harness.isConnected }
        moreRows()
        assertNull(vin)
        assertNull(state.tripMessage)
        assertNull(state.carNotice)
    }

    @Test
    fun `a car that can't be told from the first one goes on, with a hint`() {
        val first = car(DemoScenario.IBIZA_RUNNING)
        val second = car(DemoScenario.IBIZA_RUNNING).apply {
            replies["0902"] = "NO DATA"
            replies["0100"] = "7E806410098190000" // 10 (air flow), which the first one hasn't, and few of its others
        }
        connect(first, second)
        startTrip()
        first.close()
        harness.until("drop") { state.connection is ConnectionState.Reconnecting }
        harness.until("the car again") { harness.isConnected }
        moreRows()
        assertEquals(maybeOtherCarNotice(), state.carNotice)
        harness.main { scanner.dismissCarNotice() }
        assertNull(state.carNotice)
    }

    @Test
    fun `a finished check keeps the VIN it was made with`() {
        val first = car(DemoScenario.IBIZA_RUNNING).apply { replies["0902"] = "NO DATA" }
        connect(first, car(DemoScenario.IBIZA_RUNNING, SECOND_VIN))
        harness.main { scanner.runUsedCarCheck() }
        harness.until("check", 90) { state.check.result != null && !state.check.running }
        val check = state.check
        harness.main { scanner.startPolling() }
        first.close()
        harness.until("a car with a VIN") { vin == SECOND_VIN }
        assertEquals(check, state.check)
        assertNull(state.check.vin)
    }

    @Test
    fun `the diagnostics hold neither car's VIN`() {
        val first = car(DemoScenario.IBIZA_RUNNING)
        connect(first, car(DemoScenario.IBIZA_RUNNING, SECOND_VIN))
        harness.main { scanner.startPolling() }
        first.close()
        harness.until("the second car") { vin == SECOND_VIN }
        harness.main { scanner.prepareDiagnosticsLog() }
        harness.until("the log") { state.diagnosticsLog != null }
        val log = state.diagnosticsLog!!.readText().filterNot { it.isWhitespace() }
        assertTrue("0902" in log)
        for (vin in listOf(SimulatedEcu.VIN, SECOND_VIN)) {
            assertFalse(vin in log || vin.takeLast(7).map { "%02X".format(it.code) }.joinToString("") in log)
        }
        assertEquals("Connected", state.diagnostics!!.result)
    }

    @Test
    fun `nothing read from a car stays in the state, what the user chose does`() {
        val module = ModuleAddress(0x710, 0x77A)
        val before = UiState(
            carGone = true,
            roundMs = 100,
            hiddenPids = setOf(0x0C),
            modules = ModulesState(scanning = true, checked = 1, total = 2, userAddresses = listOf(module), demoAddresses = listOf(module)),
            carData = CarDataState(modelYear = 2012, reading = true, done = 1, total = 3, message = rawText("Reading"), includeUnverified = true),
            consoleBusy = true,
            dtc = DtcState(loading = true),
        )
        val info = AdapterInfo("ELM327 v1.5", "ISO 15765-4 (CAN 11/500)", null, SECOND_VIN, setOf(0x0C), listOf("7E8"))
        assertEquals(
            UiState(
                hiddenPids = setOf(0x0C),
                modules = ModulesState(userAddresses = listOf(module)),
                carData = CarDataState(modelYear = 2012, includeUnverified = true),
            ),
            before.forNewCar(info, demoAddresses = emptyList(), notice = null),
        )
    }

    @Test
    fun `a check that was running says nothing about the second car`() {
        val first = car(DemoScenario.IBIZA_RUNNING)
        connect(first, car(DemoScenario.GEARBOX_FAULT, SECOND_VIN))
        harness.main {
            scanner.runUsedCarCheck()
            scanner.scanModules()
            scanner.readMonitorTests()
            scanner.readTroubleCodes()
        }
        Thread.sleep(300)
        first.close()
        harness.until("the second car") { vin == SECOND_VIN }
        Thread.sleep(500)
        assertEquals(CheckState(), state.check)
        assertEquals(DtcState(), state.dtc)
        assertEquals(MonitorTestsState(), state.monitorTests)
        assertNull(state.modules.message)
        assertFalse(state.modules.scanning)
    }

    @Test
    fun `the first car coming back is another one again`() {
        val first = car(DemoScenario.IBIZA_RUNNING)
        val second = car(DemoScenario.GEARBOX_FAULT, SECOND_VIN)
        connect(first, second, car(DemoScenario.IBIZA_RUNNING))
        harness.main { scanner.startPolling() }
        first.close()
        harness.until("the second car") { vin == SECOND_VIN }
        harness.main { scanner.readTroubleCodes() }
        harness.until("codes") { state.dtc.report != null && !state.dtc.loading }
        second.close()
        harness.until("the first car") { vin == SimulatedEcu.VIN }
        assertEquals(DtcState(), state.dtc)
    }

    private fun connect(vararg cars: ObdTransport) {
        var calls = 0
        harness.connect { cars[calls++] }
    }

    /** [car], whose VIN is only the wrong one the first time it is asked. */
    private fun onceWrong(car: DtcActionsTest.FaultyAdapter) = object : ObdTransport by car {
        private var asked = 0

        override suspend fun write(bytes: ByteArray) {
            if (bytes.decodeToString().trim() == "0902" && ++asked == 2) car.replies.remove("0902")
            car.write(bytes)
        }
    }

    private fun startTrip() {
        harness.main { scanner.startPolling() }
        harness.until("live values") { state.live[0x0C]?.available == true }
        harness.main { scanner.startRecording() }
        moreRows()
    }

    private fun moreRows() {
        val rows = state.recording?.rows ?: 0
        harness.until("more rows") { (state.recording?.rows ?: 0) > rows + 1 }
    }
}
