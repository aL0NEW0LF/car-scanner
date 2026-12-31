package io.github.al0new0lf.carscanner.check

import io.github.al0new0lf.carscanner.R
import io.github.al0new0lf.carscanner.ui.UiText
import io.github.al0new0lf.carscanner.ui.formatModuleAddress
import io.github.al0new0lf.carscanner.ui.rawText
import io.github.al0new0lf.carscanner.ui.uiText
import io.github.al0new0lf.obd.ModuleAddress

/*
 * Which modules the check says something about. Only the emissions-related ones have standard addresses; the
 * ABS and the airbag nearly always have the maker's own, which nobody can ask without knowing them. That is so
 * for most cars, and checking again doesn't change it, so it doesn't make a check Incomplete: that verdict
 * would then mean nothing. Instead, what the check covers is said right under every verdict, and explained in
 * a finding. Which module is the ABS is never guessed: only the names that the modules give tell.
 */

/** Said with the verdict, so that "no problems" isn't taken for the whole car. */
val UsedCarCheck.coverage: UiText
    get() = uiText(
        when {
            readings.modules == null -> R.string.check_coverage_no_scan
            readings.anAddedAddressAnswered -> R.string.check_coverage_with_added
            else -> R.string.check_coverage_standard
        },
    )

private val UsedCarReadings.anAddedAddressAnswered: Boolean
    get() = modules.orEmpty().any { it.address in addedAddresses }

/** What the module scan asked, what it didn't, and what the user can do. Without a scan, its own finding says why. */
internal fun coverageFindings(r: UsedCarReadings): List<Finding> {
    val modules = r.modules ?: return emptyList()
    val title = if (r.anAddedAddressAnswered) R.string.check_coverage_others_title else R.string.check_coverage_abs_title
    // The adapter's failures have a finding of their own.
    val silent = r.addedAddresses - modules.map { it.address }.toSet() - r.uncheckedModules.map { it.address }.toSet()
    val sentences = buildList {
        if (r.addedAddresses.isEmpty()) {
            add(uiText(R.string.check_coverage_asked_standard))
        } else {
            add(uiText(R.string.check_coverage_asked_added, addressList(r.addedAddresses)))
            if (silent.isNotEmpty()) add(uiText(R.string.check_coverage_silent, addressList(silent)))
            add(uiText(R.string.check_coverage_not_found))
        }
        add(uiText(R.string.check_coverage_add_addresses))
        if (r.otherBusAddresses.isNotEmpty()) add(uiText(R.string.addressing_modules_other_bus, addressList(r.otherBusAddresses)))
    }
    return listOf(Finding(Severity.Info, uiText(title), UiText.Joined(sentences)))
}

private fun addressList(addresses: List<ModuleAddress>): UiText =
    UiText.Joined(addresses.map { rawText(formatModuleAddress(it)) }, uiText(R.string.list_separator))
