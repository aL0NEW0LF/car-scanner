package io.github.al0new0lf.carscanner.ui

import io.github.al0new0lf.obd.ConnectionLostException
import io.github.al0new0lf.obd.ObdClient
import io.github.al0new0lf.obd.ObdOptions
import io.github.al0new0lf.obd.ObdTransport
import io.github.al0new0lf.obd.simulator.DemoScenario
import io.github.al0new0lf.obd.simulator.SimulatedElm327
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.currentTime
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class MonitorTestsReaderTest {

    private var state = MonitorTestsState()
    private val states = mutableListOf<MonitorTestsState>()
    private val lost = mutableListOf<ObdClient>()

    /** The simulated car, with [replies] instead of its own to some commands; the connection drops at [dropsAt]. */
    private class Adapter(private val car: ObdTransport) : ObdTransport by car {
        val replies = mutableMapOf<String, String>()
        var dropsAt: String? = null
        private var pending: String? = null

        override suspend fun write(bytes: ByteArray) {
            val command = bytes.decodeToString().trimEnd('\r')
            if (command == dropsAt) throw ConnectionLostException()
            pending = replies[command]?.let { "$it\r\r>" }
            if (pending == null) car.write(bytes)
        }

        override suspend fun read(buffer: ByteArray): Int {
            val reply = pending ?: return car.read(buffer)
            pending = null
            return reply.encodeToByteArray().copyInto(buffer).let { reply.length }
        }
    }

    private lateinit var adapter: Adapter

    private suspend fun TestScope.connected(): ObdClient {
        adapter = Adapter(SimulatedElm327(DemoScenario.IBIZA_RUNNING, clock = { currentTime }))
        return ObdClient(adapter, ObdOptions(allowWrites = true)).also { it.connect() }
    }

    private fun TestScope.reader() = MonitorTestsReader(this, onConnectionLost = { lost += it }) { change ->
        state = state.change()
        states += state
    }

    @Test
    fun aReadShowsItsProgressThenTheResults() = runTest {
        val client = connected()
        val reader = reader()
        reader.read(client)
        runCurrent()
        assertTrue(state.reading)
        reader.read(client) // a second tap changes nothing
        advanceUntilIdle()

        assertFalse(state.reading)
        assertNull(state.message)
        assertTrue(state.results!!.results.isNotEmpty())
        assertEquals((0..12).toList(), states.map { it.done }.distinct())
        assertEquals(12, states.last().total)
    }

    @Test
    fun stoppingSaysSo() = runTest {
        val reader = reader()
        reader.read(connected())
        advanceTimeBy(200)
        assertTrue(state.reading)
        reader.stop()
        advanceUntilIdle()

        assertFalse(state.reading)
        assertNull(state.results)
        assertEquals("Reading stopped.", state.message!!.inEnglish())
    }

    /** After the codes are cleared, neither the results on screen nor those of a read under way are the car's. */
    @Test
    fun forgettingLeavesNothingBehind() = runTest {
        val client = connected()
        val reader = reader()
        val clear = TypedClear(0x04, confirmed = true)
        reader.forget(clear)
        assertEquals("nothing was read, nothing is said", MonitorTestsState(), state)
        val cleared = "Fault codes were cleared, which resets these results too, so those from before are no longer shown."

        reader.read(client)
        advanceUntilIdle()
        assertNotNull(state.results)
        reader.forget(clear)
        assertEquals(cleared, state.message!!.inEnglish())
        assertEquals(MonitorTestsState(message = state.message), state)

        reader.read(client)
        advanceTimeBy(200)
        assertTrue(state.reading)
        reader.forget(TypedClear(0x04, confirmed = false))
        advanceUntilIdle()
        assertEquals(cleared.replace("were cleared", "may have been cleared"), state.message!!.inEnglish())
        assertEquals(MonitorTestsState(message = state.message), state)

        // And the next read works.
        reader.read(client)
        advanceUntilIdle()
        assertNotNull(state.results)
    }

    @Test
    fun aCarWithoutThemIsSaidSo() = runTest {
        val client = connected()
        adapter.replies["0600"] = "7E8037F0611"
        reader().read(client)
        advanceUntilIdle()

        assertNull(state.results)
        assertTrue(state.message!!.inEnglish().startsWith("The car doesn't report detailed test results"))
    }

    @Test
    fun aLostConnectionIsReported() = runTest {
        val client = connected()
        adapter.dropsAt = "0621"
        reader().read(client)
        advanceUntilIdle()

        assertEquals(listOf(client), lost)
        assertEquals("Connection lost.", state.message!!.inEnglish())
        assertFalse(state.reading)
    }

    @Test
    fun aFailedRequestIsReported() = runTest {
        val client = connected()
        adapter.replies["0600"] = "BUFFER FULL"
        reader().read(client)
        advanceUntilIdle()

        assertTrue(state.message!!.inEnglish(), state.message!!.inEnglish().startsWith("A request to the car failed: "))
        assertTrue(lost.isEmpty())
    }
}
