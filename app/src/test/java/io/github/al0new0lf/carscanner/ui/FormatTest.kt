package io.github.al0new0lf.carscanner.ui

import org.junit.Assert.assertEquals
import org.junit.Test
import java.util.Locale

class FormatTest {

    @Test
    fun fileSizesUseThousandsAndPlainDigits() {
        assertEquals("0 kB", fileSize(0).inEnglish())
        assertEquals("1 kB", fileSize(1).inEnglish())
        assertEquals("4 kB", fileSize(3_400).inEnglish())
        assertEquals("1.2 MB", fileSize(1_234_567).inEnglish())
        assertEquals("1.2 ميغابايت", fileSize(1_234_567).resolve(XmlStrings("ar")))
    }

    /** A fast adapter with one value on screen takes a few hundredths of a second. */
    @Test
    fun theUpdateIntervalIsNeverZero() {
        val shown = listOf(0L, 4L, 38L, 96L, 100L, 149L, 951L, 2_340L).map(::updateInterval)
        assertEquals(listOf("0.01", "0.01", "0.04", "0.10", "0.1", "0.1", "1.0", "2.3"), shown)
    }

    @Test
    fun languagesAreNamedInTheirOwnLanguage() {
        val app = listOf(Locale.forLanguageTag("en-US"), Locale.FRENCH, Locale.forLanguageTag("ar"))
        assertEquals("English", languageName(app[0], app))
        assertEquals("Français", languageName(app[1], app))
        assertEquals("العربية", languageName(app[2], app))
        // A debug build also lists the en-XA pseudo-locale: the two English entries need telling apart.
        val debug = app + Locale.forLanguageTag("en-XA")
        assertEquals("English (United States)", languageName(app[0], debug))
    }
}
