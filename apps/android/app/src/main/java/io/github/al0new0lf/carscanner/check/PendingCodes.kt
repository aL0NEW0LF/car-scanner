package io.github.al0new0lf.carscanner.check

import io.github.al0new0lf.carscanner.R
import io.github.al0new0lf.carscanner.ui.uiPlural
import io.github.al0new0lf.carscanner.ui.uiText

/**
 * Pending codes (service 07) failed during this drive or the last one. Many cars list those that they have already
 * confirmed there too, so being in that list alone doesn't make a code unconfirmed. Stored and permanent codes have
 * findings of their own.
 */
internal fun pendingFindings(r: UsedCarReadings): List<Finding> {
    val codes = r.codes
    val (confirmed, others) = (codes.pending - (codes.stored + codes.permanent.orEmpty()).toSet()).partition(r::isConfirmed)
    return buildList {
        if (confirmed.isNotEmpty()) {
            add(
                Finding(
                    Severity.Problem,
                    uiPlural(R.plurals.check_confirmed_codes, confirmed.size),
                    uiText(R.string.check_confirmed_codes_detail, r.describeObdCodes(confirmed)),
                ),
            )
        }
        if (others.isNotEmpty()) {
            // They may be among the stored codes that weren't read.
            val detail = if (codes.storedKnown) R.string.check_pending_detail else R.string.check_pending_unsure_detail
            add(
                Finding(
                    if (others.any(r::isActive)) Severity.Problem else Severity.Caution,
                    uiPlural(R.plurals.check_pending_codes, others.size),
                    uiText(detail, r.describeObdCodes(others)),
                ),
            )
        }
    }
}
