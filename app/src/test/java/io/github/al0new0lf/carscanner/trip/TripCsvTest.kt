package io.github.al0new0lf.carscanner.trip

import io.github.al0new0lf.carscanner.obd.DASHBOARD_PIDS
import io.github.al0new0lf.carscanner.obd.LivePid
import io.github.al0new0lf.carscanner.obdb.LiveSignal
import io.github.al0new0lf.obd.signalsets.SignalSet
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.IOException
import java.io.StringWriter
import java.io.Writer
import java.time.LocalDateTime
import java.time.OffsetDateTime
import java.time.ZoneOffset

class TripCsvTest {

    @get:Rule
    val tmp = TemporaryFolder()

    private val columns = listOf(
        TripColumn(0x0C, TripCsv.header("Engine speed", "RPM")),
        TripColumn(0x05, TripCsv.header("Coolant temp", "°C")),
        TripColumn(0x1F, TripCsv.header("Time since start", "")),
    )
    private val t0 = OffsetDateTime.of(2026, 12, 17, 14, 3, 22, 512_000_000, ZoneOffset.ofHours(1))

    @Test
    fun headersAreAsciiWithUnits() {
        assertEquals(
            "timestamp,elapsed_s,Engine speed (RPM),Coolant temp (degC),Time since start",
            TripCsv.headerLine(columns),
        )
        assertEquals("Vehicle speed (km/h)", TripCsv.header("Vehicle speed", "Km/h"))
    }

    /** Values with these names and units, as the OBDb would describe them. */
    private fun manufacturerValues(vararg values: Triple<String, String, String>): List<LivePid> {
        val signals = values.joinToString { (id, name, unit) ->
            """{"id": "$id", "name": "$name", "fmt": {"len": 8, "max": 255, "unit": "$unit"}}"""
        }
        val command = SignalSet.parse("""{"commands": [{"hdr": "7E0", "cmd": {"22": "0001"}, "freq": 1, "signals": [$signals]}]}""").commands.single()
        return command.signals.mapIndexed { i, signal -> LivePid(LiveSignal(0x2000 + i, command, signal)) }
    }

    @Test
    fun manufacturerColumnsNeverPassForAnother() {
        val values = manufacturerValues(
            Triple("EOT", "Engine oil temperature", "celsius"),
            Triple("VSS", "Vehicle speed", "kilometersPerHour"),
            Triple("COOLANT", "coolant temp", "celsius"),
            Triple("ODO", "Odometer", "kilometers"),
            Triple("ODO_2", "Odometer", "kilometers"),
        )
        val speed = DASHBOARD_PIDS.first { it.pid == 0x0D }
        val columns = TripCsv.columnsFor(listOf(speed) + values)
        assertEquals(
            listOf(
                "Vehicle speed (km/h)",
                "Engine oil temperature (degC)",
                "Vehicle speed [VSS] (km/h)",
                // Named apart from the standard value even when that one isn't recorded.
                "coolant temp [COOLANT] (degC)",
                "Odometer [ODO] (km)",
                "Odometer [ODO_2] (km)",
            ),
            columns.map { it.header },
        )
        assertEquals(listOf(0x0D) + values.map { it.pid }, columns.map { it.pid })
    }

    @Test
    fun manufacturerHeadersAreAscii() {
        val headers = TripCsv.columnsFor(
            manufacturerValues(
                Triple("A", "Speed \u200b\u200boutput", "newtonMeters"),
                Triple("B", "D\u00e9bit (moyen)", "scalar"),
                Triple("C", "Isolation", "kiloohms"),
                Triple("D", "\u6cb9\u6e29", "metersPerSecondSquared"),
                Triple("E", "Bus", "microohms"),
            ),
        ).map { it.header }
        assertEquals(
            listOf("Speed output (N.m)", "Debit [moyen]", "Isolation (kOhm)", "[D] (m/s2)", "Bus (uOhm)"),
            headers,
        )
    }

    /** The standard columns are what they were before there were others. */
    @Test
    fun standardHeadersDoNotChange() {
        assertEquals(DASHBOARD_PIDS.map { TripCsv.header(it.name, it.unit) }, TripCsv.columnsFor(DASHBOARD_PIDS).map { it.header })
        assertTrue("Air flow (MAF) (g/s)" in TripCsv.columnsFor(DASHBOARD_PIDS).map { it.header })
    }

    @Test
    fun rowNormalisesDecimalsAndLeavesGapsForMissingValues() {
        val row = TripCsv.rowLine(
            t0,
            elapsedMs = 1_250,
            columns = columns,
            values = mapOf(0x0C to "782", 0x05 to "45,3", 0x1F to null),
        )
        assertEquals("2026-12-17T14:03:22.512+01:00,1.3,782,45.3,", row)
    }

    @Test
    fun escaping() {
        assertEquals("plain", TripCsv.escape("plain"))
        assertEquals("\"a,b\"", TripCsv.escape("a,b"))
        assertEquals("\"say \"\"hi\"\"\"", TripCsv.escape("say \"hi\""))
        assertEquals("00:12:04", TripCsv.normalize("00:12:04"))
    }

    @Test
    fun recorderWritesHeaderThenRows() {
        val out = StringWriter()
        val recorder = TripRecorder(out, columns)
        recorder.writeRow(t0, 0, mapOf(0x0C to "780", 0x05 to "20,0", 0x1F to "00:00:05"))
        recorder.writeRow(t0.plusSeconds(1), 1_000, mapOf(0x0C to "800"))
        recorder.close()
        recorder.writeRow(t0.plusSeconds(2), 2_000, mapOf(0x0C to "999")) // ignored after close

        val lines = out.toString().split("\r\n").filter { it.isNotEmpty() }
        assertEquals(3, lines.size)
        assertEquals(2, recorder.rows)
        assertEquals("2026-12-17T14:03:22.512+01:00,0.0,780,20.0,00:00:05", lines[1])
        assertEquals("2026-12-17T14:03:23.512+01:00,1.0,800,,", lines[2])
    }

    @Test
    fun storeListsSummariesNewestFirst() {
        val store = TripStore(tmp.root)
        val older = store.newTripFile(LocalDateTime.of(2026, 12, 16, 9, 0, 0))
        val newer = store.newTripFile(LocalDateTime.of(2026, 12, 17, 14, 3, 22))

        TripRecorder(older, columns).close() // header only
        TripRecorder(newer, columns).use {
            it.writeRow(t0, 0, mapOf(0x0C to "780"))
            it.writeRow(t0.plusSeconds(754), 754_400, mapOf(0x0C to "2100"))
        }

        val trips = store.list()
        assertEquals(listOf(newer.name, older.name), trips.map { it.file.name })
        assertEquals(LocalDateTime.of(2026, 12, 17, 14, 3, 22), trips[0].startedAt)
        assertEquals(2, trips[0].rows)
        assertEquals(754L, trips[0].durationSec)
        assertEquals(0, trips[1].rows)
        assertNull(trips[1].durationSec)
    }

    @Test
    fun aFullDiskLeavesNothingOpen() {
        var closed = false
        val full = object : Writer() {
            override fun write(buffer: CharArray, offset: Int, length: Int) = throw IOException("ENOSPC")
            override fun flush() = Unit
            override fun close() {
                closed = true
            }
        }
        assertThrows(IOException::class.java) { TripRecorder(full, columns) }
        assertTrue(closed)
    }

    @Test
    fun sameSecondGetsSuffixAndDeleteStaysInsideFolder() {
        val store = TripStore(tmp.newFolder("trips"))
        val time = LocalDateTime.of(2026, 12, 17, 14, 3, 22)
        val first = store.newTripFile(time).apply { writeText("x") }
        val second = store.newTripFile(time)
        assertEquals("trip_2026-12-17_14-03-22_2.csv", second.name)

        val outside = tmp.newFile("elsewhere.csv")
        assertTrue(!store.delete(outside) && outside.exists())
        assertTrue(store.delete(first))
    }
}
