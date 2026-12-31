//! What the common generic fault codes mean, in the project's own words. The same as Kotlin's
//! `DtcDescriptions`: when one changes, change the other.

use std::borrow::Cow;

/// The meaning of a generic fault code such as `P0301`, or `None` if it isn't known here.
pub(super) fn description(code: &str) -> Option<Cow<'static, str>> {
    if let Ok(position) = TABLE.binary_search_by_key(&code, |&(known, _)| known) {
        return Some(TABLE[position].1.into());
    }
    let number = code.strip_prefix("P0")?.parse().ok()?;
    numbered(number).map(Cow::Owned)
}

/// The code families that follow a numbering pattern, per cylinder or sensor.
fn numbered(number: u16) -> Option<String> {
    Some(match number {
        130..=147 | 150..=167 => {
            let (bank, first) = if number < 150 { (1, 130) } else { (2, 150) };
            let offset = usize::from(number - first);
            let (sensor, fault) = (offset / 6 + 1, O2_SENSOR_FAULTS[offset % 6]);
            format!("O2 sensor {fault} (Bank {bank} Sensor {sensor})")
        }
        201..=212 => format!("Injector circuit malfunction, cylinder {}", number - 200),
        261..=296 => {
            let cylinder = (number - 261) / 3 + 1;
            match (number - 261) % 3 {
                0 => format!("Cylinder {cylinder} injector circuit low"),
                1 => format!("Cylinder {cylinder} injector circuit high"),
                _ => format!("Cylinder {cylinder} contribution/balance fault"),
            }
        }
        301..=312 => format!("Cylinder {} misfire detected", number - 300),
        351..=362 => {
            let cylinder = number - 350;
            let coil = char::from(b"ABCDEFGHIJKL"[usize::from(cylinder - 1)]);
            format!(
                "Ignition coil {coil} (cylinder {cylinder}) primary/secondary circuit malfunction"
            )
        }
        _ => return None,
    })
}

const O2_SENSOR_FAULTS: [&str; 6] = [
    "circuit malfunction",
    "circuit low voltage",
    "circuit high voltage",
    "circuit slow response",
    "circuit no activity detected",
    "heater circuit malfunction",
];

/// The others, in order.
const TABLE: [(&str, &str); 153] = [
    // Camshaft / crankshaft timing
    (
        "P0010",
        "Intake camshaft position actuator circuit (Bank 1)",
    ),
    (
        "P0011",
        "Intake camshaft position timing over-advanced or system performance (Bank 1)",
    ),
    (
        "P0012",
        "Intake camshaft position timing over-retarded (Bank 1)",
    ),
    (
        "P0016",
        "Crankshaft position / camshaft position correlation (Bank 1 Sensor A)",
    ),
    (
        "P0030",
        "O2 sensor heater control circuit (Bank 1 Sensor 1)",
    ),
    (
        "P0036",
        "O2 sensor heater control circuit (Bank 1 Sensor 2)",
    ),
    ("P0068", "MAP/MAF and throttle position correlation"),
    ("P0087", "Fuel rail/system pressure too low"),
    ("P0088", "Fuel rail/system pressure too high"),
    // Air metering and sensors
    ("P0100", "Mass air flow (MAF) circuit malfunction"),
    ("P0101", "Mass air flow (MAF) circuit range/performance"),
    ("P0102", "Mass air flow (MAF) circuit low input"),
    ("P0103", "Mass air flow (MAF) circuit high input"),
    (
        "P0105",
        "Manifold absolute pressure (MAP) / barometric pressure circuit malfunction",
    ),
    (
        "P0106",
        "Manifold absolute pressure (MAP) / barometric pressure circuit range/performance",
    ),
    (
        "P0107",
        "Manifold absolute pressure (MAP) / barometric pressure circuit low input",
    ),
    (
        "P0108",
        "Manifold absolute pressure (MAP) / barometric pressure circuit high input",
    ),
    ("P0110", "Intake air temperature circuit malfunction"),
    ("P0111", "Intake air temperature circuit range/performance"),
    ("P0112", "Intake air temperature circuit low input"),
    ("P0113", "Intake air temperature circuit high input"),
    ("P0115", "Engine coolant temperature circuit malfunction"),
    (
        "P0116",
        "Engine coolant temperature circuit range/performance",
    ),
    ("P0117", "Engine coolant temperature circuit low input"),
    ("P0118", "Engine coolant temperature circuit high input"),
    (
        "P0120",
        "Throttle/pedal position sensor A circuit malfunction",
    ),
    (
        "P0121",
        "Throttle/pedal position sensor A circuit range/performance",
    ),
    (
        "P0122",
        "Throttle/pedal position sensor A circuit low input",
    ),
    (
        "P0123",
        "Throttle/pedal position sensor A circuit high input",
    ),
    (
        "P0125",
        "Insufficient coolant temperature for closed loop fuel control",
    ),
    (
        "P0128",
        "Coolant thermostat (coolant temperature below thermostat regulating temperature)",
    ),
    // Fuel trim / fuel system
    ("P0169", "Incorrect fuel composition"),
    ("P0170", "Fuel trim malfunction (Bank 1)"),
    ("P0171", "System too lean (Bank 1)"),
    ("P0172", "System too rich (Bank 1)"),
    ("P0173", "Fuel trim malfunction (Bank 2)"),
    ("P0174", "System too lean (Bank 2)"),
    ("P0175", "System too rich (Bank 2)"),
    ("P0190", "Fuel rail pressure sensor circuit malfunction"),
    (
        "P0191",
        "Fuel rail pressure sensor circuit range/performance",
    ),
    ("P0192", "Fuel rail pressure sensor circuit low input"),
    ("P0193", "Fuel rail pressure sensor circuit high input"),
    ("P0200", "Injector circuit malfunction"),
    ("P0219", "Engine overspeed condition"),
    (
        "P0220",
        "Throttle/pedal position sensor B circuit malfunction",
    ),
    (
        "P0221",
        "Throttle/pedal position sensor B circuit range/performance",
    ),
    (
        "P0222",
        "Throttle/pedal position sensor B circuit low input",
    ),
    (
        "P0223",
        "Throttle/pedal position sensor B circuit high input",
    ),
    ("P0230", "Fuel pump primary circuit malfunction"),
    ("P0234", "Turbocharger/supercharger overboost condition"),
    ("P0299", "Turbocharger/supercharger underboost"),
    // Ignition / misfire
    ("P0300", "Random/multiple cylinder misfire detected"),
    ("P0313", "Misfire detected with low fuel"),
    ("P0314", "Single cylinder misfire (cylinder not specified)"),
    (
        "P0320",
        "Ignition/distributor engine speed input circuit malfunction",
    ),
    (
        "P0321",
        "Ignition/distributor engine speed input circuit range/performance",
    ),
    (
        "P0322",
        "Ignition/distributor engine speed input circuit no signal",
    ),
    (
        "P0325",
        "Knock sensor 1 circuit malfunction (Bank 1 or single sensor)",
    ),
    (
        "P0326",
        "Knock sensor 1 circuit range/performance (Bank 1 or single sensor)",
    ),
    (
        "P0327",
        "Knock sensor 1 circuit low input (Bank 1 or single sensor)",
    ),
    (
        "P0328",
        "Knock sensor 1 circuit high input (Bank 1 or single sensor)",
    ),
    ("P0330", "Knock sensor 2 circuit malfunction (Bank 2)"),
    ("P0335", "Crankshaft position sensor A circuit malfunction"),
    (
        "P0336",
        "Crankshaft position sensor A circuit range/performance",
    ),
    ("P0337", "Crankshaft position sensor A circuit low input"),
    ("P0338", "Crankshaft position sensor A circuit high input"),
    ("P0339", "Crankshaft position sensor A circuit intermittent"),
    (
        "P0340",
        "Camshaft position sensor A circuit malfunction (Bank 1 or single sensor)",
    ),
    (
        "P0341",
        "Camshaft position sensor A circuit range/performance (Bank 1 or single sensor)",
    ),
    (
        "P0342",
        "Camshaft position sensor A circuit low input (Bank 1 or single sensor)",
    ),
    (
        "P0343",
        "Camshaft position sensor A circuit high input (Bank 1 or single sensor)",
    ),
    (
        "P0344",
        "Camshaft position sensor A circuit intermittent (Bank 1 or single sensor)",
    ),
    // Emission controls
    ("P0400", "Exhaust gas recirculation (EGR) flow malfunction"),
    (
        "P0401",
        "Exhaust gas recirculation (EGR) flow insufficient detected",
    ),
    (
        "P0402",
        "Exhaust gas recirculation (EGR) flow excessive detected",
    ),
    (
        "P0403",
        "Exhaust gas recirculation (EGR) circuit malfunction",
    ),
    (
        "P0404",
        "Exhaust gas recirculation (EGR) circuit range/performance",
    ),
    (
        "P0405",
        "Exhaust gas recirculation (EGR) sensor A circuit low",
    ),
    (
        "P0406",
        "Exhaust gas recirculation (EGR) sensor A circuit high",
    ),
    ("P0410", "Secondary air injection system malfunction"),
    (
        "P0411",
        "Secondary air injection system incorrect flow detected",
    ),
    (
        "P0420",
        "Catalyst system efficiency below threshold (Bank 1)",
    ),
    (
        "P0421",
        "Warm-up catalyst efficiency below threshold (Bank 1)",
    ),
    (
        "P0430",
        "Catalyst system efficiency below threshold (Bank 2)",
    ),
    (
        "P0440",
        "Evaporative emission (EVAP) control system malfunction",
    ),
    (
        "P0441",
        "Evaporative emission (EVAP) control system incorrect purge flow",
    ),
    (
        "P0442",
        "Evaporative emission (EVAP) control system leak detected (small leak)",
    ),
    (
        "P0443",
        "Evaporative emission (EVAP) purge control valve circuit malfunction",
    ),
    (
        "P0444",
        "Evaporative emission (EVAP) purge control valve circuit open",
    ),
    (
        "P0445",
        "Evaporative emission (EVAP) purge control valve circuit shorted",
    ),
    (
        "P0446",
        "Evaporative emission (EVAP) vent control circuit malfunction",
    ),
    (
        "P0455",
        "Evaporative emission (EVAP) control system leak detected (gross leak/no flow)",
    ),
    (
        "P0456",
        "Evaporative emission (EVAP) control system leak detected (very small leak)",
    ),
    ("P0460", "Fuel level sensor circuit malfunction"),
    ("P0461", "Fuel level sensor circuit range/performance"),
    ("P0462", "Fuel level sensor circuit low input"),
    ("P0463", "Fuel level sensor circuit high input"),
    ("P0480", "Cooling fan 1 control circuit malfunction"),
    ("P0481", "Cooling fan 2 control circuit malfunction"),
    ("P0491", "Secondary air injection system (Bank 1)"),
    // Speed / idle / auxiliary inputs
    ("P0500", "Vehicle speed sensor malfunction"),
    ("P0501", "Vehicle speed sensor range/performance"),
    ("P0502", "Vehicle speed sensor circuit low input"),
    ("P0503", "Vehicle speed sensor intermittent/erratic/high"),
    ("P0505", "Idle control system malfunction"),
    ("P0506", "Idle control system RPM lower than expected"),
    ("P0507", "Idle control system RPM higher than expected"),
    (
        "P0520",
        "Engine oil pressure sensor/switch circuit malfunction",
    ),
    (
        "P0521",
        "Engine oil pressure sensor/switch circuit range/performance",
    ),
    (
        "P0530",
        "A/C refrigerant pressure sensor circuit malfunction",
    ),
    ("P0560", "System voltage malfunction"),
    ("P0562", "System voltage low"),
    ("P0563", "System voltage high"),
    ("P0571", "Brake switch A circuit malfunction"),
    // Computer / output circuits
    ("P0600", "Serial communication link malfunction"),
    ("P0601", "Internal control module memory checksum error"),
    ("P0602", "Control module programming error"),
    (
        "P0603",
        "Internal control module keep-alive memory (KAM) error",
    ),
    (
        "P0604",
        "Internal control module random access memory (RAM) error",
    ),
    (
        "P0605",
        "Internal control module read only memory (ROM) error",
    ),
    ("P0606", "ECM/PCM processor fault"),
    ("P0627", "Fuel pump control circuit open"),
    (
        "P0638",
        "Throttle actuator control range/performance (Bank 1)",
    ),
    ("P0641", "Sensor reference voltage A circuit open"),
    (
        "P0650",
        "Malfunction indicator lamp (MIL) control circuit malfunction",
    ),
    // Transmission
    (
        "P0700",
        "Transmission control system malfunction (MIL request)",
    ),
    ("P0705", "Transmission range sensor circuit malfunction"),
    ("P0715", "Input/turbine speed sensor circuit malfunction"),
    ("P0720", "Output speed sensor circuit malfunction"),
    ("P0730", "Incorrect gear ratio"),
    ("P0740", "Torque converter clutch circuit malfunction"),
    // P2xxx generic
    (
        "P2004",
        "Intake manifold runner control stuck open (Bank 1)",
    ),
    ("P2096", "Post-catalyst fuel trim system too lean (Bank 1)"),
    ("P2097", "Post-catalyst fuel trim system too rich (Bank 1)"),
    (
        "P2101",
        "Throttle actuator control motor circuit range/performance",
    ),
    (
        "P2135",
        "Throttle/pedal position sensor A/B voltage correlation",
    ),
    (
        "P2138",
        "Throttle/pedal position sensor D/E voltage correlation",
    ),
    ("P2177", "System too lean off idle (Bank 1)"),
    ("P2178", "System too rich off idle (Bank 1)"),
    ("P2181", "Cooling system performance"),
    ("P2187", "System too lean at idle (Bank 1)"),
    ("P2188", "System too rich at idle (Bank 1)"),
    ("P2195", "O2 sensor signal stuck lean (Bank 1 Sensor 1)"),
    ("P2196", "O2 sensor signal stuck rich (Bank 1 Sensor 1)"),
    ("P2270", "O2 sensor signal stuck lean (Bank 1 Sensor 2)"),
    ("P2271", "O2 sensor signal stuck rich (Bank 1 Sensor 2)"),
    ("P2279", "Intake air system leak"),
    ("P2610", "ECM/PCM internal engine off timer performance"),
    // Network
    ("U0001", "High speed CAN communication bus"),
    ("U0100", "Lost communication with ECM/PCM A"),
    ("U0101", "Lost communication with TCM"),
    (
        "U0121",
        "Lost communication with anti-lock brake system (ABS) control module",
    ),
    (
        "U0155",
        "Lost communication with instrument panel cluster (IPC) control module",
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_is_in_order() {
        assert!(TABLE.is_sorted_by(|a, b| a.0 < b.0));
    }

    #[test]
    fn no_code_is_in_the_table_and_in_a_family() {
        for (code, _) in TABLE {
            let number = code
                .strip_prefix("P0")
                .and_then(|digits| digits.parse().ok());
            assert_eq!(number.and_then(numbered), None, "{code}");
        }
    }
}
