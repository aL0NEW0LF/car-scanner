package io.github.al0new0lf.obd

import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlin.concurrent.Volatile
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.TimeSource

/**
 * Wraps a transport and records every byte written and read, with timings, into a [Transcript].
 *
 * ```
 * val recorder = RecordingTransport(BluetoothConnector(adapter).connect(address))
 * ObdClient(recorder).use { it.connect() }
 * File("session.txt").writeText(recorder.transcript().withVinRedacted().encode())
 * ```
 *
 * The recording is kept in memory. Continuous polling adds roughly 100 000 events an hour, so for
 * long sessions set [maxEvents]: the start of a session (connection, protocol detection) is usually
 * what matters, and a truncated transcript still replays up to where it stops. With [latestEvents], a long session
 * also keeps its end, where the problem that made someone save it usually is.
 *
 * @param timeSource clock for the event times; pass a test scheduler's time source in tests.
 * @param maxEvents how many events to keep; see [isTruncated].
 * @param latestEvents how many of [maxEvents] are for the most recent traffic. The others are for the start, and what
 *   came between is dropped, in whole exchanges: the time between two events shows where.
 */
public class RecordingTransport(
    private val transport: ObdTransport,
    timeSource: TimeSource,
    private val maxEvents: Int,
    private val latestEvents: Int,
) : ObdTransport {

    /** Keeps the first [maxEvents]. */
    public constructor(transport: ObdTransport, timeSource: TimeSource = TimeSource.Monotonic, maxEvents: Int = Int.MAX_VALUE) :
        this(transport, timeSource, maxEvents, latestEvents = 0)

    init {
        require(maxEvents > 0) { "maxEvents must be positive" }
        require(latestEvents in 0..<maxEvents) { "latestEvents must be less than maxEvents" }
    }

    private val start = timeSource.markNow()
    private val lock = Mutex()
    private val events = mutableListOf<TranscriptEvent>() // guarded by lock, like latest
    private val latest = ArrayDeque<TranscriptEvent>()

    /** True once there was more than [maxEvents], so that some of the traffic isn't in the [transcript]. */
    @Volatile
    public var isTruncated: Boolean = false
        private set

    override suspend fun write(bytes: ByteArray) {
        try {
            transport.write(bytes)
        } catch (e: ConnectionLostException) {
            record(TranscriptEvent.Kind.CONNECTION_LOST, "")
            throw e
        }
        if (bytes.isNotEmpty()) record(TranscriptEvent.Kind.SENT, bytes.toByteString(bytes.size))
    }

    override suspend fun read(buffer: ByteArray): Int {
        val count = try {
            transport.read(buffer)
        } catch (e: ConnectionLostException) {
            record(TranscriptEvent.Kind.CONNECTION_LOST, "")
            throw e
        }
        when {
            count > 0 -> record(TranscriptEvent.Kind.RECEIVED, buffer.toByteString(count))
            count < 0 -> record(TranscriptEvent.Kind.CONNECTION_LOST, "")
        }
        return count
    }

    /** Everything recorded so far. Can be called at any time, also while the session goes on. */
    public suspend fun transcript(): Transcript = lock.withLock {
        if (!isTruncated || latestEvents == 0) return@withLock Transcript(events + latest)
        // Half a reply on either side of the gap would look like one that the adapter sent.
        val lastRequest = events.indexOfLast { it.kind == TranscriptEvent.Kind.SENT }
        Transcript(events.take(lastRequest.coerceAtLeast(0)) + latest.dropWhile { it.kind != TranscriptEvent.Kind.SENT })
    }

    /** Closes the wrapped transport. */
    override fun close() {
        transport.close()
    }

    private suspend fun record(kind: TranscriptEvent.Kind, data: String) = lock.withLock {
        // Taken under the lock so times never go backwards. Whole milliseconds, as in the file, so a
        // saved and reloaded transcript equals this one.
        val event = TranscriptEvent(start.elapsedNow().inWholeMilliseconds.milliseconds, kind, data)
        if (events.size < maxEvents - latestEvents) {
            events += event
            return@withLock
        }
        latest += event
        if (latest.size > latestEvents) {
            latest.removeFirst()
            isTruncated = true
        }
    }
}

/** Bytes as a [TranscriptEvent.data] string: one char per byte. */
internal fun ByteArray.toByteString(count: Int): String =
    CharArray(count) { (this[it].toInt() and 0xFF).toChar() }.concatToString()
