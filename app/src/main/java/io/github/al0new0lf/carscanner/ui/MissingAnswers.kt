package io.github.al0new0lf.carscanner.ui

import io.github.al0new0lf.carscanner.R
import io.github.al0new0lf.obd.MissingAnswer
import io.github.al0new0lf.obd.NegativeResponseException

/*
 * Several computers of a car may answer for the whole of it (engine, gearbox…). If one's answer is missing, what the
 * others say isn't the whole truth: the tabs say so with these.
 */

/** Which computers didn't answer and why, as part of a sentence. They are named by address, all the car tells. */
internal fun missingReasons(missing: List<MissingAnswer>): UiText =
    UiText.Joined(missing.map(::missingReason).distinct(), uiText(R.string.code_list_separator))

private fun missingReason(answer: MissingAnswer): UiText {
    val ecu = if (answer.ecu.isEmpty()) uiText(R.string.ecus_one) else uiText(R.string.ecus_name, answer.ecu)
    return when (answer.reason) {
        MissingAnswer.Reason.NoAnswer -> uiText(R.string.ecus_silent, ecu)
        MissingAnswer.Reason.Damaged -> uiText(R.string.ecus_damaged, ecu)
        MissingAnswer.Reason.Refused ->
            answer.refusal?.let { uiText(R.string.ecus_refused_why, ecu, failureReason(NegativeResponseException(answer.service, it))) }
                ?: uiText(R.string.ecus_refused, ecu)
        MissingAnswer.Reason.CodesNotListed -> uiText(R.string.ecus_codes_not_listed, ecu)
    }
}

/** What to say about one of the lists of codes on the Codes tab: [note] if codes may be missing from it, or don't go away. */
internal class CodeListText(val showList: Boolean, val note: UiText?)

internal const val STORED_CODES = 0x03
internal const val PENDING_CODES = 0x07
internal const val PERMANENT_CODES = 0x0A

/** An empty list isn't shown if codes may be missing from it: "No codes" would be a claim nobody made. */
internal fun codeListText(codes: List<String>?, service: Int, missing: List<MissingAnswer>, unknown: UiText?): CodeListText {
    val lost = missing.filter { it.service == service }
    val note = when {
        lost.isEmpty() -> unknown
        codes.isNullOrEmpty() -> uiText(
            when (service) {
                STORED_CODES -> R.string.ecus_stored_unknown
                PENDING_CODES -> R.string.ecus_pending_unknown
                else -> R.string.ecus_permanent_unknown
            },
            missingReasons(lost),
        )
        else -> uiText(R.string.ecus_list_incomplete, missingReasons(lost))
    }
    if (service == PERMANENT_CODES && !codes.isNullOrEmpty()) {
        // They are still there after a clear that worked, which would look as if it hadn't.
        return CodeListText(showList = true, UiText.Joined(listOfNotNull(note, uiText(R.string.codes_permanent_note))))
    }
    return CodeListText(showList = !codes.isNullOrEmpty() || (codes != null && note == null), note)
}
