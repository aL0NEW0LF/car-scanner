package io.github.al0new0lf.carscanner.ui.screens

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import io.github.al0new0lf.carscanner.R
import io.github.al0new0lf.carscanner.check.sinceClearCounts
import io.github.al0new0lf.carscanner.check.withDashboardHint
import io.github.al0new0lf.carscanner.ui.CodeListText
import io.github.al0new0lf.carscanner.ui.DtcState
import io.github.al0new0lf.carscanner.ui.LocalUnits
import io.github.al0new0lf.carscanner.ui.MonitorTestsState
import io.github.al0new0lf.carscanner.ui.PENDING_CODES
import io.github.al0new0lf.carscanner.ui.PERMANENT_CODES
import io.github.al0new0lf.carscanner.ui.STORED_CODES
import io.github.al0new0lf.carscanner.ui.UiText
import io.github.al0new0lf.carscanner.ui.asString
import io.github.al0new0lf.carscanner.ui.codeListText
import io.github.al0new0lf.carscanner.ui.codeSystemLabel
import io.github.al0new0lf.carscanner.ui.hasOnlyZeros
import io.github.al0new0lf.carscanner.ui.liveReading
import io.github.al0new0lf.carscanner.ui.ltr
import io.github.al0new0lf.carscanner.ui.missingReasons
import io.github.al0new0lf.carscanner.ui.monitorLabel
import io.github.al0new0lf.carscanner.ui.pidLabel
import io.github.al0new0lf.carscanner.ui.rawText
import io.github.al0new0lf.carscanner.ui.stateText
import io.github.al0new0lf.carscanner.ui.steadySpeed
import io.github.al0new0lf.carscanner.ui.uiPlural
import io.github.al0new0lf.carscanner.ui.uiText
import io.github.al0new0lf.obd.DtcDescriptions
import io.github.al0new0lf.obd.DtcInfo
import io.github.al0new0lf.obd.FreezeFrame
import io.github.al0new0lf.obd.MonitorStatus
import io.github.al0new0lf.obd.Readiness

/** [confirmingClear] asks the user to confirm before [onClear], which ends that question if it could start. */
@Composable
fun DtcScreen(
    dtc: DtcState,
    connected: Boolean,
    onRead: () -> Unit,
    confirmingClear: Boolean,
    onAskToClear: () -> Unit,
    onClear: () -> Unit,
    onCancelClear: () -> Unit,
    tests: MonitorTestsState,
    onReadTests: () -> Unit,
    onStopTests: () -> Unit,
    modifier: Modifier = Modifier,
) {
    LazyColumn(
        modifier = modifier,
        contentPadding = PaddingValues(16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        item {
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), itemVerticalAlignment = Alignment.CenterVertically) {
                Button(onClick = onRead, enabled = connected && !dtc.loading) { Text(stringResource(R.string.codes_read)) }
                OutlinedButton(onClick = onAskToClear, enabled = connected && !dtc.loading) {
                    Text(stringResource(R.string.codes_clear))
                }
                if (dtc.loading) CircularProgressIndicator(Modifier.size(24.dp), strokeWidth = 3.dp)
            }
        }
        item {
            Text(
                stringResource(R.string.codes_intro),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        dtc.message?.let { message ->
            item { Text(message.asString(), Modifier.announced(), style = MaterialTheme.typography.bodyMedium) }
        }

        dtc.report?.let { report ->
            item {
                val text = codeListText(report.stored, STORED_CODES, report.missing, unknown = null)
                CodeList(stringResource(R.string.codes_section_stored), report.stored, text, Modifier.announced())
            }
            item {
                val unknown = if (report.pendingKnown) null else uiText(R.string.codes_pending_unknown)
                val text = codeListText(report.pending, PENDING_CODES, report.missing, unknown)
                CodeList(stringResource(R.string.codes_section_pending), report.pending, text)
            }
            item {
                val unknown = if (report.permanent != null) null else uiText(R.string.codes_permanent_unknown)
                val text = codeListText(report.permanent, PERMANENT_CODES, report.missing, unknown)
                CodeList(stringResource(R.string.codes_section_permanent), report.permanent.orEmpty(), text)
            }
            item { FreezeFrameCard(dtc.freezeFrame) }
            item {
                dtc.readiness?.let { ReadinessCard(it) } ?: Text(
                    unreadStatusText(dtc.statusReported).asString(),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
        item { MonitorTestsCard(tests, canRead = connected && !dtc.loading, onReadTests, onStopTests) }
    }

    if (confirmingClear) {
        AlertDialog(
            onDismissRequest = onCancelClear,
            title = { Text(stringResource(R.string.codes_clear_confirm_title)) },
            text = { DialogText { Text(stringResource(R.string.codes_clear_confirm_text)) } },
            confirmButton = {
                // Stays open if nothing was sent: closing would look as if the codes were being cleared.
                TextButton(onClick = onClear, enabled = connected) {
                    Text(stringResource(R.string.codes_clear_confirm))
                }
            },
            dismissButton = { TextButton(onClick = onCancelClear) { Text(stringResource(R.string.codes_cancel)) } },
        )
    }
}

@Composable
private fun CodeList(title: String, codes: List<String>, text: CodeListText, summaryModifier: Modifier = Modifier) {
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        if (text.showList) CodeSection(title, codes, summaryModifier)
        text.note?.let { Muted(it.asString(), summaryModifier) }
    }
}

@Composable
private fun CodeSection(title: String, codes: List<String>, titleModifier: Modifier) {
    Card(modifier = Modifier.fillMaxWidth()) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Text(stringResource(R.string.codes_section_title, title, codes.size), titleModifier.sectionTitle(), style = MaterialTheme.typography.titleMedium)
            if (codes.isEmpty()) {
                Text(stringResource(R.string.codes_none), color = MaterialTheme.colorScheme.onSurfaceVariant)
            } else {
                codes.forEach { code -> CodeRow(DtcDescriptions.describe(code)) }
            }
        }
    }
}

@Composable
private fun FreezeFrameCard(freezeFrame: FreezeFrame?) {
    Card(modifier = Modifier.fillMaxWidth()) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text(stringResource(R.string.codes_freeze_frame_title), Modifier.sectionTitle(), style = MaterialTheme.typography.titleMedium)
            // A local copy: properties from another module (the OBD library) can't be smart-cast.
            val dtc = freezeFrame?.dtc
            when {
                freezeFrame == null -> Muted(stringResource(R.string.codes_freeze_frame_unknown))
                dtc == null && freezeFrame.missing.isNotEmpty() ->
                    Muted(uiText(R.string.ecus_freeze_frame_unknown, missingReasons(freezeFrame.missing)).asString())
                dtc == null -> Muted(stringResource(R.string.codes_freeze_frame_none))
                freezeFrame.hasOnlyZeros -> {
                    Text(stringResource(R.string.codes_freeze_frame_all_zero, dtc), style = MaterialTheme.typography.bodyLarge)
                    DtcDescriptions.describe(dtc).description?.let { Muted("$dtc: $it") }
                    if (freezeFrame.missing.isNotEmpty()) {
                        Muted(uiText(R.string.ecus_freeze_frame_another, missingReasons(freezeFrame.missing)).asString())
                    }
                }
                else -> {
                    Text(
                        stringResource(R.string.codes_freeze_frame_heading, dtc),
                        style = MaterialTheme.typography.bodyLarge,
                    )
                    DtcDescriptions.describe(dtc).description?.let { Muted("$dtc: $it") }
                    Muted(stringResource(R.string.codes_freeze_frame_hint))
                    if (freezeFrame.values.isEmpty()) {
                        Muted(stringResource(R.string.codes_freeze_frame_values_unknown))
                    }
                    if (freezeFrame.missing.isNotEmpty()) {
                        Muted(uiText(R.string.ecus_freeze_frame_another, missingReasons(freezeFrame.missing)).asString())
                    }
                    val units = LocalUnits.current
                    freezeFrame.values.forEach { value ->
                        val reading = units.show(liveReading(value))
                        Row(verticalAlignment = Alignment.Top) {
                            Text(
                                pidLabel(value.pid, value.name).asString(),
                                style = MaterialTheme.typography.bodyMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                modifier = Modifier.weight(1f),
                            )
                            val isState = value.value == null
                            Text(
                                if (isState) stateText(value.text).asString() else "${reading.value} ${reading.unit}".trim(),
                                style = MaterialTheme.typography.bodyMedium.let { if (isState) it else it.ltr() },
                                textAlign = TextAlign.End,
                                modifier = Modifier.weight(1f),
                            )
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun ReadinessCard(readiness: Readiness) {
    val supported = readiness.supported
    val incomplete = readiness.incomplete
    val verdict = readinessVerdict(readiness)
    val failing = readiness.milOn

    Card(modifier = Modifier.fillMaxWidth()) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text(stringResource(R.string.codes_readiness_title), Modifier.sectionTitle(), style = MaterialTheme.typography.titleMedium)
            Muted(stringResource(R.string.codes_readiness_intro))

            // Verdict: symbol + words, colour only reinforces it.
            Card(
                colors = CardDefaults.cardColors(
                    containerColor = if (failing) MaterialTheme.colorScheme.errorContainer else MaterialTheme.colorScheme.surfaceContainerHighest,
                    contentColor = if (failing) MaterialTheme.colorScheme.onErrorContainer else MaterialTheme.colorScheme.onSurface,
                ),
                modifier = Modifier.fillMaxWidth(),
            ) {
                Row(Modifier.padding(12.dp), verticalAlignment = Alignment.CenterVertically) {
                    Text(verdict.symbol, style = MaterialTheme.typography.titleLarge, modifier = Modifier.padding(end = 12.dp))
                    Column {
                        Text(verdict.headline.asString(), Modifier.announced(), style = MaterialTheme.typography.titleSmall)
                        Text(verdict.detail.asString(), style = MaterialTheme.typography.bodySmall)
                    }
                }
            }

            val sinceClear = sinceClearCounts(readiness.kmSinceClear, readiness.warmUpsSinceClear, engineMinutes = null, LocalUnits.current.distance)
            if (sinceClear.isNotEmpty()) {
                Muted(uiText(R.string.codes_since_clear, UiText.Joined(sinceClear, rawText(" · "))).asString())
            }

            // Without the light, the verdict says so.
            if (failing && readiness.missing.isNotEmpty()) {
                Muted(uiText(R.string.light_codes_self_tests_partial, missingReasons(readiness.missing)).asString())
            }

            supported.forEach { monitor ->
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(monitorLabel(monitor.name).asString(), style = MaterialTheme.typography.bodyMedium, modifier = Modifier.weight(1f))
                    val done = monitor.status == MonitorStatus.Complete
                    Text(
                        stringResource(if (done) R.string.codes_monitor_complete else R.string.codes_monitor_incomplete),
                        style = MaterialTheme.typography.labelLarge,
                        color = if (done) MaterialTheme.colorScheme.onSurfaceVariant else MaterialTheme.colorScheme.error,
                    )
                }
            }
            val notFitted = readiness.monitors.filter { it.status == MonitorStatus.NotSupported }
            if (supported.isEmpty()) {
                // The car reports none, which doesn't mean that they aren't fitted. Without the light, the verdict says so.
                if (failing) Muted(stringResource(R.string.codes_no_self_tests))
            } else if (notFitted.isNotEmpty()) {
                val names = notFitted.map { monitorLabel(it.name).asString() }
                Muted(stringResource(R.string.codes_not_fitted, names.joinToString(stringResource(R.string.codes_list_separator))))
            }
            if (incomplete.isNotEmpty()) {
                Text(
                    stringResource(R.string.codes_drive_hint, LocalUnits.current.distance.steadySpeed),
                    style = MaterialTheme.typography.bodySmall,
                )
            }
        }
    }
}

/** Instead of the readiness monitors, which come with the light. [reported] is false if the car doesn't have them. */
internal fun unreadStatusText(reported: Boolean): UiText =
    if (reported) uiText(R.string.light_codes_unread) else withDashboardHint(uiText(R.string.light_codes_not_reported))

internal class ReadinessVerdict(val symbol: String, val headline: UiText, val detail: UiText)

internal fun readinessVerdict(readiness: Readiness): ReadinessVerdict {
    val supported = readiness.supported.size
    val incomplete = readiness.incomplete.size
    return when {
        readiness.milOn -> ReadinessVerdict(
            "✕",
            uiPlural(R.plurals.codes_mil_on, readiness.storedCodeCount),
            uiText(R.string.codes_mil_on_detail),
        )
        // Neither the light nor the self-tests are known for the car then.
        readiness.missing.isNotEmpty() -> ReadinessVerdict(
            "!",
            uiText(R.string.ecus_status_missing),
            uiText(R.string.ecus_status_missing_detail, missingReasons(readiness.missing)),
        )
        supported == 0 -> ReadinessVerdict(
            "i",
            uiText(R.string.codes_no_self_tests),
            uiText(R.string.codes_no_self_tests_detail),
        )
        incomplete > 0 -> ReadinessVerdict(
            "!",
            uiPlural(R.plurals.codes_not_ready, incomplete, incomplete, supported),
            uiText(R.string.codes_not_ready_detail),
        )
        else -> ReadinessVerdict(
            "✓",
            uiPlural(R.plurals.codes_ready, supported),
            uiText(R.string.codes_ready_detail),
        )
    }
}

@Composable
private fun Muted(text: String, modifier: Modifier = Modifier) {
    Text(text, modifier, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
}

@Composable
private fun CodeRow(info: DtcInfo) {
    Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
        Text(info.code, style = MaterialTheme.typography.titleLarge, fontFamily = FontFamily.Monospace)
        Text(
            text = info.description ?: when {
                info.manufacturerSpecific -> stringResource(R.string.codes_manufacturer_specific)
                else -> stringResource(R.string.codes_no_description)
            },
            style = MaterialTheme.typography.bodyLarge,
        )
        Text(
            codeSystemLabel(info.system).asString(),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}
