package io.github.al0new0lf.carscanner.ui

import io.github.al0new0lf.carscanner.R
import io.github.al0new0lf.carscanner.obd.DASHBOARD_PIDS
import io.github.al0new0lf.obd.simulator.DemoScenario

/*
 * The OBD library speaks English: its readiness monitor names, code systems, value names, connection steps and
 * reasons for not sending a typed command or not connecting are fixed texts.
 * They are matched here to translated resources; a text the app doesn't know yet (a newer library)
 * is shown as the library wrote it.
 */

private val MONITORS = mapOf(
    "Misfire" to R.string.monitor_misfire,
    "Fuel system" to R.string.monitor_fuel_system,
    "Components" to R.string.monitor_components,
    "Catalyst" to R.string.monitor_catalyst,
    "Heated catalyst" to R.string.monitor_heated_catalyst,
    "Evaporative system (EVAP)" to R.string.monitor_evap,
    "Secondary air system" to R.string.monitor_secondary_air,
    "A/C refrigerant" to R.string.monitor_ac_refrigerant,
    "Oxygen sensor" to R.string.monitor_oxygen_sensor,
    "Oxygen sensor heater" to R.string.monitor_oxygen_sensor_heater,
    "EGR / VVT system" to R.string.monitor_egr_vvt,
    "NMHC catalyst" to R.string.monitor_nmhc_catalyst,
    "NOx / SCR aftertreatment" to R.string.monitor_nox_scr,
    "Boost pressure" to R.string.monitor_boost_pressure,
    "Exhaust gas sensor" to R.string.monitor_exhaust_gas_sensor,
    "Particulate filter (DPF)" to R.string.monitor_dpf,
)

/** A readiness monitor's name ([io.github.al0new0lf.obd.Monitor.name]) in the user's language. */
fun monitorLabel(name: String): UiText = MONITORS[name]?.let { uiText(it) } ?: rawText(name)

private val CODE_SYSTEMS = mapOf(
    "Powertrain · manufacturer-specific" to R.string.code_system_manufacturer,
    "Powertrain · cylinder deactivation" to R.string.code_system_cylinder_deactivation,
    "Powertrain · fuel, air or emissions" to R.string.code_system_fuel_air_emissions,
    "Fuel and air metering" to R.string.code_system_fuel_air,
    "Ignition system or misfire" to R.string.code_system_ignition,
    "Auxiliary emission controls" to R.string.code_system_emissions,
    "Vehicle speed, idle control and auxiliary inputs" to R.string.code_system_speed_idle,
    "Auxiliary inputs" to R.string.code_system_auxiliary_inputs,
    "Computer and output circuits" to R.string.code_system_computer,
    "Transmission" to R.string.code_system_transmission,
    "Hybrid propulsion" to R.string.code_system_hybrid,
    "Powertrain" to R.string.code_system_powertrain,
    "Chassis (ABS, steering, suspension)" to R.string.code_system_chassis,
    "Body (airbag, comfort, lighting)" to R.string.code_system_body,
    "Network communication" to R.string.code_system_network,
    "Unknown" to R.string.code_system_unknown,
)

/** The part of the car a fault code is about ([io.github.al0new0lf.obd.DtcInfo.system]), in the user's language. */
fun codeSystemLabel(system: String): UiText = CODE_SYSTEMS[system]?.let { uiText(it) } ?: rawText(system)

/** Names of the values that a freeze frame can have; the Live tab has the others. */
private val FRAME_NAMES = mapOf(
    0x03 to R.string.frame_fuel_system,
    0x08 to R.string.frame_short_fuel_trim_b2,
    0x09 to R.string.frame_long_fuel_trim_b2,
    0x0A to R.string.frame_fuel_pressure,
    0x21 to R.string.frame_distance_light_on,
    0x22 to R.string.frame_rail_pressure_relative,
    0x23 to R.string.frame_rail_pressure,
    0x2C to R.string.frame_commanded_egr,
    0x30 to R.string.frame_warm_ups,
    0x31 to R.string.frame_distance_since_clear,
    0x3C to R.string.frame_catalyst_temp,
    0x43 to R.string.frame_absolute_load,
    0x44 to R.string.frame_commanded_lambda,
    0x45 to R.string.frame_relative_throttle,
    0x47 to R.string.frame_throttle_b,
    0x49 to R.string.frame_pedal_d,
    0x4A to R.string.frame_pedal_e,
    0x4C to R.string.frame_commanded_throttle,
    0x4D to R.string.frame_time_light_on,
    0x4E to R.string.frame_time_since_clear,
    0x52 to R.string.frame_ethanol,
    0x5A to R.string.frame_relative_pedal,
    0x5E to R.string.frame_fuel_rate,
)

/** The name of a value of a freeze frame, as on the Live tab if it has it. [name] is the library's. */
fun pidLabel(pid: Int, name: String): UiText =
    DASHBOARD_PIDS.firstOrNull { it.pid == pid }?.title ?: FRAME_NAMES[pid]?.let { uiText(it) } ?: rawText(name)

private val FUEL_SYSTEM_STATES = mapOf(
    "Not reported" to R.string.fuel_system_not_reported,
    "Open loop: engine still cold" to R.string.fuel_system_open_cold,
    "Closed loop (normal, using O2 sensor)" to R.string.fuel_system_closed,
    "Open loop: load or deceleration" to R.string.fuel_system_open_load,
    "Open loop: system fault" to R.string.fuel_system_open_fault,
    "Closed loop with a fault in the feedback (O2 sensor)" to R.string.fuel_system_closed_fault,
)

/** A value that is a state, not a number: the fuel system's ([io.github.al0new0lf.obd.Pids.fuelSystemStatus]). */
fun stateText(text: String): UiText = FUEL_SYSTEM_STATES[text]?.let { uiText(it) } ?: rawText(text)

private val STATUS = Regex("""\(status (\d+)\)""")

/** Why [io.github.al0new0lf.obd.android.BleConnector] couldn't connect, as part of a sentence. */
fun bleFailureReason(message: String): UiText = when {
    "no serial service" in message -> uiText(R.string.msg_reason_not_an_adapter)
    "has to be paired" in message -> uiText(R.string.msg_reason_needs_pairing)
    else -> STATUS.find(message)?.let { uiText(R.string.msg_reason_bluetooth_error, it.groupValues[1]) }
        ?: uiText(R.string.msg_reason_adapter_unreachable)
}

private val SCAN_ERROR = Regex("""\(error (\d+)\)""")

/** Why [io.github.al0new0lf.obd.android.BleScanner] couldn't scan, as part of a sentence. */
fun bleScanFailureReason(e: Exception): UiText {
    val message = e.message.orEmpty()
    return when {
        message == "Bluetooth is off" -> uiText(R.string.msg_reason_bluetooth_off)
        else -> SCAN_ERROR.find(message)?.let { uiText(R.string.msg_reason_bluetooth_error, it.groupValues[1]) }
            ?: rawText(message.ifEmpty { e.javaClass.simpleName })
    }
}

private val STEPS = mapOf(
    "Opening connection…" to R.string.step_opening,
    "Resetting adapter…" to R.string.step_resetting,
    "Configuring adapter…" to R.string.step_configuring,
    "Searching for the car's protocol…" to R.string.step_searching_protocol,
    "Reading vehicle info…" to R.string.step_reading_info,
)

// No else branch: a new scenario in the simulator doesn't compile until it has its texts.
/** A demo adapter's name, in the user's language. */
fun demoName(scenario: DemoScenario): UiText = uiText(
    when (scenario) {
        DemoScenario.IBIZA_RUNNING -> R.string.demo_ibiza_running
        DemoScenario.CODES_CLEARED -> R.string.demo_codes_cleared
        DemoScenario.FLAKY_CLONE -> R.string.demo_flaky_clone
        DemoScenario.IGNITION_OFF -> R.string.demo_ignition_off
        DemoScenario.CAN_29_BIT -> R.string.demo_can_29_bit
        DemoScenario.GEARBOX_FAULT -> R.string.demo_gearbox_fault
    },
)

/** What a demo adapter simulates, in the user's language. */
fun demoDescription(scenario: DemoScenario): UiText = uiText(
    when (scenario) {
        DemoScenario.IBIZA_RUNNING -> R.string.demo_ibiza_running_description
        DemoScenario.CODES_CLEARED -> R.string.demo_codes_cleared_description
        DemoScenario.FLAKY_CLONE -> R.string.demo_flaky_clone_description
        DemoScenario.IGNITION_OFF -> R.string.demo_ignition_off_description
        DemoScenario.CAN_29_BIT -> R.string.demo_can_29_bit_description
        DemoScenario.GEARBOX_FAULT -> R.string.demo_gearbox_fault_description
    },
)

private val CONTACTING = Regex("""Contacting the car \((.+)\)…""")

/** A step of [io.github.al0new0lf.carscanner.obd.AdapterLink.connect] in the user's language. */
fun connectStepText(step: String): UiText {
    STEPS[step]?.let { return uiText(it) }
    CONTACTING.matchEntire(step)?.let { return uiText(R.string.step_contacting, it.groupValues[1]) }
    return rawText(step)
}

private val CHANGES_SETTINGS = Regex("""(.+) changes adapter settings this session relies on; reconnect instead""")
private val HIDES_WRITES = Regex("""After (.+), a harmless request could change the car's state""")

/** Why [io.github.al0new0lf.obd.ObdClient.sendRaw] didn't send a command, in the user's language. */
fun commandNotSentText(message: String): UiText {
    CHANGES_SETTINGS.matchEntire(message)?.let { return uiText(R.string.msg_console_changes_settings, it.groupValues[1]) }
    HIDES_WRITES.matchEntire(message)?.let { return uiText(R.string.msg_console_hides_writes, it.groupValues[1]) }
    if (message == "Commands can only contain plain ASCII characters") return uiText(R.string.msg_console_not_ascii)
    return rawText(message)
}
