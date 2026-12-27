package io.github.al0new0lf.carscanner.obd

import android.Manifest
import android.annotation.SuppressLint
import android.content.Context
import android.content.pm.PackageManager
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.os.Build
import androidx.core.content.ContextCompat
import io.github.al0new0lf.obd.ObdTransport
import io.github.al0new0lf.obd.WifiConnector
import kotlinx.coroutines.CompletableDeferred
import java.io.IOException
import kotlin.time.Duration.Companion.seconds

/** The phone isn't on any Wi-Fi network, so it can't be on the adapter's. */
class NoWifiNetworkException : IOException("The phone isn't connected to a Wi-Fi network")

/** The phone is on Wi-Fi, but the adapter didn't accept a connection at [host]:[port]. */
class WifiAdapterUnreachableException(val host: String, val port: Int, cause: IOException) :
    IOException("No adapter answered at $host:$port", cause)

/** Android doesn't let the app reach the adapter: the user hasn't granted [localNetworkPermission]. */
class LocalNetworkBlockedException : IOException("Android blocks the local network until the user allows it")

/**
 * The permission needed to reach a Wi-Fi adapter from a phone with Android API level [sdk], or null if
 * none is. Before Android 17 the permission doesn't exist and Android reports it as denied, so it must
 * never be checked or asked for without this function.
 */
@SuppressLint("InlinedApi") // lint doesn't see that [sdk] is the phone's version
fun localNetworkPermission(sdk: Int = Build.VERSION.SDK_INT): String? =
    if (sdk >= Build.VERSION_CODES.CINNAMON_BUN) Manifest.permission.ACCESS_LOCAL_NETWORK else null

/** True if Android lets the app reach a Wi-Fi adapter: always before Android 17, then once the user allowed it. */
fun isLocalNetworkAllowed(context: Context): Boolean = isLocalNetworkAllowed(Build.VERSION.SDK_INT) { permission ->
    ContextCompat.checkSelfPermission(context, permission) == PackageManager.PERMISSION_GRANTED
}

/** The same for a phone with Android API level [sdk], where [isGranted] looks up what the user allowed. */
fun isLocalNetworkAllowed(sdk: Int, isGranted: (permission: String) -> Boolean): Boolean =
    localNetworkPermission(sdk)?.let(isGranted) ?: true

/** How long to wait for Android to hand over the Wi-Fi network. */
private val WIFI_NETWORK_TIMEOUT = 3.seconds

/**
 * Connects to a Wi-Fi ELM327 adapter over the phone's Wi-Fi network.
 *
 * The adapter's network has no internet, so Android would send the connection over mobile data
 * and may even leave that Wi-Fi network. Requesting a Wi-Fi network without the internet capability
 * avoids both: the socket is bound to it, and the request (held until the transport is closed) tells
 * Android the network is in use.
 *
 * On Android 17 and later the user must have granted [localNetworkPermission] first.
 */
suspend fun connectWifiAdapter(context: Context, host: String, port: Int): ObdTransport {
    // Android would drop the attempt without an error, which looks like an adapter that is off.
    if (!isLocalNetworkAllowed(context)) throw LocalNetworkBlockedException()
    val connectivity = context.getSystemService(ConnectivityManager::class.java)
    val wifi = CompletableDeferred<Network?>()
    val callback = object : ConnectivityManager.NetworkCallback() {
        override fun onAvailable(network: Network) {
            wifi.complete(network)
        }

        override fun onUnavailable() {
            wifi.complete(null)
        }
    }
    val request = NetworkRequest.Builder()
        .addTransportType(NetworkCapabilities.TRANSPORT_WIFI)
        .removeCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
        .build()
    connectivity.requestNetwork(request, callback, WIFI_NETWORK_TIMEOUT.inWholeMilliseconds.toInt())

    fun release() {
        try {
            connectivity.unregisterNetworkCallback(callback)
        } catch (_: IllegalArgumentException) {
            // Already unregistered.
        }
    }
    try {
        val network = wifi.await() ?: throw NoWifiNetworkException()
        val transport = try {
            WifiConnector(socketFactory = network.socketFactory).connect(host, port)
        } catch (e: IOException) {
            throw WifiAdapterUnreachableException(host, port, e)
        }
        return object : ObdTransport by transport {
            override fun close() {
                transport.close()
                release()
            }
        }
    } catch (e: Throwable) {
        release()
        throw e
    }
}
