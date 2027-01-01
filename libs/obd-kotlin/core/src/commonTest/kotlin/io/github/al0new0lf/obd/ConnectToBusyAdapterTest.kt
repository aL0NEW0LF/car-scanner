package io.github.al0new0lf.obd

import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertTrue
import kotlin.time.Duration.Companion.milliseconds

/**
 * An ELM327 that outlives its connections, on a virtual clock. As the datasheet says, any character stops it
 * while it waits for the car, and is discarded; when idle, it ignores spaces and a CR alone repeats the last
 * command. Its header stays until a reset.
 */
private class LastingAdapter(
    private val now: () -> Long,
    /** Its replies to `ATZ`, each with its prompt; none means that it never finishes one. */
    private val banners: List<String> = listOf("\r\rELM327 v1.5\r\r>"),
    private val resetMs: Long = 600,
    /** What it can't carry out: it answers `?`. */
    private val refused: Set<String> = emptySet(),
    /** Whether the characters right behind the one that stopped it are lost too. */
    private val losesTheRest: Boolean = false,
    /** Whether it reads what arrives during a reset afterwards, instead of losing it. */
    private val buffers: Boolean = false,
    /** How much later than usual its word that it stopped arrives. */
    private val stopMs: Long = 20,
    private val searchMs: Long = 8_000,
    /** Whether a character stops it; if not, it is busy until it is done. */
    private val canBeStopped: Boolean = true,
) {
    private class Output(val text: String, val readyAt: Long)

    private val output = ArrayDeque<Output>()
    private val line = StringBuilder()
    private var last = ""
    private var waitingUntil = 0L
    private var deafUntil = 0L
    private var freeAt = 0L
    private var echo = true
    private var extended = false

    var header = "7DF"
    val carriedOut = mutableListOf<String>()

    /** What went to the car, with the header it had. */
    val requests = mutableListOf<String>()

    /** Something it says by itself, or that is still on its way. */
    fun say(text: String, afterMs: Long) {
        output += Output(text, now() + afterMs)
    }

    /** A new connection to it. Closing it doesn't stop the adapter, and what it says next waits for another. */
    fun link(): ObdTransport = object : ObdTransport {
        private var closed = false

        override suspend fun write(bytes: ByteArray) {
            if (closed) throw ConnectionLostException()
            bytes.decodeToString().forEach(::receive)
        }

        override suspend fun read(buffer: ByteArray): Int {
            while (closed || (output.firstOrNull()?.readyAt ?: Long.MAX_VALUE) > now()) {
                if (closed) throw ConnectionLostException()
                delay(5.milliseconds)
            }
            val text = output.removeFirst().text.encodeToByteArray()
            text.copyInto(buffer)
            return text.size
        }

        override fun close() {
            closed = true
        }
    }

    private fun receive(c: Char) {
        when {
            now() < deafUntil -> Unit
            now() < waitingUntil && !canBeStopped && !buffers -> Unit
            now() < waitingUntil && canBeStopped -> {
                waitingUntil = 0
                output.removeLast()
                say("STOPPED\r\r>", stopMs)
                if (losesTheRest) deafUntil = now() + 10
            }
            c == '\r' -> {
                val command = line.toString().ifEmpty { last }
                line.clear()
                last = command
                carryOut(command)
            }
            c != ' ' -> line.append(c)
        }
    }

    private fun carryOut(command: String) {
        carriedOut += command
        val start = maxOf(now(), freeAt)
        val prefix = if (echo) "$command\r" else ""
        fun answer(text: String, ms: Long = 30) {
            freeAt = start + ms
            output += Output("$prefix$text\r\r>", freeAt)
        }
        when {
            command in refused -> answer("?")
            command == "ATZ" -> {
                defaults()
                freeAt = start + resetMs
                if (!buffers) deafUntil = freeAt
                banners.forEachIndexed { i, banner -> output += Output(banner, freeAt + i * 100) }
            }
            command == "ATD" -> {
                defaults()
                answer("OK")
            }
            command == "ATI" -> answer("ELM327 v1.5")
            command == "ATDPN" -> answer("6")
            command == "ATDP" -> answer("ISO 15765-4 (CAN 11/500)")
            command == "ATRV" -> answer("12.4V")
            command == "ATCEA" -> { extended = false; answer("OK") }
            command.startsWith("ATCEA") -> { extended = true; answer("OK") }
            command.startsWith("ATE") -> { echo = command == "ATE1"; answer("OK") }
            command.startsWith("ATSH") -> { header = command.drop(4); answer("OK") }
            command.startsWith("AT") -> answer("OK")
            command.isEmpty() || !command.isHex() -> answer("?")
            else -> {
                requests += (if (extended) "extended " else "") + "$header $command"
                val data = when {
                    header != "7DF" || extended -> null
                    command == "0100" -> "064100001800010000"
                    command == "0120" -> "0641200000000000"
                    command == "010C" -> "04410C1AF8"
                    command == "010D" -> "03410D39"
                    command == "04" -> "0144"
                    else -> null
                }
                val ms = if (command == "0100" && header == SEARCHING) searchMs else 60
                answer(if (data == null) "NO DATA" else "7E8$data", ms)
                waitingUntil = freeAt
            }
        }
    }

    private fun defaults() {
        header = "7DF"
        echo = true
        extended = false
    }

    companion object {
        /** A header with which 0100 takes as long as a search. */
        const val SEARCHING = "SEARCHING"
    }
}

/** The adapter may still be at work for a connection that was cancelled or lost when the next one starts. */
@OptIn(ExperimentalCoroutinesApi::class) // TestCoroutineScheduler
class ConnectToBusyAdapterTest {

    private val settings = listOf("ATE0", "ATL0", "ATS0", "ATAT1", "ATH1")
    private val now: TestScope.() -> () -> Long = { { testScheduler.currentTime } }

    /** Connects and checks that the replies are in step and that requests go to all ECUs, a clear too. */
    private suspend fun assertConnects(adapter: LastingAdapter, what: String): AdapterInfo {
        val client = ObdClient(adapter.link(), ObdOptions(allowWrites = true))
        val info = try {
            client.connect()
        } catch (e: ObdException) {
            throw AssertionError("$what: $e after ${adapter.carriedOut}")
        }
        assertEquals("ISO 15765-4 (CAN 11/500)", info.protocol, what)
        assertEquals(12.4, info.batteryVoltage, what)
        assertEquals("57", client.readPid(0x0D).text, what)
        assertEquals("1726", client.readPid(0x0C).text, what)
        adapter.requests.clear()
        client.clearTroubleCodes()
        assertEquals(listOf("7DF 04"), adapter.requests.toList(), what)
        return info
    }

    /** Leaves [adapter] waiting for the car, in the middle of a request. */
    private suspend fun startSearch(adapter: LastingAdapter) {
        adapter.header = LastingAdapter.SEARCHING
        adapter.link().write("ATE0\r".encodeToByteArray())
        delay(50.milliseconds)
        adapter.link().read(ByteArray(64))
        adapter.link().write("0100\r".encodeToByteArray())
        delay(500.milliseconds)
    }

    @Test
    fun anIdleAdapterGetsNoMoreThanItNeeds() = runTest {
        val adapter = LastingAdapter(now())
        ObdClient(adapter.link()).connect()

        assertEquals(listOf("ATZ") + settings + listOf("ATSP6", "0100"), adapter.carriedOut.take(8))
        // 0.6 s for the reset, 30 to 60 ms for each of the others, and 0.15 s to see that it is idle.
        assertTrue(testScheduler.currentTime < 1_500, "${testScheduler.currentTime} ms")
    }

    @Test
    fun aBusyAdapterIsStoppedAndReset() = runTest {
        for (losesTheRest in listOf(false, true)) for (stopMs in listOf(20L, 140L, 400L, 900L)) {
            val adapter = LastingAdapter(now(), losesTheRest = losesTheRest, stopMs = stopMs)
            startSearch(adapter)

            val info = assertConnects(adapter, "loses the rest: $losesTheRest, stops after $stopMs ms")

            assertEquals("ELM327 v1.5", info.adapterVersion)
            assertTrue("ATZ" in adapter.carriedOut)
        }
    }

    /** Setting up a K-line can take several seconds, during which nothing stops some adapters. */
    @Test
    fun anAdapterThatCannotBeStoppedIsWaitedFor() = runTest {
        for (buffers in listOf(false, true)) for (searchMs in 1_000L..12_000L step 500) {
            val adapter = LastingAdapter(now(), buffers = buffers, searchMs = searchMs, canBeStopped = false)
            startSearch(adapter)
            assertConnects(adapter, "busy for $searchMs ms, buffers: $buffers")
        }
    }

    @Test
    fun repliesStillOnTheirWayAreDropped() = runTest {
        for (reply in listOf("7E803410D39", "OK", "?", "NO DATA", "12.4V", "7E8037F0122\r7E9")) {
            for (afterMs in listOf(0L, 100L, 200L, 400L, 700L)) {
                val adapter = LastingAdapter(now()).apply { say("$reply\r\r>", afterMs) }
                assertConnects(adapter, "$reply after $afterMs ms")
            }
        }
    }

    @Test
    fun severalOldRepliesAreDropped() = runTest {
        val adapter = LastingAdapter(now()).apply { for (i in 0L..3L) say("7E803410D39\r\r>", 100 + i * 200) }
        assertConnects(adapter, "four")
    }

    /** The user stops the connection and starts it again, at any moment of the handshake. */
    @Test
    fun aCancelledConnectionDoesNotSpoilTheNext() = runTest {
        for (buffers in listOf(false, true)) for (afterMs in 0L..1_500L step 50) {
            val adapter = LastingAdapter(now(), buffers = buffers, resetMs = 1_000)
            val client = ObdClient(adapter.link())
            val first = launch {
                try {
                    client.connect()
                } catch (_: ConnectionLostException) {
                    // closed below, while a command was under way
                }
            }
            delay(afterMs.milliseconds)
            first.cancel()
            client.close()
            assertConnects(adapter, "stopped after $afterMs ms, buffers: $buffers")
        }
    }

    @Test
    fun aRequestOfTheEarlierConnectionIsNeverRepeated() = runTest {
        for (losesTheRest in listOf(false, true)) {
            val adapter = LastingAdapter(now(), losesTheRest = losesTheRest)
            startSearch(adapter)
            adapter.requests.clear()
            ObdClient(adapter.link()).connect()
            assertEquals(1, adapter.requests.count { it.endsWith(" 0100") }, "${adapter.requests}")
            assertTrue("" !in adapter.carriedOut)
        }
    }

    @Test
    fun bannersOfAllKinds() = runTest {
        val elm = "\r\rELM327 v1.5\r\r>"
        val kinds = mapOf(
            "twice" to listOf(elm, elm),
            "behind a prompt of its own" to listOf("ATZ\r\r>", elm),
            "another name" to listOf("\r\rOBDII v1.5\r\r>"),
            "no version" to listOf("ELM 327\r>"),
            "OK" to listOf("OK\r\r>"),
            "nothing" to listOf("\r\r>"),
            "refused" to listOf("?\r\r>"),
            "in pieces" to listOf("ATZ\r\r\rELM3", "27 v1.5", "\r\r>"),
            "never finished" to emptyList(),
        )
        for ((kind, banners) in kinds) for (resetMs in listOf(300L, 1_000L, 2_000L)) {
            val adapter = LastingAdapter(now(), banners = banners, resetMs = resetMs, buffers = true)
            adapter.header = "714"
            assertConnects(adapter, "$kind after $resetMs ms")
        }
    }

    /** The banner with the version comes among the settings, after one without it. */
    @Test
    fun aVersionThatComesLateIsKept() = runTest {
        for (first in listOf("ELM 327\r\r>", "\r\rOBDII v1.5\r\r>")) {
            val adapter = LastingAdapter(now(), banners = listOf(first, "\r\rELM327 v2.1\r\r>"), buffers = true)
            assertEquals("ELM327 v2.1", assertConnects(adapter, first).adapterVersion, first)
        }
    }

    /** Neither a banner nor `ATD`: then the settings are put back one by one, once the protocol is known. */
    @Test
    fun withoutAnyResetTheHeaderIsSetBeforeTheNextRequest() = runTest {
        val adapter = LastingAdapter(now(), banners = listOf("\r\r>"), refused = setOf("ATD"))
        val client = ObdClient(adapter.link(), ObdOptions(allowWrites = true))
        client.connect()

        val afterProtocol = adapter.carriedOut.dropWhile { it != "ATDPN" }
        assertTrue(listOf("ATCEA", "ATSH7DF", "ATAR").all { it in afterProtocol }, "$afterProtocol")
        assertFalse("ATSH7DF" in adapter.carriedOut.takeWhile { it != "0100" }) // it would spoil the search
        client.clearTroubleCodes()
        assertEquals("7DF 04", adapter.requests.last())
    }

    @Test
    fun anAdapterThatWakesUpDuringTheSetUpIsStillPutBackToItsDefaults() = runTest {
        val adapter = LastingAdapter(now())
        adapter.header = "714"
        var writes = 0
        val link = adapter.link()
        val asleep = object : ObdTransport by link {
            override suspend fun write(bytes: ByteArray) {
                if (testScheduler.currentTime > 13_000) link.write(bytes) else writes++
            }
        }
        val info = ObdClient(asleep).connect()
        assertTrue(writes > 0)
        assertTrue("ATD" in adapter.carriedOut || "ATZ" in adapter.carriedOut, "${adapter.carriedOut}")
        assertEquals(setOf(0x0C, 0x0D, 0x20), info.supportedPids)
    }

    /** It took 113 s, and was reported as a car that doesn't answer. */
    @Test
    fun aDeadAdapterIsGivenUpDuringTheSetUp() = runTest {
        val dead = object : ObdTransport {
            override suspend fun write(bytes: ByteArray) = Unit
            override suspend fun read(buffer: ByteArray): Int {
                delay(1_000_000.milliseconds)
                return 0
            }
            override fun close() = Unit
        }
        assertFailsWith<ObdTimeoutException> { ObdClient(dead).connect() }
        assertTrue(testScheduler.currentTime <= 19_000, "${testScheduler.currentTime} ms")
    }

    @Test
    fun aSilentCarIsStillReportedAsSilentAfterABusyAdapter() = runTest {
        val adapter = LastingAdapter(now())
        startSearch(adapter)
        val link = adapter.link()
        val silentCar = object : ObdTransport by link {
            override suspend fun write(bytes: ByteArray) =
                link.write(if (bytes.decodeToString() == "0100\r") "0166\r".encodeToByteArray() else bytes)
        }
        val error = assertFailsWith<EcuNotRespondingException> { ObdClient(silentCar).connect() }
        assertTrue(error.attempts.all { it.error is NoDataException }, "${error.attempts}")
    }

    // ---- Session logs ----

    private fun log(vararg exchanges: Pair<String, String?>) = Transcript(
        exchanges.flatMapIndexed { i, (command, reply) ->
            listOfNotNull(
                TranscriptEvent((i * 100).milliseconds, TranscriptEvent.Kind.SENT, command),
                reply?.let { TranscriptEvent((i * 100 + 50).milliseconds, TranscriptEvent.Kind.RECEIVED, it) },
            )
        },
    )

    private val rest = arrayOf<Pair<String, String?>>(
        "ATS0\r" to "OK\r\r>", "ATAT1\r" to "OK\r\r>", "ATH1\r" to "OK\r\r>", "ATSP6\r" to "OK\r\r>",
        "0100\r" to "7E806410000180000\r\r>", "ATDPN\r" to "6\r\r>", "ATDP\r" to "ISO 15765-4 (CAN 11/500)\r\r>",
        "ATRV\r" to "12.4V\r\r>", "0902\r" to "NO DATA\r\r>",
    )

    /** Logs of versions that sent `ATZ` once, whatever the reply, must keep replaying. */
    @Test
    fun logsOfOlderVersionsReplay() = runTest {
        val e0 = "ATE0\r" to "ATE0\rOK\r\r>"
        val l0 = "ATL0\r" to "OK\r\r>"
        val logs = mapOf(
            "usual" to log("ATZ\r" to "ATZ\r\r\rELM327 v2.1\r\r>", e0, l0, *rest),
            "no banner" to log("ATZ\r" to "OK\r\r>", e0, l0, *rest),
            "empty" to log("ATZ\r" to "\r\r>", e0, l0, *rest),
            "ATZ unanswered" to log("ATZ\r" to null, "ATI\r" to "ELM327 v2.1\r\r>", e0, l0, *rest),
            "ATZ unanswered, interrupted" to log("ATZ\r" to null, " " to null, "ATI\r" to "ELM327 v2.1\r\r>", e0, l0, *rest),
            "two banners" to log("ATZ\r" to "ELM327 v2.1\r\r>", "ATE0\r" to "ELM327 v2.1\r\r>", "ATL0\r" to "OK\r\r>", *rest),
            "busy" to log("ATZ\r" to "STOPPED\r\r>", "ATE0\r" to "?\r\r>", l0, *rest),
        )
        for ((name, log) in logs) for (timing in listOf(false, true)) {
            val transport = ReplayTransport(log, timing, testScheduler.timeSource)
            val info = try {
                ObdClient(transport).connect()
            } catch (e: IllegalStateException) {
                throw AssertionError("$name: $e")
            }
            assertEquals(setOf(0x0C, 0x0D), info.supportedPids, name)
            assertTrue(transport.isComplete, name)
        }
    }

    @Test
    fun otherUnrecordedCommandsAreStillAMismatch() = runTest {
        val elm = Elm327(ReplayTransport(log("ATZ\r" to "ELM327 v2.1\r\r>", "ATSP6\r" to "OK\r\r>", "0100\r" to "NO DATA\r\r>")))
        elm.send("ATZ")
        elm.send("ATSP6")
        assertFailsWith<TranscriptMismatchException> { elm.send("ATD") } // the set-up is over
    }

    @Test
    fun aLogOfABusyAdapterReplaysAsRecorded() = runTest {
        val adapter = LastingAdapter(now(), losesTheRest = true, stopMs = 300)
        startSearch(adapter)
        val recorder = RecordingTransport(adapter.link(), testScheduler.timeSource)
        val info = ObdClient(recorder).connect()
        val log = Transcript.parse(recorder.transcript().encode())

        for (timing in listOf(false, true)) {
            val transport = ReplayTransport(log, timing, testScheduler.timeSource)
            assertEquals(info, ObdClient(transport).connect(), "timing: $timing")
            assertTrue(transport.isComplete)
        }
        assertNotNull(info.batteryVoltage)
    }
}
