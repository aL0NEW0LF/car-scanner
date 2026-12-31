package io.github.al0new0lf.carscanner.obdb

import io.github.al0new0lf.obd.AdapterErrorException
import io.github.al0new0lf.obd.LongReplyException
import io.github.al0new0lf.obd.ModuleAddress
import io.github.al0new0lf.obd.NegativeResponseException
import io.github.al0new0lf.obd.NoDataException
import io.github.al0new0lf.obd.ObdClient
import io.github.al0new0lf.obd.ObdException
import io.github.al0new0lf.obd.ObdTimeoutException
import io.github.al0new0lf.obd.UnsupportedAddressException
import io.github.al0new0lf.obd.signalsets.Signal
import io.github.al0new0lf.obd.signalsets.SignalCommand
import io.github.al0new0lf.obd.signalsets.SignalSet
import io.github.al0new0lf.obd.signalsets.SignalValue
import io.github.al0new0lf.obd.signalsets.readSignals
import kotlinx.coroutines.delay
import kotlin.time.Duration.Companion.milliseconds

/** A value read with an OBDb definition, ready to show. */
data class CarDataValue(
    /** The signal's place in the OBDb's tree, e.g. "Engine.DPF"; empty if it has none. */
    val path: String,
    val name: String,
    /** Null when the car answered without a value for it. */
    val text: String?,
    val unit: String,
    /** From a definition the OBDb marks as still being worked out: may be wrong. */
    val unverified: Boolean,
    /** Which of its car's definitions it was read with. */
    val signal: SignalRef,
    /** Whether it can be read again and again on the Live tab (see [canReadLive]). */
    val live: Boolean = false,
)

/** "Engine" for "Engine.DPF"; what the user picks to read. */
val Signal.category: String get() = categoryOf(path.orEmpty())

fun categoryOf(path: String): String = path.substringBefore('.').ifBlank { OTHER_CATEGORY }

/** For signals the OBDb files under no path. */
const val OTHER_CATEGORY = "Other"

/** "Engine › DPF": how a path is shown. */
fun pathLabel(path: String): String = path.split('.').filter { it.isNotBlank() }.joinToString(" › ").ifEmpty { OTHER_CATEGORY }

/** The signals worth showing: the OBDb hides those that only feed other signals. */
private fun SignalCommand.shownSignals(): List<Signal> = signals.filter { !it.hidden }

/** The categories of [set]'s readable signals for [modelYear], sorted, with how many signals each has. */
fun readableCategories(set: SignalSet, modelYear: Int?, includeUnverified: Boolean): Map<String, Int> =
    readableCommands(set, modelYear, includeUnverified, categories = null)
        .flatMap { it.shownSignals() }
        .groupingBy { it.category }
        .eachCount()
        .toSortedMap()

/**
 * The commands of [set] this app can send for a car of [modelYear] that have something to show in
 * [categories] (all of them when null), unverified ones only on request. A car's bus carries only some of
 * them: see [ObdClient.canReach].
 */
fun readableCommands(
    set: SignalSet,
    modelYear: Int?,
    includeUnverified: Boolean,
    categories: Set<String>?,
): List<SignalCommand> = set.commandsFor(modelYear).filter { command ->
    command.address != null &&
        (includeUnverified || !command.debug) &&
        command.shownSignals().any { categories == null || it.category in categories }
}

/**
 * What the car showed during this connection, so reading again spends less time on what it doesn't
 * have. Start a new one for each connection.
 */
class CarDataMemory {
    /** Modules that answered something, if only to refuse: they are there. */
    internal val presentModules = mutableSetOf<ModuleAddress>()

    /** Modules that never answered. A later read still tries each of them once: the ignition may have been off. */
    internal val silentModules = mutableSetOf<ModuleAddress>()

    /** Requests refused for good, not for the moment. */
    internal val refused = mutableSetOf<SignalCommand>()
}

/**
 * How a read went: requests answered, refused by a module, refused for the moment ([notNow]), left
 * without an answer, and skipped; not possible with this adapter ([unsupported]), answered with more than it
 * can receive ([tooLong]), and left out before the read because they are [forAnotherBus]. Those that [failed] got an
 * error of the adapter, or a reply that isn't to them.
 */
data class CarDataSummary(
    val answered: Int,
    val refused: Int,
    val notNow: Int,
    val noAnswer: Int,
    val skipped: Int,
    val unsupported: Int = 0,
    val tooLong: Int = 0,
    val forAnotherBus: Int = 0,
    val failed: Int = 0,
)

private const val BUSY = 0x21
private const val CONDITIONS_NOT_CORRECT = 0x22

/** ISO 14229's refusals for one condition: engine speed, vehicle speed, temperature, voltage… */
private val CONDITION_CODES = 0x81..0x93

private val NegativeResponseException.isTemporary: Boolean
    get() = code == BUSY || code == CONDITIONS_NOT_CORRECT || code in CONDITION_CODES

private val BUSY_WAIT = 200.milliseconds

/** An adapter that left so many replies in a row unfinished isn't working any more. Each takes seconds. */
private const val MAX_TIMEOUTS_IN_A_ROW = 3

/**
 * Sends each of [commands] and reports the values of every command that answered through [onValues],
 * as they come. Reading only: [readSignals] sends nothing but read requests and changes to sessions for
 * reading, whatever the definitions say.
 *
 * A module that stays silent twice, and never answered before, is taken as missing for the rest of this
 * read. One that refuses a request is still asked the others, and isn't asked that one again during this
 * connection (see [memory]), unless it only refused for the moment.
 *
 * Some adapters can't send to every kind of address, or receive every reply: the others are still read.
 *
 * @throws IllegalStateException if one of [commands] is for another kind of bus than the car's.
 * @throws io.github.al0new0lf.obd.ObdException for anything else that stops the read, e.g. a lost connection or an
 *   adapter that no longer finishes its replies, or if no request got further than the adapter: why the last didn't.
 */
suspend fun readCarData(
    client: ObdClient,
    commands: List<SignalCommand>,
    memory: CarDataMemory,
    onProgress: (done: Int, total: Int) -> Unit = { _, _ -> },
    onValues: (List<CarDataValue>) -> Unit,
): CarDataSummary {
    var answered = 0
    var refused = 0
    var notNow = 0
    var noAnswer = 0
    var skipped = 0
    var unsupported = 0
    var tooLong = 0
    var failed = 0
    var timeouts = 0
    var whyUnsupported: UnsupportedAddressException? = null
    var whyFailed: ObdException? = null
    val missing = mutableSetOf<ModuleAddress>()
    val unreachable = mutableSetOf<ModuleAddress>()
    commands.forEachIndexed { index, command ->
        val address = requireNotNull(command.address) { "Choose the commands with readableCommands" }
        if (command in memory.refused || address in missing) {
            skipped++
        } else if (address in unreachable) {
            unsupported++
        } else {
            val timeoutsBefore = timeouts
            timeouts = 0
            try {
                val shown = command.shownSignals().toSet()
                val values = client.readPatiently(command, memory).filter { it.signal in shown }
                answered++
                memory.answered(address)
                onValues(
                    values.map {
                        CarDataValue(
                            path = it.signal.path.orEmpty(),
                            name = it.signal.name,
                            text = it.text,
                            unit = it.signal.unitSymbol,
                            unverified = command.debug,
                            signal = SignalRef(it.signal.id, command.key),
                            live = canReadLive(command),
                        )
                    },
                )
            } catch (_: NoDataException) {
                noAnswer++
                // One that answered before is there: it only ignores this request.
                if (address !in memory.presentModules) {
                    missing += address
                    memory.silentModules += address
                }
            } catch (e: UnsupportedAddressException) {
                unsupported++
                unreachable += address
                whyUnsupported = e
            } catch (_: LongReplyException) {
                tooLong++
                memory.answered(address)
            } catch (e: AdapterErrorException) {
                failed++
                whyFailed = e
            } catch (e: ObdTimeoutException) {
                timeouts = timeoutsBefore + 1
                if (timeouts == MAX_TIMEOUTS_IN_A_ROW) throw e
                failed++
                whyFailed = e
            } catch (e: NegativeResponseException) {
                memory.answered(address)
                if (e.isTemporary) {
                    notNow++
                } else {
                    refused++
                    memory.refused += command
                }
            }
        }
        onProgress(index + 1, commands.size)
    }
    // Nothing but that: say what the adapter refused, or what went wrong.
    if (unsupported + failed == commands.size) (whyFailed ?: whyUnsupported)?.let { throw it }
    return CarDataSummary(answered, refused, notNow, noAnswer, skipped, unsupported, tooLong, failed = failed)
}

private fun CarDataMemory.answered(module: ModuleAddress) {
    presentModules += module
    silentModules -= module
}

/** Asks a second time if the module is busy or stays silent, or the reply is damaged: a single one can get lost. */
private suspend fun ObdClient.readPatiently(command: SignalCommand, memory: CarDataMemory): List<SignalValue> {
    // It was already asked twice in an earlier read.
    if (command.address in memory.silentModules) return readSignals(command)
    try {
        return readSignals(command)
    } catch (_: NoDataException) {
    } catch (e: AdapterErrorException) {
        if (e is LongReplyException || e is UnsupportedAddressException) throw e
    } catch (e: NegativeResponseException) {
        if (e.code != BUSY) throw e
        // Even if it stays silent now, it is there.
        command.address?.let { memory.answered(it) }
        delay(BUSY_WAIT)
    }
    return readSignals(command)
}
