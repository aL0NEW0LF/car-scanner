package io.github.al0new0lf.carscanner.ui

import io.github.al0new0lf.carscanner.R
import io.github.al0new0lf.carscanner.ui.screens.ltr
import io.github.al0new0lf.obd.AdapterCapability
import io.github.al0new0lf.obd.AdapterFamily
import io.github.al0new0lf.obd.AdapterIdentity
import io.github.al0new0lf.obd.ModuleAddress
import io.github.al0new0lf.obd.signalsets.SignalCommand

/** What the app does that some adapters can't, with the capability it takes. */
enum class AdapterFeature(val needs: AdapterCapability) {
    /** Car data from modules with CAN extended addresses, as in BMW and Mini cars. */
    ExtendedCarData(AdapterCapability.EXTENDED_ADDRESSING),

    /** Car data from modules whose two addresses aren't 8 apart. */
    OffsetCarData(AdapterCapability.CUSTOM_FLOW_CONTROL),

    /** A scan of modules whose two addresses aren't 8 apart. */
    OffsetModuleScan(AdapterCapability.CUSTOM_FLOW_CONTROL),
}

/** What a scan of [candidates] asks of the adapter. */
fun moduleScanFeatures(candidates: List<ModuleAddress>): Set<AdapterFeature> =
    // One with an extended address isn't asked at all then, and the scan says why.
    if (candidates.any { it.extendedAddress == null && it.isOffset }) setOf(AdapterFeature.OffsetModuleScan) else emptySet()

/** What reading [commands], a car's definitions, asks of the adapter. */
fun carDataFeatures(commands: List<SignalCommand>): Set<AdapterFeature> = buildSet {
    if (commands.any { it.extendedAddress != null }) add(AdapterFeature.ExtendedCarData)
    if (commands.any { it.address?.isOffset == true }) add(AdapterFeature.OffsetCarData)
}

/** The adapter's own flow control expects the standard's pairs: 8 apart, or with the two addresses in a 29-bit ID swapped. */
private val ModuleAddress.isOffset: Boolean
    get() = when {
        extendedAddress != null -> true
        request <= 0x7FF -> response - request != 8
        else -> this != ModuleAddress.normalFixed(request shr 8 and 0xFF)
    }

/**
 * The one thing to say about the adapter where [features] are used, the most limiting first. Null if it can do
 * them all, and also if that isn't known: only a refusal is worth a warning.
 */
fun adapterWarning(identity: AdapterIdentity?, features: Set<AdapterFeature>): UiText? =
    when (AdapterFeature.entries.firstOrNull { it in features && identity?.supports(it.needs) == false }) {
        AdapterFeature.ExtendedCarData -> uiText(R.string.adapter_warning_extended_car_data)
        AdapterFeature.OffsetCarData -> uiText(R.string.adapter_warning_offset_car_data)
        AdapterFeature.OffsetModuleScan -> uiText(R.string.adapter_warning_offset_scan)
        null -> null
    }

/** The adapter in plain words, for the Connect tab; null if it didn't say enough. */
fun adapterTypeText(identity: AdapterIdentity): UiText? = when (identity.family) {
    AdapterFamily.STN -> stnName(identity)?.let { uiText(R.string.adapter_type, ltr(it)) }
    AdapterFamily.ELM327 -> uiText(R.string.adapter_type_elm327)
    AdapterFamily.CLONE -> uiText(R.string.adapter_type_clone)
    AdapterFamily.UNKNOWN -> null
}

private val REVISION = Regex("""\s+r\d+(\.\d+)*$""")

/** "OBDLink MX+ (STN2255)": the revisions matter to the maintainer only, who gets them in the diagnostics. */
private fun stnName(identity: AdapterIdentity): String? {
    val chip = identity.firmware?.substringBefore(' ') ?: return null
    val device = identity.description?.replace(REVISION, "")
    return if (device == null || device == ELM_DESCRIPTION || chip in device) chip else "$device ($chip)"
}

/** What `AT@1` says on an ELM327, and on most adapters that imitate it: no name. */
private const val ELM_DESCRIPTION = "OBDII to RS232 Interpreter"
