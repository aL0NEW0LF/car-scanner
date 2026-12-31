package io.github.al0new0lf.carscanner.obd

import io.github.al0new0lf.obd.AdapterInfo
import io.github.al0new0lf.obd.ConnectionLostException
import io.github.al0new0lf.obd.ObdClient
import io.github.al0new0lf.obd.ObdException

/** Whether the car found after a reconnection is the one from before it. */
enum class SameCar {
    /** Its VIN says so, or nothing says otherwise: many cars don't report a VIN, and a reply can get lost. */
    Yes,

    /** Something is odd, but a lost or garbled reply can explain it. */
    Unsure,

    No,
}

/**
 * What [KnownCar.recognise] found. [info] has the VIN if only a later try could read it and, unless it is another
 * car, also what the car had before: a reply lost while reconnecting must not take its values away.
 */
class RecognisedCar(val same: SameCar, val info: AdapterInfo)

/**
 * The car behind the adapter, to tell after a reconnection whether the adapter was moved to another one. It is
 * only taken for another one on proof: that ends a trip and drops what was read. A plain class, so that two of
 * them are never equal.
 *
 * It holds the VIN, which is personal data: keep it in memory only.
 */
class KnownCar(private val first: AdapterInfo) {

    /** Every VIN that one of its computers gave: a second-hand one may still have that of its first car. */
    private val vins = setOfNotNull(first.vin?.takeIf(::isPlausibleVin)).toMutableSet()

    /** What it was seen to have, whichever connection showed it. */
    private var pids = first.supportedPids
    private var batteryVoltage = first.batteryVoltage

    /**
     * Compares with what the handshake found, [info]. If it doesn't have the VIN from before, [readVins] asks
     * again, once or twice: another VIN only counts when it was read twice.
     */
    suspend fun recognise(info: AdapterInfo, readVins: suspend () -> List<String>): RecognisedCar {
        val found = compare(info, readVins)
        if (found.same == SameCar.No) return found
        pids += info.supportedPids
        batteryVoltage = info.batteryVoltage ?: batteryVoltage
        return RecognisedCar(found.same, found.info.copy(supportedPids = pids, batteryVoltage = batteryVoltage))
    }

    private suspend fun compare(info: AdapterInfo, readVins: suspend () -> List<String>): RecognisedCar {
        val vin = info.vin?.takeIf(::isPlausibleVin)
        if (vin != null && vin in vins) return RecognisedCar(SameCar.Yes, info)

        val others = setOfNotNull(vin).toMutableSet()
        if (vins.isNotEmpty()) {
            repeat(VIN_RETRIES) {
                val read = readVins().filter(::isPlausibleVin)
                read.firstOrNull { it in vins }?.let { return RecognisedCar(SameCar.Yes, info.copy(vin = it)) }
                read.firstOrNull { it in others }?.let { return RecognisedCar(SameCar.No, info.copy(vin = it)) }
                others += read
            }
        }

        val otherBus = busOf(first.protocol)?.let { bus -> busOf(info.protocol)?.let { it != bus } } == true
        // Lost replies only leave values out, so they rarely explain that each has some the other hasn't.
        val otherValues = (first.supportedPids - info.supportedPids).isNotEmpty() && (info.supportedPids - first.supportedPids).isNotEmpty()
        val otherEcus = first.ecus.isNotEmpty() && info.ecus.isNotEmpty() && first.ecus.none { it in info.ecus }
        val vinGone = vins.isNotEmpty() && (others.isNotEmpty() || info.supportedPids != first.supportedPids)
        val same = when {
            // A few cars answer on two kinds of bus, but with the same values.
            otherBus && otherValues -> SameCar.No
            otherBus || otherValues || otherEcus || vinGone -> SameCar.Unsure
            else -> SameCar.Yes
        }
        // The first VIN this car gives: from now on, another one is another car's.
        if (same == SameCar.Yes && vin != null) vins += vin
        return RecognisedCar(same, info)
    }

    private companion object {
        const val VIN_RETRIES = 2
    }
}

/** The VIN each of the car's computers reports, the engine's first; empty if none did. Only a lost connection is thrown. */
internal suspend fun ObdClient.readVins(): List<String> = try {
    request(0x09, 0x02).sortedBy { it.ecu }.map { reply ->
        // 49 02, how many follow, and the VIN, on K-line after some padding.
        reply.data.drop(3).filter { it in 0x21..0x7E }.map { it.toChar() }.joinToString("").takeLast(VIN_LENGTH)
    }
} catch (e: ConnectionLostException) {
    throw e
} catch (_: ObdException) {
    emptyList()
}

/** Not one cut short or garbled, nor what a computer reports that was never given one, such as all zeros. */
internal fun isPlausibleVin(vin: String): Boolean =
    vin.length == VIN_LENGTH && vin.all { it in '0'..'9' || it in 'A'..'Z' } && vin.toSet().size >= MIN_DIFFERENT

/** The kind of bus in [protocol], as the adapter describes it (`AUTO, ISO 15765-4 (CAN 11/500)`); null if it doesn't say. */
internal fun busOf(protocol: String): String? {
    val text = protocol.uppercase()
    return CAN_BUS.find(text)?.value ?: when {
        "PWM" in text -> "PWM"
        "VPW" in text -> "VPW"
        // Two protocols on the same wire: which one a search finds may change.
        "9141" in text || "14230" in text || "KWP" in text -> "K-line"
        else -> null
    }
}

private val CAN_BUS = Regex("""CAN (11|29)/\d+""")

private const val VIN_LENGTH = 17

private const val MIN_DIFFERENT = 4
