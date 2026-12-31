package io.github.al0new0lf.carscanner.trip

import io.github.al0new0lf.carscanner.obd.BATTERY_VOLTAGE
import kotlin.time.Duration
import kotlin.time.Duration.Companion.minutes

/**
 * How long the car may stay silent before a trip ends by itself and the screen may turn off. Most cars
 * keep the OBD port powered after parking, so the adapter stays connected and a forgotten trip, or Live
 * tab, would drain both batteries. Long enough for what isn't the end of a trip: a start-stop system, a
 * stall at traffic lights, cranking.
 */
val CAR_SILENCE_LIMIT: Duration = 5.minutes

/** What the polling rounds say about the car. */
enum class CarPresence {
    Answering,

    /** No answer, but not for long: it may be back. */
    Silent,

    /** Silent for as long as [CAR_SILENCE_LIMIT]: parked, most likely. */
    Gone,
}

/** Tells from the polling rounds when the car has stopped answering. */
class CarSilence(private val limit: Duration = CAR_SILENCE_LIMIT) {

    /**
     * When the first round without an answer ended; null while the car answers. Not when the car last
     * answered: time without any round (a reconnection, a long request) says nothing about the car.
     */
    private var silentSinceMs: Long? = null

    /**
     * [values]: what the round read, per PID, null when unavailable. [nowMs]: a clock that is never set back.
     * [pids]: the values that matter. With only the adapter's own ones among them, the car is never taken
     * for silent: they come with the engine off too.
     * [modulesAnswered]: whether a module asked for a manufacturer value answered, if only to refuse; null if
     * none was asked, as in most rounds. Those values aren't in [values]: they are kept from round to round,
     * so they say nothing about this one.
     */
    fun onRound(
        values: Map<Int, String?>,
        nowMs: Long,
        pids: Set<Int> = values.keys,
        modulesAnswered: Boolean? = null,
    ): CarPresence {
        val carAnswered = modulesAnswered == true || values.any { (pid, value) -> pid != BATTERY_VOLTAGE && value != null }
        if (carAnswered || pids.none { it != BATTERY_VOLTAGE }) {
            silentSinceMs = null
            return CarPresence.Answering
        }
        val carAsked = modulesAnswered != null || values.keys.any { it != BATTERY_VOLTAGE }
        if (!carAsked && silentSinceMs == null) return CarPresence.Answering
        val since = silentSinceMs ?: nowMs.also { silentSinceMs = it }
        return if (nowMs - since >= limit.inWholeMilliseconds) CarPresence.Gone else CarPresence.Silent
    }

    /** The adapter is back. That takes an answer from the car too, so the silence starts over. */
    fun onReconnected() {
        silentSinceMs = null
    }
}
