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
 * An OBDb value the user put on the Live tab. [key] stands for it there, where a standard value has its PID
 * (tile, history, order, trip column). It is given once and never to another value, of this car or another.
 */
data class LivePin(val key: Int, val signalId: String)

/** A [LivePin] with its definition, ready to read. */
data class LiveSignal(val key: Int, val command: SignalCommand, val signal: Signal) {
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
 */
fun liveSignals(pins: List<LivePin>, set: SignalSet?, modelYear: Int?, includeUnverified: Boolean): List<LiveSignal> {
    if (set == null || pins.isEmpty()) return emptyList()
    val commands = readableCommands(set, modelYear, includeUnverified, categories = null).filter(::canReadLive)
    return pins.mapNotNull { pin ->
        commands.firstNotNullOfOrNull { command ->
            command.signals.firstOrNull { it.id == pin.signalId && !it.hidden }?.let { LiveSignal(pin.key, command, it) }
        }
    }.take(MAX_LIVE_SIGNALS)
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

/** "2000:IBIZA_EOT", one per line: how the pins of a car are stored. */
fun encodePins(pins: List<LivePin>): String = pins.joinToString("\n") { "${it.key.toString(16)}:${it.signalId}" }

fun decodePins(text: String): List<LivePin> = text.lines().mapNotNull { line ->
    val key = line.substringBefore(':', "").toIntOrNull(16)?.takeIf { it >= FIRST_LIVE_SIGNAL_KEY }
    val id = line.substringAfter(':', "")
    if (key == null || id.isEmpty()) null else LivePin(key, id)
}.distinctBy { it.key }.distinctBy { it.signalId }
