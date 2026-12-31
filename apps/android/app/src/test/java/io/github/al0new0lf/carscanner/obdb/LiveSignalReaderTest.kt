package io.github.al0new0lf.carscanner.obdb

import io.github.al0new0lf.obd.AdapterErrorException
import io.github.al0new0lf.obd.ConnectionLostException
import io.github.al0new0lf.obd.NegativeResponseException
import io.github.al0new0lf.obd.NoDataException
import io.github.al0new0lf.obd.ObdClient
import io.github.al0new0lf.obd.ObdOptions
import io.github.al0new0lf.obd.ObdTimeoutException
import io.github.al0new0lf.obd.ObdTransport
import io.github.al0new0lf.obd.signalsets.SignalCommand
import io.github.al0new0lf.obd.signalsets.SignalSet
import io.github.al0new0lf.obd.signalsets.readSignals
import io.github.al0new0lf.obd.simulator.DemoScenario
import io.github.al0new0lf.obd.simulator.SimulatedElm327
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.random.Random

/** When the OBDb values on the Live tab are read, and what is shown of them. */
class LiveSignalReaderTest {

    // Our own file. A and A2 come in one reply; E is at the same module as A, C at another one, S is a state.
    private val set = SignalSet.parse(
        """
        { "commands": [
          { "hdr": "7E0", "cmd": {"22": "0001"}, "freq": 1,
            "signals": [{"id": "A", "name": "A", "fmt": {"len": 8, "max": 255, "unit": "scalar"}},
                        {"id": "A2", "name": "A2", "fmt": {"bix": 8, "len": 8, "max": 255, "unit": "scalar"}}]},
          { "hdr": "7E0", "cmd": {"22": "0005"}, "freq": 60,
            "signals": [{"id": "E", "name": "E", "fmt": {"len": 8, "max": 255, "unit": "scalar"}}]},
          { "hdr": "714", "rax": "77E", "cmd": {"22": "0003"}, "freq": 5,
            "signals": [{"id": "C", "name": "C", "fmt": {"len": 8, "max": 255, "unit": "scalar"}}]},
          { "hdr": "7E1", "cmd": {"22": "0004"}, "freq": 1,
            "signals": [{"id": "S", "name": "S", "fmt": {"len": 8, "map": {"7": "PARK", "9": "4"}}}]}
        ]}
        """.trimIndent(),
    )

    private val keys = listOf("A", "A2", "E", "C", "S").withIndex().associate { (i, id) -> id to 0x2000 + i }

    private fun signals(vararg ids: String) =
        liveSignals(ids.map { LivePin(keys.getValue(it), SignalRef(it, null)) }, set, modelYear = null, includeUnverified = false)

    /** A clock that only the requests and [wait] move, and a car that answers as [replies] says. */
    private var now = 1_000_000L
    private val sent = mutableListOf<Int>()
    private var costMs = 100L
    private val replies = mutableMapOf<Int, () -> List<Int>>()

    private val reader = LiveSignalReader({ now }) { command: SignalCommand ->
        sent += command.identifier
        now += costMs
        val data = replies[command.identifier]?.invoke() ?: listOf(10, 20)
        command.signals.map { it.decode(data) }
    }

    private fun turn(signals: List<LiveSignal>, withStandard: Boolean = false, carSilent: Boolean = false) =
        runBlocking { reader.next(signals, withStandard, carSilent) }

    private fun LiveSignalRound.text(id: String) = readings[keys.getValue(id)]?.text

    private fun fail(identifier: Int, error: () -> Exception) {
        replies[identifier] = { throw error() }
    }

    @Test
    fun oneRequestATurnForAllTheSignalsOfItsCommand() {
        val signals = signals("A", "C", "A2")
        val first = turn(signals)
        assertEquals(listOf(1), sent)
        assertEquals("10", first.text("A"))
        assertEquals(20.0, first.readings.getValue(keys.getValue("A2")).number!!, 0.0)
        assertEquals(setOf(keys["A"], keys["A2"]), first.justRead)
        assertEquals(true, first.carAnswered)
        assertFalse("not asked yet", keys["C"] in first.readings)

        val second = turn(signals)
        assertEquals(listOf(1, 3), sent)
        assertEquals("10", second.text("A"))
        assertEquals(setOf(keys["C"]), second.justRead)
    }

    @Test
    fun aValueIsNotReadAgainBeforeItsRefreshTime() {
        val signals = signals("A", "C")
        turn(signals)
        turn(signals)
        val idle = turn(signals)
        assertNull("nothing was due", idle.carAnswered)
        assertEquals("10", idle.text("A"))
        assertTrue(idle.justRead.isEmpty())

        now += 1_000
        turn(signals)
        turn(signals)
        assertEquals(listOf(1, 3, 1), sent)

        now += 5_000 // both are due, A for longer
        turn(signals)
        turn(signals)
        assertEquals(listOf(1, 3, 1, 1, 3), sent)
    }

    /** The standard values keep four fifths of the time, whatever a module's request costs. */
    @Test
    fun standardValuesComeFirst() {
        costMs = 400
        val signals = signals("A", "C", "S")
        val roundMs = 100L
        var standardRounds = 0
        val start = now
        while (now - start < 60_000) {
            now += roundMs
            standardRounds++
            turn(signals, withStandard = true)
        }
        assertTrue("$standardRounds rounds", standardRounds >= 60_000 / roundMs * 4 / 5)
        assertTrue("${sent.size} requests", sent.size > 20)
    }

    @Test
    fun aModuleThatHangsDoesNotStallTheRest() {
        costMs = 5_000
        fail(3) { ObdTimeoutException("220003") }
        val signals = signals("C")
        assertNull(turn(signals, withStandard = true).text("C"))
        repeat(19) {
            now += 1_000
            turn(signals, withStandard = true)
        }
        assertEquals(1, sent.size)
    }

    @Test
    fun whatStaysSilentIsAskedLessAndLess() {
        fail(3) { NoDataException("220003") }
        val signals = signals("C")
        val asked = mutableListOf<Long>()
        val end = now + 30 * 60_000
        while (now < end) {
            val round = turn(signals)
            if (round.carAnswered != null) {
                assertEquals(false, round.carAnswered)
                asked += now
            }
            assertEquals(LiveSignalReading(null, null), round.readings[keys["C"]])
            now += 250
        }
        val gaps = asked.zipWithNext { a, b -> b - a }
        assertEquals("never sooner than before", gaps.sorted(), gaps)
        assertTrue("$gaps", gaps.first() < 3_000 && gaps.max() in 300_000L..301_000L)

        // Back as soon as it answers.
        replies.clear()
        now += 300_000
        assertEquals("10", turn(signals).text("C"))
        now += 5_000
        assertEquals(setOf(keys["C"]), turn(signals).justRead)
    }

    @Test
    fun aMissingModuleIsAskedForOneOfItsValuesOnly() {
        fail(1) { NoDataException("220001") }
        fail(5) { NoDataException("220005") }
        val signals = signals("A", "E")
        val round = turn(signals)
        assertEquals("both have no value", setOf(keys["A"], keys["E"]), round.readings.keys)
        turn(signals)
        assertEquals(listOf(1), sent)
    }

    @Test
    fun aModuleThatAnswersIsStillAskedItsOtherValues() {
        fail(5) { NoDataException("220005") }
        val signals = signals("A", "E")
        turn(signals)
        val round = turn(signals)
        assertEquals(listOf(1, 5), sent)
        assertEquals("10", round.text("A"))
        assertNull(round.text("E"))
        now += 1_000
        assertEquals(setOf(keys["A"]), turn(signals).justRead)
    }

    @Test
    fun aRefusalIsAnAnswerWithoutAValue() {
        turn(signals("A"))
        fail(1) { NegativeResponseException(0x22, 0x31) }
        now += 1_000
        val round = turn(signals("A"))
        assertEquals(true, round.carAnswered)
        assertTrue("the value read before isn't shown any more", keys["A"] in round.readings && round.text("A") == null)
        assertTrue(round.justRead.isEmpty())
    }

    /** As with 29-bit definitions on an 11-bit bus. */
    @Test
    fun whatTheBusCannotCarryIsNotTriedAgain() {
        fail(1) { IllegalStateException("needs 11-bit CAN") }
        repeat(5) {
            val round = turn(signals("A"))
            assertNull(round.carAnswered)
            assertEquals(LiveSignalReading(null, null), round.readings[keys["A"]])
            now += 600_000
        }
        assertEquals(1, sent.size)
    }

    @Test
    fun onlyALostConnectionAndACancellationComeOut() {
        fail(1) { AdapterErrorException("ATSH7E0", "?") }
        assertNull(turn(signals("A")).text("A"))
        now += 10_000
        fail(1) { ConnectionLostException() }
        assertThrows(ConnectionLostException::class.java) { turn(signals("A")) }
        fail(1) { CancellationException("stopped") } // an IllegalStateException too
        assertThrows(CancellationException::class.java) { turn(signals("A")) }
    }

    @Test
    fun aSilentCarIsNotAskedAndHasNoValues() {
        turn(signals("A"), withStandard = true)
        now += 10_000
        val silent = turn(signals("A"), withStandard = true, carSilent = true)
        assertNull(silent.carAnswered)
        assertEquals(LiveSignalReading(null, null), silent.readings[keys["A"]])
        assertEquals(1, sent.size)
        assertEquals("10", turn(signals("A"), withStandard = true).text("A"))
    }

    @Test
    fun aValueThatWaitedTooLongForItsTurnIsNotCurrent() {
        costMs = 10_000 // the next turn is 40 s later
        val signals = signals("A")
        turn(signals, withStandard = true)
        now += 29_000
        assertEquals("10", turn(signals, withStandard = true).text("A"))
        now += 2_000
        val late = turn(signals, withStandard = true)
        assertNull(late.carAnswered)
        assertNull(late.text("A"))
        assertEquals("twice its refresh time", 120_000, LiveSignalReader.freshForMs(signals("E").single().command))
    }

    @Test
    fun statesHaveATextButNothingToDraw() {
        replies[4] = { listOf(9) }
        assertEquals(LiveSignalReading("4", null), turn(signals("S")).readings[keys["S"]])
        // A value the file has no name for.
        replies[4] = { listOf(1) }
        now += 1_000
        assertEquals(LiveSignalReading(null, null), turn(signals("S")).readings[keys["S"]])
    }

    /** What the user takes off, or an update of the definitions changes, leaves nothing behind. */
    @Test
    fun changedValuesStartOver() {
        turn(signals("A", "E"))
        turn(signals("E"))
        val back = turn(signals("E", "A"))
        assertEquals(listOf(1, 5, 1), sent)
        assertEquals(setOf(keys["A"]), back.justRead)

        val updated = signals("A").map { it.copy(command = it.command.copy(identifier = 6)) }
        assertEquals(setOf(keys["A"]), turn(updated).justRead)
        assertEquals(6, sent.last())
        assertTrue(turn(emptyList()).readings.isEmpty())
    }

    // ---- With the library and the simulated car ----

    // Our own file, for what the demo car's modules answer.
    private val demoSet = SignalSet.parse(
        """
        { "commands": [
          { "hdr": "7E0", "rax": "7E8", "cmd": {"22": "20A1"}, "freq": 0.1,
            "signals": [{"id": "OIL", "name": "Oil temperature", "fmt": {"len": 8, "max": 215, "min": -40, "add": -40, "unit": "celsius"}}]},
          { "hdr": "7E1", "rax": "7E9", "cmd": {"22": "102B"}, "freq": 0.1,
            "signals": [{"id": "CLUTCH", "name": "Clutch temperature", "fmt": {"len": 8, "max": 255, "unit": "celsius"}}]},
          { "hdr": "7A0", "rax": "7A8", "cmd": {"22": "0001"}, "freq": 0.1,
            "signals": [{"id": "NOBODY", "name": "Nobody", "fmt": {"len": 8, "max": 255, "unit": "scalar"}}]},
          { "hdr": "760", "rax": "768", "cmd": {"22": "F197"}, "freq": 0.1, "din": "03", "dout": "01",
            "signals": [{"id": "ABS", "name": "System", "fmt": {"len": 56, "max": 0, "unit": "ascii"}}]}
        ]}
        """.trimIndent(),
    )

    @Test
    fun readsTheDemoCarBetweenStandardValues() = runBlocking {
        val commands = mutableListOf<String>()
        val car = SimulatedElm327(DemoScenario.IBIZA_RUNNING, Random(1))
        val adapter = object : ObdTransport by car {
            override suspend fun write(bytes: ByteArray) {
                commands += bytes.decodeToString().trim()
                car.write(bytes)
            }
        }
        // Writes aren't even allowed: nothing here may need them.
        val client = ObdClient(adapter, ObdOptions()).also { it.connect() }
        val origin = System.nanoTime()
        val reader = LiveSignalReader({ (System.nanoTime() - origin) / 1_000_000 }) { client.readSignals(it) }
        val pins = listOf("OIL", "CLUTCH", "NOBODY", "ABS").mapIndexed { i, id -> LivePin(0x2000 + i, SignalRef(id, null)) }
        val signals = liveSignals(pins, demoSet, modelYear = 2012, includeUnverified = false)
        commands.clear()

        var last: LiveSignalRound? = null
        repeat(60) {
            val speed = client.readPids(listOf(0x0C, 0x0D))
            assertEquals("the standard values are always there", setOf(0x0C, 0x0D), speed.keys)
            last = reader.next(signals, withStandard = true, carSilent = false)
        }

        assertEquals(setOf(0x2000, 0x2001, 0x2002), last!!.readings.keys)
        assertTrue(last.readings.getValue(0x2000).number!! in 0.0..120.0)
        assertEquals("64", last.readings.getValue(0x2001).text)
        assertNull(last.readings.getValue(0x2002).text)
        val requests = commands.filterNot { it.startsWith("AT") }.map { it.take(2) }.toSet()
        assertEquals("only reads, and no session", setOf("01", "22"), requests)
    }
}
