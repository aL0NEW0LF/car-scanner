package io.github.al0new0lf.carscanner.ui

import io.github.al0new0lf.carscanner.R
import java.util.Locale

/** 75 -> "1:15", 3725 -> "1:02:05", with 0-9 digits in every language. */
fun formatDuration(totalSeconds: Long): String {
    val s = totalSeconds.coerceAtLeast(0)
    val hours = s / 3600
    val minutes = s % 3600 / 60
    val seconds = s % 60
    return if (hours > 0) {
        String.format(Locale.ROOT, "%d:%02d:%02d", hours, minutes, seconds)
    } else {
        String.format(Locale.ROOT, "%d:%02d", minutes, seconds)
    }
}

/** With 0-9 digits and a '.' in every language, and never "-0.0". */
fun formatNumber(value: Double, decimals: Int): String {
    val text = String.format(Locale.ROOT, "%.${decimals}f", value)
    return if (text.trimStart('-').all { it == '0' || it == '.' }) text.trimStart('-') else text
}

/** Seconds between two updates of the live values: "0.4", "2.3", and "0.04" for a fast adapter; never "0.0". */
fun updateInterval(ms: Long): String =
    if (ms < 100) formatNumber(ms.coerceAtLeast(10) / 1000.0, 2) else formatNumber(ms / 1000.0, 1)

/** 1_234_567 -> "1.2 MB", 3_400 -> "4 kB": units of 1000 bytes like Android's settings, 0-9 digits. */
fun fileSize(bytes: Long): UiText = when {
    bytes < 1_000_000 -> uiText(R.string.settings_size_kb, (bytes + 999) / 1000)
    else -> uiText(R.string.settings_size_mb, String.format(Locale.ROOT, "%.1f", bytes / 1_000_000.0))
}

/**
 * [locale]'s name in its own language, as language pickers show them: "English", "Français",
 * "العربية". The country is added only when [all] has the language more than once (en-US and the
 * en-XA pseudo-locale of debug builds).
 */
fun languageName(locale: Locale, all: List<Locale>): String {
    val name = if (all.count { it.language == locale.language } > 1) {
        locale.getDisplayName(locale)
    } else {
        locale.getDisplayLanguage(locale)
    }
    return name.replaceFirstChar { it.titlecase(locale) }
}
