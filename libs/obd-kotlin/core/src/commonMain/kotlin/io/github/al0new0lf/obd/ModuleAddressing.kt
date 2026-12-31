package io.github.al0new0lf.obd

/*
 * What it takes to reach modules at other addresses than the standard pairs, without a frame that another
 * module on the bus could take for something else.
 */

/** What fits in one frame behind an extended address and the length: adapters don't split requests. */
private const val MAX_EXTENDED_REQUEST = 6

/** Clear to send, no block limit, no gap. */
private val CLEAR_TO_SEND = listOf(0x30, 0x00, 0x00)

/** The address of [ecu], an ECU's reply ID on 29-bit CAN as the adapter shows it (`18DAF110`); null if it isn't one. */
internal fun normalFixedAddress(ecu: String): ModuleAddress? =
    ecu.takeIf { it.length == 8 && it.startsWith("18DAF1") }?.takeLast(2)?.toIntOrNull(16)?.let { ModuleAddress.normalFixed(it) }

/** Neither the adapter's automatic flow control nor the plain commands for a pair will do. */
internal val ModuleAddress.needsOwnFlowControl: Boolean
    get() = !isStandardPair && (extendedAddress != null || bus == Bus.CAN_29)

/** The three header bytes for `AT SH`. The two digits before them, on 29-bit CAN, are set apart: [priorityHex]. */
internal val ModuleAddress.headerHex: String get() = if (bus == Bus.CAN_29) requestHex.drop(2) else requestHex

internal val ModuleAddress.priorityHex: String get() = requestHex.take(2)

/**
 * Refuses a request that a module could take for a write because of the extended address at [address], even
 * when writes are allowed: the user can't know what they would confirm.
 *
 * A frame holds the address, the request's length and the request. A module that uses no such addresses takes the
 * address for the length, and the length for the service: behind 01 to 07, any request of four bytes becomes
 * 04, clear codes. The other way round, a clone may accept `AT CEA` without knowing it: then a module behind an
 * extended address takes the length for its address, the service for the length and what follows for the request.
 */
internal fun requireNoHiddenWrite(address: ModuleAddress, request: List<Int>, isWrite: (List<Int>) -> Boolean) {
    val extended = address.extendedAddress ?: return
    require(request.size <= MAX_EXTENDED_REQUEST) { "Behind an extended address, a request has at most $MAX_EXTENDED_REQUEST bytes" }
    val misread = listOf(singleFrame(listOf(extended, request.size) + request), singleFrame(request))
    require(misread.none(isWrite)) {
        "${request.joinToString("") { it.toHex2() }} to $address could change something in a module that reads it differently"
    }
}

/**
 * The flow control message for the module at [address], with its extended address in front. Null if a module
 * that uses no such addresses could take it for a write: behind 01 to 07, 30 is a service (I/O control).
 */
internal fun flowControlFor(address: ModuleAddress, isWrite: (List<Int>) -> Boolean): List<Int>? {
    val message = listOfNotNull(address.extendedAddress) + CLEAR_TO_SEND
    return message.takeUnless { address.extendedAddress != null && isWrite(singleFrame(message)) }
}

/**
 * The message in [frame], padded to 8 bytes, for a module that takes its first byte for the length; empty if
 * that isn't the length of a message in one frame. A longer one (10 to 1F) never gets complete.
 */
private fun singleFrame(frame: List<Int>): List<Int> {
    val length = frame.firstOrNull() ?: return emptyList()
    return if (length in 1..7) (frame.drop(1) + List(8) { 0 }).take(length) else emptyList()
}
