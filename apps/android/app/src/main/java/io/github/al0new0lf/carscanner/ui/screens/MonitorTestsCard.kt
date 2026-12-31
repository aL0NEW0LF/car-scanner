package io.github.al0new0lf.carscanner.ui.screens

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Card
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import io.github.al0new0lf.carscanner.R
import io.github.al0new0lf.carscanner.ui.LocalUnits
import io.github.al0new0lf.carscanner.ui.MonitorTestGroups
import io.github.al0new0lf.carscanner.ui.MonitorTestsState
import io.github.al0new0lf.carscanner.ui.asString
import io.github.al0new0lf.carscanner.ui.monitorLabelOf
import io.github.al0new0lf.carscanner.ui.monitorTestLabel
import io.github.al0new0lf.carscanner.ui.monitorTestLimits
import io.github.al0new0lf.carscanner.ui.monitorTestValue
import io.github.al0new0lf.carscanner.ui.unreadMonitorsText
import io.github.al0new0lf.obd.MonitorTest
import io.github.al0new0lf.obd.MonitorTests

/**
 * The results of the engine's self-tests with their limits (mode 06), read with their own button: it can
 * take dozens of requests, which Read shouldn't wait for.
 */
@Composable
internal fun MonitorTestsCard(tests: MonitorTestsState, canRead: Boolean, onRead: () -> Unit, onStop: () -> Unit) {
    Card(modifier = Modifier.fillMaxWidth()) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text(stringResource(R.string.detailed_tests_title), Modifier.sectionTitle(), style = MaterialTheme.typography.titleMedium)
            Muted(stringResource(R.string.detailed_tests_intro))
            if (tests.reading) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(
                        if (tests.total == 0) {
                            stringResource(R.string.detailed_tests_listing)
                        } else {
                            stringResource(R.string.detailed_tests_reading, tests.done, tests.total)
                        },
                        modifier = Modifier.weight(1f),
                    )
                    OutlinedButton(onClick = onStop) { Text(stringResource(R.string.detailed_tests_stop)) }
                }
                LinearProgressIndicator(
                    progress = { if (tests.total == 0) 0f else tests.done.toFloat() / tests.total },
                    modifier = Modifier.fillMaxWidth(),
                )
            } else {
                OutlinedButton(onClick = onRead, enabled = canRead) { Text(stringResource(R.string.detailed_tests_read)) }
            }
            tests.message?.let { Text(it.asString(), Modifier.announced(), style = MaterialTheme.typography.bodyMedium) }
            tests.results?.let { Results(it) }
        }
    }
}

@Composable
private fun Results(tests: MonitorTests) {
    val groups = remember(tests) { MonitorTestGroups(tests.results) }
    if (groups.failed.isNotEmpty()) {
        Heading("✕", stringResource(R.string.detailed_tests_failed_title, groups.failed.size), MaterialTheme.colorScheme.error)
        Muted(stringResource(R.string.detailed_tests_failed_hint))
        groups.failed.forEach { ResultRow(it, groups.severalEcus) }
    }
    if (groups.close.isNotEmpty()) {
        Heading("!", stringResource(R.string.detailed_tests_close_title, groups.close.size), MaterialTheme.colorScheme.tertiary)
        Muted(stringResource(R.string.detailed_tests_close_hint))
        groups.close.forEach { ResultRow(it, groups.severalEcus) }
    }
    if (groups.failed.isEmpty() && groups.close.isEmpty()) {
        Text(
            stringResource(if (groups.withinLimits > 0) R.string.detailed_tests_none_outside else R.string.detailed_tests_no_result),
            Modifier.announced(),
            style = MaterialTheme.typography.bodyMedium,
        )
    }
    if (tests.unread.isNotEmpty()) {
        Muted(stringResource(R.string.detailed_tests_unread, unreadMonitorsText(tests.unread).asString()))
    }
    if (groups.others.isNotEmpty()) {
        var expanded by rememberSaveable { mutableStateOf(false) }
        TextButton(onClick = { expanded = !expanded }) {
            Text(
                if (expanded) {
                    stringResource(R.string.detailed_tests_hide_others)
                } else {
                    pluralStringResource(R.plurals.detailed_tests_show_others, groups.others.size, groups.others.size)
                },
            )
        }
        if (expanded) groups.others.forEach { ResultRow(it, groups.severalEcus) }
    }
}

/** Symbol and words carry the meaning; the colour only reinforces it. */
@Composable
private fun Heading(symbol: String, title: String, color: Color) {
    HorizontalDivider()
    Row(Modifier.announced(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(symbol, style = MaterialTheme.typography.titleSmall, color = color)
        Text(title, style = MaterialTheme.typography.titleSmall)
    }
}

@Composable
private fun ResultRow(test: MonitorTest, severalEcus: Boolean) {
    val units = LocalUnits.current
    Row(verticalAlignment = Alignment.Top, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Column(Modifier.weight(3f)) {
            Text(monitorLabelOf(test, severalEcus).asString(), style = MaterialTheme.typography.bodyMedium)
            Muted(monitorTestLabel(test.testId).asString())
        }
        Column(Modifier.weight(2f), horizontalAlignment = Alignment.End) {
            Text(
                monitorTestValue(test, units) ?: stringResource(R.string.detailed_tests_not_run),
                style = MaterialTheme.typography.bodyMedium,
                textAlign = TextAlign.End,
            )
            monitorTestLimits(test, units)?.let { Muted(it.asString(), TextAlign.End) }
            if (!test.scalingKnown) Muted(stringResource(R.string.detailed_tests_raw), TextAlign.End)
        }
    }
}

@Composable
private fun Muted(text: String, textAlign: TextAlign? = null) {
    Text(text, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = textAlign)
}
