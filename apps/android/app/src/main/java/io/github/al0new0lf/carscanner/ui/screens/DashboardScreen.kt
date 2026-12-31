package io.github.al0new0lf.carscanner.ui.screens

import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import android.os.SystemClock
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.animateScrollBy
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyGridScope
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.Checkbox
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.LifecycleStartEffect
import io.github.al0new0lf.carscanner.R
import io.github.al0new0lf.carscanner.obd.LivePid
import io.github.al0new0lf.carscanner.obdb.SignalRef
import io.github.al0new0lf.carscanner.ui.ConnectionState
import io.github.al0new0lf.carscanner.ui.LandscapeLayout
import io.github.al0new0lf.carscanner.ui.LivePinResult
import io.github.al0new0lf.carscanner.ui.LiveReading
import io.github.al0new0lf.carscanner.ui.LocalUnits
import io.github.al0new0lf.carscanner.ui.OneLineText
import io.github.al0new0lf.carscanner.ui.RecordingState
import io.github.al0new0lf.carscanner.ui.UiState
import io.github.al0new0lf.carscanner.ui.asString
import io.github.al0new0lf.carscanner.ui.chart.ChartMath
import io.github.al0new0lf.carscanner.ui.chart.ChartWindow
import io.github.al0new0lf.carscanner.ui.chart.LiveChartCard
import io.github.al0new0lf.carscanner.ui.chart.Sample
import io.github.al0new0lf.carscanner.ui.chart.Sparkline
import io.github.al0new0lf.carscanner.ui.formatDuration
import io.github.al0new0lf.carscanner.ui.gauge.GaugeSpec
import io.github.al0new0lf.carscanner.ui.gauge.RoundGaugeCard
import io.github.al0new0lf.carscanner.ui.ltr
import io.github.al0new0lf.carscanner.ui.updateInterval
import kotlinx.coroutines.delay
import sh.calvin.reorderable.ReorderableItem
import sh.calvin.reorderable.rememberReorderableLazyGridState

private const val SPARKLINE_WINDOW_MS = 60_000L

@Composable
fun DashboardScreen(
    state: UiState,
    onStartPolling: () -> Unit,
    onStopPolling: () -> Unit,
    onStartRecording: () -> Unit,
    onStopRecording: () -> Unit,
    onSetPidVisible: (pid: Int, visible: Boolean) -> Unit,
    onShowAllPids: () -> Unit,
    onSetRoundGauges: (Boolean) -> Unit,
    onMovePid: (fromPid: Int, toPid: Int) -> Unit,
    onRemoveCarValue: (SignalRef) -> LivePinResult,
    modifier: Modifier = Modifier,
) {
    // Poll while this screen is visible and the app is in the foreground. A recording trip keeps
    // polling on its own (in the background too).
    LifecycleStartEffect(Unit) {
        onStartPolling()
        onStopOrDispose { onStopPolling() }
    }

    if (state.dashboardPids.isEmpty()) {
        Text(
            stringResource(R.string.live_no_supported_pids),
            modifier = modifier.padding(16.dp),
        )
        return
    }

    // Kept here, not where they are used: turning the phone changes the layout, and what its parts remember is lost.
    var selectedPid by rememberSaveable { mutableStateOf<Int?>(null) }
    var chartWindow by rememberSaveable { mutableStateOf(ChartWindow.M1) }
    var choosingValues by rememberSaveable { mutableStateOf(false) }
    val startRecording = rememberStartRecording(onStartRecording)

    val units = LocalUnits.current
    val visible = state.visiblePids
    val gauges = if (state.roundGauges) {
        visible.mapNotNull { pid -> GaugeSpec.forPid(pid.pid, units)?.let { pid to it } }
    } else {
        emptyList()
    }
    val tiles = visible.filter { pid -> gauges.none { it.first == pid } }
    val selected = visible.firstOrNull { it.pid == selectedPid && it.hasChart }

    val window = LocalWindowInfo.current.containerDpSize
    val landscape = LandscapeLayout.isSideBySide(window.width.value, window.height.value)

    val haptics = LocalHapticFeedback.current
    // One for each layout: a tile isn't at the same index in both.
    val gridState = key(landscape) { rememberLazyGridState() }
    val reorderState = rememberReorderableLazyGridState(gridState) { from, to ->
        // Only tiles (Int keys) are reorderable; headers, gauges and the chart use String keys.
        val fromPid = from.key as? Int
        val toPid = to.key as? Int
        if (fromPid != null && toPid != null) {
            onMovePid(fromPid, toPid)
            haptics.performHapticFeedback(HapticFeedbackType.SegmentFrequentTick)
        }
    }

    val toggleChart = { pid: Int ->
        selectedPid = if (selectedPid == pid) null else pid
        // In landscape the chart comes first: without this, the grid would stay on the tiles below it.
        if (landscape && selectedPid != null) gridState.requestScrollToItem(0)
    }
    LaunchedEffect(landscape) {
        // Opened in portrait: this grid may still be where the tiles were scrolled to before.
        if (landscape && selectedPid != null) gridState.requestScrollToItem(0)
    }

    // In portrait the chart comes after the gauges: out of sight for a tile tapped further down.
    LaunchedEffect(landscape, selected?.pid) {
        if (landscape || selected == null) return@LaunchedEffect
        withFrameNanos { } // until then, the chart has no place in the grid yet
        val chart = gridState.layoutInfo.visibleItemsInfo.firstOrNull { it.key == "chart" }
        if (chart == null) {
            // The recording bar and the header are always there, the gauges aren't.
            gridState.animateScrollToItem(if (gauges.isEmpty()) 2 else 3)
        } else {
            val distance = ChartMath.scrollToShow(chart.offset.y, chart.size.height, gridState.layoutInfo.viewportEndOffset)
            if (distance != 0) gridState.animateScrollBy(distance.toFloat())
        }
    }

    val recordingBar = @Composable { barModifier: Modifier ->
        RecordingBar(
            state.recording,
            // While it reconnects, there is no car to record. The banner above says so.
            canRecord = visible.isNotEmpty() && state.connection is ConnectionState.Connected,
            onStart = startRecording,
            onStop = onStopRecording,
            compact = landscape,
            modifier = barModifier,
        )
    }
    val header = @Composable { headerModifier: Modifier ->
        DashboardHeader(
            shown = visible.size,
            total = state.dashboardPids.size,
            roundMs = state.roundMs,
            hintLines = when {
                !landscape -> Int.MAX_VALUE
                state.recording == null -> 2
                // Beside it, the state of the recording needs the room more.
                else -> 0
            },
            onChooseValues = { choosingValues = true },
            modifier = headerModifier,
        )
    }
    val gauge = @Composable { pid: LivePid, spec: GaugeSpec, gaugeModifier: Modifier ->
        RoundGaugeCard(
            label = pid.title.asString(),
            spec = spec,
            reading = state.live[pid.pid]?.let(units::show),
            selected = pid.pid == selectedPid,
            onClick = { toggleChart(pid.pid) },
            enlargeText = landscape,
            modifier = gaugeModifier.gaugeForScreenReaders(selected = pid.pid == selectedPid),
        )
    }

    // The round gauges come before these, or beside them in landscape.
    fun LazyGridScope.chartAndTiles(plotHeight: Dp) {
        if (visible.isEmpty()) {
            item(key = "empty", span = { GridItemSpan(maxLineSpan) }) {
                Text(
                    stringResource(R.string.live_no_values_selected),
                    style = MaterialTheme.typography.bodyMedium,
                    modifier = Modifier.padding(vertical = 24.dp),
                )
            }
        }
        if (selected != null) {
            item(key = "chart", span = { GridItemSpan(maxLineSpan) }) {
                // History is kept in the car's units, so it stays right when the user changes theirs.
                val samples = state.history[selected.pid].orEmpty()
                val shownSamples = remember(samples, units) {
                    samples.map { it.copy(value = units.convert(it.value.toDouble(), selected.unit).toFloat()) }
                }
                LiveChartCard(
                    label = selected.title.asString(),
                    unit = units.symbol(selected.unit),
                    samples = shownSamples,
                    current = state.live[selected.pid]?.available == true,
                    window = chartWindow,
                    onWindowChange = { chartWindow = it },
                    onClose = { selectedPid = null },
                    plotHeight = plotHeight,
                )
            }
        }
        items(tiles, key = { it.pid }) { pid ->
            ReorderableItem(reorderState, key = pid.pid) { dragging ->
                GaugeCard(
                    label = pid.title.asString(),
                    reading = state.live[pid.pid]?.let(units::show),
                    // Not converted: the sparkline scales to its own range, so its shape is the same in any unit.
                    samples = state.history[pid.pid].orEmpty(),
                    selected = pid.pid == selectedPid,
                    dragging = dragging,
                    compact = landscape,
                    isNumber = pid.hasChart,
                    onClick = { toggleChart(pid.pid) },
                    // Long-press then drag to move a tile; a short tap still opens its chart.
                    modifier = Modifier
                        .tileForScreenReaders(
                            selected = pid.pid == selectedPid,
                            hasChart = pid.hasChart,
                            place = TilePlace.of(pid.pid, tiles.map { it.pid }),
                            onSwap = { onMovePid(pid.pid, it) },
                        )
                        .longPressDraggableHandle(
                            onDragStarted = { haptics.performHapticFeedback(HapticFeedbackType.LongPress) },
                        ),
                )
            }
        }
    }

    if (landscape) {
        val gap = LandscapeLayout.GAP.dp
        Column(modifier.padding(horizontal = 16.dp)) {
            Row(
                Modifier.padding(vertical = 4.dp),
                horizontalArrangement = Arrangement.spacedBy(16.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                val recording = state.recording != null
                recordingBar(if (recording) Modifier.weight(1f) else Modifier)
                header(if (recording) Modifier else Modifier.weight(1f))
            }
            BoxWithConstraints {
                val height = (maxHeight - gap).value
                val gaugeSize = LandscapeLayout.gaugeSize(maxWidth.value, height, gauges.size, chartOpen = selected != null)
                val chartLabel = with(LocalDensity.current) { MaterialTheme.typography.labelSmall.lineHeight.toDp() }
                Row(horizontalArrangement = Arrangement.spacedBy(gap)) {
                    for ((pid, spec) in gauges) gauge(pid, spec, Modifier.width(gaugeSize.dp))
                    LazyVerticalGrid(
                        columns = GridCells.Adaptive(LandscapeLayout.MIN_TILE.dp),
                        state = gridState,
                        contentPadding = PaddingValues(bottom = gap),
                        horizontalArrangement = Arrangement.spacedBy(gap),
                        verticalArrangement = Arrangement.spacedBy(gap),
                    ) {
                        chartAndTiles(plotHeight = LandscapeLayout.plotHeight(height, chartLabel.value).dp)
                    }
                }
            }
        }
    } else {
        LazyVerticalGrid(
            columns = GridCells.Adaptive(minSize = 160.dp),
            state = gridState,
            modifier = modifier,
            contentPadding = PaddingValues(16.dp),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            item(key = "recording", span = { GridItemSpan(maxLineSpan) }) { recordingBar(Modifier) }
            item(key = "header", span = { GridItemSpan(maxLineSpan) }) { header(Modifier) }
            if (gauges.isNotEmpty()) {
                item(key = "gauges", span = { GridItemSpan(maxLineSpan) }) {
                    Row(
                        Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(12.dp, Alignment.CenterHorizontally),
                    ) {
                        for ((pid, spec) in gauges) gauge(pid, spec, Modifier.weight(1f).widthIn(max = 320.dp))
                        // A lone gauge stays half-width instead of filling the row.
                        if (gauges.size == 1) Spacer(Modifier.weight(1f).widthIn(max = 320.dp))
                    }
                }
            }
            chartAndTiles(plotHeight = 200.dp)
        }
    }

    if (choosingValues) {
        ChooseValuesDialog(
            pids = state.dashboardPids,
            hiddenPids = state.hiddenPids,
            live = state.live,
            roundGauges = state.roundGauges,
            recording = state.recording != null,
            onSetPidVisible = onSetPidVisible,
            onShowAll = onShowAllPids,
            onSetRoundGauges = onSetRoundGauges,
            onRemoveCarValue = onRemoveCarValue,
            onDismiss = { choosingValues = false },
        )
    }
}

@Composable
private fun DashboardHeader(
    shown: Int,
    total: Int,
    roundMs: Long?,
    hintLines: Int,
    onChooseValues: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val text = if (roundMs == null) {
        pluralStringResource(R.plurals.live_header, total, shown, total)
    } else {
        val seconds = updateInterval(roundMs)
        pluralStringResource(R.plurals.live_header_with_refresh, total, shown, total, seconds)
    }

    @Composable
    fun Hint(modifier: Modifier) {
        if (hintLines == 0) return
        Text(
            text,
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            maxLines = hintLines,
            overflow = TextOverflow.Ellipsis,
            modifier = modifier,
        )
    }

    @Composable
    fun ChooseValues() {
        TextButton(onClick = onChooseValues) { Text(stringResource(R.string.live_choose_values)) }
    }

    // With a large font, the button would leave the hint a column of single words.
    if (hintLines == Int.MAX_VALUE && LocalDensity.current.fontScale > 1.3f) {
        Column(modifier) {
            Hint(Modifier)
            ChooseValues()
        }
    } else {
        Row(modifier, verticalAlignment = Alignment.CenterVertically) {
            Hint(Modifier.weight(1f))
            ChooseValues()
        }
    }
}

@Composable
private fun ChooseValuesDialog(
    pids: List<LivePid>,
    hiddenPids: Set<Int>,
    live: Map<Int, LiveReading>,
    roundGauges: Boolean,
    recording: Boolean,
    onSetPidVisible: (Int, Boolean) -> Unit,
    onShowAll: () -> Unit,
    onSetRoundGauges: (Boolean) -> Unit,
    onRemoveCarValue: (SignalRef) -> LivePinResult,
    onDismiss: () -> Unit,
) {
    val units = LocalUnits.current
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.live_choose_values)) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState())) {
                Text(
                    stringResource(
                        if (recording) R.string.live_choose_values_hint_recording else R.string.live_choose_values_hint,
                    ),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(bottom = 8.dp),
                )
                if (pids.any { it.pid in GaugeSpec.BY_PID }) {
                    Row(
                        Modifier
                            .fillMaxWidth()
                            .toggleable(value = roundGauges, role = Role.Switch, onValueChange = onSetRoundGauges)
                            .padding(vertical = 8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(stringResource(R.string.live_round_gauges), Modifier.weight(1f))
                        Switch(checked = roundGauges, onCheckedChange = null)
                    }
                    HorizontalDivider(Modifier.padding(vertical = 4.dp))
                }
                val (carValues, standard) = pids.partition { it.signal != null }
                for (pid in standard + carValues) {
                    if (pid == carValues.firstOrNull()) CarValuesHeader()
                    val checked = pid.pid !in hiddenPids
                    Row(
                        Modifier
                            .fillMaxWidth()
                            .toggleable(
                                value = checked,
                                role = Role.Checkbox,
                                onValueChange = { onSetPidVisible(pid.pid, it) },
                            )
                            .padding(vertical = 2.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Checkbox(checked = checked, onCheckedChange = null, modifier = Modifier.padding(12.dp))
                        Text(pid.title.asString(), Modifier.weight(1f))
                        live[pid.pid]?.takeIf { it.available }?.let(units::show)?.let { reading ->
                            Text(
                                "${reading.value} ${reading.unit}".trim(),
                                // A value with its unit reads "12.5 %" in every language, like the gauges.
                                style = MaterialTheme.typography.bodySmall.ltr(),
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        pid.signal?.let { RemoveCarValueButton(it, onRemoveCarValue) }
                    }
                }
            }
        },
        confirmButton = { TextButton(onClick = onDismiss) { Text(stringResource(R.string.live_done)) } },
        dismissButton = {
            TextButton(onClick = onShowAll, enabled = hiddenPids.isNotEmpty()) { Text(stringResource(R.string.live_show_all)) }
        },
    )
}

/** Starts recording, after asking to show its notification if need be. */
@Composable
private fun rememberStartRecording(onStart: () -> Unit): () -> Unit {
    val context = LocalContext.current
    // The recording notification (with its Stop button) needs this; recording works either way.
    val askNotifications = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {
        onStart()
    }
    return {
        // Android 12 has no such permission: a request for it is dropped without calling back,
        // so with notifications turned off the recording would never start.
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            askNotifications.launch(Manifest.permission.POST_NOTIFICATIONS)
        } else {
            onStart()
        }
    }
}

@Composable
private fun RecordingBar(
    recording: RecordingState?,
    canRecord: Boolean,
    onStart: () -> Unit,
    onStop: () -> Unit,
    compact: Boolean,
    modifier: Modifier = Modifier,
) {
    if (recording == null) {
        OutlinedButton(onClick = onStart, enabled = canRecord, modifier = modifier) {
            Text(stringResource(R.string.live_record_trip))
        }
        return
    }

    var now by remember { mutableLongStateOf(SystemClock.elapsedRealtime()) }
    LaunchedEffect(recording.startedAtElapsedMs) {
        while (true) {
            now = SystemClock.elapsedRealtime()
            delay(1_000)
        }
    }
    val elapsed = formatDuration((now - recording.startedAtElapsedMs) / 1000)

    Card(
        modifier = modifier.fillMaxWidth(),
        colors = CardDefaults.cardColors(
            containerColor = MaterialTheme.colorScheme.errorContainer,
            contentColor = MaterialTheme.colorScheme.onErrorContainer,
        ),
    ) {
        Row(
            // Compact, it is as high as the "Record trip" button, so that the gauges keep their place.
            Modifier.padding(horizontal = 16.dp, vertical = if (compact) 0.dp else 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(
                Modifier
                    .size(12.dp)
                    .background(MaterialTheme.colorScheme.error, CircleShape),
            )
            val status = if (recording.waitingForCar) {
                stringResource(R.string.live_recording_waiting)
            } else {
                pluralStringResource(R.plurals.live_recording_status, recording.rows, elapsed, recording.rows)
            }
            val statusStyle = MaterialTheme.typography.titleSmall
            val statusModifier = Modifier
                .weight(1f)
                .padding(horizontal = 12.dp)
            if (compact) {
                OneLineText(status, statusModifier, statusStyle, LocalContentColor.current)
            } else {
                Text(status, statusModifier, style = statusStyle)
            }
            Button(onClick = onStop) { Text(stringResource(R.string.live_stop)) }
        }
    }
}

@Composable
private fun GaugeCard(
    label: String,
    reading: LiveReading?,
    samples: List<Sample>,
    selected: Boolean,
    dragging: Boolean,
    compact: Boolean,
    /** False for a state ("PARK"), which has no chart to open. */
    isNumber: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val containerColor = if (selected) {
        MaterialTheme.colorScheme.secondaryContainer
    } else {
        MaterialTheme.colorScheme.surfaceContainerHighest
    }
    val colors = CardDefaults.cardColors(containerColor = containerColor)
    // Lift the tile while it is being dragged.
    val elevation = CardDefaults.cardElevation(defaultElevation = if (dragging) 8.dp else 0.dp)
    val content = @Composable {
        Column(if (compact) Modifier.padding(horizontal = 12.dp, vertical = 8.dp) else Modifier.padding(16.dp)) {
            OneLineText(label)
            // Value then unit, left to right in every language, like the gauges.
            CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Ltr) {
                Row(verticalAlignment = Alignment.Bottom) {
                    val color = if (reading?.available == false) {
                        MaterialTheme.colorScheme.outline
                    } else {
                        MaterialTheme.colorScheme.onSurface
                    }
                    val style = MaterialTheme.typography.headlineMedium
                    if (isNumber) {
                        Text(reading?.value ?: "…", style = style, color = color)
                    } else {
                        // It can be a few words: on one line, so that the tile stays as high as the others.
                        OneLineText(reading?.value ?: "…", Modifier.weight(1f, fill = false), style, color)
                    }
                    if (!reading?.unit.isNullOrBlank()) {
                        Text(
                            " ${reading.unit}",
                            style = MaterialTheme.typography.bodyMedium,
                            modifier = Modifier.padding(bottom = 4.dp),
                        )
                    }
                }
            }
            Sparkline(
                samples = samples,
                current = reading?.available == true,
                windowMs = SPARKLINE_WINDOW_MS,
                ringColor = containerColor,
                modifier = Modifier
                    .fillMaxWidth()
                    .height(if (compact) 24.dp else 32.dp)
                    .padding(top = 4.dp),
            )
        }
    }
    val cardModifier = modifier.fillMaxWidth()
    if (isNumber) {
        Card(onClick, cardModifier, colors = colors, elevation = elevation) { content() }
    } else {
        Card(cardModifier, colors = colors, elevation = elevation) { content() }
    }
}
