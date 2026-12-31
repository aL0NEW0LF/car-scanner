package io.github.al0new0lf.carscanner.trip

import io.github.al0new0lf.carscanner.ui.TripView
import io.github.al0new0lf.carscanner.ui.chart.Sample
import io.github.al0new0lf.carscanner.ui.readTrip
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File
import java.util.Locale
import java.util.concurrent.CancellationException

class TripReaderTest {

    @get:Rule
    val tmp = TemporaryFolder()

    /** [rows]: the elapsed time, then the values. */
    private fun trip(header: String, vararg rows: String): TripDetails =
        TripReader.read(("timestamp,elapsed_s,$header\r\n" + rows.joinToString("") { "$T,$it\r\n" }).reader())

    private fun TripValue.times() = lines.map { line -> line.map { it.timeMs } }

    @Test
    fun readsWhatTheRecorderWrites() {
        val file = tmp.newFile()
        val columns = listOf(TripColumn(0x0C, "Engine speed (rpm)"), TripColumn(0x05, "Coolant temp (degC)"))
        TripRecorder(file, columns).use {
            val start = java.time.OffsetDateTime.parse(T)
            it.writeRow(start, 0, mapOf(0x0C to "780", 0x05 to "-20"))
            it.writeRow(start.plusSeconds(1), 1_000, mapOf(0x0C to "1220", 0x05 to "20"))
        }
        val trip = TripReader.read(file)
        assertEquals(2, trip.rows)
        assertEquals(1_000L, trip.durationMs)
        assertNull("no speed, no distance", trip.distanceKm)
        assertEquals(listOf("Engine speed (rpm)", "Coolant temp (degC)"), trip.values.map { it.header })
        assertEquals(TripStats(780f, 1000f, 1220f), trip.values[0].stats)
        assertEquals(listOf(listOf(Sample(0, -20f), Sample(1_000, 20f))), trip.values[1].lines)
    }

    @Test
    fun anEmptyFieldIsAGapInItsValueOnly() {
        val trip = trip("A,B", "0.0,1,1", "1.0,,2", "2.0,3,3", "3.0,4,4")
        assertEquals(listOf(listOf(0L), listOf(2_000L, 3_000L)), trip.values[0].times())
        assertEquals(listOf(listOf(0L, 1_000L, 2_000L, 3_000L)), trip.values[1].times())
    }

    @Test
    fun missingRowsAreAGap() {
        val trip = trip("A", "0.0,1", "1.0,1", "2.0,1", "3.5,1", "20.0,1", "21.0,1")
        assertEquals(listOf(listOf(0L, 1_000L, 2_000L, 3_500L), listOf(20_000L, 21_000L)), trip.values[0].times())
    }

    @Test
    fun aSlowCarHasNoGapsBetweenItsRounds() {
        val rows = (0..20).map { "${it * 5}.0,1" }.toTypedArray()
        assertEquals(1, trip("A", *rows).values[0].lines.size)
    }

    @Test
    fun aGapStillShowsInALongTrip() {
        // Two hours, a row per second, with two minutes missing and a value that fails now and then.
        val rows = (0 until 7_200).filter { it !in 3_000 until 3_120 }.map { "$it.0,${if (it % 10 == 5) "" else "1"}" }
        val lines = trip("A", *rows.toTypedArray()).values[0].lines
        assertEquals(2, lines.size)
        assertEquals(2_999_000L, lines[0].last().timeMs)
        assertEquals(3_120_000L, lines[1].first().timeMs)
    }

    @Test
    fun textIsListedAndNotDrawn() {
        val trip = trip("Fuel system", "0.0,Closed loop", "1.0,Open loop", "2.0,Closed loop", "3.0,")
        val value = trip.values.single()
        assertEquals(listOf("Closed loop", "Open loop"), value.texts)
        assertFalse(value.moreTexts)
        assertNull(value.stats)
        assertTrue(value.lines.isEmpty())

        val run = trip("Time since start", *Array(20) { "$it.0,00:00:${10 + it}" }).values.single()
        assertEquals(TripValue.MAX_TEXTS, run.texts.size)
        assertTrue(run.moreTexts)
    }

    @Test
    fun distanceCountsOnlyTheTimeWithASpeed() {
        val steady = trip("Vehicle speed (km/h)", *Array(61) { "${it * 2}.0,90" })
        assertEquals(3.0, steady.distanceKm!!, 1e-6)

        val speedingUp = trip("Vehicle speed (km/h)", "0.0,0", "1.0,36", "2.0,72")
        assertEquals(0.020, speedingUp.distanceKm!!, 1e-6)

        // 10 s at 36 km/h (100 m), an hour without the adapter, 10 s more; then a value missing for 2 s of 4.
        val withGaps = (0..10).map { "$it.0,36" } + (3_600..3_610).map { "$it.0,36" } + listOf("3611.0,", "3612.0,36", "3613.0,36")
        assertEquals(0.210, trip("Vehicle speed (km/h)", *withGaps.toTypedArray()).distanceKm!!, 1e-6)

        assertNull(trip("Vehicle speed (km/h)", "0.0,", "1.0,").distanceKm)
    }

    @Test
    fun rowsThatWereDamagedAreSkipped() {
        val text = "timestamp,elapsed_s,A,B\r\n$T,0.0,1,2\r\n$T,,1,2\r\n$T,x,1,2\r\n$T,5.0\r\n$T,4.0,1,2\r\n" +
            "$T,99999999999,1,2\r\n$T,6.0,1,2,3,4\r\n$T,7.0,1,78"
        val trip = TripReader.read(text.reader())
        assertEquals(3, trip.rows)
        assertEquals(6_000L, trip.durationMs)
        assertEquals(listOf(listOf(0L), listOf(6_000L)), trip.values[1].times())
    }

    @Test
    fun filesWithoutRowsAreEmptyTrips() {
        for (text in listOf("", "timestamp,elap", "timestamp,elapsed_s,A\r\n", "timestamp,elapsed_s,A\r\n$T,0.0,1")) {
            val trip = TripReader.read(text.reader())
            assertEquals(text, 0, trip.rows)
            assertEquals(text, 0L, trip.durationMs)
        }
    }

    @Test
    fun aFileThatIsMissingOrNoTripIsSaidSo() {
        val file = tmp.newFile()
        file.writeText("name,price\r\nbolt,2\r\n")
        assertEquals(TripView.Unreadable, readTrip(file))
        assertEquals(TripView.Missing, readTrip(File(tmp.root, "gone.csv")))
        file.writeText("timestamp,elapsed_s,A\r\n$T,0.0,1\r\n")
        assertEquals(1, (readTrip(file) as TripView.Ready).trip.rows)
    }

    /** 10 hours, 2 rows per second, 18 values: about 11 MB. */
    /** Hexadecimal values, or codes: those that happen to have no letter would make a curve that means nothing. */
    @Test
    fun aColumnOfCodesHasNoNumbers() {
        for (codes in listOf(listOf("12", "1A", "0F", "33"), listOf("0", "P0420", "0"), listOf("3", "2D"))) {
            val value = trip("Code", *codes.mapIndexed { i, code -> "$i.0,$code" }.toTypedArray()).values.single()
            assertNull("$codes", value.stats)
            assertEquals(emptyList<Any>(), value.lines)
            assertEquals(codes.distinct(), value.texts)
        }
        // A state among numbers is one, and one damaged row doesn't hide a curve.
        val mixed = trip("Gear", "0.0,1", "1.0,N", "2.0,2").values.single()
        assertEquals(2f, mixed.stats!!.max)
        assertEquals(listOf("N"), mixed.texts)
        val damaged = trip("Engine speed (rpm)", *Array(100) { if (it == 50) "$it.0,8x1" else "$it.0,800" }).values.single()
        assertEquals(800f, damaged.stats!!.average)
        assertEquals(listOf("8x1"), damaged.texts)
    }

    @Test
    fun aLongTripIsReadQuicklyIntoLittleMemoryWithItsPeaks() {
        val file = tmp.newFile()
        val rows = 72_000
        file.bufferedWriter().use { out ->
            out.write("timestamp,elapsed_s," + List(18) { "Value $it (rpm)" }.joinToString(",") + "\r\n")
            for (i in 0 until rows) {
                out.write("$T,${i / 2}.${i % 2 * 5}")
                for (column in 0 until 18) {
                    // One reading in 72 000 stands out, at another place in each column.
                    val value = if (i == 1_234 + column * 3_000) 9_999.0 else 1_000 + (i * (column + 1) % 977) * 1.5
                    out.write(String.format(Locale.ROOT, ",%.1f", value))
                }
                out.write("\r\n")
            }
        }
        assertTrue("${file.length()} bytes", file.length() > 10_000_000)

        var progress = 0
        val start = System.nanoTime()
        val trip = TripReader.read(file) { progress++ }
        val ms = (System.nanoTime() - start) / 1_000_000
        println("Read ${file.length() / 1_000_000} MB in $ms ms")

        assertTrue("$ms ms", ms < 10_000) // well under a second here; the limit is for a busy machine
        assertEquals(rows, trip.rows)
        assertTrue(progress >= rows / 1000)
        trip.values.forEachIndexed { column, value ->
            assertEquals(9_999f, value.stats?.max)
            assertEquals(1_000f, value.stats?.min)
            val points = value.lines.single()
            assertTrue("${points.size} points", points.size in 1_000..4 * 1024)
            assertTrue(points.contains(Sample((1_234 + column * 3_000) * 500L, 9_999f)))
            assertEquals(points.sortedBy { it.timeMs }, points)
        }
    }

    @Test(expected = CancellationException::class)
    fun readingStopsWhenTold() {
        trip("A", "0.0,1")
        val rows = List(1_000) { "$T,$it.0,1\r\n" }.joinToString("")
        TripReader.read("timestamp,elapsed_s,A\r\n$rows".reader()) { throw CancellationException() }
    }

    private companion object {
        const val T = "2026-12-17T14:03:22.512+01:00"
    }
}
