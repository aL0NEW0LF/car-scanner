package io.github.al0new0lf.obd

public enum class MonitorStatus { Complete, Incomplete, NotSupported }

/**
 * A readiness monitor.
 *
 * @property name in English, always the same for the same bit. "A/C refrigerant" may be the petrol particulate filter:
 *   that is what newer editions of J1979 are said to use the bit for.
 */
public data class Monitor(val name: String, val status: MonitorStatus, val continuous: Boolean)

/**
 * Readiness monitors: the ECU's emissions self-tests (mode 01 PID 01, plus PIDs 30/31 for context).
 *
 * Clearing codes or disconnecting the battery resets them to "incomplete". They complete again
 * after the right driving conditions have been met. Many inspections (e.g. the French contrôle
 * technique) check them.
 */
public data class Readiness(
    /** The check-engine light is asked for, by any ECU if read with [ObdClient.readReadiness]. */
    val milOn: Boolean,
    /** Confirmed codes, those of every ECU added up if read with [ObdClient.readReadiness]. */
    val storedCodeCount: Int,
    val compressionIgnition: Boolean,
    val monitors: List<Monitor>,
    /** PID 30, null if not supported. */
    val warmUpsSinceClear: Int?,
    /** PID 31, null if not supported. */
    val kmSinceClear: Int?,
    /**
     * ECUs that have a status but didn't give it to [ObdClient.readReadiness]: they may ask for the light, count
     * codes or have tests that aren't complete.
     */
    val missing: List<MissingAnswer>,
) {
    public constructor(
        milOn: Boolean,
        storedCodeCount: Int,
        compressionIgnition: Boolean,
        monitors: List<Monitor>,
        warmUpsSinceClear: Int? = null,
        kmSinceClear: Int? = null,
    ) : this(milOn, storedCodeCount, compressionIgnition, monitors, warmUpsSinceClear, kmSinceClear, missing = emptyList())

    /** For callers built before [missing] was added. */
    @Deprecated("Kept for binary compatibility", level = DeprecationLevel.HIDDEN)
    public fun copy(
        milOn: Boolean = this.milOn,
        storedCodeCount: Int = this.storedCodeCount,
        compressionIgnition: Boolean = this.compressionIgnition,
        monitors: List<Monitor> = this.monitors,
        warmUpsSinceClear: Int? = this.warmUpsSinceClear,
        kmSinceClear: Int? = this.kmSinceClear,
    ): Readiness = Readiness(milOn, storedCodeCount, compressionIgnition, monitors, warmUpsSinceClear, kmSinceClear, missing)

    public val supported: List<Monitor> get() = monitors.filter { it.status != MonitorStatus.NotSupported }
    public val incomplete: List<Monitor> get() = monitors.filter { it.status == MonitorStatus.Incomplete }

    /** False, too, if an ECU's answer is [missing]. */
    public val allComplete: Boolean get() = incomplete.isEmpty() && missing.isEmpty()

    public companion object {
        private val CONTINUOUS = listOf("Misfire", "Fuel system", "Components")

        private val SPARK = listOf(
            "Catalyst", "Heated catalyst", "Evaporative system (EVAP)", "Secondary air system",
            "A/C refrigerant", "Oxygen sensor", "Oxygen sensor heater", "EGR / VVT system",
        )
        private val COMPRESSION = listOf(
            "NMHC catalyst", "NOx / SCR aftertreatment", null, "Boost pressure",
            null, "Exhaust gas sensor", "Particulate filter (DPF)", "EGR / VVT system",
        )

        /** Parses the 4 data bytes A B C D of mode 01 PID 01. */
        public fun parse(bytes: List<Int>, warmUps: Int? = null, kmSinceClear: Int? = null): Readiness {
            require(bytes.size >= 4) { "PID 01 needs 4 bytes" }
            val a = bytes[0]
            val b = bytes[1]
            val c = bytes[2]
            val d = bytes[3]
            val compression = b and 0x08 != 0

            val monitors = buildList {
                // Byte B: bits 0-2 = supported, bits 4-6 = incomplete.
                CONTINUOUS.forEachIndexed { bit, name ->
                    add(Monitor(name, status(b, bit, b, bit + 4), continuous = true))
                }
                // Bytes C (supported) and D (incomplete); their meaning depends on the engine type.
                (if (compression) COMPRESSION else SPARK).forEachIndexed { bit, name ->
                    if (name != null) add(Monitor(name, status(c, bit, d, bit), continuous = false))
                }
            }
            return Readiness(
                milOn = a and 0x80 != 0,
                storedCodeCount = a and 0x7F,
                compressionIgnition = compression,
                monitors = monitors,
                warmUpsSinceClear = warmUps,
                kmSinceClear = kmSinceClear,
            )
        }

        /**
         * What the car as a whole reports, from the status of each ECU, the engine first. A gearbox ECU can
         * ask for the light and has self-tests of its own. A test that several ECUs have is complete once
         * all of them have run it, as an inspection sees it.
         */
        internal fun combine(ecus: List<Readiness>): Readiness {
            val engine = ecus.first()
            // Other ECUs may not say that the engine is a diesel, so by name: what a bit means depends on that.
            val byName = ecus.flatMap { it.monitors }.groupBy { it.name }
            val monitors = byName.values.mapNotNull { sameTest ->
                val fitted = sameTest.filter { it.status != MonitorStatus.NotSupported }
                val known = engine.monitors.any { it.name == sameTest.first().name }
                fitted.firstOrNull { it.status == MonitorStatus.Incomplete } ?: fitted.firstOrNull() ?: sameTest.first().takeIf { known }
            }
            return engine.copy(
                milOn = ecus.any { it.milOn },
                storedCodeCount = ecus.sumOf { it.storedCodeCount },
                monitors = monitors,
            )
        }

        private fun status(supportedByte: Int, supportedBit: Int, incompleteByte: Int, incompleteBit: Int) = when {
            supportedByte and (1 shl supportedBit) == 0 -> MonitorStatus.NotSupported
            incompleteByte and (1 shl incompleteBit) != 0 -> MonitorStatus.Incomplete
            else -> MonitorStatus.Complete
        }
    }
}

/**
 * Mode 02 freeze frame: engine values the ECU saved when [dtc] was set.
 * [dtc] is null when the ECU answered but has no freeze frame stored, or if [missing] isn't empty, when none was found.
 */
public data class FreezeFrame(
    val dtc: String?,
    val values: List<PidValue>,
    /** ECUs whose answer didn't come, so that they may have a frame that should be here instead. */
    val missing: List<MissingAnswer>,
) {
    public constructor(dtc: String?, values: List<PidValue>) : this(dtc, values, missing = emptyList())

    /** For callers built before [missing] was added. */
    @Deprecated("Kept for binary compatibility", level = DeprecationLevel.HIDDEN)
    public fun copy(dtc: String? = this.dtc, values: List<PidValue> = this.values): FreezeFrame = FreezeFrame(dtc, values, missing)
}

/** Fault codes read from every ECU that answered; [missing] says which didn't. */
public data class TroubleCodes(
    /** Mode 03: confirmed codes, the ones that light the check-engine lamp. There may be more: see [storedKnown]. */
    val stored: List<String>,
    /**
     * Mode 07: detected during the current or the last driving cycle. Many cars list codes here that are confirmed
     * and [stored] too. Empty, too, when they couldn't be read: see [pendingKnown].
     */
    val pending: List<String>,
    /**
     * Mode 0A: can't be cleared with a scan tool. Null when they couldn't be read: usually because the
     * ECU doesn't support mode 0A, but also after an adapter error or a timeout, which [missing] tells apart.
     */
    val permanent: List<String>?,
    /**
     * False if the car, or one of its ECUs, didn't answer mode 07 or refused it, or if the adapter reported an error
     * or didn't finish its reply in time: there may be [pending] codes that aren't in the list.
     */
    val pendingKnown: Boolean,
    /** The answers that are missing from the three lists: [MissingAnswer.service] is 0x03, 0x07 or 0x0A. */
    val missing: List<MissingAnswer>,
) {
    public constructor(stored: List<String>, pending: List<String>, permanent: List<String>?, pendingKnown: Boolean = true) :
        this(stored, pending, permanent, pendingKnown, missing = emptyList())

    /** False if an ECU's answer to mode 03 is [missing]: there may be [stored] codes that aren't in the list. */
    public val storedKnown: Boolean get() = missing.none { it.service == 0x03 }

    /** For callers built before [missing] was added. */
    @Deprecated("Kept for binary compatibility", level = DeprecationLevel.HIDDEN)
    public fun copy(
        stored: List<String> = this.stored,
        pending: List<String> = this.pending,
        permanent: List<String>? = this.permanent,
        pendingKnown: Boolean = this.pendingKnown,
    ): TroubleCodes = TroubleCodes(stored, pending, permanent, pendingKnown, missing)
}

/** Two DTC bytes -> "P0301"; null for 00 00 (no code). */
public fun decodeDtc(high: Int, low: Int): String? {
    if (high == 0 && low == 0) return null
    val letter = "PCBU"[(high shr 6) and 0x03]
    val firstDigit = (high shr 4) and 0x03
    val rest = ((high and 0x0F) shl 8) or (low and 0xFF)
    return "$letter$firstDigit" + rest.toString(16).uppercase().padStart(3, '0')
}

/** "P0301" -> [0x03, 0x01]. The inverse of [decodeDtc]. */
public fun encodeDtc(code: String): List<Int> {
    val letter = "PCBU".indexOf(code.firstOrNull()?.uppercaseChar() ?: ' ')
    // Checked by hand: digitToInt and toInt(16) would also take a sign or a non-ASCII digit.
    require(letter >= 0 && code.length == 5 && code[1] in '0'..'3' && code.drop(2).all { it.isHexDigit() }) {
        "Invalid DTC $code"
    }
    val firstDigit = code[1] - '0'
    val rest = code.substring(2).toInt(16)
    return listOf((letter shl 6) or (firstDigit shl 4) or (rest shr 8), rest and 0xFF)
}
