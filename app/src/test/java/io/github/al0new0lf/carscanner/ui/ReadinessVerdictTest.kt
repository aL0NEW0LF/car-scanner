package io.github.al0new0lf.carscanner.ui

import io.github.al0new0lf.carscanner.ui.screens.readinessVerdict
import io.github.al0new0lf.obd.Readiness
import org.junit.Assert.assertEquals
import org.junit.Test

class ReadinessVerdictTest {

    /** The symbol and headline for the 4 data bytes of PID 01. */
    private fun verdict(vararg bytes: Int): String =
        readinessVerdict(Readiness.parse(bytes.toList())).let { "${it.symbol} ${it.headline.inEnglish()}" }

    @Test
    fun saysWhetherTheMonitorsAreComplete() {
        assertEquals("✓ Ready: all 7 supported monitors complete", verdict(0x00, 0x07, 0x65, 0x00))
        assertEquals("! Not ready: 2 of 7 monitors incomplete", verdict(0x00, 0x07, 0x65, 0x05))
    }

    @Test
    fun aCarWithoutSelfTestsIsNotReady() {
        assertEquals("i The car reports no self-tests", verdict(0x00, 0x00, 0x00, 0x00))
    }

    @Test
    fun aLitLightMattersMost() {
        assertEquals("✕ Check-engine light ON (2 stored codes)", verdict(0x82, 0x07, 0x65, 0x05))
        assertEquals("✕ Check-engine light ON (1 stored code)", verdict(0x81, 0x00, 0x00, 0x00))
    }
}
