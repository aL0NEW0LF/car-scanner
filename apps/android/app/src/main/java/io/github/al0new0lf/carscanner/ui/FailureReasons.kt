package io.github.al0new0lf.carscanner.ui

import androidx.annotation.StringRes
import io.github.al0new0lf.carscanner.R
import io.github.al0new0lf.obd.AdapterErrorException
import io.github.al0new0lf.obd.EcuNotRespondingException
import io.github.al0new0lf.obd.LongReplyException
import io.github.al0new0lf.obd.ModuleAddress
import io.github.al0new0lf.obd.ModuleScanReport
import io.github.al0new0lf.obd.NegativeResponseException
import io.github.al0new0lf.obd.NoDataException
import io.github.al0new0lf.obd.ObdException
import io.github.al0new0lf.obd.ObdProtocol
import io.github.al0new0lf.obd.ObdTimeoutException
import io.github.al0new0lf.obd.UnansweredModule
import io.github.al0new0lf.obd.UnsupportedAddressException
import java.util.Locale

/*
 * Why the car or a module couldn't be reached. "Nothing answered" is about the car (often just the
 * ignition); an unfinished or garbled reply is about the adapter or the bus, and needs other advice.
 */

/**
 * The adapter did its job and heard nothing. `UNABLE TO CONNECT` counts: it is how the automatic
 * protocol search says so, and what a car with the ignition off usually gives.
 */
internal val ObdException.nothingAnswered: Boolean
    get() = this is NoDataException || (this is AdapterErrorException && "UNABLE TO CONNECT" in reply)

/**
 * On a connection where the car has answered before: it probably fell asleep. With the ignition off, no module is
 * awake to acknowledge a CAN frame or to answer the start of a K-line connection, and the adapter says so in these words.
 */
internal val ObdException.carMayBeAsleep: Boolean
    get() = nothingAnswered || (this is AdapterErrorException && NOBODY_THERE.containsMatchIn(reply))

private val NOBODY_THERE = Regex("CAN ERROR|BUS INIT:.*ERROR")

/**
 * True if every attempt fits a car that is asleep. With the ignition off no module is awake to
 * acknowledge a frame, which the adapter may report as `CAN ERROR` on a fixed protocol; that only
 * counts as silence if the automatic search heard nothing either.
 */
private val EcuNotRespondingException.carIsSilent: Boolean
    get() {
        val searchHeardNothing = attempts.any { it.protocol == ObdProtocol.AUTO && it.error.nothingAnswered }
        return attempts.all { (_, error) ->
            error.nothingAnswered || (searchHeardNothing && error is AdapterErrorException && "CAN ERROR" in error.reply)
        }
    }

/**
 * The car said that its answer would take longer (`7F xx 78`, "response pending"), and nothing else came. Many clones
 * stop listening then, also those that claim to be a version that waits.
 */
internal val ObdException.answerNeverCame: Boolean
    get() {
        if (this !is AdapterErrorException) return false
        val pending = "7F${command.take(2)}78"
        return reply.split(" / ").all { pending in it.replace(" ", "") }
    }

/** Why one request failed, as part of a sentence. The adapter's own words are kept as they are. */
fun failureReason(e: ObdException): UiText = when (e) {
    is NoDataException -> uiText(R.string.msg_reason_no_answer)
    is ObdTimeoutException -> uiText(R.string.msg_reason_adapter_unfinished)
    is UnsupportedAddressException -> uiText(R.string.addressing_reason_unsupported, e.command)
    is LongReplyException -> uiText(R.string.addressing_reason_long_reply)
    is AdapterErrorException -> when {
        // The library's words, not the adapter's.
        e.reply == "(empty reply)" -> uiText(R.string.msg_reason_adapter_empty)
        e.answerNeverCame -> uiText(R.string.msg_reason_answer_never_came)
        // So is this prefix; "replied" already says it.
        else -> uiText(R.string.msg_reason_adapter_replied, e.reply.removePrefix("unexpected reply: "))
    }
    is NegativeResponseException -> uiText(R.string.msg_reason_refused, refusalReason(e.code), hex2(e.service), hex2(e.code))
    else -> rawText(e.message ?: e.javaClass.simpleName)
}

private fun hex2(byte: Int) = "%02X".format(Locale.ROOT, byte)

/** What a negative response's code means (ISO 14229), as the library says it in English. */
private fun refusalReason(code: Int): UiText = uiText(
    when (code) {
        0x10 -> R.string.msg_refusal_general
        0x11 -> R.string.msg_refusal_service_not_supported
        0x12 -> R.string.msg_refusal_sub_function_not_supported
        0x13 -> R.string.msg_refusal_wrong_length
        0x14 -> R.string.msg_refusal_response_too_long
        0x21 -> R.string.msg_refusal_busy
        0x22 -> R.string.msg_refusal_conditions
        0x24 -> R.string.msg_refusal_sequence
        0x31 -> R.string.msg_refusal_out_of_range
        0x33 -> R.string.msg_refusal_security
        0x7E -> R.string.msg_refusal_sub_function_not_in_session
        0x7F -> R.string.msg_refusal_service_not_in_session
        else -> R.string.msg_refusal_unknown
    },
)

/**
 * The message for a request that failed on a working connection. Only a negative response is the car
 * refusing, said with [refused] (its %1$s is the reason); anything else is about the adapter
 * or the bus.
 */
fun requestFailedMessage(e: ObdException, @StringRes refused: Int): UiText = when (e) {
    is NegativeResponseException -> uiText(refused, failureReason(e))
    else -> uiText(if (e.carMayBeAsleep) R.string.msg_request_failed_ignition else R.string.msg_request_failed, failureReason(e))
}

/** The same for a command typed on the Console tab, which may be for the adapter only. */
fun consoleFailedMessage(e: ObdException): UiText = when (e) {
    is NegativeResponseException -> uiText(R.string.msg_car_refused_the_request, failureReason(e))
    else -> uiText(R.string.msg_console_failed, failureReason(e))
}

/**
 * The same for requests to a single module, which need commands that some clone adapters don't know. Only
 * a `?` to one of those is the adapter refusing, said with [refused] (its %1$s is the command and reply).
 */
fun moduleRequestFailedMessage(e: ObdException, @StringRes refused: Int): UiText = when {
    e is AdapterErrorException && e.command.startsWith("AT") && "?" in e.reply -> uiText(refused, e.message.orEmpty())
    else -> uiText(if (e.carMayBeAsleep) R.string.msg_request_failed_ignition else R.string.msg_request_failed, failureReason(e))
}

/** The message for a connection that found the adapter but not the car. */
fun carNotReachedMessage(e: EcuNotRespondingException): UiText {
    return when {
        e.carIsSilent -> uiText(R.string.msg_connect_car_silent)
        e.attempts.all { it.error is ObdTimeoutException } -> uiText(R.string.msg_connect_adapter_unfinished)
        else -> {
            // A protocol is tried more than once, usually with the same result.
            val attempts = e.attempts.map { attempt ->
                val protocol = when (attempt.protocol) {
                    ObdProtocol.AUTO -> uiText(R.string.msg_connect_automatic_search)
                    else -> rawText(attempt.protocol.displayName)
                }
                uiText(R.string.msg_connect_attempt, protocol, failureReason(attempt.error))
            }.distinct()
            UiText.Joined(
                listOf(
                    uiText(R.string.msg_connect_car_not_reached),
                    uiText(R.string.msg_connect_attempts, UiText.Joined(attempts, uiText(R.string.code_list_separator))),
                ),
            )
        }
    }
}

/** The same in a few words, for the reconnection messages. */
fun carNotReachedReason(e: EcuNotRespondingException): UiText =
    if (e.carIsSilent) {
        uiText(R.string.msg_reason_car_silent)
    } else {
        // "No answer" next to a real error adds nothing in this short form.
        reasons(e.attempts.map { it.error }.filterNot { it.nothingAnswered })
    }

/**
 * True if the adapter never got as far as reporting that nothing replied, so the scan says nothing
 * about whether there is a module at this address.
 */
val UnansweredModule.notChecked: Boolean
    get() = attempts.none { it.nothingAnswered }

/** Addresses that failed the same way, in the order they were tried. */
data class UnansweredGroup(val reason: UiText, val addresses: List<ModuleAddress>)

fun groupByReason(unanswered: List<UnansweredModule>): List<UnansweredGroup> =
    unanswered.groupBy({ reasons(it.attempts) }, { it.address }).map { (reason, addresses) -> UnansweredGroup(reason, addresses) }

/**
 * What to say above the results of a module scan; null if the results speak for themselves. The addresses
 * [forAnotherBus] weren't part of it.
 */
fun moduleScanMessage(report: ModuleScanReport, forAnotherBus: List<ModuleAddress> = emptyList()): UiText? {
    val result = when {
        report.found.isNotEmpty() -> null
        report.unanswered.isNotEmpty() && report.unanswered.all { it.notChecked } -> {
            val errors = report.unanswered.flatMap { it.attempts }
            if (errors.all { it.carMayBeAsleep }) uiText(R.string.msg_modules_ignition, reasons(errors)) else uiText(R.string.msg_modules_not_checked)
        }
        else -> uiText(R.string.msg_modules_none_answered)
    }
    if (forAnotherBus.isEmpty()) return result
    val addresses = UiText.Joined(forAnotherBus.map { rawText(formatModuleAddress(it)) }, uiText(R.string.list_separator))
    return UiText.Joined(listOfNotNull(result, uiText(R.string.addressing_modules_other_bus, addresses)))
}

/** Why there is no address to scan: the car isn't on CAN, or, on 29-bit CAN, the adapter doesn't show who answers. */
fun nothingToScanMessage(canReach: (ModuleAddress) -> Boolean): UiText =
    if (canReach(ModuleAddress.normalFixed(0x10))) {
        uiText(R.string.addressing_no_addresses)
    } else {
        uiText(R.string.msg_module_scan_needs_can)
    }

private fun reasons(errors: List<ObdException>): UiText =
    UiText.Joined(errors.map(::failureReason).distinct(), uiText(R.string.list_separator))
