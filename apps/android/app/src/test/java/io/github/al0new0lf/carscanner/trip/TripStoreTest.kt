package io.github.al0new0lf.carscanner.trip

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File
import java.io.IOException
import java.io.Reader

class TripStoreTest {

    @get:Rule
    val folder = TemporaryFolder()

    private val first = "trip_2026-12-17_14-03-22.csv"
    private val second = "trip_2026-12-18_08-00-00.csv"

    private fun trip(name: String) = folder.newFile(name).apply {
        writeText("timestamp,elapsed_s,rpm\r\n2026-12-17T14:03:22Z,0.0,800\r\n2026-12-17T14:04:27Z,65.4,900\r\n")
    }

    @Test
    fun listsTheLatestTripFirst() {
        trip(first)
        trip(second)

        val trips = TripStore(folder.root).list()

        assertEquals(listOf(second, first), trips.map { it.file.name })
        assertEquals(2, trips[0].rows)
        assertEquals(65L, trips[0].durationSec)
    }

    @Test
    fun aTripDeletedWhileListingIsLeftOut() {
        trip(first)
        trip(second)
        val deletesFirst = { file: File ->
            if (file.name == first) assertTrue(file.delete())
            file.bufferedReader()
        }

        assertEquals(listOf(second), TripStore(folder.root, deletesFirst).list().map { it.file.name })
    }

    @Test
    fun anUnreadableTripIsStillListed() {
        val broken = trip(first)
        trip(second)
        val failsWhileReading = { file: File ->
            if (file == broken) BrokenReader() else file.bufferedReader()
        }

        val trips = TripStore(folder.root, failsWhileReading).list()

        assertEquals(listOf(second, first), trips.map { it.file.name })
        assertEquals(0, trips[1].rows)
        assertNull(trips[1].durationSec)
    }

    /** As the viewer shows it: a phone that dies while recording leaves half a row, or zeros. */
    @Test
    fun aDamagedEndIsNoRow() {
        for ((name, end) in listOf(first to "2026-12-17T14:04:28Z,6", second to "\u0000".repeat(50) + "\r\n")) {
            trip(name).appendText(end)
            val listed = TripStore(folder.root).list().single { it.file.name == name }
            val viewed = TripReader.read(listed.file)
            assertEquals(2 to 65L, listed.rows to listed.durationSec)
            assertEquals(viewed.rows to viewed.durationMs / 1000, listed.rows to listed.durationSec)
        }
    }

    @Test
    fun aFileWithoutRowsOrTimesHasNoDuration() {
        folder.newFile(first).writeText("timestamp,elapsed_s,rpm\r\n")
        folder.newFile(second).writeText("a,b\r\n1,2\r\n")

        assertEquals(listOf(0 to null, 0 to null), TripStore(folder.root).list().map { it.rows to it.durationSec })
    }

    private class BrokenReader : Reader() {
        override fun read(buffer: CharArray, offset: Int, length: Int): Int = throw IOException("I/O error")
        override fun close() = Unit
    }
}
