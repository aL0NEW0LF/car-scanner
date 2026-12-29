package io.github.al0new0lf.carscanner.ui

import io.github.al0new0lf.carscanner.R
import io.github.al0new0lf.carscanner.ui.screens.ltr
import io.github.al0new0lf.obd.AdapterCapability
import io.github.al0new0lf.obd.AdapterFamily
import io.github.al0new0lf.obd.AdapterIdentity
import io.github.al0new0lf.obd.ModuleAddress
import io.github.al0new0lf.obd.signalsets.SignalSet
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class AdapterTextsTest {

    private fun identity(vararg capabilities: Pair<AdapterCapability, Boolean>) =
        AdapterIdentity(AdapterFamily.CLONE, null, null, mapOf(*capabilities))

    private val limited = identity(AdapterCapability.EXTENDED_ADDRESSING to false, AdapterCapability.CUSTOM_FLOW_CONTROL to false)

    @Test
    fun warnsOnlyAboutWhatTheAdapterRefused() {
        val all = AdapterFeature.entries.toSet()
        assertNull("not asked yet", adapterWarning(null, all))
        assertNull("unknown", adapterWarning(identity(), all))
        assertNull("nothing special needed", adapterWarning(limited, emptySet()))
        val capable = identity(AdapterCapability.EXTENDED_ADDRESSING to true, AdapterCapability.CUSTOM_FLOW_CONTROL to true)
        assertNull(adapterWarning(capable, all))
    }

    @Test
    fun saysOneThingTheMostLimitingFirst() {
        assertEquals(
            uiText(R.string.adapter_warning_offset_scan),
            adapterWarning(limited, setOf(AdapterFeature.OffsetModuleScan)),
        )
        val carData = setOf(AdapterFeature.OffsetCarData, AdapterFeature.ExtendedCarData)
        assertEquals(uiText(R.string.adapter_warning_extended_car_data), adapterWarning(limited, carData))
        val noFlowControl = identity(AdapterCapability.EXTENDED_ADDRESSING to true, AdapterCapability.CUSTOM_FLOW_CONTROL to false)
        assertEquals(uiText(R.string.adapter_warning_offset_car_data), adapterWarning(noFlowControl, carData))
    }

    @Test
    fun aScanNeedsFlowControlOnlyForAddressesNot8Apart() {
        assertEquals(emptySet<AdapterFeature>(), moduleScanFeatures(ModuleAddress.OBD_ECUS + ModuleAddress(0x760, 0x768)))
        assertEquals(setOf(AdapterFeature.OffsetModuleScan), moduleScanFeatures(listOf(ModuleAddress(0x714, 0x77E))))
        // On 29-bit CAN the standard's pairs swap the two addresses, and the others need it.
        assertEquals(emptySet<AdapterFeature>(), moduleScanFeatures(listOf(ModuleAddress.normalFixed(0x28))))
        assertEquals(setOf(AdapterFeature.OffsetModuleScan), moduleScanFeatures(listOf(ModuleAddress(0x1DD01635, 0x1EC6AE80))))
        assertEquals(emptySet<AdapterFeature>(), moduleScanFeatures(listOf(ModuleAddress(0x6F1, 0x612, 0x12))))
    }

    @Test
    fun carDataNeedsDependOnTheDefinitions() {
        fun features(addressing: String) = carDataFeatures(
            SignalSet.parse(
                """{"commands": [{$addressing, "cmd": {"22": "1234"}, "freq": 1,
                    "signals": [{"id": "A", "name": "A", "fmt": {"len": 8, "max": 255, "unit": "scalar"}}]}]}""",
            ).commandsFor(null),
        )
        assertEquals(emptySet<AdapterFeature>(), features(""""hdr": "7E0", "rax": "7E8""""))
        assertEquals(setOf(AdapterFeature.OffsetCarData), features(""""hdr": "714", "rax": "77E""""))
        // The adapter's own flow control message lacks the extended address.
        val both = setOf(AdapterFeature.ExtendedCarData, AdapterFeature.OffsetCarData)
        assertEquals(both, features(""""hdr": "6F1", "rax": "612", "eax": "12""""))
    }

    @Test
    fun namesTheAdapterInPlainWords() {
        fun stn(description: String?) = adapterTypeText(AdapterIdentity(AdapterFamily.STN, "STN2255 v5.10.3", description, emptyMap()))
        assertEquals(uiText(R.string.adapter_type, ltr("OBDLink MX+ (STN2255)")), stn("OBDLink MX+ r3.2.1"))
        assertEquals(uiText(R.string.adapter_type, ltr("STN2255")), stn("STN2255 r1.0"))
        assertEquals(uiText(R.string.adapter_type, ltr("STN2255")), stn("OBDII to RS232 Interpreter"))
        assertEquals(uiText(R.string.adapter_type, ltr("STN2255")), stn(null))
        assertEquals(uiText(R.string.adapter_type_clone), adapterTypeText(limited))
        assertNull(adapterTypeText(AdapterIdentity(AdapterFamily.UNKNOWN, null, null, emptyMap())))
    }
}
