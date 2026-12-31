package io.github.al0new0lf.obd.simulator

import io.github.al0new0lf.obd.AdapterCapability
import io.github.al0new0lf.obd.AdapterFamily
import io.github.al0new0lf.obd.AdapterIdentity
import io.github.al0new0lf.obd.ModuleAddress
import io.github.al0new0lf.obd.ObdClient
import io.github.al0new0lf.obd.identifyAdapter
import kotlinx.coroutines.runBlocking
import kotlin.random.Random
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotNull
import kotlin.test.assertNull

/** What a client makes of each [SimulatedAdapter], and that it goes on working after asking. */
class SimulatedAdapterTest {

    private fun identify(simulator: SimulatedElm327): AdapterIdentity = runBlocking {
        val client = ObdClient(simulator)
        client.connect()
        val identity = client.identifyAdapter()
        assertNotNull(client.readPid(0x0C).value, "live data after the questions")
        assertNotNull(client.module(ModuleAddress(0x760, 0x768)).readIdentification().systemName)
        identity
    }

    private fun identify(adapter: SimulatedAdapter) = identify(SimulatedElm327(DemoScenario.IBIZA_RUNNING, adapter, Random(1)))

    @Test
    fun elm327CanDoEverything() {
        val identity = identify(SimulatedAdapter.ELM327)
        assertEquals(AdapterFamily.ELM327, identity.family)
        assertEquals(AdapterCapability.entries.associateWith { true }, identity.capabilities)
    }

    @Test
    fun stnChipIsRecognised() {
        val identity = identify(SimulatedAdapter.STN2120)
        assertEquals(AdapterFamily.STN, identity.family)
        assertEquals("STN2120 v5.6.19", identity.firmware)
        assertEquals("Simulated OBDLink r1.0", identity.description)
        assertEquals(AdapterCapability.entries.associateWith { true }, identity.capabilities)
    }

    @Test
    fun limitedCloneRefusesWhatItLacks() {
        val identity = identify(SimulatedAdapter.LIMITED_CLONE)
        assertEquals(AdapterFamily.CLONE, identity.family)
        assertEquals(false, identity.supports(AdapterCapability.EXTENDED_ADDRESSING))
        assertEquals(false, identity.supports(AdapterCapability.CUSTOM_FLOW_CONTROL))
        assertEquals(true, identity.supports(AdapterCapability.HEADERS))
    }

    @Test
    fun silentCloneKeepsWorking() {
        val identity = identify(SimulatedAdapter.SILENT_CLONE)
        assertEquals(AdapterFamily.UNKNOWN, identity.family)
        assertNull(identity.supports(AdapterCapability.CUSTOM_FLOW_CONTROL))
        assertEquals(true, identity.supports(AdapterCapability.BATTERY_VOLTAGE))
    }

    @Test
    fun flakyDemoIsALimitedClone() = runBlocking {
        val client = ObdClient(SimulatedElm327(DemoScenario.FLAKY_CLONE, Random(7)))
        client.connect()
        assertEquals(AdapterFamily.CLONE, client.identifyAdapter().family)
    }
}
