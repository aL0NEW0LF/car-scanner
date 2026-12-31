package io.github.al0new0lf.obd

import kotlinx.coroutines.test.runTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

/** The check-engine light and the self-tests when several ECUs report them. */
class ReadinessTest {

    /** What the client reads if the ECUs answer PID 01 with [lines]: headers on, 11-bit CAN. */
    private suspend fun read(vararg lines: String): Readiness? {
        val adapter = ScriptedAdapter(mapOf("0100" to listOf("7E8 06 41 00 00 00 00 01"), "0101" to lines.toList()))
        return ObdClient(adapter).also { it.connect() }.readReadiness()
    }

    private fun Readiness.withStatus(status: MonitorStatus) = monitors.filter { it.status == status }.map { it.name }

    @Test
    fun theLightIsOnIfAnyEcuAsksForIt() = runTest {
        for (lines in listOf(
            arrayOf("7E8 06 41 01 00 07 65 00", "7E9 06 41 01 81 00 00 00"),
            arrayOf("7E9 06 41 01 81 00 00 00", "7E8 06 41 01 00 07 65 00"), // the gearbox was faster
        )) {
            val readiness = assertNotNull(read(*lines))
            assertTrue(readiness.milOn)
            assertEquals(1, readiness.storedCodeCount)
            // The self-tests are the engine's.
            assertEquals(7, readiness.supported.size)
            assertTrue(readiness.allComplete)
        }
    }

    @Test
    fun theLightIsOffIfNoEcuAsksForIt() = runTest {
        assertFalse(assertNotNull(read("7E8 06 41 01 00 07 65 00", "7E9 06 41 01 00 00 00 00")).milOn)
    }

    @Test
    fun storedCodesAreAddedUp() = runTest {
        val readiness = assertNotNull(read("7E8 06 41 01 82 07 65 00", "7E9 06 41 01 01 00 00 00"))
        assertTrue(readiness.milOn)
        assertEquals(3, readiness.storedCodeCount)
    }

    @Test
    fun aSelfTestIsCompleteOnceEveryEcuHasRunIt() = runTest {
        // Both have "Components": incomplete in the gearbox. EVAP is only in the engine.
        val readiness = assertNotNull(read("7E8 06 41 01 00 07 65 04", "7E9 06 41 01 00 44 00 00"))
        assertEquals(listOf("Components", "Evaporative system (EVAP)"), readiness.incomplete.map { it.name })
        assertEquals(7, readiness.supported.size)
        assertEquals(11, readiness.monitors.size)
    }

    @Test
    fun aDieselsGearboxNeedNotSayThatItIsADiesel() = runTest {
        val readiness = assertNotNull(read("7E8 06 41 01 00 0F C2 40", "7E9 06 41 01 00 04 00 00"))
        assertTrue(readiness.compressionIgnition)
        assertEquals(listOf("Particulate filter (DPF)"), readiness.withStatus(MonitorStatus.Incomplete))
        // No tests of a petrol engine, not even as missing.
        assertEquals(9, readiness.monitors.size)
    }

    @Test
    fun oneEcuIsReadAsBefore() = runTest {
        assertEquals(Readiness.parse(listOf(0x82, 0x27, 0x65, 0x24)), read("7E8 06 41 01 82 27 65 24"))
    }

    @Test
    fun unusableRepliesAreLeftOut() = runTest {
        assertNull(read("NO DATA"))
        assertNull(read("7E8 03 41 01 00"))
        assertTrue(assertNotNull(read("7E8 03 7F 01 22", "7E9 06 41 01 81 00 00 00")).milOn)
    }
}
