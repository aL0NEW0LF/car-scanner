package io.github.al0new0lf.carscanner.trip

import io.github.al0new0lf.carscanner.R
import io.github.al0new0lf.carscanner.obd.DASHBOARD_PIDS
import io.github.al0new0lf.obd.signalsets.SignalUnits
import org.junit.Assert.assertEquals
import org.junit.Test

class TripValueNameTest {

    @Test
    fun everyValueOfTheAppGetsItsLabelBack() {
        for (pid in DASHBOARD_PIDS) {
            assertEquals(TripValueName(pid.label, pid.name, pid.unit), TripValueName.of(TripCsv.header(pid.name, pid.unit)))
        }
    }

    @Test
    fun unitsOfEarlierVersionsAreKnown() {
        assertEquals(TripValueName(R.string.pid_engine_speed, "Engine speed", "rpm"), TripValueName.of("Engine speed (RPM)"))
    }

    @Test
    fun unitsAreWrittenAsOnTheLiveTab() {
        // All that the library has a symbol for, by their names in the OBDb.
        val names = listOf(
            "celsius", "fahrenheit", "degrees", "newtonMeters", "poundFoot", "inchPound", "ohms", "kiloohms", "megaohms", "milliohms",
            "microohms", "microhertz", "metersPerSecondSquared", "metersPerSecond", "kilowattHoursPer100Kilometers", "gallons", "psi",
            "milligramsPerStroke", "percent", "rpm", "seconds",
        )
        for (unit in names.map(SignalUnits::symbol)) assertEquals(unit, TripValueName.of(TripCsv.header("X", unit)).unit)
    }

    @Test
    fun otherColumnsKeepTheirNameAndUnit() {
        assertEquals(TripValueName(null, "Oil temperature", "°C"), TripValueName.of("Oil temperature (degC)"))
        assertEquals(TripValueName(null, "Average use", "kWh/100 km"), TripValueName.of("Average use (kWh/100 km)"))
        assertEquals(TripValueName(null, "Tyre pressure (front left)", ""), TripValueName.of("Tyre pressure (front left)"))
        assertEquals(TripValueName(null, "Tyre pressure (front left)", "bar"), TripValueName.of("Tyre pressure (front left) (bar)"))
        assertEquals(TripValueName(null, "Oil temp [CAR_EOT]", "°C"), TripValueName.of("Oil temp [CAR_EOT] (degC)"))
        for (name in listOf("Gear", "", "(x)", "Odd ()", "Odd (x) y")) {
            assertEquals(TripValueName(null, name, ""), TripValueName.of(name))
        }
        assertEquals("another unit isn't the app's value", null, TripValueName.of("Vehicle speed (mph)").label)
    }
}
