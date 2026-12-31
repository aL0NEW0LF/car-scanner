package io.github.al0new0lf.carscanner.obd

import io.github.al0new0lf.obd.AdapterInfo
import io.github.al0new0lf.obd.ObdClient
import io.github.al0new0lf.obd.ObdTransport
import io.github.al0new0lf.obd.simulator.DemoScenario
import io.github.al0new0lf.obd.simulator.SimulatedEcu
import io.github.al0new0lf.obd.simulator.SimulatedElm327
import kotlinx.coroutines.test.currentTime
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class KnownCarTest {

    private val vin = "TESTVIN0123456789"
    private val other = "TESTVIN0123456780"

    private fun info(
        vin: String? = this.vin,
        protocol: String = "ISO 15765-4 (CAN 11/500)",
        pids: Set<Int> = setOf(0x04, 0x0C, 0x0D),
        ecus: List<String> = listOf("7E8"),
    ) = AdapterInfo("ELM327 v2.1", protocol, batteryVoltage = null, vin, pids, ecus)

    private var asked = 0

    /** [reads]: the VINs that each further request finds. */
    private suspend fun KnownCar.recognise(info: AdapterInfo, vararg reads: List<String>) =
        recognise(info) { reads.getOrElse(asked++) { emptyList() } }

    @Test
    fun theSameVinIsTheSameCar() = runTest {
        // Whatever else changed: it answers on another bus, and part of its replies got lost.
        val found = KnownCar(info()).recognise(info(protocol = "ISO 9141-2", pids = setOf(0x05), ecus = listOf("10")))
        assertEquals(SameCar.Yes, found.same)
        assertEquals(0, asked)
    }

    @Test
    fun repliesLostWhileReconnectingTakeNothingAway() = runTest {
        val car = KnownCar(info(pids = setOf(0x0C, 0x33)).copy(batteryVoltage = 12.4))
        val found = car.recognise(info(pids = setOf(0x0C))).info
        assertEquals(setOf(0x0C, 0x33), found.supportedPids)
        assertEquals(12.4, found.batteryVoltage)
        // Nor does what was lost in the first connection stay lost.
        assertEquals(setOf(0x0C, 0x33, 0x46), car.recognise(info(pids = setOf(0x0C, 0x46))).info.supportedPids)
        // Another car has its own.
        assertEquals(setOf(0x0C), car.recognise(info(vin = other, pids = setOf(0x0C)), listOf(other)).info.supportedPids)
    }

    @Test
    fun anotherVinCountsOnceItWasReadTwice() = runTest {
        val found = KnownCar(info()).recognise(info(vin = other), listOf(other))
        assertEquals(SameCar.No, found.same)
        assertEquals(1, asked)
    }

    @Test
    fun aVinLostInTheHandshakeIsReadAgain() = runTest {
        val same = KnownCar(info()).recognise(info(vin = null), listOf(vin))
        assertEquals(SameCar.Yes, same.same)
        assertEquals(vin, same.info.vin)
        asked = 0
        val another = KnownCar(info()).recognise(info(vin = null), listOf(other), listOf(other))
        assertEquals(SameCar.No, another.same)
        assertEquals(other, another.info.vin)
    }

    @Test
    fun aGarbledVinIsNoProof() = runTest {
        assertEquals(SameCar.Yes, KnownCar(info()).recognise(info(vin = other), listOf(vin)).same)
        asked = 0
        // Read once, or never the same twice.
        assertEquals(SameCar.Unsure, KnownCar(info()).recognise(info(vin = other)).same)
        asked = 0
        assertEquals(SameCar.Unsure, KnownCar(info()).recognise(info(vin = other), listOf("TESTVIN0123456781"), listOf("TESTVIN0123456782")).same)
        asked = 0
        // Always the same, but not a VIN.
        val zeros = "0".repeat(17)
        assertEquals(SameCar.Yes, KnownCar(info()).recognise(info(vin = zeros), listOf(zeros), listOf(zeros)).same)
    }

    @Test
    fun aSecondHandGearboxHasItsOwnVin() = runTest {
        // The engine's reply was lost in the handshake: the gearbox's VIN stands there.
        assertEquals(SameCar.Yes, KnownCar(info()).recognise(info(vin = other), listOf(vin, other)).same)
    }

    @Test
    fun withoutAVinTheRestMustSayItTogether() = runTest {
        val kLine = info(vin = null, protocol = "ISO 14230-4 (KWP FAST)", ecus = listOf("10"))
        val can = info(pids = setOf(0x04, 0x0C, 0x5C))
        assertEquals(SameCar.No, KnownCar(kLine).recognise(can).same)
        assertEquals(SameCar.Unsure, KnownCar(kLine).recognise(info()).same)
        assertEquals(SameCar.Unsure, KnownCar(info(vin = null)).recognise(can).same)
        // A list of PIDs that didn't come in one of the handshakes.
        assertEquals(SameCar.Yes, KnownCar(info(vin = null)).recognise(info(vin = null, pids = setOf(0x04))).same)
        assertEquals(SameCar.Yes, KnownCar(info(vin = null, pids = setOf(0x04))).recognise(info(vin = null)).same)
        assertEquals(0, asked)
        assertEquals(SameCar.Unsure, KnownCar(info()).recognise(info(vin = null, pids = setOf(0x04))).same)
        assertEquals(SameCar.Yes, KnownCar(info()).recognise(info(vin = null)).same)
    }

    @Test
    fun theFirstVinFoundLaterIsRemembered() = runTest {
        val car = KnownCar(info(vin = null))
        assertEquals(SameCar.Yes, car.recognise(info()).same)
        assertEquals(SameCar.No, car.recognise(info(vin = other), listOf(other)).same)
    }

    @Test
    fun theSearchThatFoundTheBusDoesNotMatter() {
        assertEquals(busOf("ISO 15765-4 (CAN 11/500)"), busOf("AUTO, ISO 15765-4 (CAN 11/500)"))
        assertEquals(busOf("ISO 14230-4 (KWP FAST)"), busOf("AUTO, ISO 9141-2"))
        assertTrue(busOf("ISO 15765-4 (CAN 11/500)") != busOf("ISO 15765-4 (CAN 29/500)"))
        assertEquals(null, busOf("Unknown"))
    }

    @Test
    fun whatAVinLooksLike() {
        assertTrue(isPlausibleVin(vin))
        for (text in listOf("", "TESTVIN", "testvin0123456789", "TESTVIN01234567 9", "F".repeat(17))) assertFalse(text, isPlausibleVin(text))
    }

    @Test
    fun everyComputersVinIsRead() = runTest {
        val replies = mutableMapOf<String, String>()
        val simulator = SimulatedElm327(DemoScenario.IBIZA_RUNNING, clock = { currentTime })
        val adapter = object : ObdTransport by simulator {
            private var reply: String? = null

            override suspend fun write(bytes: ByteArray) {
                reply = replies[bytes.decodeToString().trim()]
                if (reply == null) simulator.write(bytes)
            }

            override suspend fun read(buffer: ByteArray): Int =
                reply?.let { "$it\r\r>".encodeToByteArray().copyInto(buffer).let { _ -> it.length + 3 } } ?: simulator.read(buffer)
        }
        val client = ObdClient(adapter).also { it.connect() }
        assertEquals(listOf(SimulatedEcu.VIN), client.readVins())
        fun frames(ecu: String, vin: String): String {
            val hex = "490201" + vin.map { "%02X".format(it.code) }.joinToString("")
            return "${ecu}1014${hex.take(12)}\r${ecu}21${hex.substring(12, 26)}\r${ecu}22${hex.substring(26)}"
        }
        replies["0902"] = frames("7E9", other) + "\r" + frames("7E8", vin)
        assertEquals(listOf(vin, other), client.readVins())
        replies["0902"] = "NO DATA"
        assertEquals(emptyList<String>(), client.readVins())
    }
}
