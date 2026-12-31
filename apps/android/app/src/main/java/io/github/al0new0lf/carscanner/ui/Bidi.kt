package io.github.al0new0lf.carscanner.ui

import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.style.TextDirection

/*
 * In Arabic, a text without Arabic letters is laid out from the right as well: "-12.5 °C" would become "°C 12.5-".
 */

/**
 * [text] as one piece inside a sentence: an address, a version or a value with its unit keeps its left-to-right
 * order, without changing the direction of the sentence around it.
 */
internal fun ltr(text: String): String = "\u2066$text\u2069"

/** For a text of its own that reads from left to right in every language, such as a value with its unit. */
internal fun TextStyle.ltr(): TextStyle = copy(textDirection = TextDirection.Ltr)
