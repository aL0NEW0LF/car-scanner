package io.github.al0new0lf.carscanner.ui

import io.github.al0new0lf.carscanner.R
import java.io.IOException
import java.io.OutputStream

/** Android doesn't let the app write to the document the user picked any more, e.g. after a long wait. */
internal class DocumentAccessLostException(cause: SecurityException) : IOException(cause.message, cause)

/**
 * Writes to a document the user picked with the system "Save as" dialog; [open] is the content resolver's.
 *
 * @throws IOException whatever the reason, a permission that is gone included.
 */
internal fun writeDocument(open: () -> OutputStream?, write: (OutputStream) -> Unit) {
    val document = try {
        open()
    } catch (e: SecurityException) {
        throw DocumentAccessLostException(e)
    }
    (document ?: throw IOException("Destination not writable")).use(write)
}

/** Why it couldn't be written, as part of a sentence. */
internal fun saveFailureReason(e: IOException): UiText =
    if (e is DocumentAccessLostException) uiText(R.string.msg_save_access_lost) else rawText(e.message.orEmpty())
