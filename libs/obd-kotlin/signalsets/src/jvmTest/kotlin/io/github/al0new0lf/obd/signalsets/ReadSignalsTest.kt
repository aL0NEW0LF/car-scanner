package io.github.al0new0lf.obd.signalsets

import io.github.al0new0lf.obd.NoDataException
import io.github.al0new0lf.obd.ObdClient
import io.github.al0new0lf.obd.ObdOptions
import io.github.al0new0lf.obd.simulator.DemoScenario
import io.github.al0new0lf.obd.simulator.SimulatedElm327
import kotlinx.coroutines.runBlocking
import kotlin.random.Random
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith

/** End to end: signal-set commands sent through ObdClient to the simulated car's modules. */
class ReadSignalsTest {

    private fun connected() = runBlocking {
        ObdClient(SimulatedElm327(DemoScenario.IBIZA_RUNNING, Random(42)), ObdOptions()).also { it.connect() }
    }

    // Our own test file, written for the simulated car's identification data.
    private val signalSet = SignalSet.parse(
        """
        { "commands": [
          { "hdr": "7E0", "cmd": {"22": "F187"}, "freq": 60,
            "signals": [{"id": "PART", "name": "Part number", "fmt": {"len": 88, "max": 0, "unit": "ascii"}}]},
          { "hdr": "760", "rax": "768", "cmd": {"22": "F197"}, "freq": 60, "din": "03", "dout": "01",
            "signals": [{"id": "SYSTEM", "name": "System", "fmt": {"len": 56, "max": 0, "unit": "ascii"}},
                        {"id": "FIRST", "name": "First letter", "fmt": {"len": 8, "max": 255, "unit": "hex"}}]},
          { "hdr": "7A0", "rax": "7A8", "cmd": {"22": "F187"}, "freq": 60,
            "signals": [{"id": "NOBODY", "name": "Nobody", "fmt": {"len": 8, "max": 255, "unit": "scalar"}}]},
          { "hdr": "18DA10F1", "cmd": {"22": "F187"}, "freq": 60,
            "signals": [{"id": "EXTENDED", "name": "A header with 8 digits", "fmt": {"len": 8, "max": 255, "unit": "scalar"}}]}
        ]}
        """.trimIndent(),
    )

    @Test
    fun readsAModuleWithTheStandardPair() = runBlocking {
        val values = connected().readSignals(signalSet.commands[0])
        assertEquals(listOf("SIM0ENG0001"), values.map { it.text })
    }

    @Test
    fun entersTheSessionTheCommandNeedsAndDecodesEverySignal() = runBlocking {
        // The ABS module also answers "response pending" first.
        val values = connected().readSignals(signalSet.commands[1])
        assertEquals(listOf("ABS ESP", "41"), values.map { it.text })
    }

    @Test
    fun aModuleThatIsNotThereIsNoData() = runBlocking {
        val client = connected()
        assertFailsWith<NoDataException> { client.readSignals(signalSet.commands[2]) }
        // The client still works afterwards.
        assertEquals("SIM0ENG0001", client.readSignals(signalSet.commands[0]).single().text)
    }

    private fun partNumberAt(address: String) = SignalSet.parse(
        """{ "commands": [{ $address, "cmd": {"22": "F187"}, "freq": 60,
             "signals": [{"id": "PART", "name": "Part number", "fmt": {"len": 88, "max": 0, "unit": "ascii"}}]}]}""",
    ).commands.single()

    @Test
    fun readsModulesOn29BitCan() = runBlocking {
        val client = ObdClient(SimulatedElm327(DemoScenario.CAN_29_BIT, Random(42)), ObdOptions()).also { it.connect() }
        assertEquals("SIM0TCU0001", client.readSignals(partNumberAt(""""hdr": "DA18", "rax": "18"""")).single().text)
        assertEquals("SIM0BMS0001", client.readSignals(partNumberAt(""""hdr": "FC00", "rax": "FE007B", "pri": "17", "tst": "7B"""")).single().text)
        // One for another kind of car says so, before anything is sent.
        assertFailsWith<IllegalStateException> { client.readSignals(signalSet.commands[0]) }
        Unit
    }

    @Test
    fun readsAModuleBehindAnExtendedAddress() = runBlocking {
        val client = connected()
        assertEquals("SIM0JBE0001", client.readSignals(partNumberAt(""""hdr": "6F1", "eax": "40"""")).single().text)
        assertEquals("SIM0ENG0001", client.readSignals(signalSet.commands[0]).single().text)
    }

    @Test
    fun unsupportedAddressingIsRefusedBeforeSendingAnything() = runBlocking {
        assertFailsWith<IllegalArgumentException> { connected().readSignals(signalSet.commands[3]) }
        Unit
    }
}
