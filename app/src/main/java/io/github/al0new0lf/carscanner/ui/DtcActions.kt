package io.github.al0new0lf.carscanner.ui

import io.github.al0new0lf.carscanner.R
import io.github.al0new0lf.obd.AdapterErrorException
import io.github.al0new0lf.obd.ConnectionLostException
import io.github.al0new0lf.obd.ObdClient
import io.github.al0new0lf.obd.ObdException
import io.github.al0new0lf.obd.ObdTimeoutException

/** Everything the Codes screen shows, with [message] above it. */
internal suspend fun ObdClient.readDiagnostics(message: UiText?) = DtcState(
    report = readTroubleCodes(),
    freezeFrame = readFreezeFrame(),
    readiness = readReadiness(),
    message = message,
)

/**
 * Clears the codes and reads what is left. Never returns the codes read before, which may be gone.
 *
 * If the connection drops, calls [onConnectionLost] and returns what is known about the codes: that
 * matters more to the user than the drop itself.
 *
 * @throws ObdException if the car refused, or nothing answered.
 */
internal suspend fun ObdClient.clearDiagnostics(onConnectionLost: () -> Unit): DtcState {
    val unconfirmed: ObdException? = try {
        clearTroubleCodes()
        null
    } catch (e: ObdTimeoutException) {
        e
    } catch (e: AdapterErrorException) {
        e
    } catch (_: ConnectionLostException) {
        onConnectionLost()
        return DtcState(message = uiText(R.string.msg_codes_clear_connection_lost))
    }
    return try {
        readDiagnostics(
            message = when (unconfirmed) {
                null -> uiText(R.string.msg_codes_cleared)
                // The car may have done it, with only its reply lost: the codes read now tell.
                else -> uiText(R.string.msg_codes_clear_unconfirmed, failureReason(unconfirmed))
            },
        )
    } catch (_: ConnectionLostException) {
        onConnectionLost()
        DtcState(
            message = when (unconfirmed) {
                null -> uiText(R.string.msg_codes_cleared_connection_lost)
                else -> uiText(R.string.msg_codes_clear_connection_lost)
            },
        )
    } catch (_: ObdException) {
        DtcState(
            message = when (unconfirmed) {
                null -> uiText(R.string.msg_codes_cleared_not_read)
                else -> uiText(R.string.msg_codes_clear_unknown, failureReason(unconfirmed))
            },
        )
    }
}
