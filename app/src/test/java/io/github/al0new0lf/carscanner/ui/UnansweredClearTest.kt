package io.github.al0new0lf.carscanner.ui

import io.github.al0new0lf.carscanner.ui.CarScannerHarness.Companion.car
import io.github.al0new0lf.carscanner.ui.DtcActionsTest.FaultyAdapter
import io.github.al0new0lf.obd.ObdClient
import io.github.al0new0lf.obd.ObdOptions
import io.github.al0new0lf.obd.ObdTransport
import io.github.al0new0lf.obd.simulator.DemoScenario
import io.github.al0new0lf.obd.simulator.SimulatedElm327
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.currentTime
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import java.util.Locale
import kotlin.time.Duration.Companion.seconds

/**
 * `NO DATA` for a clear only says that nothing came while the adapter waited, usually 0.2 s: the car may have cleared
 * the codes and answered later.
 */
@OptIn(ExperimentalCoroutinesApi::class)
class UnansweredClearTest {

    @get:Rule
    internal val harness = CarScannerHarness()

    private lateinit var adapter: FaultyAdapter
    private val clears = mutableListOf<TypedClear>()
    private var connectionsLost = 0

    private suspend fun TestScope.connected(scenario: DemoScenario = DemoScenario.IBIZA_RUNNING): ObdClient {
        adapter = FaultyAdapter(SimulatedElm327(scenario, clock = { currentTime }))
        return ObdClient(adapter, ObdOptions(allowWrites = true)).also { it.connect() }
    }

    private suspend fun ObdClient.clear() = clearDiagnostics(onClear = { clears += it }, onConnectionLost = { connectionsLost++ })

    /** Nothing answers anything any more. */
    private fun FaultyAdapter.fallAsleep(reply: String = "NO DATA") {
        for (command in listOf("04", "03", "07", "0A", "0100", "0101", "020200")) replies[command] = reply
    }

    private fun assertSentOnce() = assertEquals(1, adapter.sent.count { it == "04" })

    private val unconfirmed = "The car didn't confirm that the codes were cleared: no answer. Below is what it reports now."
    private val unknown = "It isn't known whether the codes were cleared: no answer. Leave the ignition ON and tap Read to see."
    private val silent = "The car answered neither the request to clear the codes nor the one to read them again, so it isn't known " +
        "whether they were cleared. The ignition may be off: turn it ON and tap Read to see."

    @Test
    fun anAnswerThatCameTooLateShowsWhatIsLeft() = runTest {
        val client = connected()
        adapter.replies["04"] = "NO DATA"
        adapter.carried += "04"

        val state = client.clear()

        assertEquals(unconfirmed, state.message!!.inEnglish())
        assertEquals(emptyList<String>(), state.report!!.stored)
        assertEquals("not confirmed, whatever was read", listOf(false), clears.map { it.confirmed })
        assertSentOnce()
    }

    @Test
    fun codesThatAreStillThereAreShown() = runTest {
        val client = connected()
        val before = client.readTroubleCodes().stored
        adapter.replies["04"] = "NO DATA"

        val state = client.clear()

        assertTrue(before.isNotEmpty())
        assertEquals(before, state.report!!.stored)
        assertEquals(unconfirmed, state.message!!.inEnglish())
        assertSentOnce()
    }

    @Test
    fun aCarBusyClearingGetsTimeToAnswer() = runTest {
        val client = connected()
        adapter.fallAsleep()
        adapter.carried += "04"
        launch {
            delay(1.seconds)
            adapter.replies.clear()
        }

        val state = client.clear()

        assertEquals(unconfirmed, state.message!!.inEnglish())
        assertEquals(emptyList<String>(), state.report!!.stored)
        assertSentOnce()
    }

    @Test
    fun onlyACarThatStaysSilentMayBeAsleep() = runTest {
        for (reply in listOf("NO DATA", "UNABLE TO CONNECT", "CAN ERROR")) {
            val client = connected()
            adapter.fallAsleep(reply)
            val state = client.clear()
            assertNull(state.report)
            assertEquals(silent, state.message!!.inEnglish())
            assertSentOnce()
        }
        assertEquals(listOf(false, false, false), clears.map { it.confirmed })
        assertEquals(0, connectionsLost)
    }

    /** It doesn't list its codes, but counts them: it isn't asleep. */
    @Test
    fun aCarThatAnswersAnythingIsNotAsleep() = runTest {
        val client = connected()
        adapter.replies["04"] = "NO DATA"
        adapter.replies["03"] = "NO DATA"

        val state = client.clear()

        assertNull(state.report)
        assertEquals(unknown, state.message!!.inEnglish())
        adapter.replies["03"] = "CAN ERROR"
        assertEquals("nor is it if the bus failed", unknown, client.clear().message!!.inEnglish())
    }

    @Test
    fun anIncompleteReadClaimsNoEmptyList() = runTest {
        val client = connected(DemoScenario.GEARBOX_FAULT)
        adapter.replies["04"] = "NO DATA"
        adapter.replies["03"] = "7E8024300"

        val state = client.clear()

        assertEquals(unconfirmed, state.message!!.inEnglish())
        val list = codeListText(state.report!!.stored, STORED_CODES, state.report.missing, unknown = null)
        assertFalse(list.showList)
        assertNotNull(list.note)
    }

    @Test
    fun aConnectionLostWhileReadingClaimsNothing() = runTest {
        for (command in listOf("03", "0101", "0A")) {
            val client = connected()
            connectionsLost = 0
            adapter.replies["04"] = "NO DATA"
            if (command == "0101") adapter.replies["03"] = "NO DATA"
            adapter.dropsAt = command
            val state = client.clear()
            assertNull(state.report)
            assertTrue(state.message!!.inEnglish().startsWith("It isn't known whether the codes were cleared: the connection was lost"))
            assertEquals(1, connectionsLost)
            assertSentOnce()
        }
    }

    /** ISO 9141, where a car without codes may stay silent when asked for them. [replies]: one after the other, the last one stays. */
    private class KLineCar(private vararg val replies: Pair<String, List<String>>) : ObdTransport {
        val sent = mutableListOf<String>()
        private var reply = ""
        private var found = false

        override suspend fun write(bytes: ByteArray) {
            val command = bytes.decodeToString().trim()
            sent += command
            if (command.startsWith("ATSP")) found = command == "ATSP0"
            reply = when {
                command == "ATZ" -> "ELM327 v1.5"
                command == "ATDPN" -> "A3"
                command.startsWith("AT") -> "OK"
                !found -> "UNABLE TO CONNECT"
                command == "0100" && "04" !in sent -> frame("4100BE1FA813")
                else -> replies.toMap()[command]?.let { it.getOrElse(sent.count { s -> s == command } - 1) { _ -> it.last() } } ?: "NO DATA"
            } + "\r\r>"
        }

        override suspend fun read(buffer: ByteArray): Int {
            val bytes = reply.encodeToByteArray()
            reply = ""
            return bytes.copyInto(buffer).let { bytes.size }
        }

        override fun close() = Unit

        companion object {
            fun frame(data: String): String {
                val bytes = "486B10$data"
                return bytes + "%02X".format(Locale.ROOT, bytes.chunked(2).sumOf { it.toInt(16) } and 0xFF)
            }
        }
    }

    @Test
    fun onAKLineCarToo() = runTest {
        suspend fun clear(car: KLineCar): DtcState {
            val client = ObdClient(car, ObdOptions(allowWrites = true)).also { it.connect() }
            return client.clear().also { assertEquals(1, car.sent.count { it == "04" }) }
        }
        val none = listOf(KLineCar.frame("410100076500"))

        // It counts none, and says nothing when asked to list them.
        val empty = clear(KLineCar("0101" to none))
        assertEquals(unconfirmed, empty.message!!.inEnglish())
        assertEquals(emptyList<String>(), empty.report!!.stored)

        // The late answer to the clear comes in place of the first list.
        val list = KLineCar.frame("43030100000000")
        val late = clear(KLineCar("0101" to listOf(KLineCar.frame("410181076500")), "03" to listOf(KLineCar.frame("44"), list)))
        assertEquals(unconfirmed, late.message!!.inEnglish())
        assertEquals(listOf("P0301"), late.report!!.stored)

        assertEquals(silent, clear(KLineCar()).message!!.inEnglish())
    }

    /** The Console can't read the codes itself: every tab says that they may be gone. */
    @Test
    fun typedOnTheConsoleItMayHaveWorked() = runTest {
        val client = connected()
        val before = client.readDiagnostics(message = null)
        for (command in listOf("04", "14FFFFFF", "STPX H:7DF, D:04, R:1")) {
            adapter.replies[command.filterNot { it == ' ' }] = "NO DATA"
            val typed = client.sendTyped(command, onConnectionLost = {})
            assertEquals("NO DATA", typed.line.text.inEnglish())
            assertEquals(command, false, typed.clear?.confirmed)
            val after = before.after(typed.clear)
            assertNull(after.report)
            assertTrue(after.message!!.inEnglish().startsWith("A command sent from the Console may have cleared the fault codes"))
        }
    }

    @Test
    fun theCodesTabReadsAgainAndTheOthersForget() {
        val car = car(DemoScenario.IBIZA_RUNNING)
        harness.connect { car }
        val scanner = harness.scanner
        harness.main { scanner.readTroubleCodes() }
        harness.until("codes") { harness.state.dtc.report != null && !harness.state.dtc.loading }
        harness.main { scanner.readMonitorTests() }
        harness.until("self-tests") { harness.state.monitorTests.results != null && !harness.state.monitorTests.reading }
        car.replies["04"] = "NO DATA"
        car.carried += "04"

        harness.main {
            scanner.askToClearCodes()
            assertTrue(scanner.clearTroubleCodes())
        }
        harness.until("the codes read again") { harness.state.dtc.report != null && !harness.state.dtc.loading }

        assertEquals(unconfirmed, harness.state.dtc.message!!.inEnglish())
        assertEquals(emptyList<String>(), harness.state.dtc.report!!.stored)
        assertNull(harness.state.monitorTests.results)
        assertTrue(harness.state.monitorTests.message!!.inEnglish().startsWith("Fault codes may have been cleared"))
        assertEquals(1, car.sent.count { it == "04" })
    }
}
