package io.github.al0new0lf.carscanner.ui

import org.junit.Assert.assertEquals
import org.junit.Test

class ModelYearTest {

    // Synthetic VINs: only the 10th character matters, C for 2012 and F for 2015.
    private val vin2012 = "XXXXXXXXXCXXXXXXX"
    private val vin2015 = "XXXXXXXXXFXXXXXXX"
    private val vinWithoutYear = "XXXXXXXXX0XXXXXXX"

    private val typed = CarDataState(modelYear = 2009)
    private val guessed = CarDataState(modelYear = 2012, modelYearFromVin = true)
    private val none = CarDataState()

    @Test
    fun theFirstCarsYearIsGuessed() {
        assertEquals(guessed, none.withYearFromVin(vin2012))
        assertEquals(none, none.withYearFromVin(null))
    }

    @Test
    fun aTypedYearIsKept() {
        for (vin in listOf(vin2012, vinWithoutYear, null)) assertEquals(typed, typed.withYearFromVin(vin))
    }

    @Test
    fun anotherCarsGuessIsReplaced() {
        assertEquals(CarDataState(modelYear = 2015, modelYearFromVin = true), guessed.withYearFromVin(vin2015))
        assertEquals(guessed, guessed.withYearFromVin(vin2012))
    }

    @Test
    fun anotherCarsGuessIsClearedWithoutANewOne() {
        assertEquals(none, guessed.withYearFromVin(null))
        assertEquals(none, guessed.withYearFromVin(vinWithoutYear))
    }
}
