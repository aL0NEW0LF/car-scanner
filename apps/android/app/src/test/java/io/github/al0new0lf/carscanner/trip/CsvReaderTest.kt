package io.github.al0new0lf.carscanner.trip

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class CsvReaderTest {

    private fun rows(text: String): List<List<String>> {
        val reader = CsvReader(text.reader())
        val row = CsvRow()
        return buildList { while (reader.read(row)) add(List(row.size) { row[it] }) }
    }

    private fun number(field: String): Double {
        val row = CsvRow()
        CsvReader("$field\r\n".reader()).read(row)
        return row.number(0)
    }

    @Test
    fun readsBackWhatTheAppEscapes() {
        val fields = listOf("plain", "a,b", "say \"hi\"", "two\r\nlines", "", "\"", "1.5")
        assertEquals(listOf(fields, fields), rows((fields.joinToString(",") { TripCsv.escape(it) } + "\r\n").repeat(2)))
    }

    @Test
    fun emptyFieldsAreKept() {
        assertEquals(listOf(listOf("", "", "")), rows(",,\r\n"))
        val row = CsvRow()
        CsvReader("1,,3\n".reader()).read(row)
        assertEquals(listOf(false, true, false, true), (0..3).map { row.isEmpty(it) })
        assertEquals("", row[3])
    }

    @Test
    fun aLineThatWasCutShortIsNotARow() {
        assertEquals(listOf(listOf("1", "782")), rows("1,782\r\n2,78"))
        assertEquals(listOf(listOf("1", "782")), rows("1,782\r\n2,\"never closed\r\n3,4\r\n"))
        assertEquals(emptyList<List<String>>(), rows(""))
    }

    @Test
    fun rowsLongerThanTheBufferAreRead() {
        val long = "x".repeat(40_000)
        assertEquals(listOf(listOf(long, "1"), listOf("2")), rows("$long,1\r\n2\r\n"))
    }

    @Test
    fun plainNumbersOnly() {
        assertEquals(782.0, number("782"), 0.0)
        assertEquals(-12.5, number("-12.5"), 0.0)
        assertEquals(0.079, number("0.079"), 0.0)
        for (text in listOf("", "-", ".", "1D", "2F", "NaN", "0:12", "1.2.3", "45,3", "Closed loop")) {
            assertTrue("\"$text\"", number(TripCsv.escape(text)).isNaN())
        }
    }
}
