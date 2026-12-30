package io.github.al0new0lf.carscanner.ui.screens

import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics

/**
 * For the outcome of something the user started: a screen reader reads it out when it appears, wherever its focus is.
 * Only for the line that sums it up, or it would talk without end.
 */
internal fun Modifier.announced(): Modifier = semantics { liveRegion = LiveRegionMode.Polite }

/** For the title of a section: a screen reader can jump from one to the next. */
internal fun Modifier.sectionTitle(): Modifier = semantics { heading() }
