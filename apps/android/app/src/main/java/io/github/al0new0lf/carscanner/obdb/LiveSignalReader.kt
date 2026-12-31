package io.github.al0new0lf.carscanner.obdb

import io.github.al0new0lf.obd.ConnectionLostException
import io.github.al0new0lf.obd.ModuleAddress
import io.github.al0new0lf.obd.NegativeResponseException
import io.github.al0new0lf.obd.ObdException
import io.github.al0new0lf.obd.signalsets.SignalCommand
import io.github.al0new0lf.obd.signalsets.SignalValue
import kotlin.coroutines.cancellation.CancellationException

/** A value for its tile. [text] is null when there is none ("—"); so is [number], and also for a state or a text. */
data class LiveSignalReading(val text: String?, val number: Double?)

/** What a turn of [LiveSignalReader] leaves to show. */
class LiveSignalRound(
    /** By [LiveSignal.key], without the values that weren't asked for yet. */
    val readings: Map<Int, LiveSignalReading>,
    /** The keys read in this very turn: a new point for their charts. */
    val justRead: Set<Int>,
    /** Whether a module answered, if only to refuse; null when none was asked. */
    val carAnswered: Boolean?,
)

/**
 * Reads the OBDb values on the Live tab in between the standard ones, for one run of the polling.
 *
 * Each command is a request to one module, and the adapter has to be pointed there and back: it takes much
 * longer than a standard value. So a turn sends one at most, the one that has waited the longest, and only
 * once the standard values have had [PAUSE_FACTOR] times as long as the last one took. That also covers a
 * module that stays silent, whose request can take seconds to time out. A command that fails is asked less
 * and less often, and never makes the polling fail.
 *
 * [read] sends a command, as `ObdClient.readSignals` does; [nowMs] is a clock that is never set back.
 */
class LiveSignalReader(
    private val nowMs: () -> Long,
    private val read: suspend (SignalCommand) -> List<SignalValue>,
) {
    private class Progress {
        /** Due from the start. */
        var nextAtMs = Long.MIN_VALUE

        /** Failures since the last answer with values. */
        var failures = 0
        var readAtMs = 0L

        /** By signal ID; null until the first answer. */
        var values: Map<String, SignalValue>? = null
    }

    private val progress = HashMap<SignalCommand, Progress>()

    /** Modules that answered something, if only to refuse. */
    private val presentModules = mutableSetOf<ModuleAddress>()
    private var pauseUntilMs = Long.MIN_VALUE

    /**
     * One turn. [withStandard]: standard values are read in the same round, so they come first.
     * [carSilent]: the car answered none of them, so its modules aren't asked and no value counts as current.
     *
     * @throws ConnectionLostException if the link fails: nothing else.
     */
    suspend fun next(signals: List<LiveSignal>, withStandard: Boolean, carSilent: Boolean): LiveSignalRound {
        // Not the commands of values taken off, nor definitions that were updated.
        progress.keys.retainAll(signals.map { it.command }.toSet())
        for (signal in signals) if (signal.command !in progress) progress[signal.command] = Progress()

        val start = nowMs()
        val command = if (carSilent || (withStandard && start < pauseUntilMs)) {
            null
        } else {
            signals.map { it.command }.filter { progress.getValue(it).nextAtMs <= start }.minByOrNull { progress.getValue(it).nextAtMs }
        }
        val answered = command?.let { ask(it) }
        val now = nowMs()
        if (command != null) pauseUntilMs = now + PAUSE_FACTOR * (now - start)

        val readings = HashMap<Int, LiveSignalReading>()
        for (signal in signals) {
            val state = progress.getValue(signal.command)
            if (state.values == null && state.failures == 0 && !carSilent) continue
            val current = !carSilent && state.failures == 0 && now - state.readAtMs <= freshForMs(signal.command)
            val value = if (current) state.values?.get(signal.signal.id) else null
            readings[signal.key] = LiveSignalReading(value?.text, value?.value?.takeIf { signal.isNumber && value.text != null })
        }
        val justRead = signals.filter { it.command == command && progress.getValue(it.command).failures == 0 }.map { it.key }.toSet()
        return LiveSignalRound(readings, justRead, answered)
    }

    /** Returns whether the module answered. */
    private suspend fun ask(command: SignalCommand): Boolean? {
        val state = progress.getValue(command)
        val module = command.address
        val answered = try {
            val values = read(command)
            state.values = values.associateBy { it.signal.id }
            state.failures = 0
            state.readAtMs = nowMs()
            state.nextAtMs = state.readAtMs + refreshMs(command)
            true
        } catch (e: CancellationException) {
            throw e // It is an IllegalStateException too.
        } catch (e: ConnectionLostException) {
            throw e
        } catch (_: NegativeResponseException) {
            state.putOff()
            true
        } catch (_: ObdException) {
            // Silent, timed out, or the adapter had trouble. If the module never answered, it is probably
            // missing: its other commands wait too, instead of each being tried in vain.
            val silent = if (module in presentModules) listOf(command) else progress.keys.filter { it.address == module }
            for (other in silent) progress.getValue(other).putOff()
            false
        } catch (_: IllegalStateException) {
            state.giveUp()
            null
        } catch (_: IllegalArgumentException) {
            state.giveUp()
            null
        }
        if (answered == true && module != null) presentModules += module
        return answered
    }

    /** Not by the refresh time, which is for values: one lost reply would hide an odometer for a minute. */
    private fun Progress.putOff() {
        failures++
        nextAtMs = nowMs() + (FIRST_RETRY_MS shl (failures - 1).coerceAtMost(20)).coerceAtMost(LAST_RETRY_MS)
    }

    /** It can't be sent on this car's bus, which won't change during this connection. */
    private fun Progress.giveUp() {
        failures++
        nextAtMs = Long.MAX_VALUE
    }

    private fun refreshMs(command: SignalCommand): Long = (command.refreshSeconds * 1000).toLong().coerceAtLeast(0)

    companion object {
        /** Values from the OBDb take a fifth of the time at most. */
        const val PAUSE_FACTOR = 4

        private const val FIRST_RETRY_MS = 2_000L
        private const val LAST_RETRY_MS = 300_000L

        /** Long enough for [MAX_LIVE_SIGNALS] commands to have their turn on an average adapter. */
        private const val MIN_FRESH_MS = 30_000L

        /** How long a value read with [command] is shown and recorded as the current one: twice its refresh time. */
        fun freshForMs(command: SignalCommand): Long = maxOf(MIN_FRESH_MS, (command.refreshSeconds * 2000).toLong())
    }
}
