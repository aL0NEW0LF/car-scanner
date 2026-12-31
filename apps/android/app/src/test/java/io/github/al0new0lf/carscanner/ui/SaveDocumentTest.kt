package io.github.al0new0lf.carscanner.ui

import io.github.al0new0lf.carscanner.R
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.FileNotFoundException
import java.io.FileOutputStream
import java.io.IOException
import java.io.OutputStream
import java.io.RandomAccessFile

class SaveDocumentTest {

    private fun failureOf(open: () -> OutputStream?): String {
        try {
            writeDocument({ open() }) { it.write(1) }
        } catch (e: IOException) {
            return uiText(R.string.msg_trip_save_failed, saveFailureReason(e)).inEnglish()
        }
        fail("Written")
        error("unreachable")
    }

    @Test
    fun writesAndClosesTheDocument() {
        var closed = false
        val document = object : ByteArrayOutputStream() {
            override fun close() {
                closed = true
            }
        }

        writeDocument({ document }) { it.write("a,b".toByteArray()) }

        assertEquals("a,b", document.toString())
        assertTrue(closed)
    }

    /** Opened as Android does: only "wt" empties it, unless the provider doesn't know that mode. */
    @Test
    fun nothingIsLeftOfALongerFile() {
        val file = File.createTempFile("trip", ".csv")
        val noTruncation = listOf(null, FileNotFoundException("mode"), IllegalArgumentException("Bad mode: wt"), UnsupportedOperationException())
        try {
            for (refusal in noTruncation) {
                file.writeText("old,old,old\r\n".repeat(5))
                writeDocument({ mode ->
                    if (mode == "wt" && refusal != null) throw refusal
                    RandomAccessFile(file, "rw").apply { if ('t' in mode) setLength(0) }.let { FileOutputStream(it.fd) }
                }) { it.write("new\r\n".toByteArray()) }
                assertEquals("$refusal", "new\r\n", file.readText())
            }
        } finally {
            file.delete()
        }
    }

    /** A SecurityException isn't an IOException: it used to end the app. */
    @Test
    fun aPermissionThatIsGoneIsAFailureLikeAnother() {
        assertEquals(
            "Couldn't save the trip: the app no longer has access to that file",
            failureOf { throw SecurityException("Permission Denial: opening provider…") },
        )
    }

    /** The document is another app's, a cloud drive's for example. */
    @Test
    fun anyErrorOfTheOtherAppIsAFailureLikeAnother() {
        val notWritten = "Couldn't save the trip: the file couldn't be written"
        assertEquals(notWritten, failureOf { throw IllegalArgumentException("Unknown document") })
        assertEquals(notWritten, failureOf { throw IllegalStateException() })
        val failsLater = object : ByteArrayOutputStream() {
            override fun write(b: Int): Unit = throw IllegalStateException("Drive is gone")
        }
        assertEquals(notWritten, failureOf { failsLater })
    }

    /** Not in Android's words, which are English in every language. */
    @Test
    fun aFullPhoneIsToldFromOtherFailures() {
        val full = "Couldn't save the trip: there is no space left on the phone"
        assertEquals(full, failureOf { throw IOException("write failed: ENOSPC (No space left on device)") })
        assertEquals(full, failureOf { throw IOException("Error", IOException("ENOSPC")) })
        assertEquals("تعذّرت كتابة الملف", saveFailureReason(IOException("open failed: EIO (I/O error)")).resolve(XmlStrings("ar")))
        assertEquals("Couldn't save the trip: the file couldn't be written", failureOf { null })
    }
}
