package io.github.al0new0lf.carscanner.ui

import android.content.Context
import androidx.core.content.edit
import io.github.al0new0lf.carscanner.obdb.FIRST_LIVE_SIGNAL_KEY
import io.github.al0new0lf.carscanner.obdb.LivePin
import io.github.al0new0lf.carscanner.obdb.ObdbVehicle
import io.github.al0new0lf.carscanner.obdb.decodePins
import io.github.al0new0lf.carscanner.obdb.encodePins

/** The OBDb values the user put on the Live tab, for each car, kept across launches. */
class LivePinPrefs(context: Context) {

    private val prefs = context.getSharedPreferences("live_car_data", Context.MODE_PRIVATE)

    fun pins(vehicle: ObdbVehicle): List<LivePin> = prefs.getString(key(vehicle), null)?.let(::decodePins).orEmpty()

    fun setPins(vehicle: ObdbVehicle, pins: List<LivePin>) = prefs.edit {
        if (pins.isEmpty()) remove(key(vehicle)) else putString(key(vehicle), encodePins(pins))
    }

    /** A key no value had before, so that none inherits another's place, or being hidden. */
    fun newKey(): Int {
        val key = prefs.getInt(KEY_NEXT, FIRST_LIVE_SIGNAL_KEY)
        prefs.edit { putInt(KEY_NEXT, key + 1) }
        return key
    }

    private fun key(vehicle: ObdbVehicle) = "pins_${vehicle.repo}"

    private companion object {
        const val KEY_NEXT = "next_key"
    }
}
