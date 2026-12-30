package io.github.al0new0lf.obd

import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import kotlin.concurrent.Volatile
import kotlin.time.Duration
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.seconds

/**
 * Low-level ELM327 driver: sends one text command at a time and returns the reply lines.
 *
 * - **Serialised:** concurrent callers are queued; only one command is on the wire at a time.
 * - **Cancellation-safe:** once a command has been sent, its reply is read up to the `>` prompt even
 *   if the caller is cancelled. Otherwise the unread reply would be taken as the answer to the next
 *   command, and every reply after it would be shifted by one. No further command is sent.
 * - **Timeout recovery:** if the prompt doesn't arrive in time, a late reply is swallowed before the
 *   next command is sent. If none comes, the adapter is interrupted first: while it is busy, it would
 *   take the start of that command for an interruption and carry out only the rest.
 *
 * Most apps use [ObdClient], which builds on this class and checks what its own driver, [ObdClient.elm],
 * sends. A driver created without a client has no write guard: it sends whatever it is given.
 */
public class Elm327 internal constructor(
    private val transport: ObdTransport,
    /** Throws if [send] must not send this command. */
    private val guard: (command: String) -> Unit,
    /** Whether the lines of a reply that isn't finished say that the car needs longer for its answer. */
    private val announcesAnswer: (lines: List<String>) -> Boolean = { false },
) : AutoCloseable {

    public constructor(transport: ObdTransport) : this(transport, guard = {})

    private val mutex = Mutex()
    private val buffer = ByteArray(512)

    /** Set after a timeout: the reply to the timed-out command may still arrive. */
    @Volatile
    private var desynchronised = false

    /**
     * Sends [command] (e.g. `ATZ`, `010C`) and returns the non-empty reply lines, without the echo,
     * the `>` prompt and progress lines such as `SEARCHING...`. Adapter messages such as `NO DATA`
     * are returned as lines: interpreting them is up to the caller (see [ObdClient]).
     *
     * @throws ObdTimeoutException if the reply isn't complete within [timeout]. The driver of an [ObdClient] waits
     *   longer if an ECU on K-line says in time that its answer will take longer (`7F xx 78`).
     * @throws ConnectionLostException if the link is gone.
     * @throws WriteNotAllowedException from [ObdClient.elm], for a command that can change the car's
     *   state, unless [ObdOptions.allowWrites] is set.
     */
    public suspend fun send(command: String, timeout: Duration = DEFAULT_TIMEOUT): List<String> {
        guard(command)
        return sendUnguarded(command, timeout)
    }

    /** For [ObdClient], which checks requests itself and has to set the adapter up. */
    internal suspend fun sendUnguarded(command: String, timeout: Duration): List<String> {
        require(command.none { it == '\r' || it == '\n' }) { "Send one command at a time, without CR" }
        return mutex.withLock {
            // Neither a free lock nor NonCancellable checks this: a cancelled module scan would run to its end.
            currentCoroutineContext().ensureActive()
            withContext(NonCancellable) { exchange(command, timeout) }
        }
    }

    /**
     * Called when a reply turned out to belong to another request: a late reply may still be on its
     * way, so it is swallowed before the next command.
     */
    internal fun markDesynchronised() {
        desynchronised = true
    }

    /**
     * Stops what the adapter may still be doing for an earlier connection, whose replies this driver doesn't
     * know of, and drops what it has to say about that. An idle adapter costs [QUIET] and does nothing.
     */
    internal suspend fun settle(): Unit = mutex.withLock {
        currentCoroutineContext().ensureActive()
        withContext(NonCancellable) {
            transport.write(INTERRUPT.encodeToByteArray())
            withTimeoutOrNull(SETTLE_LIMIT) {
                do {
                    val count = withTimeoutOrNull(QUIET) { readSome() }
                } while (count != null)
            }
        }
    }

    /**
     * The next reply without sending anything, for when the last one was the reply to something earlier. Null if
     * none is complete within [timeout].
     */
    internal suspend fun nextReply(timeout: Duration): List<String>? = mutex.withLock {
        currentCoroutineContext().ensureActive()
        withContext(NonCancellable) {
            val received = StringBuilder()
            val reply = withTimeoutOrNull(timeout) { readUntilPrompt(received) }
            if (reply == null && received.isNotEmpty()) desynchronised = true // the rest may still come
            reply?.let { replyLines(it, "") }
        }
    }

    /** Closes the transport. */
    override fun close() {
        transport.close()
    }

    private suspend fun exchange(command: String, timeout: Duration): List<String> {
        if (desynchronised) {
            // Swallow the late reply to the command that timed out, if it comes.
            if (withTimeoutOrNull(RESYNC_WAIT) { readUntilPrompt() } == null) {
                // A busy adapter now stops and shows its prompt; an idle one ignores this, and stays silent.
                transport.write(INTERRUPT.encodeToByteArray())
                withTimeoutOrNull(INTERRUPT_WAIT) { readUntilPrompt() }
            }
            desynchronised = false
        }
        transport.write("$command\r".encodeToByteArray())
        val received = StringBuilder()
        var reply = withTimeoutOrNull(timeout) { readUntilPrompt(received) }
        if (reply == null && announcesAnswer(replyLines(received.toString(), command))) {
            // The adapter is still waiting for the answer too, and starts over each time the ECU asks for more time.
            var waits = 0
            do {
                val before = received.length
                reply = withTimeoutOrNull(ANNOUNCED_WAIT) { readUntilPrompt(received) }
            } while (reply == null && received.length > before && ++waits < MAX_ANNOUNCED_WAITS)
        }
        if (reply == null) {
            desynchronised = true
            throw ObdTimeoutException(command)
        }
        return replyLines(reply, command)
    }

    private suspend fun readUntilPrompt(reply: StringBuilder = StringBuilder()): String {
        while (true) {
            val count = readSome()
            for (i in 0 until count) {
                val c = (buffer[i].toInt() and 0xFF).toChar()
                if (c == '>') return reply.toString()
                if (c != '\u0000') reply.append(c) // some clones send NUL bytes
            }
        }
    }

    /** Reads at least one byte into [buffer] and returns how many. */
    private suspend fun readSome(): Int {
        while (true) {
            val count = transport.read(buffer)
            if (count < 0) throw ConnectionLostException()
            if (count > 0) return count
            delay(1.milliseconds) // misbehaving transport: stay cancellable
        }
    }

    public companion object {
        /** Default time to wait for the `>` prompt. */
        public val DEFAULT_TIMEOUT: Duration = 5.seconds
        private val RESYNC_WAIT = 1.seconds
        private val INTERRUPT_WAIT = 500.milliseconds

        /** An ECU has 5 seconds for its answer after `7F xx 78`. The adapter then listens for others, and shows its prompt. */
        private val ANNOUNCED_WAIT = 6.seconds
        private const val MAX_ANNOUNCED_WAITS = 5

        /**
         * How long [settle] waits for a sign of life. Most busy adapters stop within this. It is short because every
         * connection pays for it: what comes later is recognised by [AdapterSetup].
         */
        private val QUIET = 150.milliseconds
        private val SETTLE_LIMIT = 2.seconds

        /**
         * Any character stops a busy adapter, which discards it; an idle one ignores spaces. Not a CR:
         * that would make an idle adapter repeat its last command.
         */
        internal const val INTERRUPT: String = " "

        /** Splits a raw reply into lines, dropping blank lines, the command echo and progress messages. */
        internal fun replyLines(reply: String, command: String): List<String> {
            val sent = command.filterNot { it.isWhitespace() }.uppercase()
            return reply.split('\r', '\n')
                .map { it.trim() }
                .filter { it.isNotEmpty() }
                .filterIndexed { i, line -> !(i == 0 && line.filterNot { it.isWhitespace() }.uppercase() == sent) }
                .filterNot { it.startsWith("SEARCHING") || (it.startsWith("BUS INIT") && it.endsWith("OK")) }
        }
    }
}
