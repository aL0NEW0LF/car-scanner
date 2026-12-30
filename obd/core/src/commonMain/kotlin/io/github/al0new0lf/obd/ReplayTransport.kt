package io.github.al0new0lf.obd

import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.getAndUpdate
import kotlinx.coroutines.flow.update
import kotlin.concurrent.Volatile
import kotlin.time.Duration
import kotlin.time.TimeMark
import kotlin.time.TimeSource

/**
 * The client did not send what the recorded client sent: its requests changed since the
 * [Transcript] was recorded, or it went past the end of it.
 *
 * Not an [ObdException], so code that recovers from adapter errors doesn't hide it.
 */
public class TranscriptMismatchException(message: String) : IllegalStateException(message)

/**
 * Plays a [Transcript] back as an adapter, to turn a recorded session into a test:
 *
 * ```
 * val transcript = Transcript.parse(File("ibiza-2012.txt").readText())
 * val info = ObdClient(ReplayTransport(transcript)).connect()
 * assertEquals("ISO 15765-4 (CAN 11/500)", info.protocol)
 * ```
 *
 * The client must send exactly the recorded bytes, in order; anything else throws
 * [TranscriptMismatchException], except what older versions didn't send. The single space that [Elm327]
 * sends to interrupt a busy adapter is ignored where the recording has none. The commands that
 * [ObdClient.connect] adds or repeats if it isn't sure that the adapter was reset get an answer from the
 * replay itself. So does a request sent again at once, because its answer was missing something, where the
 * recorded client went on: it gets the recorded answer once more. Each recorded reply becomes readable once the client has sent
 * everything that came before it in the recording. A recorded `LOST` makes reads and writes throw
 * [ConnectionLostException] from that point. After the last recorded reply, reads wait until
 * cancelled, like a silent adapter.
 *
 * @param useRecordedTiming by default replies are readable at once. If true, each reply is delayed
 *   as in the recording, measured from the request before it: needed to replay timeouts faithfully.
 *   In `runTest`, delays use virtual time; pass `testScheduler.timeSource` as [timeSource] too.
 * @param timeSource clock for [useRecordedTiming].
 */
public class ReplayTransport(
    transcript: Transcript,
    private val useRecordedTiming: Boolean = false,
    private val timeSource: TimeSource = TimeSource.Monotonic,
) : ObdTransport {

    private val events = transcript.events

    /**
     * Index of the first event the client hasn't caught up with: a [TranscriptEvent.Kind.SENT] not
     * fully written yet, or a [TranscriptEvent.Kind.CONNECTION_LOST]. Every reply before it has been
     * released for reading.
     */
    @Volatile
    private var txCursor = nextRequest(0)
    private var txOffset = 0

    /** Bumped when [txCursor] moves or the transport closes, to wake a waiting [read]. */
    private val changes = MutableStateFlow(0)

    /** Next event to deliver to [read], and how much of it was delivered already. */
    private var rxCursor = 0
    private var rxOffset = 0

    /** Answers to commands that aren't in the recording, delivered once the recorded replies before them are. */
    private val ownReplies = MutableStateFlow("")

    /** When each request was fully written, to pace the replies after it. */
    private val sentAt = arrayOfNulls<TimeMark>(events.size)
    private val start = timeSource.markNow()

    @Volatile
    private var closed = false

    /** True once the client has sent every recorded request. */
    public val isComplete: Boolean
        get() = events.subList(txCursor, events.size).none { it.kind == TranscriptEvent.Kind.SENT }

    override suspend fun write(bytes: ByteArray) {
        checkOpen()
        if (isUnrecordedInterrupt(bytes)) return
        (unrecordedSetUpReply(bytes) ?: unrecordedRepeatReply(bytes))?.let { reply ->
            ownReplies.update { it + reply }
            changes.update { it + 1 }
            return
        }
        for ((i, byte) in bytes.withIndex()) {
            val cursor = txCursor
            val event = events.getOrNull(cursor)
                ?: throw mismatch(bytes, "the recording has no more requests")
            if (event.kind == TranscriptEvent.Kind.CONNECTION_LOST) throw ConnectionLostException("Recorded connection loss")
            val expected = event.data[txOffset].code.toByte()
            if (byte != expected) {
                throw mismatch(bytes, "event ${cursor + 1} at ${event.at} expected ${quote(event.data)}, byte ${i + 1} differs")
            }
            if (++txOffset == event.data.length) {
                sentAt[cursor] = timeSource.markNow()
                txOffset = 0
                txCursor = nextRequest(cursor + 1)
                changes.update { it + 1 }
            }
        }
    }

    /** The recorded client was older and sent nothing here, so its adapter had nothing to say to it either. */
    private fun isUnrecordedInterrupt(bytes: ByteArray): Boolean {
        if (bytes.decodeToString() != Elm327.INTERRUPT || txOffset != 0) return false
        val event = events.getOrNull(txCursor) ?: return true
        return event.kind == TranscriptEvent.Kind.SENT && !event.data.startsWith(Elm327.INTERRUPT)
    }

    /** The reply to a set-up command that the recorded client, an older one, didn't send at this point; or null. */
    private fun unrecordedSetUpReply(bytes: ByteArray): String? {
        val command = bytes.decodeToString()
        val reply = AdapterSetup.REPLAY_REPLIES[command.removeSuffix("\r")] ?: return null
        val next = events.getOrNull(txCursor) ?: return null
        if (txOffset != 0 || next.kind != TranscriptEvent.Kind.SENT || next.data.startsWith(command)) return null
        val previous = events.subList(0, txCursor)
            .lastOrNull { it.kind == TranscriptEvent.Kind.SENT && it.data.isNotBlank() }?.data?.trim()
        return reply.takeIf { previous == "ATI" || previous in AdapterSetup.REPLAY_REPLIES }
    }

    /** The recorded reply to the request before, if this is the same one again and the recording has it once; or null. */
    private fun unrecordedRepeatReply(bytes: ByteArray): String? {
        val request = bytes.decodeToString()
        if (txOffset != 0 || !REQUEST.matches(request) || events.getOrNull(txCursor)?.data == request) return null
        if (events.getOrNull(txCursor)?.kind == TranscriptEvent.Kind.CONNECTION_LOST) return null
        // The client asks for the protocol before it can tell that the engine's answer to its first request is missing.
        val between = if (request == "0100\r") "ATDPN\r" else null
        val previous = events.subList(0, txCursor)
            .indexOfLast { it.kind == TranscriptEvent.Kind.SENT && it.data.isNotEmpty() && it.data != between }
        if (previous < 0 || events[previous].data != request) return null
        return events.subList(previous + 1, txCursor).takeWhile { it.kind != TranscriptEvent.Kind.SENT }
            .filter { it.kind == TranscriptEvent.Kind.RECEIVED }.joinToString("") { it.data }
    }

    override suspend fun read(buffer: ByteArray): Int {
        while (true) {
            checkOpen()
            val version = changes.value
            val tx = txCursor
            while (rxCursor < tx && events[rxCursor].kind == TranscriptEvent.Kind.SENT) rxCursor++
            val event = events.getOrNull(rxCursor)
            when {
                // Past the end of the recording: a silent adapter.
                event == null -> changes.first { it != version }
                event.kind == TranscriptEvent.Kind.CONNECTION_LOST && rxCursor == tx -> {
                    if (useRecordedTiming) awaitRecordedTime(rxCursor)
                    throw ConnectionLostException("Recorded connection loss")
                }
                event.kind == TranscriptEvent.Kind.RECEIVED && rxCursor < tx -> {
                    if (rxOffset == 0 && useRecordedTiming) awaitRecordedTime(rxCursor)
                    val count = minOf(buffer.size, event.data.length - rxOffset)
                    for (i in 0 until count) buffer[i] = event.data[rxOffset + i].code.toByte()
                    rxOffset += count
                    if (rxOffset == event.data.length) {
                        rxCursor++
                        rxOffset = 0
                    }
                    return count
                }
                ownReplies.value.isNotEmpty() -> {
                    val count = minOf(buffer.size, ownReplies.value.length)
                    val reply = ownReplies.getAndUpdate { it.drop(count) }
                    for (i in 0 until count) buffer[i] = reply[i].code.toByte()
                    return count
                }
                // The adapter's next output comes after a request the client hasn't sent (yet).
                else -> changes.first { it != version }
            }
        }
    }

    override fun close() {
        closed = true
        changes.update { it + 1 }
    }

    private fun checkOpen() {
        if (closed) throw ConnectionLostException("Replay closed")
    }

    /** The first event from [from] on that the client must catch up with (see [txCursor]). */
    private fun nextRequest(from: Int): Int {
        var i = from
        while (i < events.size && events[i].kind != TranscriptEvent.Kind.CONNECTION_LOST) {
            // An empty write (hand-edited file) has nothing to match: don't let it block the replay.
            if (events[i].kind == TranscriptEvent.Kind.SENT && events[i].data.isNotEmpty()) break
            i++
        }
        return i
    }

    /** Waits until as much time has passed since the preceding request as in the recording. */
    private suspend fun awaitRecordedTime(index: Int) {
        val previous = (index - 1 downTo 0).firstOrNull { events[it].kind == TranscriptEvent.Kind.SENT }
        val anchor = previous?.let { sentAt[it] } ?: start
        val recordedGap = events[index].at - (previous?.let { events[it].at } ?: Duration.ZERO)
        val wait = recordedGap - anchor.elapsedNow()
        if (wait.isPositive()) delay(wait)
    }

    private fun mismatch(written: ByteArray, detail: String) = TranscriptMismatchException(
        "The client sent ${quote(written.toByteString(written.size))}, but $detail",
    )

    private fun quote(data: String) = "\"" + Transcript.escape(data, bytes = true) + "\""

    private companion object {
        /** Reading services only: a clear must never be repeated. */
        val REQUEST = Regex("0[1-35-79A][0-9A-F]*\r")
    }
}
