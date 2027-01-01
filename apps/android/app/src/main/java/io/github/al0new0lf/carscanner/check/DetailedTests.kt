package io.github.al0new0lf.carscanner.check

import io.github.al0new0lf.carscanner.R
import io.github.al0new0lf.carscanner.ui.MonitorTestGroups
import io.github.al0new0lf.carscanner.ui.UiText
import io.github.al0new0lf.carscanner.ui.Units
import io.github.al0new0lf.carscanner.ui.failureReason
import io.github.al0new0lf.carscanner.ui.monitorLabelOf
import io.github.al0new0lf.carscanner.ui.monitorTestLabel
import io.github.al0new0lf.carscanner.ui.monitorTestLimits
import io.github.al0new0lf.carscanner.ui.monitorTestValue
import io.github.al0new0lf.carscanner.ui.uiPlural
import io.github.al0new0lf.carscanner.ui.uiText
import io.github.al0new0lf.carscanner.ui.unreadMonitorsText
import io.github.al0new0lf.obd.ConnectionLostException
import io.github.al0new0lf.obd.MonitorTest
import io.github.al0new0lf.obd.MonitorTests
import io.github.al0new0lf.obd.ObdClient
import io.github.al0new0lf.obd.ObdException
import io.github.al0new0lf.obd.readMonitorTests

/** The detailed self-test results (mode 06) in a used-car check. */
data class DetailedTests(
    /** Null if the car doesn't report them, or if they couldn't be read, see [problem]. */
    val results: MonitorTests?,
    /** Why they couldn't be read, as part of a sentence. */
    val problem: UiText? = null,
)

/** Reads them without letting an error end the check, unless the connection is gone. */
internal suspend fun ObdClient.readDetailedTests(onProgress: (done: Int, total: Int) -> Unit): DetailedTests = try {
    DetailedTests(readMonitorTests(onProgress))
} catch (e: ConnectionLostException) {
    throw e
} catch (e: ObdException) {
    DetailedTests(results = null, problem = failureReason(e))
}

/**
 * A result outside its limits is worth a question even without a code, but isn't one: the engine computer
 * confirms most faults over several trips. Results close to a limit are only mentioned. [readings] are those of the same
 * check: its fault codes, and when they were cleared, say what a failed test can mean.
 */
internal fun detailedTestFindings(tests: DetailedTests, readings: UsedCarReadings): List<Finding> {
    tests.problem?.let {
        return listOf(notRead(uiText(R.string.detailed_tests_check_unread_title), uiText(R.string.detailed_tests_check_problem, it)))
    }
    val results = tests.results?.results.orEmpty()
    val unread = tests.results?.unread.orEmpty()
    if (results.isEmpty() && unread.isEmpty()) {
        return listOf(
            Finding(
                Severity.Info,
                uiText(R.string.detailed_tests_check_none_title),
                uiText(R.string.detailed_tests_check_none_detail),
            ),
        )
    }
    val groups = MonitorTestGroups(results)
    return buildList {
        if (groups.failed.isNotEmpty()) {
            add(
                Finding(
                    Severity.Caution,
                    uiPlural(R.plurals.detailed_tests_check_failed, groups.failed.size),
                    failedTestsDetail(monitorNames(groups.failed, groups.severalEcus), readings),
                ),
            )
        }
        if (groups.close.isNotEmpty()) {
            add(
                Finding(
                    Severity.Info,
                    uiPlural(R.plurals.detailed_tests_check_close, groups.close.size),
                    uiText(R.string.detailed_tests_check_close_detail, monitorNames(groups.close, groups.severalEcus)),
                ),
            )
        }
        if (unread.isNotEmpty()) {
            add(
                notRead(
                    uiText(R.string.detailed_tests_check_unread_title),
                    uiText(R.string.detailed_tests_check_unread_detail, unreadMonitorsText(unread)),
                ),
            )
        }
        when {
            groups.failed.isNotEmpty() -> Unit
            groups.withinLimits > 0 -> add(
                Finding(
                    Severity.Good,
                    uiPlural(R.plurals.detailed_tests_check_within, groups.withinLimits),
                    uiText(R.string.detailed_tests_check_within_detail),
                ),
            )
            // Nothing to judge: neither good news nor bad.
            groups.notRun > 0 -> add(
                Finding(
                    Severity.Info,
                    uiText(R.string.detailed_tests_check_not_run_title),
                    uiText(R.string.detailed_tests_check_not_run_detail),
                ),
            )
        }
    }
}

private fun failedTestsDetail(names: UiText, readings: UsedCarReadings): UiText {
    val codes = readings.codes
    val hasCodes = codes.stored.isNotEmpty() || codes.pending.isNotEmpty() || !codes.permanent.isNullOrEmpty()
    return UiText.Joined(
        listOfNotNull(
            uiText(if (hasCodes) R.string.detailed_tests_check_failed_with_codes else R.string.detailed_tests_check_failed_detail, names),
            uiText(R.string.detailed_tests_check_failed_cleared).takeIf { readings.clearedRecently != false },
            uiText(R.string.detailed_tests_check_failed_advice),
        ),
    )
}

/** Several tests of the same system are named once: the report has each. */
private fun monitorNames(tests: List<MonitorTest>, severalEcus: Boolean): UiText =
    UiText.Joined(tests.map { monitorLabelOf(it, severalEcus) }.distinct(), uiText(R.string.code_list_separator))

/** The numbers behind the findings, for whoever repairs the car; empty if there is nothing to look into. */
internal fun detailedTestReport(tests: DetailedTests, units: Units): List<UiText> {
    val groups = MonitorTestGroups(tests.results?.results.orEmpty())
    return (groups.failed + groups.close).map { test ->
        uiText(
            R.string.detailed_tests_report_line,
            monitorLabelOf(test, groups.severalEcus),
            monitorTestLabel(test.testId),
            monitorTestValue(test, units).orEmpty(),
            monitorTestLimits(test, units) ?: uiText(R.string.detailed_tests_no_limits),
        )
    }
}
