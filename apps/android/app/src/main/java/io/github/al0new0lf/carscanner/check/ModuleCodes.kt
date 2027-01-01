package io.github.al0new0lf.carscanner.check

import io.github.al0new0lf.carscanner.R
import io.github.al0new0lf.carscanner.ui.UiText
import io.github.al0new0lf.carscanner.ui.answerNeverCame
import io.github.al0new0lf.carscanner.ui.dtcStatusLabels
import io.github.al0new0lf.carscanner.ui.failureReason
import io.github.al0new0lf.carscanner.ui.rawText
import io.github.al0new0lf.carscanner.ui.uiPlural
import io.github.al0new0lf.carscanner.ui.uiText
import io.github.al0new0lf.obd.DtcStatus
import io.github.al0new0lf.obd.ModuleScanResult
import io.github.al0new0lf.obd.UdsTroubleCode

/*
 * Fault codes come from two requests that overlap: the OBD ones, which the engine and often the gearbox
 * answer, and the module scan (UDS), which asks the same computers again. Neither list contains the other,
 * so they are compared code by code, whatever module it is: one that OBD listed is shown once, with what
 * the scan knows about it, and any other is a finding of its own.
 */

/** Codes that the check shows as the OBD ones. */
private fun UsedCarReadings.isObdCode(code: String): Boolean =
    code in codes.stored || code in codes.pending || code in codes.permanent.orEmpty()

/** The codes of [module] that only the module scan found. */
internal fun UsedCarReadings.codesNotInObd(module: ModuleScanResult): List<UdsTroubleCode> =
    module.faultCodes.orEmpty().filterNot { isObdCode(it.code) }

/** The modules that have [code] and its status there; a code can be in a module more than once, with other failure types. */
private fun UsedCarReadings.modulesWith(code: String): List<Pair<ModuleScanResult, DtcStatus>> =
    modules.orEmpty().mapNotNull { module ->
        module.faultCodes.orEmpty().filter { it.code == code }.map { it.status }
            .reduceOrNull { all, status -> DtcStatus(all.bits or status.bits) }
            ?.let { module to it }
    }

/** A code failing now or lighting a warning lamp, in the ABS or airbag for example, is more than history. */
private val DtcStatus.active: Boolean get() = testFailed || warningIndicator

/** Whether a module says that [code], one of the OBD ones, is failing now or lights a warning lamp. */
internal fun UsedCarReadings.isActive(code: String): Boolean = modulesWith(code).any { (_, status) -> status.active }

/** Whether a module says that [code], one of the OBD ones, is confirmed there. */
internal fun UsedCarReadings.isConfirmed(code: String): Boolean = modulesWith(code).any { (_, status) -> status.confirmed }

/** OBD codes with their descriptions, and what the module scan adds: "P0730 Incorrect gear ratio (GEARBOX: Failing now, Stored)". */
internal fun UsedCarReadings.describeObdCodes(codes: List<String>): UiText = codeList(
    codes.map { code ->
        val places = modulesWith(code).map { (module, status) ->
            val labels = dtcStatusLabels(status).map { uiText(it) }
            if (labels.isEmpty()) {
                moduleName(module)
            } else {
                uiText(R.string.check_code_place, moduleName(module), UiText.Joined(labels, uiText(R.string.list_separator)))
            }
        }
        if (places.isEmpty()) rawText(describeCode(code)) else uiText(R.string.check_code_with_status, describeCode(code), codeList(places))
    },
)

/** One finding for each of [modules] with codes that aren't among the OBD ones. */
internal fun moduleCodeFindings(r: UsedCarReadings, modules: List<ModuleScanResult>): List<Finding> = modules.mapNotNull { module ->
    val codes = r.codesNotInObd(module)
    if (codes.isEmpty()) return@mapNotNull null
    val title = if (codes.size == module.faultCodes.orEmpty().size) R.plurals.check_module_codes else R.plurals.check_module_more_codes
    Finding(
        if (codes.any { it.status.active }) Severity.Problem else Severity.Caution,
        uiPlural(title, codes.size, moduleName(module), codes.size),
        codeList(codes.map { describeModuleCode(it) }),
    )
}

/**
 * The engine's list from the module scan got lost, so codes that OBD doesn't list may be missing. Null if the engine
 * doesn't give such a list: its OBD codes are then all there is to read.
 */
internal fun engineCodesFinding(r: UsedCarReadings): Finding? {
    val engine = r.modules.orEmpty().firstOrNull { it.address == r.engine && it.faultCodesReadFailed } ?: return null
    val error = engine.faultCodesError ?: return null
    val detail = if (error.answerNeverCame) {
        // The scan has asked twice already: asking again won't make the adapter wait longer.
        uiText(R.string.check_engine_codes_never_came_detail)
    } else {
        uiText(R.string.check_engine_codes_unread_detail, failureReason(error))
    }
    return notRead(uiText(R.string.check_engine_codes_unread_title), detail)
}

/** The codes of [module] for the report, which has already listed the OBD ones. */
internal fun UsedCarReadings.reportModuleCodes(module: ModuleScanResult): UiText {
    val inObd = module.faultCodes.orEmpty().map { it.code }.filter(::isObdCode).distinct()
    val listed = if (inObd.isEmpty()) {
        null
    } else {
        uiText(R.string.check_report_module_listed_codes, UiText.Joined(inObd.map(::rawText), uiText(R.string.list_separator)))
    }
    return codeList(codesNotInObd(module).map { describeModuleCode(it) } + listOfNotNull(listed))
}
