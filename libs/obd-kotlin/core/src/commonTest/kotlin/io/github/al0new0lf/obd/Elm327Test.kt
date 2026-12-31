package io.github.al0new0lf.obd

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.async
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.runTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertTrue
import kotlin.time.Duration
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.seconds

/** A transport that answers each command with a scripted reply after a scripted delay (virtual time). */
internal class ScriptedTransport(
    private val now: () -> Long,
    private val script: (String) -> Pair<String, Duration>,
) : ObdTransport {
    private class Chunk(val bytes: ByteArray, val readyAtMs: Long)

    private val queue = ArrayDeque<Chunk>()
    val sent = mutableListOf<String>()

    override suspend fun write(bytes: ByteArray) {
        val command = bytes.decodeToString().trimEnd('\r')
        sent += command
        val reply = script(command)
        queue += Chunk(reply.first.encodeToByteArray(), now() + reply.second.inWholeMilliseconds)
    }

    override suspend fun read(buffer: ByteArray): Int {
        while (true) {
            val chunk = queue.firstOrNull()
            if (chunk == null) {
                delay(10.milliseconds)
                continue
            }
            val wait = chunk.readyAtMs - now()
            if (wait > 0) delay(wait.milliseconds)
            queue.removeFirst()
            chunk.bytes.copyInto(buffer)
            return chunk.bytes.size
        }
    }

    override fun close() = Unit
}

/**
 * An adapter that never finishes [slowCommand] by itself. As the ELM327 datasheet says, any character
 * interrupts it and is discarded; when idle, it ignores spaces and a CR alone repeats the last command.
 */
private class BusyAdapter(private val slowCommand: String) : ObdTransport {
    private val pending = ArrayDeque<Byte>()
    private val line = StringBuilder()
    private var last = ""
    private var busy = false
    var written = ""
    val carriedOut = mutableListOf<String>()

    override suspend fun write(bytes: ByteArray) {
        for (c in bytes.decodeToString()) {
            written += c
            when {
                busy -> {
                    busy = false
                    print("STOPPED\r\r>")
                }
                c == '\r' -> carryOut()
                c != ' ' -> line.append(c)
            }
        }
    }

    private fun carryOut() {
        val command = line.toString().ifEmpty { last }
        line.clear()
        last = command
        carriedOut += command
        if (command == slowCommand) busy = true else print("$command-reply\r\r>")
    }

    private fun print(text: String) = text.encodeToByteArray().forEach { pending.addLast(it) }

    override suspend fun read(buffer: ByteArray): Int {
        while (pending.isEmpty()) delay(10.milliseconds)
        var n = 0
        while (n < buffer.size && pending.isNotEmpty()) buffer[n++] = pending.removeFirst()
        return n
    }

    override fun close() = Unit
}

@OptIn(ExperimentalCoroutinesApi::class) // TestCoroutineScheduler.currentTime
class Elm327Test {

    @Test
    fun replyLinesDropEchoBlankLinesAndProgress() {
        val lines = Elm327.replyLines("0100\rSEARCHING...\r7E8 06 41 00 BE 3F A8 13\r\r", "0100")
        assertEquals(listOf("7E8 06 41 00 BE 3F A8 13"), lines)
        assertEquals(listOf("OK"), Elm327.replyLines("ATE0\rOK\r\r", "ATE0"))
        assertEquals(listOf("41 0D 39"), Elm327.replyLines("BUS INIT: ...OK\r\n41 0D 39\r\n", "010D"))
    }

    @Test
    fun cancelledCallerDoesNotShiftLaterReplies() = runTest {
        val transport = ScriptedTransport({ testScheduler.currentTime }) { command ->
            "$command-reply\r\r>" to 100.milliseconds
        }
        val elm = Elm327(transport)

        val first = async { elm.send("010C") }
        delay(50.milliseconds) // the request is on the wire, its reply not read yet
        first.cancel()
        assertFailsWith<CancellationException> { first.await() }

        // Without the cancellation guard this would return "010C-reply".
        assertEquals(listOf("010D-reply"), elm.send("010D"))
    }

    @Test
    fun aCancelledCallerSendsNoFurtherCommand() = runTest {
        val transport = ScriptedTransport({ testScheduler.currentTime }) { command ->
            "$command-reply\r\r>" to 100.milliseconds
        }
        val elm = Elm327(transport)

        val reading = launch { for (command in listOf("010C", "010D", "0105")) elm.send(command) }
        delay(150.milliseconds) // the second request is on the wire
        reading.cancelAndJoin()

        assertEquals(listOf("010C", "010D"), transport.sent)
    }

    @Test
    fun lateReplyAfterTimeoutIsSwallowed() = runTest {
        val transport = ScriptedTransport({ testScheduler.currentTime }) { command ->
            if (command == "010C") "late\r\r>" to 5_500.milliseconds else "$command-reply\r\r>" to 50.milliseconds
        }
        val elm = Elm327(transport)

        assertFailsWith<ObdTimeoutException> { elm.send("010C", timeout = 5.seconds) }
        assertEquals(listOf("010D-reply"), elm.send("010D"))
        assertEquals(listOf("010C", "010D"), transport.sent, "nothing to interrupt")
    }

    @Test
    fun aBusyAdapterIsInterruptedBeforeTheNextCommand() = runTest {
        val adapter = BusyAdapter(slowCommand = "ATMA")
        val elm = Elm327(adapter)

        assertFailsWith<ObdTimeoutException> { elm.send("ATMA") }
        // Without the interruption, the adapter would drop the 0 and carry out 104.
        assertEquals(listOf("0104-reply"), elm.send("0104"))
        assertEquals(listOf("010D-reply"), elm.send("010D"))

        assertEquals(listOf("ATMA", "0104", "010D"), adapter.carriedOut)
        assertEquals("ATMA\r 0104\r010D\r", adapter.written)
    }

    @Test
    fun anIdleAdapterIgnoresTheInterruption() = runTest {
        val adapter = BusyAdapter(slowCommand = "")
        val elm = Elm327(adapter)
        elm.send("010C")

        elm.markDesynchronised() // no late reply comes after all

        assertEquals(listOf("010D-reply"), elm.send("010D"))
        assertEquals(listOf("010C", "010D"), adapter.carriedOut)
    }

    @Test
    fun aReplyThatComesAfterTheInterruptionIsSwallowed() = runTest {
        // 010C is answered 6.2 s after it was sent: 5 s of timeout, 1 s of waiting, then the interruption.
        val transport = ScriptedTransport({ testScheduler.currentTime }) { command ->
            when (command) {
                "010C" -> "late\r\r>" to 6_200.milliseconds
                Elm327.INTERRUPT -> "" to Duration.ZERO
                else -> "$command-reply\r\r>" to 50.milliseconds
            }
        }
        val elm = Elm327(transport)

        assertFailsWith<ObdTimeoutException> { elm.send("010C", timeout = 5.seconds) }
        assertEquals(listOf("010D-reply"), elm.send("010D"))
        assertEquals(listOf("010C", " ", "010D"), transport.sent)
    }

    @Test
    fun nulBytesFromClonesAreIgnored() = runTest {
        val transport = ScriptedTransport({ testScheduler.currentTime }) { "\u0000OK\r\r>" to Duration.ZERO }
        assertEquals(listOf("OK"), Elm327(transport).send("ATE0"))
    }

    @Test
    fun multiLineCommandsAreRejected() = runTest {
        val elm = Elm327(ScriptedTransport({ 0 }) { "" to Duration.ZERO })
        assertTrue(runCatching { elm.send("ATZ\rATE0") }.exceptionOrNull() is IllegalArgumentException)
    }
}
