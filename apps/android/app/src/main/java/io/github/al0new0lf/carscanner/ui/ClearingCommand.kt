package io.github.al0new0lf.carscanner.ui

/**
 * A command that asks the car for [service], one that clears fault codes. [replyConfirms] is false if the
 * adapter's reply can't prove that the car did it.
 */
internal class ClearingCommand(val service: Int, val replyConfirms: Boolean)

/** The clear in [command], typed on the Console (upper case, without spaces); null if it carries none. */
internal fun clearingCommand(command: String): ClearingCommand? {
    fun service(pattern: Regex) = pattern.find(command)?.groupValues?.get(1)?.toInt(16)
    ANSWERED_CLEARS.firstNotNullOfOrNull(::service)?.let { return ClearingCommand(it, replyConfirms = true) }
    return OTHER_CLEARS.firstNotNullOfOrNull(::service)?.let { ClearingCommand(it, replyConfirms = false) }
}

private const val CLEAR = "(04|14)"

/** With the length in front that CAN frames have: `0104`, `0414FFFFFF`. */
private const val MAYBE_RAW_CLEAR = "(?:01(?=04)|0[3-5](?=14))?$CLEAR"

/** K-line and J1850: 3 bytes, or 4 if the second digit is 0, as the length then has a byte of its own. */
private const val HEADER = "(?:.0.{6}|.[^0].{4})"

/** The reply is the car's, in the same frames for both. */
private val ANSWERED_CLEARS = listOf(
    Regex("^$CLEAR"),
    // OBDLink's "STPX H:7DF, D:04, R:1", in any order. With a length (L:) instead of the data (D:), the
    // adapter asks for the data, which is then typed as a command of its own.
    Regex("^STPX.*D:$CLEAR"),
)

/** Messages that the adapter sends later, or to open a connection. */
private val OTHER_CLEARS = listOf(
    Regex("^ATWM$HEADER$CLEAR"), // keep-alive
    Regex("^STIFI[^,]*,[^,]*,$HEADER$CLEAR"), // "STIFI 25, 25, C133F18166"
    // "STPPMA 250, 7DF, 3E00", repeated. The manual doesn't say whether the length belongs in the data:
    // 0104 may be a read of PID 04 or a clear.
    Regex("^STPPMA[^,]*,[^,]*,$MAYBE_RAW_CLEAR"),
    Regex("^ATFCSD$MAYBE_RAW_CLEAR"), // flow control, sent as it is during a long reply
)
