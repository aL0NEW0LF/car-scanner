package io.github.al0new0lf.carscanner.ui

import io.github.al0new0lf.carscanner.R
import io.github.al0new0lf.carscanner.obdb.ObdbVehicle
import io.github.al0new0lf.obd.signalsets.SignalSet
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** A car without anything to read: what is suggested must be able to help. */
class CarDataAdviceTest {

    private val years = 1990..2027

    private fun set(more: String?) = SignalSet.parse(
        if (more == null) """{ "commands": [] }""" else """
        { "commands": [ { "hdr": "7E0", "cmd": {"22": "F40C"}, "freq": 1, $more
            "signals": [{"id": "RPM", "name": "Speed", "fmt": {"len": 16, "max": 9000, "unit": "rpm"}}]} ]}
        """,
    )

    private fun advice(more: String?, state: CarDataState = CarDataState(vehicle = ObdbVehicle("Seat-Ibiza"))) =
        nothingToReadAdvice(state.copy(signalSet = set(more)), years)

    private val ibiza = CarDataState(vehicle = ObdbVehicle("Seat-Ibiza"))

    @Test
    fun `nothing is said when there is something to read, or no definitions yet`() {
        assertNull(advice(""))
        assertNull(nothingToReadAdvice(ibiza, years))
    }

    @Test
    fun `unverified definitions are only suggested when there are some`() {
        assertEquals(uiText(R.string.car_data_no_verified_values), advice(""""dbg": true,"""))
        assertEquals(uiText(R.string.car_data_no_values_try_make), advice(null))
    }

    @Test
    fun `values for other years ask for the year`() {
        val from2016 = """"filter": {"from": 2016},"""
        assertEquals(uiText(R.string.car_data_no_values_without_year), advice(from2016))
        assertEquals(uiText(R.string.car_data_no_values_this_year, 2012), advice(from2016, ibiza.copy(modelYear = 2012)))
        assertNull(advice(from2016, ibiza.copy(modelYear = 2016)))
    }

    @Test
    fun `the make is only suggested when it may have definitions of its own`() {
        val listed = listOf(ObdbVehicle("Seat-Ibiza"), ObdbVehicle("SEAT"))
        assertEquals(uiText(R.string.car_data_no_values_try_make), advice(null, ibiza.copy(vehicles = listed)))
        assertEquals(uiText(R.string.car_data_no_values), advice(null, ibiza.copy(vehicles = listed.take(1))))
        assertEquals(uiText(R.string.car_data_no_values), advice(null, CarDataState(vehicle = ObdbVehicle("SEAT"))))
    }
}
