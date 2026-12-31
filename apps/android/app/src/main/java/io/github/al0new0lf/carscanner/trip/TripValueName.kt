package io.github.al0new0lf.carscanner.trip

import androidx.annotation.StringRes
import io.github.al0new0lf.carscanner.obd.DASHBOARD_PIDS

/**
 * What to call a column of a trip file on screen: [label] for a value the app knows, otherwise [name] as
 * it is in the file. [unit] is as the rest of the app writes it, e.g. "°C".
 */
data class TripValueName(@param:StringRes val label: Int?, val name: String, val unit: String) {
    companion object {
        /** The other way round from [TripCsv.header]. */
        fun of(header: String): TripValueName {
            // Ignoring case: units were once written "RPM" and "Km/h".
            DASHBOARD_PIDS.firstOrNull { TripCsv.header(it.name, it.unit).equals(header, ignoreCase = true) }
                ?.let { return TripValueName(it.label, it.name, it.unit) }
            val open = header.lastIndexOf(" (")
            if (open <= 0 || !header.endsWith(")")) return TripValueName(null, header, "")
            val unit = header.substring(open + 2, header.length - 1)
            // "Tyre pressure (front left)" has no unit, but "kWh/100 km" is one.
            if (unit.isEmpty() || (' ' in unit && '/' !in unit)) return TripValueName(null, header, "")
            return TripValueName(null, header.substring(0, open), symbolOf(unit))
        }

        /** The ASCII unit of a header as it was on the Live tab. */
        private fun symbolOf(unit: String): String = unit
            .replace("deg", "°")
            .replace("Ohm", "Ω")
            .replace(PRODUCT, "·")
            .replace(MICRO, "µ")
            .replace("/s2", "/s²")

        /** "N.m" */
        private val PRODUCT = Regex("(?<=[A-Za-z])\\.(?=[A-Za-z])")

        /** "uHz" */
        private val MICRO = Regex("^u(?=(Hz|Ω|[AVWFHsgm])$)")
    }
}
