package io.github.al0new0lf.carscanner.ui

import io.github.al0new0lf.carscanner.R
import io.github.al0new0lf.carscanner.obdb.readableCategories
import io.github.al0new0lf.obd.signalsets.SignalSet

/**
 * What to say when [CarDataState.signalSet] has nothing to read with the user's choices, for the model years that
 * can be entered: only what would help is suggested. Null if it has something.
 */
fun nothingToReadAdvice(carData: CarDataState, years: IntRange): UiText? {
    val set = carData.signalSet ?: return null
    if (set.hasValues(carData.modelYear, carData.includeUnverified)) return null
    return when {
        set.hasValues(carData.modelYear, includeUnverified = true) -> uiText(R.string.car_data_no_verified_values)
        years.any { set.hasValues(it, includeUnverified = true) } -> when (val year = carData.modelYear) {
            null -> uiText(R.string.car_data_no_values_without_year)
            else -> uiText(R.string.car_data_no_values_this_year, year)
        }
        carData.mayHaveSharedDefinitions() -> uiText(R.string.car_data_no_values_try_make)
        else -> uiText(R.string.car_data_no_values)
    }
}

private fun SignalSet.hasValues(year: Int?, includeUnverified: Boolean) =
    readableCategories(this, year, includeUnverified).isNotEmpty()

/** Whether the list of cars has this one's make alone. Until it is loaded, that isn't known. */
private fun CarDataState.mayHaveSharedDefinitions(): Boolean {
    val vehicle = vehicle ?: return false
    return !vehicle.makeWide &&
        vehicles?.any { it.makeWide && vehicle.repo.startsWith(it.repo + "-", ignoreCase = true) } != false
}
