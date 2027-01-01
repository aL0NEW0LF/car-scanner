package io.github.al0new0lf.carscanner.ui

import io.github.al0new0lf.obd.FreezeFrame
import io.github.al0new0lf.obd.Pids
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class FreezeFrameValuesTest {

    private fun frame(vararg values: Pair<Int, List<Int>>) =
        FreezeFrame("P0420", values.map { (pid, bytes) -> checkNotNull(Pids.decode(pid, bytes)) { "PID $pid" } })

    /** What a 2012 SEAT Ibiza 1.2 answers for its stored P0420: every value it lists, all of them zero bytes. */
    private val ibiza = listOf(
        0x03, 0x04, 0x05, 0x06, 0x07, 0x0B, 0x0C, 0x0D, 0x0E, 0x0F, 0x11, 0x1F,
        0x33, 0x42, 0x43, 0x44, 0x45, 0x46, 0x47, 0x49, 0x4A, 0x4C,
    ).map { it to listOf(0, 0) }

    @Test
    fun aCarThatSavesOnlyTheCodeHasNoConditionsToShow() {
        assertTrue(frame(*ibiza.toTypedArray()).hasOnlyZeros)
    }

    @Test
    fun oneRealValueMakesItAFrame() {
        for ((pid, _) in ibiza) {
            val values = ibiza.map { if (it.first == pid) pid to listOf(0x01, 0x01) else it }
            assertFalse("PID $pid", frame(*values.toTypedArray()).hasOnlyZeros)
        }
    }

    /** Ignition on, engine off: zero is what these are. */
    @Test
    fun zerosThatCanBeTrueAreShown() {
        assertFalse(frame(0x04 to listOf(0), 0x0C to listOf(0, 0), 0x0D to listOf(0)).hasOnlyZeros)
        assertFalse(frame().hasOnlyZeros)
    }
}
