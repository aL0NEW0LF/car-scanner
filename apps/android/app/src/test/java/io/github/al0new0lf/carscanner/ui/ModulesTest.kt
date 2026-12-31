package io.github.al0new0lf.carscanner.ui

import io.github.al0new0lf.carscanner.R
import io.github.al0new0lf.obd.DtcStatus
import io.github.al0new0lf.obd.ModuleAddress
import io.github.al0new0lf.obd.UdsTroubleCode
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Test

class ModulesTest {

    @Test
    fun parsesTheUsualWaysOfWritingAnAddressPair() {
        val abs = ModuleAddress(0x760, 0x768)
        for (text in listOf("760/768", "760 768", " 760 / 768 ", "0x760, 0x768", "760-768", "760,768")) {
            assertEquals(text, abs, parseModuleAddress(text))
        }
        assertEquals(ModuleAddress(0x714, 0x77E), parseModuleAddress("714/77e"))
    }

    @Test
    fun parsesLongerAddressesAndModuleAddresses() {
        val abs = ModuleAddress(0x18DA28F1, 0x18DAF128)
        for (text in listOf("18DA28F1/18DAF128", "18da28f1 18daf128", "0x18DA28F1, 0x18DAF128")) {
            assertEquals(text, abs, parseModuleAddress(text))
        }
        val bmw = ModuleAddress(0x6F1, 0x612, 0x12)
        for (text in listOf("6F1:12/612", "6f1:12 / 612:f1", "0x6F1:12, 0x612")) {
            assertEquals(text, bmw, parseModuleAddress(text))
        }
        assertEquals(ModuleAddress(0x750, 0x758, 0x2A, 0x2A), parseModuleAddress("750:2A/758:2A"))
    }

    @Test
    fun rejectsLongerAddressesThatCannotBeUsed() {
        val wrong = listOf(
            "18DA28F1", "18DA28F1/128", "7E0/18DAF110", "18DB33F1/18DAF110", "18DA28F1/18DA28F1", "08DA28F1/08DAF128",
            "FFFFFFFF/18DAF110", "18DA28F1:12/18DAF128", "6F1/612:F1", "6F1:1/612", "6F1:12/6F1", "6F1:/612", "6F1:123/612",
        )
        for (text in wrong) assertNull(text, parseModuleAddress(text))
    }

    @Test
    fun rejectsWhatIsNotAModuleAddressPair() {
        for (text in listOf("", "760", "760/", "7600/768", "76/768", "760/768/770", "GGG/768", "800/808", "7DF/7E8", "760/760")) {
            assertNull(text, parseModuleAddress(text))
        }
    }

    @Test
    fun formatsForDisplayAndStorageAndReadsItBack() {
        val cluster = ModuleAddress(0x714, 0x77E)
        assertEquals("714/77E", formatModuleAddress(cluster))
        assertEquals(cluster, parseModuleAddress(formatModuleAddress(cluster)))
        assertEquals("07A/082", formatModuleAddress(ModuleAddress(0x07A, 0x082)))

        // ModulePrefs separates them with commas.
        for (address in listOf(ModuleAddress.normalFixed(0x28), ModuleAddress(0x6F1, 0x612, 0x12), ModuleAddress(0x750, 0x758, 0x2A, 0x2A))) {
            assertEquals(address, parseModuleAddress(formatModuleAddress(address)))
            assertFalse(',' in formatModuleAddress(address))
        }
    }

    @Test
    fun aScanChecksWhatTheCarsBusCarries() {
        val abs = ModuleAddress(0x760, 0x768)
        val wideAbs = ModuleAddress.normalFixed(0x28)
        val engine = ModuleAddress.normalFixed(0x10)
        val state = ModulesState(userAddresses = listOf(abs, wideAbs, ModuleAddress.ENGINE))

        val on11Bit = moduleCandidates(ModuleAddress.OBD_ECUS, state) { it.request <= 0x7FF }
        assertEquals(ModuleAddress.OBD_ECUS + abs, on11Bit.toCheck)
        assertEquals(listOf(wideAbs), on11Bit.forAnotherBus)
        assertEquals("7E0 is an OBD address anyway", listOf(abs), on11Bit.added)

        val on29Bit = moduleCandidates(listOf(engine), state.copy(demoAddresses = listOf(engine))) { it.request > 0x7FF }
        assertEquals(listOf(engine, wideAbs), on29Bit.toCheck)
        assertEquals(listOf(abs, ModuleAddress.ENGINE), on29Bit.forAnotherBus)
        assertEquals(listOf(wideAbs), on29Bit.added)

        // K-line: nothing to check, and only the user's own addresses are worth a word.
        val onKLine = moduleCandidates(ModuleAddress.OBD_ECUS, state) { false }
        assertEquals(emptyList<ModuleAddress>(), onKLine.toCheck)
        assertEquals(state.userAddresses, onKLine.forAnotherBus)
    }

    @Test
    fun findsTheEnginesAddress() {
        val gearbox = ModuleAddress.normalFixed(0x18)
        assertEquals(ModuleAddress.ENGINE, engineAddress(ModuleAddress.OBD_ECUS))
        assertEquals(ModuleAddress.normalFixed(0x10), engineAddress(listOf(gearbox, ModuleAddress.normalFixed(0x10))))
        assertEquals(ModuleAddress.normalFixed(0x0E), engineAddress(listOf(ModuleAddress.normalFixed(0x0E))))
        assertEquals("unknown: none is left out", ModuleAddress.ENGINE, engineAddress(listOf(gearbox, ModuleAddress.normalFixed(0x0E))))
    }

    @Test
    fun labelsTheStatusOfAModuleCode() {
        assertEquals(listOf(R.string.dtc_status_failing_now, R.string.dtc_status_stored, R.string.dtc_status_warning_light), dtcStatusLabels(DtcStatus(0x89)))
        assertEquals(listOf(R.string.dtc_status_not_failing_now, R.string.dtc_status_stored), dtcStatusLabels(DtcStatus(0x28)))
        assertEquals(listOf(R.string.dtc_status_pending), dtcStatusLabels(DtcStatus(0x24)))
        // Stored, and its test hasn't run since the ignition came on: nobody knows whether it still fails.
        assertEquals(listOf(R.string.dtc_status_not_retested, R.string.dtc_status_stored), dtcStatusLabels(DtcStatus(0x48)))
        assertEquals(listOf(R.string.dtc_status_failing_now, R.string.dtc_status_pending), dtcStatusLabels(DtcStatus(0x05)))
        assertEquals(emptyList<Int>(), dtcStatusLabels(DtcStatus(0x00)))
        // Failed since the clear, but neither now nor stored: what else would say why it is listed?
        assertEquals(listOf(R.string.dtc_status_failed_earlier), dtcStatusLabels(DtcStatus(0x20)))
        assertEquals(listOf(R.string.dtc_status_failed_earlier), dtcStatusLabels(DtcStatus(0x62)))
        assertEquals(listOf(R.string.dtc_status_failed_earlier, R.string.dtc_status_warning_light), dtcStatusLabels(DtcStatus(0xA0)))
    }

    @Test
    fun theSameCodeTwiceIsToldApart() {
        fun details(failureType: Int) =
            moduleCodeDetails(UdsTroubleCode("C0035", failureType, DtcStatus(0x09))).map { it.inEnglish() }
        assertEquals(listOf("Failure type 15", "Failing now", "Stored"), details(0x15))
        assertEquals(listOf("Failure type 1C", "Failing now", "Stored"), details(0x1C))
        // 00: the module says nothing about how it fails.
        assertEquals(listOf("Failing now", "Stored"), details(0))
    }
}
