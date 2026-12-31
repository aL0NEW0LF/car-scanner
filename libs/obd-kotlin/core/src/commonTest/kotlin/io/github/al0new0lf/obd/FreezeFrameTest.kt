package io.github.al0new0lf.obd

import kotlinx.coroutines.test.runTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotNull
import kotlin.test.assertNull

/** The freeze frame when several ECUs answer: each has its own, or none. Headers on, 11-bit CAN. */
class FreezeFrameTest {

    private suspend fun read(vararg replies: Pair<String, List<String>>): FreezeFrame? {
        val adapter = ScriptedAdapter(mapOf("0100" to listOf("7E8 06 41 00 00 18 00 01")) + replies)
        return ObdClient(adapter).also { it.connect() }.readFreezeFrame()
    }

    private val gearboxFrame = arrayOf(
        "020000" to listOf("7E9 07 42 00 00 40 18 00 00"),
        "020C00" to listOf("7E9 05 42 0C 00 31 38"),
        "020D00" to listOf("7E9 04 42 0D 00 39"),
    )

    @Test
    fun theGearboxsFrameIsReadIfTheEngineHasNone() = runTest {
        val frame = assertNotNull(read("020200" to listOf("7E8 05 42 02 00 00 00", "7E9 05 42 02 00 07 30"), *gearboxFrame))

        assertEquals("P0730", frame.dtc)
        assertEquals(mapOf("Engine speed" to "3150", "Vehicle speed" to "57"), frame.values.associate { it.name to it.text })
    }

    @Test
    fun theEnginesFrameComesFirstAndIsNotMixedWithAnother() = runTest {
        val frame = assertNotNull(
            read(
                "020200" to listOf("7E9 05 42 02 00 07 30", "7E8 05 42 02 00 03 01"),
                "020000" to listOf("7E9 07 42 00 00 40 18 00 00", "7E8 07 42 00 00 40 18 00 00"),
                "020C00" to listOf("7E9 05 42 0C 00 31 38", "7E8 05 42 0C 00 21 70"),
                "020D00" to listOf("7E9 04 42 0D 00 39"), // the engine's reply got lost
            ),
        )

        assertEquals("P0301", frame.dtc)
        assertEquals(mapOf("Engine speed" to "2140"), frame.values.associate { it.name to it.text })
    }

    @Test
    fun noEcuHasAFrame() = runTest {
        val frame = assertNotNull(read("020200" to listOf("7E8 05 42 02 00 00 00", "7E9 05 42 02 00 00 00")))
        assertNull(frame.dtc)
        assertNull(read(), "no ECU answers mode 02")
    }
}
