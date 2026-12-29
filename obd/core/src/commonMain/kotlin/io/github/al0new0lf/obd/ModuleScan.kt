package io.github.al0new0lf.obd

import kotlinx.coroutines.delay
import kotlin.time.Duration
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.seconds

/** A module that answered a [scanModules], with what could be read from it. */
public data class ModuleScanResult(
    val address: ModuleAddress,
    /** Null if the module answered none of the identification requests. */
    val identification: ModuleIdentification?,
    /**
     * Null if the module doesn't report fault codes with UDS (an engine ECU that only speaks
     * OBD-II modes 03 / 07, for example), or refused or failed to answer: see [faultCodesError].
     */
    val faultCodes: List<UdsTroubleCode>?,
    /** Why [faultCodes] is null; null if they were read, or if the reason isn't known. */
    val faultCodesError: ObdException?,
) {
    public constructor(address: ModuleAddress, identification: ModuleIdentification?, faultCodes: List<UdsTroubleCode>?) :
        this(address, identification, faultCodes, faultCodesError = null)

    /** For callers built before [faultCodesError] was added. */
    @Deprecated("Kept for binary compatibility", level = DeprecationLevel.HIDDEN)
    public fun copy(
        address: ModuleAddress = this.address,
        identification: ModuleIdentification? = this.identification,
        faultCodes: List<UdsTroubleCode>? = this.faultCodes,
    ): ModuleScanResult = ModuleScanResult(address, identification, faultCodes, if (faultCodes == null) faultCodesError else null)

    /**
     * True if the module may have fault codes that a read should have shown: the reply was lost or cut short, the
     * adapter reported an error, or the module refused for the moment. False if it doesn't report them with
     * UDS: it said so, or it stayed silent each time ([NoDataException]), as some modules do for a service that
     * they don't know.
     */
    public val faultCodesReadFailed: Boolean
        get() = when (val error = faultCodesError) {
            null, is NoDataException -> false
            is NegativeResponseException -> error.code !in NOT_SUPPORTED
            else -> true
        }
}

/**
 * An address where no module answered a [scanModulesWithReport].
 *
 * @property attempts why each probe failed, in order: [NoDataException] if the adapter reported that
 *   nothing replied, [ObdTimeoutException] if the adapter itself didn't finish its reply,
 *   [UnsupportedAddressException] if it can't send to this kind of address, or another
 *   [AdapterErrorException] for a bus error or an unusable reply. Only the first says something
 *   about the car, and even then the module may exist: at another address, or behind a gateway that
 *   doesn't forward the request.
 */
public data class UnansweredModule(val address: ModuleAddress, val attempts: List<ObdException>)

/** The outcome of a [scanModulesWithReport]: each candidate is in one of the two lists. */
public data class ModuleScanReport(
    /** The modules that answered. */
    val found: List<ModuleScanResult>,
    /** The addresses that didn't, and why. */
    val unanswered: List<UnansweredModule>,
)

/**
 * Like [scanModulesWithReport], for callers that only need the modules that answered.
 *
 * @throws AdapterErrorException if the adapter refuses the commands that point it at a module.
 * @throws IllegalStateException if one of [candidates] is for another kind of bus than the car's.
 * @throws ConnectionLostException if the link fails.
 */
public suspend fun ObdClient.scanModules(
    candidates: List<ModuleAddress> = obdModules,
    onProgress: (checked: Int, total: Int) -> Unit = { _, _ -> },
): List<ModuleScanResult> = scanModulesWithReport(candidates, onProgress).found

/**
 * Finds which of [candidates] answer, and reads the identification and fault codes of each one. For
 * the others, the report says why each probe failed.
 *
 * A module counts as present if it answers "tester present" (`3E 00`), even with a refusal. An
 * address that doesn't answer is asked once more, since a reply can get lost, and so is a module that
 * doesn't give its fault codes, unless it says that it doesn't support that. The
 * default candidates are the emission-related ECUs (engine, often gearbox, sometimes hybrid or other
 * powertrain modules): on 11-bit CAN the 8 address pairs ISO 15765-4 reserves for them, on 29-bit CAN
 * those that answered in [ObdClient.connect] ([ObdClient.obdModules]). Other modules use
 * manufacturer-specific addresses: pass them in [candidates], leaving out what the car's bus can't
 * carry ([ObdClient.canReach]).
 *
 * Only the addresses given are contacted: guessing IDs could send frames to IDs the car uses for
 * normal traffic. The scan reads only; nothing is cleared or changed.
 *
 * [onProgress] is called after each candidate with the number checked so far and the total.
 * Cancelling the calling coroutine stops the scan after the current request.
 *
 * @throws AdapterErrorException if the adapter refuses the commands that point it at any module. One that only
 *   can't send to some kinds of address doesn't stop the scan: see [UnansweredModule.attempts].
 * @throws IllegalStateException if one of [candidates] is for another kind of bus than the car's.
 * @throws ConnectionLostException if the link fails.
 */
public suspend fun ObdClient.scanModulesWithReport(
    candidates: List<ModuleAddress> = obdModules,
    onProgress: (checked: Int, total: Int) -> Unit = { _, _ -> },
): ModuleScanReport {
    val distinct = candidates.distinct()
    val found = mutableListOf<ModuleScanResult>()
    val unanswered = mutableListOf<UnansweredModule>()
    distinct.forEachIndexed { index, address ->
        val module = module(address)
        val failures = module.probe()
        if (failures == null) {
            val identification = orNull { module.readIdentification() }?.takeIf { it.hasAnyValue() }
            found += module.scanFaultCodes(identification)
        } else {
            unanswered += UnansweredModule(address, failures)
        }
        onProgress(index + 1, distinct.size)
    }
    return ModuleScanReport(found, unanswered)
}

/** Probes are answered (or NO DATA is printed by the adapter) well within this. */
private val PROBE_TIMEOUT: Duration = 2.seconds

private const val PROBE_ATTEMPTS = 2

/** Null if the module answers, otherwise why each attempt failed. */
private suspend fun DiagnosticModule.probe(): List<ObdException>? {
    val failures = mutableListOf<ObdException>()
    repeat(PROBE_ATTEMPTS) {
        try {
            request(0x3E, 0x00, timeout = PROBE_TIMEOUT)
            return null
        } catch (_: NegativeResponseException) {
            return null // refused, but it's there
        } catch (e: ConnectionLostException) {
            throw e
        } catch (e: UnsupportedAddressException) {
            return failures + e // asking again won't change that
        } catch (e: ObdException) {
            // The adapter refusing AT SH / AT CRA would make every module look absent: report it instead.
            if (e is AdapterErrorException && e.command.startsWith("AT")) throw e
            failures += e
        }
    }
    return failures
}

/**
 * Refusals that asking again doesn't change, because the module doesn't know the request, or not in this session:
 * general reject, service or sub-function not supported (also in the active session; 80 is KWP 2000's code
 * for that), wrong format, out of range.
 */
private val NOT_SUPPORTED = setOf(0x10, 0x11, 0x12, 0x13, 0x31, 0x7E, 0x7F, 0x80)

/** For a module that is busy, or whose conditions aren't right yet. */
private val REFUSED_WAIT: Duration = 200.milliseconds

/**
 * The module's fault codes, or why they couldn't be read. If two attempts fail in different ways, it is
 * the one that says more than that nothing answered: half a reply shows that the module has something to say.
 */
private suspend fun DiagnosticModule.scanFaultCodes(identification: ModuleIdentification?): ModuleScanResult {
    lateinit var failed: ModuleScanResult
    repeat(PROBE_ATTEMPTS) { attempt ->
        val error = try {
            return ModuleScanResult(address, identification, readFaultCodes())
        } catch (e: ConnectionLostException) {
            throw e
        } catch (e: ObdException) {
            if (e is AdapterErrorException && e.command.startsWith("AT")) throw e
            e
        }
        val result = ModuleScanResult(address, identification, faultCodes = null, faultCodesError = error)
        if (attempt == 0 || !failed.faultCodesReadFailed) failed = result
        if (error is LongReplyException) return failed // it would be cut short again
        if (error is NegativeResponseException) {
            if (!result.faultCodesReadFailed) return result
            if (attempt == 0) delay(REFUSED_WAIT)
        }
    }
    return failed
}

/** [block]'s result, or null on any error except a lost connection or a refused adapter setup. */
private suspend fun <T> orNull(block: suspend () -> T): T? = try {
    block()
} catch (e: ConnectionLostException) {
    throw e
} catch (e: AdapterErrorException) {
    if (e.command.startsWith("AT")) throw e
    null
} catch (_: ObdException) {
    null
}

private fun ModuleIdentification.hasAnyValue(): Boolean =
    listOf(systemName, partNumber, softwareVersion, hardwareNumber, serialNumber).any { it != null }
