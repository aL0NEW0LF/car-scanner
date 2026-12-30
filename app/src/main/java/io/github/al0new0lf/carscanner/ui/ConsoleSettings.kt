package io.github.al0new0lf.carscanner.ui

import io.github.al0new0lf.carscanner.R

/**
 * The adapter settings typed on the Console that say where its requests go and which replies are shown. The
 * library keeps them for one connection only: once that is lost, a request meant for one module would go to
 * every computer of the car. So the first request after that is held back, for the user to know.
 *
 * Settings are by kind, such as `ATSH`, in the order typed.
 */
internal data class ConsoleSettings(
    /** Those of the connection in use, which the adapter confirmed. */
    val applied: Map<String, String> = emptyMap(),
    /** Those of lost connections, until the user was told on trying to send something. */
    val lost: Map<String, String> = emptyMap(),
) {
    /** [command] got [reply] from the adapter; null if it got none, or wasn't sent. */
    fun after(command: String, reply: String?): ConsoleSettings {
        val sent = plain(command)
        val answers = reply.orEmpty().lines().map { it.trim() }
        // What follows an STPX that announced data was that data.
        val before = applied - DATA_ANNOUNCED
        val kind = kindOf(sent)
        val confirmed = if (kind == DATA_ANNOUNCED) "DATA" in answers else "OK" in answers
        if (kind == null || !confirmed) return copy(applied = before)
        return ConsoleSettings(before - kind + (kind to sent), lost - kind)
    }

    /** The connection was lost, maybe while [sending], whose effect isn't known then. */
    fun connectionLost(sending: String? = null): ConsoleSettings {
        val unknown = sending?.let(::plain)?.let { sent -> kindOf(sent)?.let { mapOf(it to sent) } }.orEmpty()
        return ConsoleSettings(lost = lost + applied + unknown)
    }

    /** Whether the user must first be told that [lost] no longer applies to [command]. */
    fun holdsBack(command: String): Boolean = lost.isNotEmpty() && isRequest(plain(command))

    /** Where [command] goes, as a sentence; null if it carries its own header, or is for the adapter. */
    fun destination(command: String): UiText? {
        val sent = plain(command)
        if (!isRequest(sent) || OWN_HEADER.containsMatchIn(sent)) return null
        // Filters only choose the replies that are shown.
        val directing = applied.filter { (kind, setting) -> kind in DIRECTING && setting !in DEFAULTS }
        return if (directing.isEmpty()) uiText(R.string.console_goes_to_all) else uiText(R.string.console_goes_where_set, directing.list())
    }

    private fun plain(command: String) = command.filterNot { it.isWhitespace() }.uppercase()

    private fun kindOf(sent: String): String? =
        if (sent.startsWith(DATA_ANNOUNCED)) DATA_ANNOUNCED.takeIf { DATA_LENGTH.containsMatchIn(sent) } else KINDS.firstOrNull { sent.startsWith(it) }

    /** For the car. The other commands that start with AT or ST are for the adapter. */
    private fun isRequest(sent: String): Boolean =
        CARRY_REQUEST.any { sent.startsWith(it) } || !(sent.startsWith("AT") || sent.startsWith("ST"))

    private companion object {
        /** The library's `TARGET_SETTINGS` (ObdClient). ATCFC comes before ATCF, its prefix. */
        val KINDS = listOf(
            "ATSH", "ATCRA", "ATAR", "ATSR", "ATRA", "ATCFC", "ATCF", "ATCM", "ATCP", "ATTA",
            "ATFCSH", "ATFCSD", "ATFCSM", "ATCEA", "STCAF",
        )

        /** OBDLink's "STPX H:7E1, L:4" asks for 4 bytes, typed as the next command: they go to 7E1. */
        const val DATA_ANNOUNCED = "STPX"
        val DATA_LENGTH = Regex("[X,]L:")

        val DIRECTING = setOf("ATSH", "ATCP", "ATCEA", "STCAF", DATA_ANNOUNCED)

        /** These put the adapter's defaults back. */
        val DEFAULTS = setOf("ATCP18", "ATCEA", "STCAF0")

        val CARRY_REQUEST = listOf("STPX", "STPPMA", "STIFI")

        /** STPX without `H:` uses ATSH's. */
        val OWN_HEADER = Regex("^(STPX.*H:|STPPMA|STIFI)")
    }
}

/** Settings as the user would type them. */
internal fun Map<String, String>.list(): String = ltr(values.joinToString())

/** A question on screen before something that changes the car, or may. It ends with the connection it was asked on. */
sealed interface PendingWrite {
    /** The Codes tab's "Clear codes". */
    data object ClearCodes : PendingWrite

    /**
     * [command], typed on the Console; [destination] says where it goes, if the command itself doesn't. If it isn't
     * [known], what it does can't be told.
     */
    data class Typed(val command: String, val destination: UiText?, val known: Boolean = true) : PendingWrite
}
