package io.github.al0new0lf.carscanner.ui

import io.github.al0new0lf.carscanner.check.Severity
import io.github.al0new0lf.carscanner.check.UsedCarCheck
import io.github.al0new0lf.carscanner.check.UsedCarReadings
import io.github.al0new0lf.carscanner.check.Verdict
import io.github.al0new0lf.carscanner.ui.screens.readinessVerdict
import io.github.al0new0lf.obd.ConnectionLostException
import io.github.al0new0lf.obd.ModuleAddress
import io.github.al0new0lf.obd.NegativeResponseException
import io.github.al0new0lf.obd.NoDataException
import io.github.al0new0lf.obd.ObdClient
import io.github.al0new0lf.obd.ObdException
import io.github.al0new0lf.obd.ObdOptions
import io.github.al0new0lf.obd.ObdTransport
import io.github.al0new0lf.obd.simulator.DemoScenario
import io.github.al0new0lf.obd.simulator.SimulatedElm327
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.currentTime
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test
import java.time.LocalDateTime

@OptIn(ExperimentalCoroutinesApi::class)
class DtcActionsTest {

    /**
     * The simulated car, with [replies] instead of its own to some commands; null never finishes. The car
     * still gets the commands in [carried], as when only the reply is lost. The connection drops for good
     * while waiting for the reply to [dropsAt].
     */
    internal class FaultyAdapter(private val car: ObdTransport) : ObdTransport by car {
        val replies = mutableMapOf<String, String?>()
        val carried = mutableSetOf<String>()
        var dropsAt: String? = null
        private var dropped = false
        private var command = ""

        override suspend fun write(bytes: ByteArray) {
            if (dropped) throw ConnectionLostException()
            command = bytes.decodeToString().trimEnd('\r')
            if (command !in replies) return car.write(bytes)
            if (command in carried) {
                car.write(bytes)
                val buffer = ByteArray(256)
                do {
                    val read = car.read(buffer)
                } while ('>' !in buffer.decodeToString(0, read))
            }
        }

        override suspend fun read(buffer: ByteArray): Int {
            if (command == dropsAt) dropped = true
            if (dropped) throw ConnectionLostException()
            if (command !in replies) return car.read(buffer)
            val reply = replies[command] ?: awaitCancellation()
            return "$reply\r\r>".encodeToByteArray().copyInto(buffer).let { reply.length + 3 }
        }
    }

    private lateinit var adapter: FaultyAdapter
    private var connectionsLost = 0

    /** What the clears told the other tabs: true: cleared, false: maybe. */
    private val clears = mutableListOf<Boolean>()

    private suspend fun ObdClient.clearDiagnostics() =
        clearDiagnostics(onClear = { clears += it.confirmed }, onConnectionLost = { connectionsLost++ })

    private suspend fun TestScope.connected(): ObdClient {
        adapter = FaultyAdapter(SimulatedElm327(DemoScenario.IBIZA_RUNNING, clock = { currentTime }))
        return ObdClient(adapter, ObdOptions(allowWrites = true)).also { it.connect() }
    }

    /** The engine (7E8) has nothing to report, but the gearbox (7E9) has a code and asks for the light. */
    @Test
    fun aLightTheGearboxAsksForIsOn() = runTest {
        val client = connected()
        adapter.replies["0101"] = "7E806410100076500\r7E906410181000000"
        adapter.replies["03"] = "7E8024300\r7E90443010715"

        val state = client.readDiagnostics(message = null)

        assertEquals(listOf("P0715"), state.report!!.stored)
        assertEquals("Check-engine light ON (1 stored code)", readinessVerdict(state.readiness!!).headline.inEnglish())
        val check = UsedCarCheck(UsedCarReadings(state.report, state.readiness), LocalDateTime.of(2026, 12, 20, 15, 46))
        assertEquals(Verdict.ProblemsFound, check.verdict)
        val light = check.findings.first()
        assertEquals(Severity.Problem, light.severity)
        assertEquals("Check-engine light is on", light.title.inEnglish())
        assertEquals("One of the car's computers has confirmed a fault.", light.detail.inEnglish())
    }

    @Test
    fun clearedCodesAreGone() = runTest {
        val client = connected()
        assertTrue(client.readDiagnostics(message = null).report!!.stored.isNotEmpty())

        val state = client.clearDiagnostics()

        assertEquals("Fault codes cleared. The readiness monitors are reset too.", state.message!!.inEnglish())
        assertEquals(emptyList<String>(), state.report!!.stored)
        assertEquals(0, connectionsLost)
    }

    @Test
    fun aLostConfirmationShowsWhatTheCarReportsNow() = runTest {
        val client = connected()
        adapter.replies["04"] = null
        adapter.carried += "04"

        val state = client.clearDiagnostics()

        assertEquals(
            "The car didn't confirm that the codes were cleared: the adapter didn't finish its reply. " +
                "Below is what it reports now.",
            state.message!!.inEnglish(),
        )
        assertEquals(emptyList<String>(), state.report!!.stored)
    }

    @Test
    fun aRequestThatNeverReachedTheCarShowsTheCodesStillThere() = runTest {
        val client = connected()
        val before = client.readTroubleCodes().stored
        adapter.replies["04"] = "CAN ERROR"

        val state = client.clearDiagnostics()

        assertEquals(before, state.report!!.stored)
        assertTrue(state.message!!.inEnglish().startsWith("The car didn't confirm that the codes were cleared: the adapter replied"))
    }

    @Test
    fun withoutConfirmationNorCodesNothingIsClaimed() = runTest {
        val client = connected()
        adapter.replies["04"] = null
        adapter.replies["03"] = "NO DATA"

        val state = client.clearDiagnostics()

        assertNull(state.report)
        assertEquals(
            "It isn't known whether the codes were cleared: the adapter didn't finish its reply. " +
                "Leave the ignition ON and tap Read to see.",
            state.message!!.inEnglish(),
        )
    }

    @Test
    fun clearedCodesThatCannotBeReadAgainAreStillCleared() = runTest {
        val client = connected()
        adapter.replies["03"] = "CAN ERROR"

        val state = client.clearDiagnostics()

        assertNull(state.report)
        assertTrue(state.message!!.inEnglish().startsWith("Fault codes cleared, but"))
    }

    @Test
    fun aConnectionLostAfterTheConfirmationLeavesTheCodesCleared() = runTest {
        val client = connected()
        adapter.dropsAt = "03"

        val state = client.clearDiagnostics()

        assertNull(state.report)
        assertEquals(
            "Fault codes cleared, but the connection was lost before they could be read again. " +
                "Leave the ignition ON and tap Read once the app has reconnected.",
            state.message!!.inEnglish(),
        )
        assertEquals(1, connectionsLost)
    }

    private val unknownAfterADrop = "It isn't known whether the codes were cleared: the connection was lost before the car " +
        "confirmed it. Leave the ignition ON and tap Read once the app has reconnected to see."

    @Test
    fun aConnectionLostBeforeTheConfirmationClaimsNothing() = runTest {
        val client = connected()
        adapter.dropsAt = "04"

        val state = client.clearDiagnostics()

        assertNull(state.report)
        assertEquals(unknownAfterADrop, state.message!!.inEnglish())
        assertEquals(1, connectionsLost)
    }

    /** The drop comes while reading, but the clear itself was never confirmed. */
    @Test
    fun aConnectionLostAfterALostConfirmationClaimsNothing() = runTest {
        val client = connected()
        adapter.replies["04"] = null
        adapter.dropsAt = "03"

        val state = client.clearDiagnostics()

        assertNull(state.report)
        assertEquals(unknownAfterADrop, state.message!!.inEnglish())
        assertEquals(1, connectionsLost)
    }

    /** The other tabs keep what they read only if the codes certainly weren't cleared. */
    @Test
    fun tellsTheOtherTabsWhetherTheCodesWereCleared() = runTest {
        suspend fun outcome(fault: FaultyAdapter.() -> Unit): Boolean? {
            val client = connected()
            client.module(ModuleAddress(0x7E1, 0x7E9)).readFaultCodes() // so that a setting comes before the 04
            adapter.fault()
            clears.clear()
            try {
                client.clearDiagnostics()
            } catch (_: ObdException) {
            }
            assertTrue(clears.size <= 1)
            return clears.singleOrNull()
        }
        assertEquals(true, outcome { })
        assertEquals("read back or not", true, outcome { replies["03"] = "NO DATA" })
        assertEquals("one of two ECUs did", true, outcome { replies["04"] = "7E80144\r7E9037F0422" })

        assertEquals("no complete reply", false, outcome { replies["04"] = null })
        assertEquals(false, outcome { replies["04"] = "CAN ERROR" })
        assertEquals(false, outcome { replies["04"] = "NO DATA" })
        assertEquals(false, outcome { dropsAt = "04" })

        assertNull("refused", outcome { replies["04"] = "7E8037F0422" })
        assertNull("not understood by the adapter", outcome { replies["04"] = "?" })
        assertNull("never sent", outcome { replies["ATSH7DF"] = null })
        assertNull("never sent", outcome { replies["ATSH7DF"] = "?" })
    }

    /** Reading the codes again takes a while: meanwhile, the other tabs must not show the old ones. */
    @Test
    fun tellsTheOtherTabsBeforeReadingTheCodesAgain() = runTest {
        val client = connected()
        adapter.dropsAt = "03"
        var lostBefore = -1
        client.clearDiagnostics(onClear = { lostBefore = connectionsLost }, onConnectionLost = { connectionsLost++ })
        assertEquals(0, lostBefore)
        assertEquals(1, connectionsLost)
    }

    /** The screen has its own messages for these. */
    @Test
    fun aRefusalAndSilenceAreLeftToTheCaller() = runTest {
        val client = connected()
        adapter.replies["04"] = "7E8037F0422"
        try {
            client.clearDiagnostics()
            fail("Refused")
        } catch (e: NegativeResponseException) {
            assertEquals(0x22, e.code)
        }
        adapter.replies["04"] = "NO DATA"
        try {
            client.clearDiagnostics()
            fail("No answer")
        } catch (_: NoDataException) {
        }
    }
}
