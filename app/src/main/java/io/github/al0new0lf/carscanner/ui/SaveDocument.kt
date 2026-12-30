package io.github.al0new0lf.carscanner.ui

import io.github.al0new0lf.carscanner.R
import java.io.FileNotFoundException
import java.io.FileOutputStream
import java.io.IOException
import java.io.OutputStream

/** Android doesn't let the app write to the document the user picked any more, e.g. after a long wait. */
internal class DocumentAccessLostException(cause: SecurityException) : IOException(cause.message, cause)

/**
 * Writes to a document the user picked with the system "Save as" dialog, in place of what it held; [open] is the
 * content resolver's, with the mode.
 *
 * @throws IOException whatever the reason, a permission that is gone included. The document belongs to another app,
 *   whose errors reach this one as any [RuntimeException].
 */
internal fun writeDocument(open: (mode: String) -> OutputStream?, write: (OutputStream) -> Unit) {
    try {
        (openEmpty(open) ?: throw IOException("Destination not writable")).use(write)
    } catch (e: SecurityException) {
        throw DocumentAccessLostException(e)
    } catch (e: RuntimeException) {
        throw IOException(e.message ?: e.javaClass.simpleName, e)
    }
}

/** "w" alone leaves the end of a longer file there since Android 10. */
private fun openEmpty(open: (mode: String) -> OutputStream?): OutputStream? {
    try {
        return open("wt")
    } catch (_: FileNotFoundException) {
        // Some document providers only know the plain modes, and say it in one of these ways.
    } catch (_: IllegalArgumentException) {
    } catch (_: UnsupportedOperationException) {
    }
    return open("w").also { document ->
        // Not possible for one that sends the document elsewhere, which then only gets the new one.
        if (document is FileOutputStream) runCatching { document.channel.truncate(0) }
    }
}

/** Why it couldn't be written, as part of a sentence. */
internal fun saveFailureReason(e: IOException): UiText =
    if (e is DocumentAccessLostException) uiText(R.string.msg_save_access_lost) else rawText(e.message.orEmpty())
