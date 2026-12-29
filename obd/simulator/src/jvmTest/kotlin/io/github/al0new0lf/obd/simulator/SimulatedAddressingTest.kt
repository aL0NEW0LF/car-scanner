package io.github.al0new0lf.obd.simulator

import io.github.al0new0lf.obd.ModuleAddress
import io.github.al0new0lf.obd.NegativeResponseException
import io.github.al0new0lf.obd.ObdClient
import io.github.al0new0lf.obd.ObdOptions
import io.github.al0new0lf.obd.UnsupportedAddressException
import io.github.al0new0lf.obd.WriteNotAllowedException
import io.github.al0new0lf.obd.scanModules
import io.github.al0new0lf.obd.scanModulesWithReport
import kotlinx.coroutines.runBlocking
import kotlin.random.Random
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertNotEquals
import kotlin.test.assertTrue

/** Modules at 29-bit addresses and behind extended ones, from a terminal app and through [ObdClient]. */
class SimulatedAddressingTest {

    private val junctionBox = ModuleAddress(0x6F1, 0x640, 0x40)

    private fun elm(scenario: DemoScenario, protocol: Char) = SimulatedElm327(scenario, Random(1)).apply {
        for (command in listOf("ATE0", "ATSP$protocol", "ATH1")) send(command)
    }

    private fun SimulatedElm327.send(command: String): List<String> = runBlocking {
        write("$command\r".encodeToByteArray())
        val reply = StringBuilder()
        val buffer = ByteArray(64)
        while ('>' !in reply) reply.append(buffer.decodeToString(0, read(buffer)))
        reply.toString().substringBefore('>').split('\r').filter { it.isNotBlank() }
    }

    private fun connected(scenario: DemoScenario = DemoScenario.CAN_29_BIT, allowWrites: Boolean = false) = runBlocking {
        ObdClient(SimulatedElm327(scenario, Random(42)), ObdOptions(allowWrites = allowWrites)).also { it.connect() }
    }

    // ---- 29-bit CAN ----

    @Test
    fun a29BitCarShowsWholeIdentifiers() {
        val elm = elm(DemoScenario.CAN_29_BIT, '7')
        assertTrue(elm.send("0100").single().startsWith("18 DA F1 10 06 41 00"))
        elm.send("ATSHDA18F1")
        elm.send("ATCRA18DAF118")
        assertEquals(listOf("18 DA F1 18 10 0A 62 F1 97 47 45 41", "18 DA F1 18 21 52 42 4F 58 00 00 00"), elm.send("22F197"))
    }

    @Test
    fun a29BitCarDoesNotAnswerOn11BitCan() {
        val elm = elm(DemoScenario.CAN_29_BIT, '6')
        assertTrue(elm.send("0100").none { "41 00" in it })
    }

    @Test
    fun connectingFindsThe29BitBus() = runBlocking {
        val client = ObdClient(SimulatedElm327(DemoScenario.CAN_29_BIT, Random(42)))
        val info = client.connect()

        assertEquals(listOf("18DAF110"), info.ecus)
        assertEquals(17, info.vin?.length)
        assertEquals(listOf(ModuleAddress.normalFixed(0x10)), client.obdModules)
        assertEquals("Vehicle speed", client.readPid(0x0D).name)
    }

    @Test
    fun aScanFindsTheModulesOfA29BitCar() = runBlocking {
        val client = connected()
        assertEquals(listOf("ENGINE"), client.scanModules().map { it.identification?.systemName })

        val found = client.scanModules(DemoScenario.CAN_29_BIT.moduleAddresses)
        assertEquals(listOf("ENGINE", "GEARBOX", "ABS ESP", "BATTERY"), found.map { it.identification?.systemName })
        assertEquals(listOf("C0035"), found[2].faultCodes?.map { it.code })

        // And back to the engine.
        assertTrue(client.sendRaw("010D").startsWith("18DAF11003410D"))
        assertTrue(client.readTroubleCodes().stored.isNotEmpty())
    }

    // ---- Extended addresses ----

    @Test
    fun aModuleBehindAnExtendedAddressNeedsItsOwnFlowControl() {
        val elm = elm(DemoScenario.IBIZA_RUNNING, '6')
        for (command in listOf("ATSH6F1", "ATCRA640")) elm.send(command)
        assertEquals(listOf("NO DATA"), elm.send("3E00"), "without its address")

        elm.send("ATCEA40")
        assertEquals(listOf("640 F1 02 7E 00"), elm.send("3E00"))
        assertEquals(listOf("640 F1 10 0E 62 F1 87 53 49"), elm.send("22F187"), "the rest never comes")

        for (command in listOf("ATFCSH6F1", "ATFCSD300000", "ATFCSM1")) elm.send(command)
        assertEquals(1, elm.send("22F187").size, "flow control for nobody")
        elm.send("ATFCSD40300000")
        assertEquals(
            listOf("640 F1 10 0E 62 F1 87 53 49", "640 F1 21 4D 30 4A 42 45 30", "640 F1 22 30 30 31 00 00 00"),
            elm.send("22F187"),
        )
    }

    /** What the write guard is about: the engine takes the address for the length. */
    @Test
    fun anExtendedAddressMakesAnotherRequestForOtherModules() {
        val elm = elm(DemoScenario.IBIZA_RUNNING, '6')
        val noCodes = listOf("7E8 02 43 00")
        assertNotEquals(noCodes, elm.send("03"))
        elm.send("ATCEA04")
        elm.send("1800FF00")
        elm.send("ATCEA")
        assertEquals(noCodes, elm.send("03"), "04 has cleared them")
    }

    @Test
    fun clientReadsAModuleBehindAnExtendedAddress() = runBlocking {
        val client = connected(DemoScenario.IBIZA_RUNNING)
        val before = client.readTroubleCodes()
        val module = client.module(junctionBox)

        assertEquals("SIM0JBE0001", module.readIdentification().partNumber)
        assertEquals(listOf("B1234"), module.readFaultCodes().map { it.code })
        assertEquals(0x31, assertFailsWith<NegativeResponseException> { module.readIdentifier(0x1234) }.code)
        assertFailsWith<WriteNotAllowedException> { module.clearFaultCodes() }

        assertEquals(before, client.readTroubleCodes())
        val found = client.scanModules(listOf(junctionBox) + ModuleAddress.OBD_ECUS)
        assertEquals(listOf("JUNCTION BOX", "ENGINE", "GEARBOX"), found.map { it.identification?.systemName })
    }

    @Test
    fun aCloneWithoutExtendedAddressesSaysSo() = runBlocking {
        val client = connected(DemoScenario.FLAKY_CLONE)

        val report = client.scanModulesWithReport(listOf(junctionBox))

        assertTrue(report.unanswered.single().attempts.single() is UnsupportedAddressException)
        assertEquals("Vehicle speed", client.readPid(0x0D).name)
    }

    @Test
    fun everyDemoCarHasTheModulesItLists() = runBlocking {
        for (scenario in listOf(DemoScenario.IBIZA_RUNNING, DemoScenario.CAN_29_BIT)) {
            val client = connected(scenario)
            assertTrue(scenario.moduleAddresses.all(client::canReach))
            assertEquals(scenario.moduleAddresses, client.scanModules(scenario.moduleAddresses).map { it.address })
        }
    }
}
