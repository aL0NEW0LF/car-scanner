package io.github.al0new0lf.carscanner.ui

import io.github.al0new0lf.carscanner.R
import io.github.al0new0lf.obd.AdapterInfo
import io.github.al0new0lf.obd.ModuleAddress

/** Said above the tabs until the user has read it. */
data class CarNotice(val title: UiText, val text: UiText)

/**
 * Once a car is connected that isn't the one before, or may not be: nothing that was read from that one stays.
 * What the user chose, such as the car on the Car data tab, does. [demoAddresses]: the modules of a simulated car.
 */
internal fun UiState.forNewCar(info: AdapterInfo, demoAddresses: List<ModuleAddress>, notice: CarNotice?): UiState = copy(
    live = emptyMap(),
    history = emptyMap(),
    roundMs = null,
    carGone = false,
    dtc = DtcState(),
    monitorTests = MonitorTestsState(),
    modules = ModulesState(userAddresses = modules.userAddresses, demoAddresses = demoAddresses),
    carData = carData.withYearFromVin(info.vin).copy(reading = false, done = 0, total = 0, values = emptyList(), message = null),
    check = CheckState(),
    console = emptyList(),
    consoleBusy = false,
    carNotice = notice,
)

/** The adapter came back in another car. [tripEnded]: one was being recorded. [carChosen]: on the Car data tab. */
internal fun otherCarNotice(tripEnded: Boolean, carChosen: Boolean) = CarNotice(
    title = uiText(R.string.other_car_title),
    text = UiText.Joined(
        listOfNotNull(
            uiText(R.string.other_car_results_gone),
            if (tripEnded) uiText(R.string.other_car_trip_saved) else null,
            if (carChosen) uiText(R.string.other_car_car_data) else null,
        ),
    ),
)

/** It may have, but that can't be told: everything goes on as with the same car. */
internal fun maybeOtherCarNotice() =
    CarNotice(title = uiText(R.string.maybe_other_car_title), text = uiText(R.string.maybe_other_car_text))
