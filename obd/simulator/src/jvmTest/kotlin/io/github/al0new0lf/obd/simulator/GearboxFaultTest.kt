package io.github.al0new0lf.obd.simulator

import io.github.al0new0lf.obd.DtcDescriptions
import io.github.al0new0lf.obd.ModuleAddress
import io.github.al0new0lf.obd.ObdClient
import io.github.al0new0lf.obd.ObdOptions
import io.github.al0new0lf.obd.Pids
import io.github.al0new0lf.obd.RecordingTransport
import io.github.al0new0lf.obd.TranscriptEvent
import io.github.al0new0lf.obd.readMonitorTests
import io.github.al0new0lf.obd.scanModules
import kotlinx.coroutines.runBlocking
import kotlin.random.Random
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

/** A car with two OBD-II ECUs: the gearbox turned on the light, the engine has nothing to report. */
class GearboxFaultTest {

    private val gearbox = ModuleAddress(0x7E1, 0x7E9)

    /** Added to the time the simulated car sees. */
    private var laterMs = 0L

    private val recorder = RecordingTransport(
        SimulatedElm327(DemoScenario.GEARBOX_FAULT, Random(42), clock = { System.nanoTime() / 1_000_000 + laterMs }),
    )

    private fun connected() = runBlocking {
        ObdClient(recorder, ObdOptions(allowWrites = true)).also { it.connect() }
    }

    @Test
    fun bothEcusAnswerInTheirOwnLines() = runBlocking {
        val client = connected()

        assertEquals("7E8024300\n7E90443010730", client.sendRaw("03"))
        assertEquals("7E8024700\n7E90447010720", client.sendRaw("07"))
        assertEquals("7E806410100076504\n7E906410181040000", client.sendRaw("0101"))
        assertEquals("7E906410080180000", client.sendRaw("0100").lines().last())
    }

    @Test
    fun theGearboxOnlyAnswersWhatItHas() = runBlocking {
        val client = connected()
        fun ecus(reply: String) = reply.lines().map { it.take(3) }.distinct()

        for (request in listOf("0105", "0120", "0902", "0600", "0A")) {
            assertEquals(listOf("7E8"), ecus(client.sendRaw(request)), request)
        }
        // Coolant, engine speed, fuel system: only the engine speed from the gearbox.
        val grouped = client.sendRaw("01050C03").lines()
        assertTrue(grouped[0].startsWith("7E8100941"), "$grouped")
        assertTrue(grouped[1].startsWith("7E904410C"), "between the frames of the engine's longer reply: $grouped")
        assertTrue(grouped[2].startsWith("7E821"), "$grouped")
        // Asked on its own address, it says that it doesn't have the VIN.
        client.sendRaw("ATSH7E1")
        assertEquals("7E9037F0911", client.sendRaw("0902"))
    }

    @Test
    fun repliesWithoutHeadersAreInLinesOfTheirOwnToo() = runBlocking {
        val client = connected()
        client.elm.send("ATH0")
        val lines = client.elm.send("01050C03")

        assertEquals(listOf("009", "0:4105"), listOf(lines[0], lines[1].take(6)))
        assertTrue(lines[2].startsWith("410C"), "$lines")
        assertTrue(lines[3].startsWith("1:"), "$lines")
    }

    @Test
    fun connectListsBothEcus() = runBlocking {
        val info = ObdClient(recorder).connect()

        assertEquals(listOf("7E8", "7E9"), info.ecus)
        assertEquals(SimulatedEcu.VIN, info.vin)
        assertEquals(SimulatedEcu.SUPPORTED_PIDS + setOf(0x20, 0x40), info.supportedPids)
    }

    @Test
    fun theLightAndTheCodesAreTheGearboxs() = runBlocking {
        val client = connected()

        val readiness = assertNotNull(client.readReadiness())
        assertTrue(readiness.milOn)
        assertEquals(1, readiness.storedCodeCount)
        assertEquals(7, readiness.supported.size)
        assertEquals(listOf("Evaporative system (EVAP)"), readiness.incomplete.map { it.name })
        assertEquals(1873, readiness.kmSinceClear)

        val codes = client.readTroubleCodes()
        assertEquals(listOf("P0730"), codes.stored)
        assertEquals(listOf("P0720"), codes.pending)
        assertTrue(codes.pendingKnown)
        assertNull(codes.permanent)
        for (code in codes.stored + codes.pending) assertNotNull(DtcDescriptions.describe(code).description, code)

        val frame = assertNotNull(client.readFreezeFrame())
        assertEquals("P0730", frame.dtc)
        assertEquals(mapOf(0x0C to "3150", 0x0D to "57"), frame.values.associate { it.pid to it.text })
    }

    @Test
    fun liveValuesAreTheEnginesAndStillGrouped() = runBlocking {
        val client = connected()
        laterMs = 35_000 // driving
        val pids = listOf(0x0C, 0x0D, 0x05, 0x04, 0x11, 0x42)
        val before = recorder.transcript().events.size

        val values = client.readPids(pids)

        assertEquals(pids, values.keys.toList())
        val exchange = recorder.transcript().events.drop(before)
        assertEquals(1, exchange.count { it.kind == TranscriptEvent.Kind.SENT }, "one request for the six")
        val lines = exchange.filter { it.kind == TranscriptEvent.Kind.RECEIVED }.joinToString("") { it.data }.split('\r')
        fun engineSpeedIn(line: String) = line.substringAfter("410C").take(4).chunked(2).map { it.toInt(16) }
        val engines = Pids[0x0C]!!.decode(engineSpeedIn(lines.first { it.startsWith("7E810") }))!!.text
        val gearboxs = Pids[0x0C]!!.decode(engineSpeedIn(lines.first { it.startsWith("7E9") }))!!.text
        assertEquals(engines, values.getValue(0x0C).text)
        assertTrue(engines != gearboxs, "both measured $engines: the test can't tell them apart")
    }

    @Test
    fun aClearReachesBothEcus() = runBlocking {
        val client = connected()
        client.clearTroubleCodes()

        val codes = client.readTroubleCodes()
        assertEquals(emptyList(), codes.stored + codes.pending)
        val readiness = assertNotNull(client.readReadiness())
        assertFalse(readiness.milOn)
        assertEquals(0, readiness.storedCodeCount)
        assertEquals(readiness.supported, readiness.incomplete)
        assertNull(assertNotNull(client.readFreezeFrame()).dtc)
        assertEquals(emptyList(), client.module(gearbox).readFaultCodes())
        assertEquals(setOf(0x50), client.module(gearbox).readFaultCodes(0xFF).map { it.status.bits }.toSet())

        // The engine has tested its components again, the gearbox hasn't.
        laterMs += 35_000
        assertTrue("Components" in client.readReadiness()!!.incomplete.map { it.name })
        laterMs += 600_000
        assertTrue(client.readReadiness()!!.allComplete)
        assertEquals(emptyList(), client.module(gearbox).readFaultCodes(0xFF)) // tested, and passed
        // Nothing was wrong with this engine: its misfire doesn't come back.
        assertEquals(emptyList(), client.readTroubleCodes().pending)
    }

    @Test
    fun theModuleScanShowsTheSameCodes() = runBlocking {
        val client = connected()
        val found = client.scanModules(DemoScenario.GEARBOX_FAULT.moduleAddresses)

        assertEquals(
            listOf("ENGINE", "GEARBOX", "ABS ESP", "AIRBAG", "BODY", "CLUSTER"),
            found.map { it.identification?.systemName },
        )
        assertEquals(emptyList(), found[0].faultCodes)
        val codes = found[1].faultCodes!!.associateBy { it.code }
        assertEquals(setOf("P0730", "P0720"), codes.keys)
        assertTrue(codes.getValue("P0730").status.run { confirmed && warningIndicator })
        assertTrue(codes.getValue("P0720").status.run { pending && !confirmed })
    }

    @Test
    fun clearingTheGearboxModuleTurnsTheLightOff() = runBlocking {
        val client = connected()
        client.module(gearbox).clearFaultCodes()

        assertFalse(client.readReadiness()!!.milOn)
        assertEquals(emptyList(), client.readTroubleCodes().stored)
        // The engine's self-tests didn't start again.
        assertEquals(1873, client.readReadiness()!!.kmSinceClear)
    }

    @Test
    fun theDetailedTestResultsAreTheEngines() = runBlocking {
        val results = assertNotNull(connected().readMonitorTests())
        assertEquals(setOf("7E8"), results.results.map { it.ecu }.toSet())
    }
}
