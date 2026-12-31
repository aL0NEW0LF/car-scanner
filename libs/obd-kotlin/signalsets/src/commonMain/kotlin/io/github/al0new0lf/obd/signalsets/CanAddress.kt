package io.github.al0new0lf.obd.signalsets

import io.github.al0new0lf.obd.ModuleAddress

/** The scan tool's address when the file doesn't give another. */
private const val TESTER = 0xF1

/** The priority bits of a 29-bit ID when the file doesn't give others. */
private const val PRIORITY = 0x18

/** BMW's and MINI's request ID for every module, and the start of the IDs they reply from (612 for module 12). */
private const val BMW_REQUEST = 0x6F1
private const val BMW_REPLIES = 0x600

/**
 * On 11-bit CAN too, the car's urgent messages (brakes, airbags, engine torque) have the lowest IDs. No module is
 * known to take requests down there (GM's start at 241), and one of those must not be imitated.
 */
private const val FIRST_REQUEST = 0x200

/** Toyota's request ID for body modules, behind extended addresses. */
private const val TOYOTA_REQUEST = 0x750

/** The extended addresses that get no flow control, so that replies are limited to one frame of 6 bytes. */
private val SHORT_REPLIES_ONLY = 0x01..0x07
private const val SHORT_REPLY = 6

/** Where [command]'s header and addresses point, as the OBDb's schema defines them; null if they don't name one module. */
internal fun canAddress(command: SignalCommand): ModuleAddress? {
    val address = when (command.header.length) {
        3 -> if (command.protocol == null || command.protocol == "15765-4-11bit") address11Bit(command) else null
        4 -> if (command.protocol == null || command.protocol == "15765-4-29bit") address29Bit(command) else null
        else -> null
    }
    return address?.takeIf { it.request != it.response }
}

private fun address11Bit(command: SignalCommand): ModuleAddress? {
    val request = hex(command.header) ?: return null
    val extended = command.extendedAddress?.let { hexByte(it) ?: return null }
    val response = when {
        command.receiveAddress != null -> hex(command.receiveAddress) ?: return null
        extended != null -> if (request == BMW_REQUEST) BMW_REPLIES + extended else return null
        // Without a reply address, only the ISO 15765-4 pairs (7E0 -> 7E8…) are known.
        request in 0x7E0..0x7E7 -> request + 8
        else -> return null
    }
    if (request == 0x7DF || request !in FIRST_REQUEST..0x7FF || response > 0x7FF) return null
    if (extended == null) return ModuleAddress(request, response)
    // The client refuses the short OBD-II requests here: modules that read them differently could take some for a write.
    if (command.service == 0x01) return null

    val replyBytes = command.request.size + (command.signals.maxOfOrNull { it.format.endBit } ?: 0).ceilDiv(8)
    if (extended in SHORT_REPLIES_ONLY && replyBytes > SHORT_REPLY) return null
    // In the replies the OBDb has recorded from Toyota's modules, their own address comes first, also where the file
    // doesn't give one.
    val reply = command.testerAddress?.let { hexByte(it) ?: return null } ?: if (request == TOYOTA_REQUEST) extended else TESTER
    return ModuleAddress(request, response, extended, reply)
}

/** The ID is the priority, the 4 digits of the header and the tester's address: `18 DA10 F1`. */
private fun address29Bit(command: SignalCommand): ModuleAddress? {
    if (command.extendedAddress != null) return null
    val header = hex(command.header) ?: return null
    val priority = command.priority?.let { hex(it)?.takeIf { bits -> bits <= 0x1F } ?: return null }
    val tester = command.testerAddress?.let { hexByte(it) ?: return null }
    val normalFixed = header shr 8 == 0xDA
    // DB goes to a group of modules. Other makes of ID have their own tester addresses: none can be assumed.
    if (header shr 8 == 0xDB || (!normalFixed && tester == null)) return null

    val receive = command.receiveAddress
    val end = receive?.let { hex(it) ?: return null }
    val response = when {
        // The standard swaps the two addresses, at its own priority. GM's modules, at 14, reply in other ways.
        end == null -> if (normalFixed && (priority ?: PRIORITY) == PRIORITY) normalFixedReply(PRIORITY, header and 0xFF) else return null
        receive.length <= 2 -> if (normalFixed) normalFixedReply(priority ?: PRIORITY, end) else return null
        receive.length <= 6 -> if (priority != null || normalFixed) id(priority ?: PRIORITY, end) else return null
        else -> end
    }
    val request = id(priority ?: PRIORITY, (header shl 8) or (tester ?: TESTER))
    // ModuleAddress takes no lower ones: they are not for diagnostics.
    return if (request < 0x10000000 || response !in 0x10000000..0x1FFFFFFF) null else ModuleAddress(request, response)
}

private fun normalFixedReply(priority: Int, ecu: Int) = id(priority, 0xDA0000 or (TESTER shl 8) or ecu)

private fun id(priority: Int, low: Int): Int = (priority shl 24) or low

/** The value of [digits], or null if they are anything but hex digits: toInt also takes a sign and other scripts' digits. */
internal fun hex(digits: String): Int? =
    digits.takeIf { text -> text.all { it in '0'..'9' || it in 'a'..'f' || it in 'A'..'F' } }?.toIntOrNull(16)

private fun hexByte(digits: String): Int? = hex(digits)?.takeIf { it <= 0xFF }

private fun Long.ceilDiv(divisor: Int): Long = (this + divisor - 1) / divisor
