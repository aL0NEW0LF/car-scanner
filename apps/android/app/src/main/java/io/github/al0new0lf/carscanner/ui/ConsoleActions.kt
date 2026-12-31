package io.github.al0new0lf.carscanner.ui

import io.github.al0new0lf.carscanner.R
import io.github.al0new0lf.obd.ConnectionLostException
import io.github.al0new0lf.obd.ObdClient
import io.github.al0new0lf.obd.ObdException
import io.github.al0new0lf.obd.ObdTimeoutException
import java.util.Locale

/**
 * What a command typed on the Console did: [line] says it there; [clear] is set if it may have cleared fault codes.
 * [reply] is what the adapter answered, if it did.
 */
internal class TypedResult(val line: ConsoleLine, val clear: TypedClear?, val reply: String? = null)

/**
 * A command typed on the Console that cleared fault codes, or may have if it isn't [confirmed]: the codes
 * read before it no longer describe the car. The Codes tab's button makes one too, not [typed]. A plain
 * class, so that two of them are never equal.
 *
 * [everywhere] is false if some of the car's computers confirmed it, but not all that keep fault codes.
 */
internal class TypedClear(val service: Int, val confirmed: Boolean, val typed: Boolean = true, val everywhere: Boolean = true)

/** OBD-II: the codes of the emissions ECUs, which the Codes tab shows. */
internal const val CLEAR_OBD_CODES = 0x04

/** UDS and KWP2000: those of the modules it is sent to, the engine's maybe among them. */
private const val CLEAR_MODULE_CODES = 0x14

/** Whether [command] changes the car, or can't be told not to: the user is asked first. */
internal fun ObdClient.mayChangeCar(command: String): Boolean = isWrite(command) || isUnknown(command)

/** Sends [command], which the user confirmed if it [mayChangeCar]. If the connection drops, calls [onConnectionLost]. */
internal suspend fun ObdClient.sendTyped(command: String, onConnectionLost: () -> Unit): TypedResult {
    val sent = command.filterNot { it.isWhitespace() }.uppercase()
    val clearing = clearingCommand(sent)
    val unconfirmed = clearing?.let { TypedClear(it.service, confirmed = false) }
    fun failed(message: UiText, clear: TypedClear? = null) = TypedResult(ConsoleLine(message, ConsoleLine.Kind.Error), clear)

    return try {
        val reply = sendRaw(command)
        val text = if (reply.isBlank()) uiText(R.string.msg_console_empty_reply) else rawText(reply)
        val clear = clearing?.let { clearFromReply(it.service, reply, ecusWithFaultCodes) }
        TypedResult(ConsoleLine(text, ConsoleLine.Kind.Reply), if (clearing?.replyConfirms == false && clear != null) unconfirmed else clear, reply)
    } catch (_: ConnectionLostException) {
        onConnectionLost()
        // The car may have carried it out, with only its reply lost.
        failed(uiText(if (mayChangeCar(command)) R.string.msg_console_write_connection_lost else R.string.msg_connection_lost), unconfirmed)
    } catch (e: ObdTimeoutException) {
        // The same, unless it is a setting sent before the command that got no reply.
        if (e.command == sent && mayChangeCar(command)) {
            failed(uiText(R.string.msg_console_write_unconfirmed, failureReason(e)), unconfirmed)
        } else {
            failed(consoleFailedMessage(e))
        }
    } catch (e: ObdException) {
        failed(consoleFailedMessage(e))
    } catch (e: IllegalArgumentException) {
        failed(commandNotSentText(e.message ?: e.toString()))
    }
}

/**
 * What [reply], the adapter's lines, says about clearing codes with [service]; null if none were cleared. The [ecus]
 * keep OBD-II fault codes: each has to confirm a 04 itself.
 */
internal fun clearFromReply(service: Int, reply: String, ecus: List<String> = emptyList()): TypedClear? {
    val lines = reply.uppercase().lines().map { line -> line.filterNot { it.isWhitespace() } }.filter { it.isNotEmpty() }
    val positive = "%02X".format(Locale.ROOT, service + 0x40)
    val refusal = "7F%02X".format(Locale.ROOT, service)
    // 78 only asks to wait for the real answer.
    fun isRefusal(line: String) = replyData(line)?.let { it.startsWith(refusal) && it.substring(refusal.length).take(2) != "78" } == true
    fun isConfirmation(line: String) = replyData(line)?.startsWith(positive) == true
    fun allAmong(lines: List<String>) = service != CLEAR_OBD_CODES || ecus.all { ecu -> lines.any { replyAddress(it) == ecu } }
    val confirmations = lines.filter(::isConfirmation)
    return when {
        // The codes read before are out of date as soon as one ECU cleared its own, but the others' may still be there.
        confirmations.isNotEmpty() ->
            TypedClear(service, confirmed = true, everywhere = lines.none(::isRefusal) && allAmong(confirmations))
        // The adapter didn't understand the command, so the car never got it.
        lines == listOf("?") -> null
        // One that said nothing may have done it.
        lines.isNotEmpty() && lines.all(::isRefusal) && allAmong(lines) -> null
        // An error, or NO DATA: the ECU may have done it and answered too late, or not at all.
        else -> TypedClear(service, confirmed = false)
    }
}

/**
 * The bytes an ECU sent in [line], without the header, length and checksum that the adapter shows around
 * them; null if there are none. Only for replies of one frame, as these all are.
 */
private fun replyData(line: String): String? {
    if (line.any { it !in '0'..'9' && it !in 'A'..'F' }) return null
    return when {
        // CAN, 11-bit header, then maybe an address (BMW): F1, which can't be a length.
        line.length % 2 == 1 -> singleFrameData(line.drop(3)) ?: singleFrameData(line.drop(5))
        line.startsWith("18DA") || hasMakersCanHeader(line) -> singleFrameData(line.drop(8)) // CAN, 29-bit header
        line.length >= 10 -> line.drop(6).dropLast(2) // K-line and J1850: 3 bytes of header, a checksum
        else -> line // an adapter that can't show headers
    }
}

/**
 * Whether [line] starts with a 29-bit CAN header that isn't the standard's: some makers have their own, such as
 * 17FE007B. It looks like the header and data of a K-line reply, but a length follows that fits the rest.
 */
private fun hasMakersCanHeader(line: String): Boolean {
    val data = singleFrameData(line.drop(8)) ?: return false
    val unpadded = line.length == 10 + data.length
    return data.length == line.substring(8, 10).toInt(16) * 2 && (unpadded || line.length == 24) &&
        ANSWER_TO_CLEAR.any(data::startsWith)
}

private val ANSWER_TO_CLEAR = listOf("44", "54", "7F04", "7F14")

/** The address of the ECU that sent [line], as in [ObdClient.ecusWithFaultCodes]; empty if it isn't shown. */
private fun replyAddress(line: String): String = when {
    line.length % 2 == 1 -> line.take(3)
    line.startsWith("18DA") || hasMakersCanHeader(line) -> line.take(8)
    line.length >= 10 -> line.substring(4, 6)
    else -> ""
}

/** What follows the length byte of a CAN frame; the rest is padding. */
private fun singleFrameData(frame: String): String? {
    val length = frame.take(2).toIntOrNull(16)?.takeIf { it in 1..7 } ?: return null
    return frame.drop(2).take(length * 2)
}

/** What the Codes tab shows once [clear] was sent, null if nothing was: no codes read before it. */
internal fun DtcState.after(clear: TypedClear?): DtcState {
    if (clear == null || report == null) return this
    // The Codes tab's own button says itself what became of the codes.
    if (!clear.typed) return copy(report = null, freezeFrame = null, readiness = null)
    // A module's 14 was maybe for the engine too, maybe not.
    val cleared = clear.confirmed && clear.service == CLEAR_OBD_CODES
    return copy(
        report = null,
        freezeFrame = null,
        readiness = null,
        message = uiText(
            when {
                !cleared -> R.string.msg_codes_maybe_cleared_from_console
                clear.everywhere -> R.string.msg_codes_cleared_from_console
                else -> R.string.ecus_partly_cleared_from_console
            },
        ),
    )
}

/** The same for the Modules tab: a 14 is meant for its codes, and a 04 clears the engine's, which are among them. */
internal fun ModulesState.after(clear: TypedClear?): ModulesState {
    if (clear == null || results == null) return this
    return copy(
        results = null,
        unanswered = emptyList(),
        message = uiText(
            when {
                clear.typed && clear.confirmed -> R.string.msg_modules_cleared_from_console
                clear.typed -> R.string.msg_modules_maybe_cleared_from_console
                clear.confirmed -> R.string.msg_modules_cleared
                else -> R.string.msg_modules_maybe_cleared
            },
        ),
    )
}
