package io.github.al0new0lf.carscanner.obd

import androidx.annotation.StringRes
import io.github.al0new0lf.carscanner.R
import io.github.al0new0lf.carscanner.obdb.LiveSignal
import io.github.al0new0lf.carscanner.ui.UiText
import io.github.al0new0lf.carscanner.ui.rawText
import io.github.al0new0lf.carscanner.ui.uiText
import io.github.al0new0lf.obd.AdapterInfo
import io.github.al0new0lf.obd.ObdClient
import io.github.al0new0lf.obd.ObdTimeoutException
import io.github.al0new0lf.obd.PidValue
import io.github.al0new0lf.obd.Pids
import java.util.Locale

/**
 * Key of the battery voltage on the dashboard. The adapter measures it (ATRV) rather than the ECU,
 * so it has no PID; mode 01 PIDs are 00–FF, so this can't clash with one.
 */
const val BATTERY_VOLTAGE = 0x1000

/**
 * A value shown on the dashboard: a standard mode 01 PID, [BATTERY_VOLTAGE], or a manufacturer value
 * from the OBDb. [pid] is the key for the live value, its history, the user's layout and the trip CSV
 * column; a manufacturer value has a [LiveSignal.key] instead of a PID.
 *
 * @property name English, for the trip CSV header: a file read by tools keeps the same columns in
 *   every language.
 * @property label the name shown in the app, in the user's language; 0 for a manufacturer value, whose
 *   name is the OBDb's, in English. [title] covers both.
 * @property signal how to read a manufacturer value; null for the others.
 */
class LivePid(val pid: Int, val name: String, @param:StringRes val label: Int, val signal: LiveSignal? = null) {
    constructor(signal: LiveSignal) : this(signal.key, signal.signal.name, 0, signal)

    val title: UiText get() = if (signal == null) uiText(label) else rawText(name)

    /** Read from the adapter with ATRV rather than asked from the ECU. */
    val fromAdapter: Boolean get() = pid == BATTERY_VOLTAGE

    /** Unit from the OBD library's decoder table or the OBDb, e.g. "°C". */
    val unit: String get() = signal?.signal?.unitSymbol ?: if (fromAdapter) "V" else Pids[pid]?.unit.orEmpty()

    /** False for a state or a text, which has no chart. */
    val hasChart: Boolean get() = signal?.isNumber != false
}

/**
 * Candidate dashboard values, in default display order. Only the ones this car and adapter provide are
 * polled (see [availableDashboardPids]). On CAN, PIDs are read 6 per request (roughly 50–150 ms each
 * with an ELM327 clone); on K-line every PID is its own request, so each one slows the refresh rate.
 */
val DASHBOARD_PIDS: List<LivePid> = listOf(
    LivePid(0x0C, "Engine speed", R.string.pid_engine_speed),
    LivePid(0x0D, "Vehicle speed", R.string.pid_vehicle_speed),
    LivePid(0x05, "Coolant temp", R.string.pid_coolant_temp),
    LivePid(0x04, "Engine load", R.string.pid_engine_load),
    LivePid(0x11, "Throttle", R.string.pid_throttle),
    LivePid(0x0B, "Intake pressure", R.string.pid_intake_pressure),
    LivePid(0x0F, "Intake air temp", R.string.pid_intake_air_temp),
    LivePid(0x10, "Air flow (MAF)", R.string.pid_maf),
    LivePid(0x0E, "Timing advance", R.string.pid_timing_advance),
    LivePid(0x06, "Short fuel trim B1", R.string.pid_short_fuel_trim_b1),
    LivePid(0x07, "Long fuel trim B1", R.string.pid_long_fuel_trim_b1),
    LivePid(0x14, "O2 sensor B1S1", R.string.pid_o2_sensor_b1s1),
    LivePid(0x15, "O2 sensor B1S2", R.string.pid_o2_sensor_b1s2),
    LivePid(0x3C, "Catalyst temp B1S1", R.string.pid_catalyst_temp),
    LivePid(BATTERY_VOLTAGE, "Battery voltage", R.string.pid_battery_voltage),
    LivePid(0x42, "ECU voltage", R.string.pid_ecu_voltage),
    LivePid(0x46, "Ambient temp", R.string.pid_ambient_temp),
    LivePid(0x33, "Barometric pressure", R.string.pid_barometric_pressure),
    LivePid(0x2F, "Fuel level", R.string.pid_fuel_level),
    LivePid(0x5C, "Oil temp", R.string.pid_oil_temp),
    LivePid(0x1F, "Time since start", R.string.pid_time_since_start),
)

/** The dashboard values this connection can show: PIDs the ECU supports, and the battery if the adapter reported it. */
fun availableDashboardPids(info: AdapterInfo): List<LivePid> = DASHBOARD_PIDS.filter {
    if (it.fromAdapter) info.batteryVoltage != null else it.pid in info.supportedPids
}

/** The adapter's battery reading as a dashboard value: one decimal, the resolution adapters report. */
fun batteryVoltageValue(volts: Double): PidValue =
    PidValue(BATTERY_VOLTAGE, "Battery voltage", volts, String.format(Locale.ROOT, "%.1f", volts), "V")

/**
 * [ObdClient.readPids], with no values from an adapter that doesn't finish its replies: a round of polling, or a check,
 * goes on with what else can be read. Only a lost connection is thrown.
 */
internal suspend fun ObdClient.readPidsOrNone(pids: Collection<Int>): Map<Int, PidValue> = try {
    readPids(pids)
} catch (_: ObdTimeoutException) {
    emptyMap()
}
