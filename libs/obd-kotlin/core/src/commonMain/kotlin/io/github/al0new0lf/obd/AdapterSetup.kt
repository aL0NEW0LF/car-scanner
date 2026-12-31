package io.github.al0new0lf.obd

import kotlin.time.Duration
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.seconds

/**
 * The start of [ObdClient.connect]: brings the adapter to its defaults, whatever an earlier connection left it
 * doing, and then to the settings that the client reads replies with.
 *
 * An adapter keeps working after its link is closed. It may still be searching for the protocol, its last reply
 * may still be on the way, and it keeps the header of the module it was pointed at. So a reply to `ATZ` only
 * counts if it looks like one. An adapter answers in order: once the banner of the last `ATZ` is there, nothing
 * older can follow. If it was that of an earlier one, another comes, and shows up among the settings.
 *
 * An adapter that answers as expected gets no more commands than it needs.
 */
internal class AdapterSetup(private val elm: Elm327, private val commandTimeout: Duration) {
    /** What the adapter calls itself, e.g. "ELM327 v2.1"; null if it didn't say. */
    var version: String? = null
        private set

    /** Whether the adapter confirmed that it is at its defaults: no header, filter or address of a module. */
    var atDefaults: Boolean = false
        private set

    /** Whether the adapter accepted `ATH1`. */
    var headersOn: Boolean = false
        private set

    /** Whether the adapter has finished a reply yet. */
    private var answers = false

    suspend fun reset() {
        elm.settle()
        repeat(RESET_ATTEMPTS) {
            var reply = ask("ATZ", RESET_TIMEOUT)
            if (reply == null) {
                // Some adapters never finish their reply to it.
                ask("ATI")?.let(::readVersion)
                if (answers) restoreDefaults()
                return
            }
            var oldReplies = 0
            while (reply != null) {
                if (isBanner(reply)) return noteReset(reply)
                // An old reply, or that to what was left of the command when the adapter was too busy to read it.
                reply = if (oldReplies++ < MAX_OLD_REPLIES) elm.nextReply(LATE_REPLY_WAIT) else null
            }
        }
        restoreDefaults() // maybe a clone without a banner
    }

    /** @throws ObdTimeoutException if the adapter hasn't answered anything by then. */
    suspend fun configure() {
        val wasSilent = !answers
        sendSettings()
        if (wasSilent && answers && !atDefaults) {
            restoreDefaults() // it is back
            if (atDefaults) sendSettings()
        }
    }

    private suspend fun sendSettings() {
        repeat(SETTINGS_ATTEMPTS) { attempt ->
            val last = attempt == SETTINGS_ATTEMPTS - 1
            if (SETTINGS.all { applySetting(it) || last }) return
        }
    }

    /** False if the adapter turned out to be still resetting: the settings before this one are lost. */
    private suspend fun applySetting(command: String): Boolean {
        val reply = ask(command)
        // Three commands without a reply, the reset among them: each of the many to come would take as long again.
        if (!answers) throw ObdTimeoutException(command)
        if (reply != null && isBanner(reply)) {
            noteReset(reply)
            replyAfterBanner()
            return false
        }
        if (command == HEADERS_ON) headersOn = reply != null && "OK" in reply
        return true
    }

    /** `ATD` does what a reset does to the settings. */
    private suspend fun restoreDefaults() {
        repeat(RESET_ATTEMPTS) {
            var reply = ask("ATD") ?: return
            if (isBanner(reply)) {
                readVersion(reply)
                reply = replyAfterBanner().orEmpty()
            }
            if ("OK" in reply) {
                atDefaults = true
                return
            }
        }
    }

    /** The reply to the command that got the banner of an earlier one; null if the adapter seems to have missed it. */
    private suspend fun replyAfterBanner(): List<String>? {
        repeat(MAX_OLD_REPLIES) {
            val reply = elm.nextReply(LATE_REPLY_WAIT)
            if (reply == null) elm.markDesynchronised() // in case it does come
            if (reply == null || !isBanner(reply)) return reply
        }
        return null
    }

    private fun noteReset(reply: List<String>) {
        atDefaults = true
        readVersion(reply)
    }

    private fun readVersion(reply: List<String>) {
        version = reply.firstNotNullOfOrNull { ELM_VERSION.find(it)?.value } ?: version
    }

    private fun isBanner(reply: List<String>) = reply.any { BANNER.containsMatchIn(it) }

    /** The reply to [command]; null if the adapter doesn't finish one. */
    private suspend fun ask(command: String, timeout: Duration = commandTimeout): List<String>? = try {
        elm.sendUnguarded(command, timeout).also { answers = true }
    } catch (_: ObdTimeoutException) {
        null
    }

    companion object {
        private val ELM_VERSION = Regex("""ELM327\s*v?[\d.]+""", RegexOption.IGNORE_CASE)

        /** Clones have their own: "OBDII v1.5", "ELM 327". No reply to another command that matters looks like it. */
        private val BANNER = Regex("""ELM|OBD|\bv\s?\d+\.\d""", RegexOption.IGNORE_CASE)

        // Headers show which ECU sent each reply; needed to tell apart engine, gearbox, ABS… replies.
        private const val HEADERS_ON = "ATH1"
        private val SETTINGS = listOf("ATE0", "ATL0", "ATS0", "ATAT1", HEADERS_ON)

        private val RESET_TIMEOUT = 5.seconds

        /** A reset takes 0.5 to 2 s. If it takes longer than this, its banner is recognised later. */
        private val LATE_REPLY_WAIT = 1_500.milliseconds
        private const val RESET_ATTEMPTS = 2
        private const val SETTINGS_ATTEMPTS = 3
        private const val MAX_OLD_REPLIES = 4

        /**
         * The commands that go out more often, or at all, only if a reply leaves a doubt, with what [ReplayTransport]
         * answers where the recorded client had no such doubts: nothing new, so that the connection goes on as recorded.
         */
        val REPLAY_REPLIES: Map<String, String> =
            mapOf("ATZ" to "\r>") + (SETTINGS + "ATD").associateWith { "OK\r\r>" }
    }
}
