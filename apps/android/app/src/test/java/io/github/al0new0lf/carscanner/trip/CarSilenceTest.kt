package io.github.al0new0lf.carscanner.trip

import io.github.al0new0lf.carscanner.obd.BATTERY_VOLTAGE
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class CarSilenceTest {

    private val limitMs = CAR_SILENCE_LIMIT.inWholeMilliseconds
    private val silence = CarSilence()

    private val answered = mapOf(RPM to "780", BATTERY_VOLTAGE to "14.1")
    /** Engine off: only the adapter still gives its value. */
    private val silent = mapOf(RPM to null, BATTERY_VOLTAGE to "12.4")

    @Test
    fun roundsAreWrittenWhileTheCarAnswers() {
        for (now in 0..3 * limitMs step 1_000) assertEquals(CarPresence.Answering, silence.onRound(answered, now))
    }

    @Test
    fun oneValueFromTheCarIsAnAnswer() {
        val round = mapOf(RPM to null, COOLANT to "85", BATTERY_VOLTAGE to null)
        assertEquals(CarPresence.Answering, CarSilence().onRound(round, 0))
    }

    @Test
    fun silentRoundsAreSkippedUntilTheLimitThenTheTripEnds() {
        silence.onRound(answered, 0)
        assertEquals(CarPresence.Silent, silence.onRound(silent, 1_000))
        assertEquals(CarPresence.Silent, silence.onRound(silent, 1_000 + limitMs - 1))
        assertEquals(CarPresence.Gone, silence.onRound(silent, 1_000 + limitMs))
    }

    @Test
    fun aCarThatNeverAnsweredEndsTheTripToo() {
        assertEquals(CarPresence.Silent, silence.onRound(silent, 0))
        assertEquals(CarPresence.Gone, silence.onRound(silent, limitMs))
    }

    @Test
    fun anAnswerResetsTheTime() {
        silence.onRound(silent, 0)
        assertEquals(CarPresence.Answering, silence.onRound(answered, limitMs - 1))
        assertEquals(CarPresence.Silent, silence.onRound(silent, limitMs))
        assertEquals(CarPresence.Silent, silence.onRound(silent, 2 * limitMs - 1))
        assertEquals(CarPresence.Gone, silence.onRound(silent, 2 * limitMs))
    }

    @Test
    fun aTripOfAdapterValuesOnlyNeverEnds() {
        val recorded = setOf(BATTERY_VOLTAGE)
        for (now in 0..3 * limitMs step limitMs) {
            assertEquals(CarPresence.Answering, silence.onRound(mapOf(BATTERY_VOLTAGE to "12.4"), now, recorded))
            // Neither when the adapter misses one, nor because of a value that is shown but not recorded.
            assertEquals(CarPresence.Answering, silence.onRound(mapOf(BATTERY_VOLTAGE to null, RPM to null), now, recorded))
        }
    }

    @Test
    fun silenceStartsOverAfterAReconnection() {
        silence.onRound(silent, 0)
        silence.onRound(silent, limitMs - 1)
        silence.onReconnected()
        val back = limitMs + 120_000
        assertEquals(CarPresence.Silent, silence.onRound(silent, back))
        assertEquals(CarPresence.Gone, silence.onRound(silent, back + limitMs))
    }

    @Test
    fun timeWithoutRoundsIsNotSilence() {
        silence.onRound(answered, 0)
        assertEquals(CarPresence.Silent, silence.onRound(silent, 2 * limitMs))
        assertEquals(CarPresence.Answering, silence.onRound(answered, 2 * limitMs + 1_000))
    }

    /** The Live tab: its values can change from one round to the next. */
    @Test
    fun aRoundThatAsksTheCarNothingIsNotSilence() {
        silence.onRound(silent, 0)
        assertEquals(CarPresence.Answering, silence.onRound(mapOf(BATTERY_VOLTAGE to "12.4"), limitMs))
        assertEquals(CarPresence.Silent, silence.onRound(silent, limitMs + 1_000))
    }

    // ---- Manufacturer values, read in turn: most rounds ask for none ----

    @Test
    fun aModuleThatAnswersIsTheCar() {
        assertEquals(CarPresence.Silent, silence.onRound(silent, 0))
        assertEquals(CarPresence.Answering, silence.onRound(silent, limitMs, modulesAnswered = true))
        assertEquals(CarPresence.Silent, silence.onRound(silent, limitMs + 1_000))
    }

    @Test
    fun aSilentModuleDoesNotEndATripWhoseCarAnswers() {
        val recorded = answered.keys + OIL
        for (now in 0..3 * limitMs step 10_000) {
            assertEquals(CarPresence.Answering, silence.onRound(answered, now, recorded, modulesAnswered = false))
        }
    }

    @Test
    fun roundsThatAskNothingSayNothing() {
        val recorded = setOf(OIL, BATTERY_VOLTAGE)
        val battery = mapOf(BATTERY_VOLTAGE to "12.4")
        for (now in 0..2 * limitMs step 10_000) {
            assertEquals(CarPresence.Answering, silence.onRound(battery, now, recorded, modulesAnswered = null))
        }
        // Once silent, the time goes on between two requests, which come less and less often.
        val since = 3 * limitMs
        assertEquals(CarPresence.Silent, silence.onRound(battery, since, recorded, modulesAnswered = false))
        assertEquals(CarPresence.Silent, silence.onRound(emptyMap(), since + 1_000, recorded, modulesAnswered = null))
        assertEquals(CarPresence.Gone, silence.onRound(battery, since + limitMs, recorded, modulesAnswered = null))
        assertEquals(CarPresence.Answering, silence.onRound(battery, since + limitMs, recorded, modulesAnswered = true))
    }

    private companion object {
        const val OIL = 0x2000
        const val RPM = 0x0C
        const val COOLANT = 0x05
    }
}
