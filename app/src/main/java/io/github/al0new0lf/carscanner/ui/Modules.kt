package io.github.al0new0lf.carscanner.ui

import io.github.al0new0lf.carscanner.R
import io.github.al0new0lf.obd.DtcStatus
import io.github.al0new0lf.obd.ModuleAddress
import io.github.al0new0lf.obd.UdsTroubleCode
import java.util.Locale

/** A CAN ID, 11-bit (3 digits) or 29-bit (8), and the address that some cars put in the first data byte: `6F1:12`. */
private const val CAN_ID = """(?:0[xX])?([0-9a-fA-F]{3}|[0-9a-fA-F]{8})(?::([0-9a-fA-F]{2}))?"""

/** Two of them, request then reply: `760/768`, `760 768`, `0x760, 0x768`, `18DA10F1/18DAF110`, `6F1:12/612`… */
private val ADDRESS_PAIR = Regex("""\s*$CAN_ID\s*[/,\s-]\s*$CAN_ID\s*""")

/**
 * The module address pair typed by the user, or null if it isn't one: two hex CAN IDs of the same kind,
 * request first, not a functional one (7DF, 18DB33F1), and not the same ID twice. With an address
 * after the request's ID, the reply's is F1 unless given.
 */
fun parseModuleAddress(text: String): ModuleAddress? {
    val (requestId, extended, responseId, extendedReply) = ADDRESS_PAIR.matchEntire(text)?.destructured ?: return null
    val request = requestId.toIntOrNull(16) ?: return null // more than an Int holds
    val response = responseId.toIntOrNull(16) ?: return null
    if (request == response || (extended.isEmpty() && extendedReply.isNotEmpty())) return null
    return try {
        when {
            extended.isEmpty() -> ModuleAddress(request, response)
            extendedReply.isEmpty() -> ModuleAddress(request, response, extended.toInt(16))
            else -> ModuleAddress(request, response, extended.toInt(16), extendedReply.toInt(16))
        }
    } catch (_: IllegalArgumentException) {
        null
    }
}

/** `760/768`, `18DA10F1/18DAF110` or `6F1:12/612:F1`: what [parseModuleAddress] reads back, for display and storage. */
fun formatModuleAddress(address: ModuleAddress): String = address.toString()

/** Which addresses a module scan of the connected car asks. */
data class ModuleCandidates(
    val toCheck: List<ModuleAddress>,
    /** Added by the user for a car with another kind of CAN bus: requests to them can't be sent here. */
    val forAnotherBus: List<ModuleAddress>,
    /** Those of [toCheck] that aren't the car's own OBD addresses. */
    val added: List<ModuleAddress>,
)

/** The car's own OBD addresses, then the demo car's and the user's, as far as its bus carries them ([canReach]). */
fun moduleCandidates(
    obdModules: List<ModuleAddress>,
    state: ModulesState,
    canReach: (ModuleAddress) -> Boolean,
): ModuleCandidates {
    val toCheck = (obdModules + state.demoAddresses + state.userAddresses).distinct().filter(canReach)
    return ModuleCandidates(
        toCheck = toCheck,
        forAnotherBus = state.userAddresses.filterNot(canReach),
        added = toCheck - obdModules.toSet(),
    )
}

/**
 * Where the engine is, which the used-car check doesn't count among the other modules. On 29-bit CAN each maker
 * picks the engine's address, most often 10; if only one module takes part in OBD, it is that one.
 */
fun engineAddress(obdModules: List<ModuleAddress>): ModuleAddress =
    obdModules.singleOrNull() ?: listOf(ModuleAddress.ENGINE, ModuleAddress.normalFixed(0x10)).firstOrNull { it in obdModules }
        ?: ModuleAddress.ENGINE

/** What is known about a module's fault code: how it fails, without which the same code can be listed twice, and its status. */
fun moduleCodeDetails(code: UdsTroubleCode): List<UiText> = buildList {
    if (code.failureType != 0) add(uiText(R.string.dtc_failure_type, "%02X".format(Locale.ROOT, code.failureType)))
    dtcStatusLabels(code.status).forEach { add(uiText(it)) }
}

/** Short labels (string resources) for a module fault code's status, most important first. */
fun dtcStatusLabels(status: DtcStatus): List<Int> = buildList {
    when {
        status.testFailed -> add(R.string.dtc_status_failing_now)
        // A wheel speed sensor, for example, can't be tested in a parked car: that isn't "not failing".
        status.confirmed && status.testNotCompletedThisCycle -> add(R.string.dtc_status_not_retested)
        status.confirmed -> add(R.string.dtc_status_not_failing_now)
    }
    if (status.confirmed) add(R.string.dtc_status_stored)
    if (status.pending) add(R.string.dtc_status_pending)
    // Nothing above says why it is listed: it failed before, and passed or hasn't been tested since.
    if (isEmpty() && (status.testFailedThisCycle || status.testFailedSinceClear)) add(R.string.dtc_status_failed_earlier)
    if (status.warningIndicator) add(R.string.dtc_status_warning_light)
}
