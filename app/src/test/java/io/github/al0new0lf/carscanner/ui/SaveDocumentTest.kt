package io.github.al0new0lf.carscanner.ui

import io.github.al0new0lf.carscanner.R
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test
import java.io.ByteArrayOutputStream
import java.io.IOException
import java.io.OutputStream

class SaveDocumentTest {

    private fun failureOf(open: () -> OutputStream?): String {
        try {
            writeDocument(open) { it.write(1) }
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

    /** A SecurityException isn't an IOException: it used to end the app. */
    @Test
    fun aPermissionThatIsGoneIsAFailureLikeAnother() {
        assertEquals(
            "Couldn't save the trip: the app no longer has access to that file",
            failureOf { throw SecurityException("Permission Denial: opening provider…") },
        )
    }

    @Test
    fun otherFailuresKeepTheirReason() {
        assertEquals("Couldn't save the trip: No space left", failureOf { throw IOException("No space left") })
        assertEquals("Couldn't save the trip: Destination not writable", failureOf { null })
    }
}
