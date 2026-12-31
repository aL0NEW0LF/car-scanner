package io.github.al0new0lf.obd.android

import android.bluetooth.BluetoothGatt
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.withTimeoutOrNull
import kotlin.time.Duration
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.seconds

/*
 * Some BLE adapters, such as the OBDLink CX, only talk to a paired phone. Android then pairs by itself in the
 * middle of the first protected operation, and asks the user, who needs more time than an adapter does.
 */

/** Android gives up on a pairing nobody accepts after 30 s. */
internal val PAIRING_TIME: Duration = 40.seconds

private val CHECK_EVERY = 250.milliseconds

/**
 * The [answer] to a Bluetooth operation, or null if none came for [timeout], not counting the time the phone
 * [isPairing], for up to [pairingTime].
 */
internal suspend fun <T : Any> awaitThroughPairing(
    answer: Deferred<T>,
    timeout: Duration,
    pairingTime: Duration = PAIRING_TIME,
    isPairing: () -> Boolean,
): T? {
    var left = timeout
    var pairingLeft = pairingTime
    while (left.isPositive()) {
        withTimeoutOrNull(minOf(left, CHECK_EVERY)) { answer.await() }?.let { return it }
        if (isPairing() && pairingLeft.isPositive()) {
            pairingLeft -= CHECK_EVERY
            left = timeout // once paired, the operation starts over
        } else {
            left -= CHECK_EVERY
        }
    }
    return null
}

/** Whether an operation failed with [status] because the phone and the adapter aren't paired. */
internal fun needsPairing(status: Int): Boolean =
    status == BluetoothGatt.GATT_INSUFFICIENT_AUTHENTICATION || status == BluetoothGatt.GATT_INSUFFICIENT_ENCRYPTION ||
        status == GATT_AUTH_FAIL

/** What Android's Bluetooth stack reports when the pairing it started failed; it has no public name. */
private const val GATT_AUTH_FAIL = 137
