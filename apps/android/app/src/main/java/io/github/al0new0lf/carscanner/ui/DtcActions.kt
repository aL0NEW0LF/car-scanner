package io.github.al0new0lf.carscanner.ui

import androidx.annotation.StringRes
import io.github.al0new0lf.carscanner.R
import io.github.al0new0lf.carscanner.check.reportsStatus
import io.github.al0new0lf.obd.AdapterErrorException
import io.github.al0new0lf.obd.ConnectionLostException
import io.github.al0new0lf.obd.IncompleteClearException
import io.github.al0new0lf.obd.NegativeResponseException
import io.github.al0new0lf.obd.NoDataException
import io.github.al0new0lf.obd.ObdClient
import io.github.al0new0lf.obd.ObdException
import io.github.al0new0lf.obd.ObdTimeoutException
import kotlinx.coroutines.delay
import kotlin.time.Duration.Companion.seconds

/** What [ObdClient.clearTroubleCodes] sends. */
private const val CLEAR_COMMAND = "04"

/** How long a car that said nothing gets before the codes are asked for again: it may be busy clearing them. */
private val CLEARING_TIME = 2.seconds

/** Everything the Codes screen shows, with [message] above it. */
internal suspend fun ObdClient.readDiagnostics(message: UiText?) = DtcState(
    report = readTroubleCodes(),
    freezeFrame = readFreezeFrame(),
    readiness = readReadiness(),
    statusReported = reportsStatus(supportedPids),
    message = message,
)

/**
 * What to say about the fault codes after [e] if the car still answers something else: turning the ignition on, the
 * usual advice for silence, wouldn't help. Null if it doesn't, or if [e] isn't silence.
 */
internal suspend fun ObdClient.awakeMessage(e: ObdException): UiText? =
    if (e.carMayBeAsleep && carAnswers()) uiText(R.string.codes_car_answers_others, failureReason(e)) else null

private suspend fun ObdClient.carAnswers(): Boolean = try {
    request(0x01, 0x00).isNotEmpty()
} catch (_: NegativeResponseException) {
    true
} catch (e: ConnectionLostException) {
    throw e
} catch (_: ObdException) {
    false
}

/**
 * Clears the codes and reads what is left. Never returns the codes read before, which may be gone.
 *
 * As soon as they were cleared, or may have been, calls [onClear]: what other tabs read before is out of date
 * too. Not if the car refused, or never got the command.
 *
 * If the connection drops, calls [onConnectionLost] and returns what is known about the codes: that
 * matters more to the user than the drop itself.
 *
 * If only some of the car's computers confirmed it, the message says which didn't. If nothing answered, the car may
 * still have done it: the codes are read all the same. The clear itself is never sent again.
 *
 * @throws ObdException if the car refused.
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
        e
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
        val message = message(R.string.msg_codes_cleared, R.string.ecus_clear_partly, R.string.msg_codes_clear_unconfirmed)
        if (unconfirmed?.carMayBeAsleep == true) readAfterSilence(message) else readDiagnostics(message)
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

/** [readDiagnostics] after a clear that nothing answered. Only if the car stays silent is the ignition a likely reason. */
private suspend fun ObdClient.readAfterSilence(message: UiText): DtcState {
    try {
        return readDiagnostics(message)
    } catch (e: ObdException) {
        if (!e.carMayBeAsleep) throw e
    }
    delay(CLEARING_TIME)
    return try {
        readDiagnostics(message)
    } catch (e: ObdException) {
        if (!e.carMayBeAsleep || carAnswers()) throw e
        DtcState(message = uiText(R.string.clear_car_silent))
    }
}
