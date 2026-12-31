package io.github.al0new0lf.carscanner.trip

import io.github.al0new0lf.carscanner.obd.DASHBOARD_PIDS
import io.github.al0new0lf.carscanner.obd.LivePid
import java.text.Normalizer
import java.time.OffsetDateTime
import java.time.format.DateTimeFormatter
import java.util.Locale

/** One CSV column = one live value. [header] includes the unit, e.g. "Coolant temp (degC)". */
data class TripColumn(val pid: Int, val header: String)

/**
 * Trip CSV format (RFC 4180): comma separator, CRLF line ends, '.' decimals, ASCII header.
 *
 * ```
 * timestamp,elapsed_s,Engine speed (RPM),Vehicle speed (km/h),...
 * 2026-12-17T14:03:22.512+01:00,0.0,782,0,...
 * ```
 * One row per polling round. An empty field means the ECU didn't answer for that value. Rows are
 * missing while the adapter was reconnecting or the car didn't answer at all; a trip that records only
 * the adapter's own values has rows whether the car answers or not.
 *
 * Manufacturer values (from the OBDb) are read less often than once per row: a row repeats the last one while
 * it is current, that is until it is read again (the field is empty if the car then doesn't answer) and for
 * twice its refresh time in the OBDb, or 30 s if that is longer. Their columns have the OBDb's English name,
 * plus its ID in brackets when the name alone would be taken for another column:
 * `Vehicle speed [IBIZA_VSS] (km/h)`. In them, parentheses only ever hold the unit.
 */
object TripCsv {

    private val TIMESTAMP: DateTimeFormatter = DateTimeFormatter.ofPattern("yyyy-MM-dd'T'HH:mm:ss.SSSXXX")

    fun columnsFor(pids: List<LivePid>): List<TripColumn> =
        pids.map { TripColumn(it.pid, header(columnName(it, pids), it.unit)) }

    private fun columnName(pid: LivePid, all: List<LivePid>): String {
        val signal = pid.signal ?: return pid.name
        val name = asciiName(pid.name)
        // Also a standard value that isn't recorded: this column must not pass for it.
        val others = (DASHBOARD_PIDS + all).filter { it.pid != pid.pid }.map { asciiName(it.name) }
        val taken = name.isEmpty() || others.any { it.equals(name, ignoreCase = true) }
        return if (taken) "$name [${asciiName(signal.signal.id)}]".trim() else name
    }

    /** "Débit (moyen)" -> "Debit [moyen]": some OBDb names have accents or invisible characters. */
    private fun asciiName(name: String): String = Normalizer.normalize(name, Normalizer.Form.NFD)
        .replace('(', '[').replace(')', ']')
        .replace(Regex("\\s+"), " ")
        .filter { it in ' '..'~' }
        .trim()

    fun header(label: String, unit: String): String {
        val asciiUnit = unit.trim()
            .replace("°", "deg")
            .replace("Km/h", "km/h")
            .replace("Ω", "Ohm")
            .replace("µ", "u")
            .replace("²", "2")
            .replace("·", ".")
        return if (asciiUnit.isEmpty()) label else "$label ($asciiUnit)"
    }

    fun headerLine(columns: List<TripColumn>): String =
        (listOf("timestamp", "elapsed_s") + columns.map { it.header }).joinToString(",") { escape(it) }

    /** [values]: raw value per PID as shown on the dashboard, null when unavailable. */
    fun rowLine(
        timestamp: OffsetDateTime,
        elapsedMs: Long,
        columns: List<TripColumn>,
        values: Map<Int, String?>,
    ): String {
        val fields = listOf(
            TIMESTAMP.format(timestamp),
            "%.1f".format(Locale.US, elapsedMs / 1000.0),
        ) + columns.map { normalize(values[it.pid]) }
        return fields.joinToString(",") { escape(it) }
    }

    /** "45,3" (French-locale library output) -> "45.3"; non-numeric values like "00:12:04" stay as-is. */
    fun normalize(value: String?): String {
        val trimmed = value?.trim().orEmpty()
        val dotted = trimmed.replace(',', '.')
        return if (dotted.toDoubleOrNull() != null) dotted else trimmed
    }

    fun escape(field: String): String =
        if (field.any { it == ',' || it == '"' || it == '\n' || it == '\r' }) {
            "\"" + field.replace("\"", "\"\"") + "\""
        } else {
            field
        }
}
