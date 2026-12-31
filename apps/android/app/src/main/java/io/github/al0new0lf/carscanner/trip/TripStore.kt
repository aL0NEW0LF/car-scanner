package io.github.al0new0lf.carscanner.trip

import java.io.File
import java.io.IOException
import java.io.Reader
import java.time.LocalDateTime
import java.time.format.DateTimeFormatter
import java.time.format.DateTimeParseException

data class TripSummary(
    val file: File,
    val startedAt: LocalDateTime?,
    /** From the last row's elapsed_s; null for an empty trip. */
    val durationSec: Long?,
    val rows: Int,
    val sizeBytes: Long,
)

/** Trip files in the app's private storage (`files/trips/trip_2026-12-17_14-03-22.csv`). No permission needed. */
class TripStore(private val directory: File, private val open: (File) -> Reader = File::bufferedReader) {

    fun newTripFile(now: LocalDateTime = LocalDateTime.now()): File {
        directory.mkdirs()
        val base = "trip_${now.format(FILE_NAME)}"
        var file = File(directory, "$base.csv")
        var suffix = 2
        while (file.exists()) file = File(directory, "${base}_${suffix++}.csv")
        return file
    }

    /** Trips may be deleted while this reads them: those are left out. */
    fun list(): List<TripSummary> =
        directory.listFiles { f -> f.isFile && f.extension == "csv" }.orEmpty()
            .mapNotNull(::summarizeOrNull)
            .sortedByDescending { it.file.name }

    /** Only deletes files inside the trips directory. */
    fun delete(file: File): Boolean =
        file.canonicalFile.parentFile == directory.canonicalFile && file.delete()

    private fun summarizeOrNull(file: File): TripSummary? = try {
        summarize(file)
    } catch (_: IOException) {
        // Still there but unreadable: listed without its contents, so that it can be deleted.
        if (file.isFile) TripSummary(file, parseStart(file.name), durationSec = null, rows = 0, file.length()) else null
    }

    private fun summarize(file: File): TripSummary {
        // As the viewer reads it: a phone that dies while recording can leave half a row, or zeros, at the end.
        var rows = 0
        var lastMs = 0L
        open(file).use { input ->
            val csv = CsvReader(input)
            val row = CsvRow()
            val times = if (csv.read(row)) RowClock.of(row) else null
            while (times != null && csv.read(row)) {
                lastMs = times.read(row) ?: continue
                rows++
            }
        }
        return TripSummary(file, parseStart(file.name), (lastMs / 1000).takeIf { rows > 0 }, rows, file.length())
    }

    private fun parseStart(name: String): LocalDateTime? {
        val stamp = name.removePrefix("trip_").take(STAMP_LENGTH)
        return try {
            LocalDateTime.parse(stamp, FILE_NAME)
        } catch (e: DateTimeParseException) {
            null
        }
    }

    private companion object {
        val FILE_NAME: DateTimeFormatter = DateTimeFormatter.ofPattern("yyyy-MM-dd_HH-mm-ss")
        const val STAMP_LENGTH = 19
    }
}
