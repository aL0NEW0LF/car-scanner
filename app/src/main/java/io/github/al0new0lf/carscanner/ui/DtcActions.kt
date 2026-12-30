package io.github.al0new0lf.carscanner.ui

import androidx.annotation.StringRes
import io.github.al0new0lf.carscanner.R
import io.github.al0new0lf.carscanner.check.reportsStatus
import io.github.al0new0lf.obd.AdapterErrorException
import io.github.al0new0lf.obd.ConnectionLostException
import io.github.al0new0lf.obd.IncompleteClearException
import io.github.al0new0lf.obd.NoDataException
import io.github.al0new0lf.obd.ObdClient
import io.github.al0new0lf.obd.ObdException
import io.github.al0new0lf.obd.ObdTimeoutException

/** What [ObdClient.clearTroubleCodes] sends. */
private const val CLEAR_COMMAND = "04"

/** Everything the Codes screen shows, with [message] above it. */
internal suspend fun ObdClient.readDiagnostics(message: UiText?) = DtcState(
    report = readTroubleCodes(),
    freezeFrame = readFreezeFrame(),
    readiness = readReadiness(),
    statusReported = reportsStatus(supportedPids),
    message = message,
)

/**
 * Clears the codes and reads what is left. Never returns the codes read before, which may be gone.
 *
 * As soon as they were cleared, or may have been, calls [onClear]: what other tabs read before is out of date
 * too. Not if the car refused, or never got the command.
 *
 * If the connection drops, calls [onConnectionLost] and returns what is known about the codes: that
 * matters more to the user than the drop itself.
 *
 * If only some of the car's computers confirmed it, the message says which didn't.
 *
 * @throws ObdException if the car refused, or nothing answered.
 */
internal suspend fun ObdClient.clearDiagnostics(onClear: (TypedClear) -> Unit, onConnectionLost: () -> Unit): DtcState {
    fun report(confirmed: Boolean) = onClear(TypedClear(CLEAR_OBD_CODES, confirmed, typed = false))
    var notEverywhere: UiText? = null
    val unconfirmed: ObdException? = try {
        clearTroubleCodes()
        report(confirmed = true)
        null
    } catch (e: IncompleteClearException) {
        report(confirmed = e.cleared.isNotEmpty())
        notEverywhere = missingReasons(e.missing)
        e
    } catch (e: ObdTimeoutException) {
        // Otherwise a setting sent before the command got no reply.
        if (e.command == CLEAR_COMMAND) report(confirmed = false)
        e
    } catch (e: AdapterErrorException) {
        // The same, and "?" is an adapter that didn't understand the command.
        if (e.command == CLEAR_COMMAND && e.reply != "?") report(confirmed = false)
        e
    } catch (e: NoDataException) {
        // It may have been carried out, and answered too late.
        report(confirmed = false)
        throw e
    } catch (_: ConnectionLostException) {
        report(confirmed = false)
        onConnectionLost()
        return DtcState(message = uiText(R.string.msg_codes_clear_connection_lost))
    }
    val someCleared = (unconfirmed as? IncompleteClearException)?.cleared?.isNotEmpty() == true
    /** [cleared] by all, [partly] by some, or [unknown]: the last two say why. */
    fun message(@StringRes cleared: Int, @StringRes partly: Int, @StringRes unknown: Int): UiText {
        if (unconfirmed == null) return uiText(cleared)
        return uiText(if (someCleared) partly else unknown, notEverywhere ?: failureReason(unconfirmed))
    }
    return try {
        // If nobody confirmed it, the car may have done it, with only its reply lost: the codes read now tell.
        readDiagnostics(message(R.string.msg_codes_cleared, R.string.ecus_clear_partly, R.string.msg_codes_clear_unconfirmed))
    } catch (_: ConnectionLostException) {
        onConnectionLost()
        DtcState(
            message = message(
                R.string.msg_codes_cleared_connection_lost,
                R.string.ecus_clear_partly_connection_lost,
                R.string.msg_codes_clear_connection_lost,
            ),
        )
    } catch (_: ObdException) {
        DtcState(message = message(R.string.msg_codes_cleared_not_read, R.string.ecus_clear_partly_not_read, R.string.msg_codes_clear_unknown))
    }
}
