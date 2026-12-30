package io.github.al0new0lf.carscanner.check

import io.github.al0new0lf.carscanner.R
import io.github.al0new0lf.carscanner.ui.DistanceUnit
import io.github.al0new0lf.carscanner.ui.UiText
import io.github.al0new0lf.carscanner.ui.missingReasons
import io.github.al0new0lf.carscanner.ui.text
import io.github.al0new0lf.carscanner.ui.uiText

/*
 * The check-engine light comes with the self-tests, in the status (PID 01) of each of the car's computers. If one is
 * missing, or all are, the light may be on: nothing here may take it for off, or for a light that has gone out.
 */

internal const val STATUS_PID = 0x01

/** Whether the car says that it has a status. Without the list of what it has, nothing says that it doesn't. */
internal fun reportsStatus(supportedPids: Set<Int>): Boolean = supportedPids.isEmpty() || STATUS_PID in supportedPids

/** Nobody said that the light is on, but not everybody said that it is off. */
private val UsedCarReadings.lightUnknown: Boolean
    get() = readiness == null || (!readiness.milOn && readiness.missing.isNotEmpty())

private val UsedCarReadings.wasDrivenWithLight: Boolean get() = (kmWithMilOn ?: 0) > 0

/** What the car says about its light, now and before. An unknown one is left to [statusFindings] if nothing hints at it. */
internal fun lightFindings(r: UsedCarReadings, distanceUnit: DistanceUnit): List<Finding> {
    val driven = r.kmWithMilOn?.takeIf { it > 0 }?.let { distanceUnit.text(it) }
    return listOfNotNull(
        when {
            r.readiness?.milOn == true -> {
                val confirmed = uiText(R.string.check_mil_on_detail)
                val detail = driven?.let { UiText.Joined(listOf(confirmed, uiText(R.string.check_mil_on_driven, it))) } ?: confirmed
                Finding(Severity.Problem, uiText(R.string.check_mil_on_title), detail)
            }
            driven != null && r.lightUnknown -> Finding(
                Severity.Caution,
                uiText(R.string.light_maybe_on_title),
                withDashboardHint(uiText(R.string.light_maybe_on_detail, driven)),
                incomplete = true,
            )
            driven != null -> Finding(
                Severity.Caution,
                uiText(R.string.check_mil_recent_title),
                uiText(R.string.check_mil_recent_detail, driven),
            )
            r.kmWithMilOn == null && KM_WITH_MIL_ON_PID in r.supportedPids -> notRead(
                uiText(R.string.check_mil_recent_unread_title),
                uiText(if (r.lightUnknown) R.string.light_distance_unread_detail else R.string.check_mil_recent_unread_detail),
            )
            else -> null
        },
    )
}

/**
 * The status that wasn't read: the self-tests, and the light unless [lightFindings] already talks about it. Every car
 * should have a status, so one that doesn't report it leaves the check incomplete too; checking again won't help there.
 */
internal fun statusFindings(r: UsedCarReadings): List<Finding> {
    val lightSaid = !r.lightUnknown || r.wasDrivenWithLight
    val finding = when {
        r.readiness != null -> unreadStatusTitle(r)?.let { title ->
            val detail = if (lightSaid) R.string.light_self_tests_partial_detail else R.string.ecus_check_status_detail
            notRead(title, uiText(detail, missingReasons(r.readiness.missing)))
        }
        reportsStatus(r.supportedPids) ->
            if (lightSaid) {
                notRead(uiText(R.string.check_readiness_missing_title), uiText(R.string.check_readiness_missing_detail))
            } else {
                notRead(uiText(R.string.light_unread_title), withDashboardHint(uiText(R.string.light_unread_detail)))
            }
        lightSaid -> Finding(Severity.Info, uiText(R.string.check_no_self_tests_title), uiText(R.string.check_no_self_tests_detail))
        else -> notRead(uiText(R.string.light_not_reported_title), withDashboardHint(uiText(R.string.light_not_reported_detail)))
    }
    return listOfNotNull(finding)
}

/** What isn't known because only some of the car's computers gave their status; null if they all did. */
internal fun unreadStatusTitle(r: UsedCarReadings): UiText? = when {
    r.readiness?.missing.isNullOrEmpty() -> null
    r.lightUnknown && !r.wasDrivenWithLight -> uiText(R.string.ecus_check_status_title)
    else -> uiText(R.string.light_self_tests_partial_title)
}

/** Anybody can see on the dashboard what the car didn't say. */
internal fun withDashboardHint(text: UiText): UiText = UiText.Joined(listOf(text, uiText(R.string.light_dashboard_hint)))
