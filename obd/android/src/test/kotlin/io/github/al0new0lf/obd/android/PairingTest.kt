package io.github.al0new0lf.obd.android

import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.currentTime
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.time.Duration.Companion.seconds

/** Android's pairing dialog needs a person, not a Bluetooth chip: 5 seconds aren't enough. */
@OptIn(ExperimentalCoroutinesApi::class)
class PairingTest {

    private val answer = CompletableDeferred<Int>()

    @Test
    fun theUserHasTimeToAcceptThePairing() = runTest {
        launch {
            delay(25.seconds)
            answer.complete(0)
        }
        assertEquals(0, awaitThroughPairing(answer, 5.seconds) { currentTime in 1_000..24_000 })
    }

    @Test
    fun aSilentAdapterFailsAsSoonAsBefore() = runTest {
        assertNull(awaitThroughPairing(answer, 5.seconds) { false })
        assertEquals(5_000L, currentTime)
    }

    @Test
    fun aPairingNobodyAcceptsEnds() = runTest {
        assertNull(awaitThroughPairing(answer, 5.seconds) { true })
        assertTrue("$currentTime", currentTime in 40_000..46_000)
    }

    @Test
    fun aRefusedPairingIsRecognised() {
        assertTrue(listOf(5, 15, 137).all(::needsPairing))
        assertFalse(listOf(0, 3, 133).any(::needsPairing))
    }
}
