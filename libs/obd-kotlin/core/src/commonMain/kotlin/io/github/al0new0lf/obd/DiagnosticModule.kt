package io.github.al0new0lf.obd

import kotlin.time.Duration
import kotlin.time.Duration.Companion.seconds

/**
 * The CAN identifiers of one control module: requests are sent to [request], replies come from
 * [response]. For example the engine ECU is `7E0` / `7E8` on an 11-bit CAN bus and usually
 * `18DA10F1` / `18DAF110` on a 29-bit one (see [normalFixed]); other modules use manufacturer-specific
 * pairs. A car's OBD connector gives access to one kind of bus: see [ObdClient.canReach].
 *
 * Identifiers up to 7FF are 11-bit ones. 29-bit ones are 10000000 to 1FFFFFFF: on a CAN bus the lower
 * identifier goes first, and those below are left to the car's urgent messages.
 *
 * Some cars (BMW and MINI, for example) put the module's address in the first data byte of each frame
 * instead, ISO 15765-2's extended addressing: every request goes to `6F1`, with [extendedAddress] saying
 * for which module.
 */
public data class ModuleAddress(
    val request: Int,
    val response: Int,
    /** The first data byte of the requests: which of the modules listening to [request] is meant. Null for none. */
    val extendedAddress: Int?,
    /** The first data byte of the replies: whom they are for, usually F1, the tester. Null without [extendedAddress]. */
    val extendedReplyAddress: Int?,
) {
    /** A pair of identifiers, without extended addresses. */
    public constructor(request: Int, response: Int) : this(request, response, null, null)

    /** A module at [extendedAddress] that replies to the usual tester address, F1. */
    public constructor(request: Int, response: Int, extendedAddress: Int) : this(request, response, extendedAddress, TESTER)

    init {
        if (request in 0..LAST_11_BIT) {
            require(response in 0..LAST_11_BIT) { "11-bit CAN IDs are 000..7FF" }
            require(request != FUNCTIONAL_ID) { "7DF is the functional address of all ECUs, not one module" }
        } else {
            require(request in FIRST_29_BIT..LAST_29_BIT && response in FIRST_29_BIT..LAST_29_BIT) {
                "11-bit CAN IDs are 000..7FF, 29-bit ones 10000000..1FFFFFFF, and a pair has two of the same kind"
            }
            require(request shr 16 and 0xFF != FUNCTIONAL_FORMAT) { "DB is the functional address of several ECUs, not one module" }
            require(extendedAddress == null) { "Extended addresses are for 11-bit CAN IDs" }
        }
        require((extendedAddress == null) == (extendedReplyAddress == null)) { "An extended address needs one for the replies" }
        require((extendedAddress ?: 0) in 0..0xFF && (extendedReplyAddress ?: 0) in 0..0xFF) { "Extended addresses are 00..FF" }
    }

    /** For callers built when an address was only a pair of identifiers. */
    @Deprecated("Kept for binary compatibility", level = DeprecationLevel.HIDDEN)
    public fun copy(request: Int = this.request, response: Int = this.response): ModuleAddress =
        ModuleAddress(request, response, extendedAddress, extendedReplyAddress)

    internal val bus: Bus get() = if (request <= LAST_11_BIT) Bus.CAN_11 else Bus.CAN_29

    /**
     * The pairs that the adapter's automatic flow control assumes. ISO 15765-4 pairs each 11-bit reply ID with
     * the request ID 8 below it, and 29-bit ones swap the two addresses in them. Others need flow control
     * set up by hand.
     */
    internal val isStandardPair: Boolean
        get() = when {
            extendedAddress != null -> false
            bus == Bus.CAN_11 -> response - request == 8
            else -> this == normalFixed(request shr 8 and 0xFF)
        }

    internal val requestHex: String get() = hexId(request)
    internal val responseHex: String get() = hexId(response)

    private fun hexId(id: Int): String = if (bus == Bus.CAN_11) id.toHex3() else id.toString(16).uppercase()

    /** `760/768`, `18DA10F1/18DAF110`, or with extended addresses `6F1:12/612:F1`. */
    override fun toString(): String =
        if (extendedAddress == null || extendedReplyAddress == null) {
            "$requestHex/$responseHex"
        } else {
            "$requestHex:${extendedAddress.toHex2()}/$responseHex:${extendedReplyAddress.toHex2()}"
        }

    public companion object {
        /** The scan tool's address in the standards. */
        internal const val TESTER = 0xF1

        /** The engine ECU's address pair, defined by ISO 15765-4 for OBD-II. */
        public val ENGINE: ModuleAddress = ModuleAddress(0x7E0, 0x7E8)

        /**
         * The 8 address pairs ISO 15765-4 reserves for emission-related ECUs, 7E0 / 7E8 to 7E7 / 7EF.
         * Which module sits at each one (after the engine at 7E0) depends on the car.
         */
        public val OBD_ECUS: List<ModuleAddress> = (0..7).map { ModuleAddress(0x7E0 + it, 0x7E8 + it) }

        /**
         * The module at address [ecu] (00 to FF) on a 29-bit CAN bus, with the identifiers that ISO 15765-4 uses
         * there for emission-related ECUs, and many makers for their other modules: `18DA<ecu>F1` and `18DAF1<ecu>`.
         */
        public fun normalFixed(ecu: Int): ModuleAddress {
            require(ecu in 0..0xFF) { "ECU addresses are 00..FF" }
            return ModuleAddress(0x18DA0000 or (ecu shl 8) or TESTER, 0x18DA0000 or (TESTER shl 8) or ecu)
        }

        internal const val FUNCTIONAL_ID = 0x7DF

        /** In ISO 15765-2's 29-bit IDs, `xxDBxxxx` goes to a group of ECUs and `xxDAxxxx` to one. */
        private const val FUNCTIONAL_FORMAT = 0xDB
        private const val LAST_11_BIT = 0x7FF
        private const val FIRST_29_BIT = 0x10000000
        private const val LAST_29_BIT = 0x1FFFFFFF
    }
}

/** UDS diagnostic sessions (ISO 14229-1). The programming session is left out on purpose. */
public enum class UdsSession(public val id: Int) {
    /** The session a module is in after power-up; reading identifiers and fault codes works here. */
    DEFAULT(0x01),

    /**
     * Unlocks more services on many modules. The module drops back to [DEFAULT] after a few seconds
     * without requests, so send [DiagnosticModule.testerPresent] regularly while it is needed.
     */
    EXTENDED(0x03),
}

/** The ISO 14229-1 status byte of a fault code. */
public data class DtcStatus(val bits: Int) {
    /** The most recent test failed. */
    public val testFailed: Boolean get() = bits and 0x01 != 0

    /** A test failed during the current operation cycle. */
    public val testFailedThisCycle: Boolean get() = bits and 0x02 != 0

    /** Failed during the current or last operation cycle. It can be [confirmed] too. */
    public val pending: Boolean get() = bits and 0x04 != 0

    /** Confirmed: stored in the module's fault memory. */
    public val confirmed: Boolean get() = bits and 0x08 != 0

    /** The test hasn't completed since the codes were last cleared. */
    public val testNotCompletedSinceClear: Boolean get() = bits and 0x10 != 0

    /** A test failed at least once since the codes were last cleared. */
    public val testFailedSinceClear: Boolean get() = bits and 0x20 != 0

    /** The test hasn't completed during the current operation cycle. */
    public val testNotCompletedThisCycle: Boolean get() = bits and 0x40 != 0

    /** The module asks for a warning lamp to be on. */
    public val warningIndicator: Boolean get() = bits and 0x80 != 0
}

/**
 * A fault code read from a module with UDS.
 *
 * @property code the first two bytes as a J2012 code, e.g. `C0035`. Codes from the `1` and `3`
 *   ranges (`P1xxx`, `B1xxx`…) are manufacturer-specific.
 * @property failureType the third byte: what kind of failure (ISO 14229-1 / J2012 failure type).
 */
public data class UdsTroubleCode(val code: String, val failureType: Int, val status: DtcStatus)

/**
 * What a module says about itself (UDS identifiers from ISO 14229-1). Each value is null if the
 * module doesn't provide it. Text values are decoded as ASCII; values that aren't text are given
 * as hex.
 *
 * The VIN (identifier F190) is not part of this on purpose: it is personal data and not needed to
 * tell modules apart. Read it with [DiagnosticModule.readIdentifier] if you really need it.
 */
public data class ModuleIdentification(
    /** F197, e.g. "ABS ESP". */
    val systemName: String?,
    /** F187: the manufacturer's spare part number. */
    val partNumber: String?,
    /** F189: the software version. */
    val softwareVersion: String?,
    /** F191: the hardware number. */
    val hardwareNumber: String?,
    /** F18C: the module's serial number. */
    val serialNumber: String?,
)

/**
 * One control module (engine, gearbox, ABS, airbag…) reached with physical addressing on a CAN
 * bus, using UDS (ISO 14229-1). Get one with [ObdClient.module].
 *
 * ```
 * val abs = client.module(ModuleAddress(0x760, 0x768))
 * val id = abs.readIdentification()
 * val codes = abs.readFaultCodes()
 * ```
 *
 * Requests are queued with the client's other requests. Before each one, the client points the
 * adapter at this module if it isn't already (`AT SH`, `AT CRA` and, for pairs that aren't the
 * standard's, custom flow control), and OBD-II requests point it back at all ECUs. So a module request
 * never mixes with live data being polled at the same time.
 *
 * Every function throws [NoDataException] if the module doesn't answer, [NegativeResponseException]
 * if it refuses, [IllegalStateException] if the car's bus isn't the kind that [address] is for (see
 * [ObdClient.canReach]), and [ConnectionLostException] if the link fails.
 *
 * With an [extended address][ModuleAddress.extendedAddress], they also throw
 * [UnsupportedAddressException] if the adapter can't send it (nothing is sent then), and
 * [IllegalArgumentException] for a request that doesn't fit in one frame (6 bytes), or that would clear
 * codes or change something else in a module that reads the frame without the address. The addresses 01 to 07
 * get no flow control for the same reason, so only their replies of up to 6 bytes can be read
 * ([LongReplyException]).
 */
public class DiagnosticModule internal constructor(
    private val client: ObdClient,
    public val address: ModuleAddress,
) {
    /**
     * Sends any request to this module, e.g. `request(0x22, 0xF1, 0x87)`, and returns its positive
     * reply, starting with the response service byte. Requests that change the car's state need
     * [ObdOptions.allowWrites].
     */
    public suspend fun request(vararg bytes: Int, timeout: Duration = client.options.commandTimeout): List<Int> {
        val responses = client.requestModule(address, bytes, timeout)
        // With headers on, the receive filter only lets this module's replies through.
        return (responses.firstOrNull { it.ecu == address.responseHex } ?: responses.first()).data
    }

    /** Switches the module to [session]. */
    public suspend fun startSession(session: UdsSession) {
        request(0x10, session.id)
    }

    /** Tells the module a tester is still there, so it stays in a non-default session. */
    public suspend fun testerPresent() {
        request(0x3E, 0x00)
    }

    /** Reads data identifier [identifier] (UDS service 22), e.g. `0xF187`, and returns its data bytes. */
    public suspend fun readIdentifier(identifier: Int): List<Int> {
        require(identifier in 0..0xFFFF) { "Data identifiers are 0000..FFFF" }
        return request(0x22, identifier shr 8, identifier and 0xFF).drop(3)
    }

    /**
     * Reads the module's name, part number, software and hardware numbers and serial number, one
     * identifier at a time (many modules refuse several in one request). An identifier the module
     * refuses or doesn't answer is null; [NoDataException] only if it answered none of them.
     */
    public suspend fun readIdentification(): ModuleIdentification {
        var answered = false
        val errors = mutableListOf<ObdException>()
        suspend fun text(identifier: Int): String? {
            if (errors.size >= MAX_IDENTIFICATION_ERRORS) return null
            try {
                return decodeIdentifierText(readIdentifier(identifier)).also { answered = true }
            } catch (_: NegativeResponseException) {
                answered = true
            } catch (_: LongReplyException) {
                answered = true // a shorter one can still be read
            } catch (_: NoDataException) {
                // some modules stay silent instead of refusing
            } catch (e: ConnectionLostException) {
                throw e
            } catch (e: ObdException) {
                // Without the settings that point the adapter at this module, nothing can be asked.
                if (e is AdapterErrorException && e.command.startsWith("AT")) throw e
                errors += e // a bad reply to one is no reason to lose the others
            }
            return null
        }

        val identification = ModuleIdentification(
            systemName = text(SYSTEM_NAME),
            partNumber = text(SPARE_PART_NUMBER),
            softwareVersion = text(SOFTWARE_VERSION),
            hardwareNumber = text(HARDWARE_NUMBER),
            serialNumber = text(SERIAL_NUMBER),
        )
        if (!answered) throw errors.firstOrNull() ?: NoDataException("22F197")
        return identification
    }

    /**
     * Reads the fault codes with at least one of the [DtcStatus] bits in [statusMask] (UDS service 19,
     * sub-function 02). The default `0xAF` is every bit that says something failed, now or since the codes were
     * last cleared. It leaves out the codes that have only 10 and 40, whose test hasn't run yet: after a clear,
     * many modules list every code they know that way. An empty list means that the module has no other codes.
     *
     * `0xFF` returns every code the module sends, those included.
     */
    public suspend fun readFaultCodes(statusMask: Int = FAILED): List<UdsTroubleCode> {
        require(statusMask in 0..0xFF) { "The status mask is one byte" }
        val reply = try {
            request(0x19, 0x02, statusMask)
        } catch (e: NegativeResponseException) {
            // Perhaps it only knows the mask for all its codes. They are picked from the reply then.
            if (e.code != REQUEST_OUT_OF_RANGE || statusMask == ALL_CODES) throw e
            request(0x19, 0x02, ALL_CODES)
        }
        return parseUdsFaultCodes(reply, statusMask)
    }

    /**
     * Clears every fault code of this module (UDS service 14, all groups). Requires [ObdOptions.allowWrites].
     *
     * Only a [NegativeResponseException] means that the module refused. After another error it may have cleared them,
     * with only its answer lost: [readFaultCodes] shows what is left.
     */
    public suspend fun clearFaultCodes() {
        request(0x14, 0xFF, 0xFF, 0xFF, timeout = maxOf(client.options.commandTimeout, 10.seconds))
    }

    override fun toString(): String = "DiagnosticModule($address)"

    private companion object {
        const val SPARE_PART_NUMBER = 0xF187
        const val SOFTWARE_VERSION = 0xF189
        const val SERIAL_NUMBER = 0xF18C
        const val HARDWARE_NUMBER = 0xF191
        const val SYSTEM_NAME = 0xF197

        /** Then the bus or the adapter has a problem, and each further request can take seconds to fail. */
        const val MAX_IDENTIFICATION_ERRORS = 2

        /** All the status bits but the two for a test that hasn't completed. */
        const val FAILED = 0xAF
        const val REQUEST_OUT_OF_RANGE = 0x31
    }
}

/** The status mask that every code matches. */
private const val ALL_CODES = 0xFF

/**
 * `59 02 <availability> (<3 DTC bytes> <status>)*` -> codes; groups of all-zero DTC bytes are skipped, and codes
 * that don't match [statusMask], in case the module didn't look at it. The availability says which status bits the
 * module uses: if none, its codes can't be told apart and are all kept.
 */
internal fun parseUdsFaultCodes(data: List<Int>, statusMask: Int = ALL_CODES): List<UdsTroubleCode> {
    val all = statusMask == ALL_CODES || data.getOrNull(2) == 0
    return data.drop(3).chunked(4)
        .filter { it.size == 4 && (all || it[3] and statusMask != 0) }
        .mapNotNull { (high, low, failureType, status) ->
            decodeDtc(high, low)?.let { UdsTroubleCode(it, failureType, DtcStatus(status)) }
        }
}

/**
 * An identifier's value as text: ASCII without the padding modules add (spaces, 00 or FF bytes),
 * or hex if it isn't text. Null if empty.
 */
internal fun decodeIdentifierText(data: List<Int>): String? {
    val trimmed = data.dropWhile { it.isPadding() }.dropLastWhile { it.isPadding() }
    if (trimmed.isEmpty()) return null
    return if (trimmed.all { it in 0x20..0x7E }) {
        trimmed.map { it.toChar() }.joinToString("").trim().ifEmpty { null }
    } else {
        trimmed.joinToString("") { it.toHex2() }
    }
}

private fun Int.isPadding(): Boolean = this == 0x00 || this == 0xFF || this == 0x20

/** "7E0", "760": three upper-case hex digits, as an 11-bit CAN ID. */
internal fun Int.toHex3(): String = toString(16).uppercase().padStart(3, '0')
