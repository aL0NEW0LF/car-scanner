package io.github.al0new0lf.obd.android

import android.Manifest
import android.bluetooth.BluetoothAdapter
import android.bluetooth.BluetoothSocket
import androidx.annotation.RequiresPermission
import io.github.al0new0lf.obd.ObdTransport
import io.github.al0new0lf.obd.StreamTransport
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import java.io.IOException
import java.util.UUID
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException

/**
 * Connects to Bluetooth Classic ELM327 adapters (RFCOMM / Serial Port Profile).
 *
 * Cheap "mini" ELM327 dongles must be paired in the Android Bluetooth settings first (the PIN is
 * usually 1234 or 0000). On Android 12+ the app needs the BLUETOOTH_CONNECT runtime permission.
 * BLE (Bluetooth Low Energy) adapters use a different API and aren't supported by this class.
 */
public class BluetoothConnector(private val adapter: BluetoothAdapter) {

    /**
     * Opens an RFCOMM socket to the paired device with the given MAC [address] and returns it as an
     * [ObdTransport] for [io.github.al0new0lf.obd.ObdClient]. Tries a secure connection, then an insecure one
     * (some clones only accept that). Cancelling stops the attempt and leaves no connection open.
     *
     * @throws IOException if the adapter can't be reached (off, out of range, used by another app).
     */
    @RequiresPermission(Manifest.permission.BLUETOOTH_CONNECT)
    public suspend fun connect(address: String): ObdTransport {
        var connected: BluetoothSocket? = null
        try {
            return withContext(Dispatchers.IO) {
                val device = adapter.getRemoteDevice(address)
                val socket = try {
                    device.createRfcommSocketToServiceRecord(SPP_UUID).connectOrClose()
                } catch (secureError: IOException) {
                    try {
                        device.createInsecureRfcommSocketToServiceRecord(SPP_UUID).connectOrClose()
                    } catch (insecureError: IOException) {
                        insecureError.addSuppressed(secureError)
                        throw insecureError
                    }
                }
                connected = socket
                StreamTransport(socket.inputStream, socket.outputStream, onClose = { socket.close() })
            }
        } catch (e: Throwable) {
            // withContext also throws after a successful connect if cancelled just then. Left open, the
            // socket would keep the adapter busy: it only takes one connection.
            runCatching { connected?.close() }
            throw e
        }
    }

    /** [BluetoothSocket.connect] blocks for many seconds if the adapter is away; only closing the socket ends it. */
    private suspend fun BluetoothSocket.connectOrClose(): BluetoothSocket = suspendCancellableCoroutine { continuation ->
        continuation.invokeOnCancellation { runCatching { close() } }
        try {
            connect()
            continuation.resume(this)
        } catch (e: IOException) {
            runCatching { close() }
            continuation.resumeWithException(e)
        }
    }

    public companion object {
        /** The standard Serial Port Profile UUID used by ELM327 adapters. */
        public val SPP_UUID: UUID = UUID.fromString("00001101-0000-1000-8000-00805F9B34FB")
    }
}
