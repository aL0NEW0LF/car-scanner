package io.github.al0new0lf.carscanner.ui.screens

import android.content.Context
import android.content.Intent
import android.widget.Toast
import androidx.annotation.StringRes
import androidx.compose.ui.platform.UriHandler
import androidx.core.net.toUri
import io.github.al0new0lf.carscanner.R

/**
 * Opens a page, a settings screen or the share sheet, and says [failure] if the phone has nothing for it: the
 * browser can be missing or disabled, and some makers leave out settings screens.
 */
internal fun Context.open(@StringRes failure: Int, intent: () -> Intent) {
    try {
        startActivity(intent())
    } catch (_: RuntimeException) {
        // ActivityNotFoundException, SecurityException for a screen that is closed to apps, or the FileProvider's.
        Toast.makeText(this, getString(failure), Toast.LENGTH_LONG).show()
    }
}

/** For every link of the app. Compose's own ends the app without a browser, or does nothing for a link in a text. */
internal class SafeUriHandler(private val context: Context) : UriHandler {
    override fun openUri(uri: String) = context.open(R.string.open_page_failed) { Intent(Intent.ACTION_VIEW, uri.toUri()) }
}
