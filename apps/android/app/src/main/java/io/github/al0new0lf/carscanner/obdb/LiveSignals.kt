package io.github.al0new0lf.carscanner.obdb

import io.github.al0new0lf.obd.signalsets.Signal
import io.github.al0new0lf.obd.signalsets.SignalCommand
import io.github.al0new0lf.obd.signalsets.SignalFormat
import io.github.al0new0lf.obd.signalsets.SignalSet

/** How many OBDb values the Live tab takes: each is a request of its own, read in turn. */
const val MAX_LIVE_SIGNALS = 8

/** The first key given to an OBDb value on the Live tab: above the mode 01 PIDs and the battery voltage. */
const val FIRST_LIVE_SIGNAL_KEY = 0x2000

/**
 * One value in a car's definitions. In a make's shared ones the same [id] can stand at several modules, so [request]
 * says which: see [SignalCommand.key]. Null for a value put on Live by a version of the app that kept only the ID.
 */
data class SignalRef(val id: String, val request: String?) {
    /** Whether what the user pinned as this is [value]. */
    fun standsFor(value: SignalRef): Boolean = id == value.id && (request == null || request == value.request)
}

/** The module and what it is asked, in the file's words: "760 22F197", or "6F1>29 22F197" with an extended address. */
val SignalCommand.key: String
    get() = buildString {
        append(header)
        extendedAddress?.let { append('>').append(it) }
        append(' ').append(service.toString(16).padStart(2, '0'))
        append(identifier.toString(16).padStart(if (service == 0x22) 4 else 2, '0'))
    }.uppercase()

/**
 * An OBDb value the user put on the Live tab. [key] stands for it there, where a standard value has its PID
 * (tile, history, order, trip column). It is given once and never to another value, of this car or another.
 */
data class LivePin(val key: Int, val signal: SignalRef)

/** A [LivePin] with its definition, ready to read. */
data class LiveSignal(val key: Int, val command: SignalCommand, val signal: Signal) {
    val ref: SignalRef get() = SignalRef(signal.id, command.key)

    /** False for states and texts ("PARK", "on"): there is nothing to draw. */
    val isNumber: Boolean
        get() = when (val format = signal.format) {
            is SignalFormat.Enumerated -> false
            is SignalFormat.Scaled -> format.unit !in TEXT_UNITS
        }
}

/** The OBDb units whose values are words, not numbers. */
private val TEXT_UNITS = setOf("ascii", "hex", "offon", "onoff", "noyes", "yesno")

/**
 * Whether [command] can be read again and again on a moving car: only a plain read. One that switches its
 * module to a diagnostic session, before or after, is left to the Car data tab: an ABS or steering module
 * must not change sessions every few seconds while driving.
 */
fun canReadLive(command: SignalCommand): Boolean =
    command.address != null && command.diagnosticSession == null && command.sessionAfter == null

/**
 * The [pins] that can be read with [set] for a car of [modelYear], in their order. The others (gone from the
 * OBDb, for other years, unverified while those are off) are left out, not forgotten.
 *
 * A pin follows its value to another request only if the ID is nowhere else in [set]: the OBDb corrected it. The value
 * of another module must not take its place.
 */
fun liveSignals(pins: List<LivePin>, set: SignalSet?, modelYear: Int?, includeUnverified: Boolean): List<LiveSignal> {
    if (set == null || pins.isEmpty()) return emptyList()
    val commands = readableCommands(set, modelYear, includeUnverified, categories = null).filter(::canReadLive)
    return pins.mapNotNull { pin ->
        val places = commands.filter { command -> command.signals.any { it.id == pin.signal.id && !it.hidden } }
        val command = places.firstOrNull { pin.signal.request == null || it.key == pin.signal.request }
            ?: places.firstOrNull()?.takeIf { set.requestsWith(pin.signal.id).size == 1 }
        command?.let { LiveSignal(pin.key, it, it.signals.first { signal -> signal.id == pin.signal.id && !signal.hidden }) }
    }.take(MAX_LIVE_SIGNALS)
}

private fun SignalSet.requestsWith(id: String): Set<String> =
    commands.filter { command -> command.signals.any { it.id == id } }.map { it.key }.toSet()

/** The pins with the request that each of them is read with now, as [liveSignals] found it. */
fun List<LivePin>.readWith(signals: List<LiveSignal>): List<LivePin> = map { pin ->
    signals.firstOrNull { it.key == pin.key }?.let { LivePin(pin.key, it.ref) } ?: pin
}

/**
 * [pins] with [pin] at the end, or null if [MAX_LIVE_SIGNALS] are [shown] already. Pins that can't be read
 * now make room if they have to: the user can't see them to remove one.
 */
fun withPin(pins: List<LivePin>, pin: LivePin, shown: Set<Int>): List<LivePin>? {
    if (pins.count { it.key in shown } >= MAX_LIVE_SIGNALS) return null
    val excess = pins.size + 1 - MAX_LIVE_SIGNALS
    val dropped = pins.filter { it.key !in shown }.take(excess.coerceAtLeast(0)).toSet()
    return pins - dropped + pin
}

/** "2000:IBIZA_EOT", a tab and "7E0 222011", one per line: how the pins of a car are stored. */
fun encodePins(pins: List<LivePin>): String = pins.joinToString("\n") { (key, signal) ->
    "${key.toString(16)}:${signal.id}" + signal.request?.let { "\t$it" }.orEmpty()
}

fun decodePins(text: String): List<LivePin> = text.lines().mapNotNull { line ->
    val key = line.substringBefore(':', "").toIntOrNull(16)?.takeIf { it >= FIRST_LIVE_SIGNAL_KEY }
    val signal = line.substringAfter(':', "")
    val id = signal.substringBefore('\t')
    if (key == null || id.isEmpty()) null else LivePin(key, SignalRef(id, signal.substringAfter('\t', "").ifEmpty { null }))
}.distinctBy { it.key }.distinctBy { it.signal }
