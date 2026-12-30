package io.github.al0new0lf.carscanner.check

import io.github.al0new0lf.carscanner.R
import io.github.al0new0lf.carscanner.ui.uiPlural
import io.github.al0new0lf.carscanner.ui.uiText

/**
 * Permanent codes (service 0A) that aren't among the stored ones. The car confirmed the fault, and erases the code only
 * when its own self-tests find the fault gone. Until they have run, a repaired car looks the same as one whose codes were
 * only cleared, so alone it is a reason to ask, not a problem found.
 */
internal fun permanentFindings(r: UsedCarReadings): List<Finding> {
    val codes = r.codes
    val (stillSeen, others) = (codes.permanent.orEmpty() - codes.stored.toSet()).partition { it in codes.pending || r.isActive(it) }
    // It can only be said to have left the stored codes if all of them are known.
    val gone = codes.storedKnown && others.none(r::isConfirmed)
    return buildList {
        if (stillSeen.isNotEmpty()) {
            add(
                Finding(
                    Severity.Problem,
                    uiPlural(R.plurals.check_permanent_still_seen, stillSeen.size),
                    uiText(R.string.check_permanent_still_seen_detail, r.describeObdCodes(stillSeen)),
                ),
            )
        }
        if (others.isNotEmpty()) {
            val detail = if (gone) R.string.check_permanent_not_stored_detail else R.string.check_permanent_codes_detail
            add(
                Finding(
                    Severity.Caution,
                    uiPlural(R.plurals.check_permanent_codes, others.size),
                    uiText(detail, r.describeObdCodes(others)),
                ),
            )
        }
    }
}
