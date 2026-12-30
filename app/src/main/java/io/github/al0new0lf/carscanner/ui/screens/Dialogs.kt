package io.github.al0new0lf.carscanner.ui.screens

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp

/** What an `AlertDialog` says. It scrolls: in a low window, or with large text, the dialog would cut what doesn't fit. */
@Composable
internal fun DialogText(content: @Composable ColumnScope.() -> Unit) {
    Column(Modifier.verticalScroll(rememberScrollState()), Arrangement.spacedBy(8.dp), content = content)
}
