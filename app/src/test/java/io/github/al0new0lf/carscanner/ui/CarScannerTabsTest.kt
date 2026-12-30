package io.github.al0new0lf.carscanner.ui

import io.github.al0new0lf.carscanner.obdb.SignalRef
import io.github.al0new0lf.carscanner.obdb.vehicleFromRepo
import io.github.al0new0lf.carscanner.ui.CarScannerHarness.Companion.car
import io.github.al0new0lf.carscanner.ui.CarScannerHarness.Spy
import io.github.al0new0lf.obd.ModuleAddress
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
import java.io.File

/** What the tabs ask of [CarScanner] once connected: trips, codes, modules, car data, the used-car check. */
class CarScannerTabsTest {

    @get:Rule
    internal val harness = CarScannerHarness()

    private val scanner get() = harness.scanner
    private val state get() = harness.state

    private val adapter = Spy(car(DemoScenario.IBIZA_RUNNING))
    private val modules = DemoScenario.IBIZA_RUNNING.moduleAddresses

    private fun connect() = harness.connect(modules = modules) { adapter }

    private fun openLive() {
        harness.main { scanner.startPolling() }
        harness.until("live values") { state.live[RPM]?.available == true }
    }

    private fun count(command: String) = synchronized(adapter.sent) { adapter.sent.count { it == command } }

    // ---- Trips ----

    @Test
    fun `a trip records what was on screen when it started, hidden later or not`() {
        connect()
        harness.main { scanner.setPidVisible(SPEED, false) }
        openLive()
        harness.main { scanner.startRecording(); scanner.startRecording() }
        harness.until("rows") { (state.recording?.rows ?: 0) > 1 }
        harness.main { scanner.setPidVisible(RPM, false); scanner.setPidVisible(SPEED, true) }
        val rows = state.recording!!.rows
        harness.until("more rows") { (state.recording?.rows ?: 0) > rows + 2 }
        harness.main { scanner.stopRecording() }

        val file = File(harness.files, "trips").listFiles()!!.single()
        val lines = file.readLines().map { it.split(',') }
        val rpm = lines[0].indexOf("Engine speed (rpm)")
        assertFalse("Vehicle speed (km/h)" in lines[0])
        assertTrue(lines[0].toString(), rpm > 0)
        assertNotEquals("still read, off the screen", "", lines.last()[rpm])
        harness.until("the trip in the list") { state.trips?.map { it.file } == listOf(file) }

        harness.main { scanner.deleteTrip(state.trips!!.single()) }
        harness.until("an empty list") { state.trips?.isEmpty() == true }
        assertFalse(file.exists())
    }

    @Test
    fun `a trip that can't start says why, and leaves no file`() {
        connect()
        val trips = File(harness.files, "trips")
        harness.until("the list") { !trips.exists() || trips.delete() }
        trips.writeText("not a folder")
        harness.main { scanner.startRecording() }
        harness.until("the reason") { state.tripMessage != null }
        assertTrue(state.tripMessage!!.inEnglish(), state.tripMessage!!.inEnglish().startsWith("Couldn't start recording: "))
        assertNull(state.recording)

        trips.delete()
        harness.main { scanner.consumeTripMessage(); scanner.startRecording() }
        harness.until("a trip after all") { state.recording != null }
    }

    @Test
    fun `Record trip as the connection drops says so`() {
        var calls = 0
        harness.connect { if (calls++ == 0) adapter else awaitCancellation() }
        openLive()
        adapter.close()
        harness.until("the drop") { state.connection is ConnectionState.Reconnecting }
        harness.main { scanner.startRecording() }
        assertEquals("Couldn't start recording: the connection to the adapter was lost", state.tripMessage!!.inEnglish())
        assertTrue(File(harness.files, "trips").listFiles().isNullOrEmpty())
    }

    // ---- Codes ----

    @Test
    fun `codes are read, and only cleared once the user has said so`() {
        connect()
        harness.main { scanner.readTroubleCodes() }
        harness.until("codes") { state.dtc.report != null && !state.dtc.loading }
        assertEquals(2, state.dtc.report!!.stored.size)
        assertNotNull(state.dtc.freezeFrame)
        assertNotNull(state.dtc.readiness)

        assertFalse("nobody asked", harness.main { scanner.clearTroubleCodes() })
        harness.main { scanner.askToClearCodes(); scanner.cancelWrite() }
        assertFalse("cancelled", harness.main { scanner.clearTroubleCodes() })
        assertEquals(0, count("04"))

        harness.main { scanner.askToClearCodes() }
        assertEquals(PendingWrite.ClearCodes, state.confirming)
        assertTrue(harness.main { scanner.clearTroubleCodes() })
        assertNull(state.confirming)
        harness.until("the codes read again") { state.dtc.message != null && !state.dtc.loading }
        assertEquals(emptyList<String>(), state.dtc.report!!.stored)
        assertEquals(1, count("04"))
    }

    /** The ignition is only a likely reason if the car says nothing at all. */
    @Test
    fun `a car that answers anything else isn't told to be switched on`() {
        val car = car(DemoScenario.IBIZA_RUNNING)
        harness.connect(modules = modules) { car }
        fun read(): String {
            harness.main { scanner.readTroubleCodes() }
            harness.until("codes") { state.dtc.message != null && !state.dtc.loading }
            assertNull(state.dtc.report)
            return state.dtc.message!!.inEnglish()
        }
        fun check(): String {
            harness.main { scanner.runUsedCarCheck() }
            harness.until("the check") { state.check.message != null && !state.check.running }
            assertNull(state.check.result)
            return state.check.message!!.inEnglish()
        }
        for ((reply, reason) in listOf("NO DATA" to "no answer", "CAN ERROR" to "the adapter replied \"CAN ERROR\"")) {
            car.replies["03"] = reply
            val expected = "The car answers other requests, but its fault codes couldn't be read: $reason. Try again."
            assertEquals(expected, read())
            assertEquals(expected, check())
        }

        for (request in listOf("0100", "0101", "03")) car.replies[request] = "NO DATA"
        assertTrue(read(), "Turn the ignition ON" in read())
        assertTrue(check(), "Turn the ignition ON" in check())
    }

    // ---- Modules ----

    @Test
    fun `a module scan finds the car's modules and can be stopped`() {
        connect()
        harness.main { scanner.scanModules() }
        harness.until("the first module") { state.modules.checked > 0 }
        harness.main { scanner.stopModuleScan() }
        harness.until("the end") { !state.modules.scanning }
        assertEquals("Scan stopped.", state.modules.message!!.inEnglish())
        assertNull(state.modules.results)

        harness.main { scanner.scanModules() }
        harness.until("results", seconds = 90) { state.modules.results != null && !state.modules.scanning }
        assertEquals(modules.toSet(), state.modules.results!!.map { it.address }.toSet())
    }

    @Test
    fun `addresses the user added are kept, once each`() {
        val address = ModuleAddress(0x6F1, 0x640, extendedAddress = 0x40)
        harness.main { scanner.addModuleAddress(address); scanner.addModuleAddress(address) }
        assertEquals(listOf(address), state.modules.userAddresses)
        harness.restart()
        assertEquals(listOf(address), state.modules.userAddresses)
        harness.main { scanner.removeModuleAddress(address) }
        harness.restart()
        assertEquals(emptyList<ModuleAddress>(), state.modules.userAddresses)
    }

    // ---- Used-car check ----

    @Test
    fun `the used-car check only reads`() {
        connect()
        harness.main { scanner.runUsedCarCheck() }
        assertTrue(state.check.running)
        harness.until("the check", seconds = 120) { state.check.result != null && !state.check.running }
        assertNull(state.check.step)
        assertNotNull(harness.main { scanner.usedCarReport() })

        val reads = setOf("01", "02", "03", "06", "07", "09", "0A", "10", "19", "22", "3E")
        val others = synchronized(adapter.sent) { adapter.sent.toList() }.filter { !it.startsWith("AT") && !it.startsWith("ST") && it.take(2) !in reads }
        assertEquals(emptyList<String>(), others.filter { it.isNotBlank() })
    }

    @Test
    fun `stopping the check leaves no half of a verdict`() {
        connect()
        harness.main { scanner.runUsedCarCheck() }
        harness.until("some of it") { count("03") > 0 }
        harness.main { scanner.stopUsedCarCheck() }
        harness.until("the end") { !state.check.running }
        assertNull(state.check.result)
        assertNull(harness.main { scanner.usedCarReport() })
        assertNotNull(state.check.message)
    }

    // ---- Settings ----

    @Test
    fun `settings are kept, and the check's distances follow the unit`() {
        connect()
        harness.main { scanner.runUsedCarCheck() }
        harness.until("the check", seconds = 120) { state.check.result != null && !state.check.running }
        val miles = state.settings.copy(units = state.settings.units.copy(distance = DistanceUnit.Miles))
        harness.main { scanner.updateSettings(miles) }
        assertEquals(DistanceUnit.Miles, state.check.result!!.distanceUnit)
        harness.restart()
        assertEquals(miles, state.settings)
    }

    // ---- Car data ----

    private val ibiza = vehicleFromRepo("SEAT-Ibiza")!!
    private val part = SignalRef("PART", "7E0 22F187")

    /** As if downloaded before: a test must not use the network. */
    private fun definitions(json: String) {
        File(harness.files, "obdb/signalsets/${ibiza.repo}.json").apply { parentFile!!.mkdirs() }.writeText(json)
    }

    private fun chooseCar() {
        definitions(DEFINITIONS)
        harness.main { scanner.chooseVehicle(ibiza) }
        harness.until("definitions") { state.carData.signalSet != null }
    }

    @Test
    fun `the chosen car's values are read, and its choice is kept`() {
        chooseCar()
        connect()
        harness.main { scanner.readCarValues() }
        harness.until("values") { state.carData.values.isNotEmpty() && !state.carData.reading }
        assertEquals(listOf("SIM0ENG0001"), state.carData.values.map { it.text })
        assertNotNull(state.carData.message)

        harness.restart()
        assertEquals(ibiza, state.carData.vehicle)
        harness.until("definitions") { state.carData.signalSet != null }
        assertEquals("another connection may be another car", 0, state.carData.values.size)
    }

    @Test
    fun `a car value on the Live tab is read there and stays while a trip records it`() {
        chooseCar()
        connect()
        assertEquals(LivePinResult.Done, harness.main { scanner.setCarValueOnLive(part, onLive = true) })
        val tile = state.dashboardPids.single { it.signal != null }.pid
        openLive()
        harness.until("the car's value") { state.live[tile]?.value == "SIM0ENG0001" }

        harness.main { scanner.startRecording() }
        harness.until("rows") { (state.recording?.rows ?: 0) > 1 }
        assertEquals(LivePinResult.Recorded, harness.main { scanner.setCarValueOnLive(part, onLive = false) })
        assertEquals(setOf(part), state.carData.onLive)
        harness.main { scanner.stopRecording() }

        assertEquals(LivePinResult.Done, harness.main { scanner.setCarValueOnLive(part, onLive = false) })
        assertTrue(state.dashboardPids.none { it.signal != null })
        assertFalse(tile in state.live)
    }

    @Test
    fun `whatever changes on the Car data tab, a recorded value keeps its column`() {
        chooseCar()
        connect()
        harness.main { scanner.setCarValueOnLive(part, onLive = true) }
        val tile = state.dashboardPids.single { it.signal != null }
        openLive()
        harness.main { scanner.startRecording() }
        harness.until("rows") { (state.recording?.rows ?: 0) > 1 }

        val other = vehicleFromRepo("SEAT-Leon")!!
        harness.main { scanner.deleteDownloadedCarData() }
        harness.until("no definitions") { state.carData.signalSet == null }
        assertEquals("downloaded data deleted", listOf(tile.signal), state.dashboardPids.mapNotNull { it.signal })
        File(harness.files, "obdb/signalsets/${other.repo}.json").apply { parentFile!!.mkdirs() }.writeText("""{ "commands": [] }""")
        harness.main { scanner.chooseVehicle(other) }
        harness.until("the other car's definitions") { state.carData.signalSet != null }
        assertEquals("another car chosen", listOf(tile.signal), state.dashboardPids.mapNotNull { it.signal })
        assertEquals(LivePinResult.Recorded, harness.main { scanner.setCarValueOnLive(part, onLive = false) })
        val rows = state.recording!!.rows
        harness.until("more rows") { (state.recording?.rows ?: 0) > rows + 5 }

        harness.main { scanner.stopRecording() }
        assertTrue("only for the trip", state.dashboardPids.none { it.signal != null })
        val last = File(harness.files, "trips").listFiles()!!.single().readLines().last()
        assertTrue(last, last.contains("SIM0ENG0001"))
    }

    private companion object {
        const val RPM = 0x0C
        const val SPEED = 0x0D
        val DEFINITIONS = """
            { "commands": [
              { "hdr": "7E0", "cmd": {"22": "F187"}, "freq": 60,
                "signals": [{"id": "PART", "path": "ECU", "name": "Part number", "fmt": {"len": 88, "max": 0, "unit": "ascii"}}]}
            ]}
        """.trimIndent()
    }
}
