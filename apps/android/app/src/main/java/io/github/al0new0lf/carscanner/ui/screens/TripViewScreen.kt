package io.github.al0new0lf.carscanner.ui.screens

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.al0new0lf.carscanner.R
import io.github.al0new0lf.carscanner.trip.TripDetails
import io.github.al0new0lf.carscanner.trip.TripStats
import io.github.al0new0lf.carscanner.trip.TripSummary
import io.github.al0new0lf.carscanner.trip.TripValue
import io.github.al0new0lf.carscanner.trip.TripValueName
import io.github.al0new0lf.carscanner.ui.LandscapeLayout
import io.github.al0new0lf.carscanner.ui.LocalUnits
import io.github.al0new0lf.carscanner.ui.TripView
import io.github.al0new0lf.carscanner.ui.TripViewModel
import io.github.al0new0lf.carscanner.ui.Units
import io.github.al0new0lf.carscanner.ui.chart.ChartMath
import io.github.al0new0lf.carscanner.ui.chart.TripLineChart
import io.github.al0new0lf.carscanner.ui.chart.measureText
import io.github.al0new0lf.carscanner.ui.formatDuration
import io.github.al0new0lf.carscanner.ui.ltr
import java.io.File

/** A saved trip: what the file holds, and a chart of each value over the whole trip. */
@Composable
fun TripViewScreen(
    path: String,
    /** The trip in the list of trips, for its date; null while that list isn't there yet. */
    summary: TripSummary?,
    viewModel: TripViewModel,
    modifier: Modifier = Modifier,
) {
    LaunchedEffect(path) { viewModel.open(path) }
    val view by viewModel.view.collectAsStateWithLifecycle()
    // The columns whose chart is open, by position; null until the user opens or closes one.
    var opened by rememberSaveable(path) { mutableStateOf<List<Int>?>(null) }

    BoxWithConstraints(modifier) {
        val labelHeight = with(LocalDensity.current) { MaterialTheme.typography.labelSmall.lineHeight.toDp() }
        val plotHeight = LandscapeLayout.plotHeight(maxHeight.value, labelHeight.value).dp

        LazyColumn(
            contentPadding = PaddingValues(16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            item {
                Text(
                    summary?.let { tripTitle(it) } ?: File(path).nameWithoutExtension,
                    Modifier.sectionTitle(),
                    style = MaterialTheme.typography.titleLarge,
                )
            }
            when (val current = view) {
                TripView.Loading -> item { Loading() }
                TripView.Missing -> item { Text(stringResource(R.string.trip_view_missing)) }
                TripView.Unreadable -> item { Text(stringResource(R.string.trip_view_unreadable)) }
                is TripView.Ready -> {
                    val trip = current.trip
                    if (trip.rows == 0) {
                        item { Text(stringResource(R.string.trip_view_empty)) }
                        return@LazyColumn
                    }
                    // Something to see at once, and an example of what a tap does.
                    val open = opened ?: listOf(trip.values.indexOfFirst { it.stats != null })
                    item { Summary(trip) }
                    itemsIndexed(trip.values, key = { index, _ -> index }) { index, value ->
                        ValueCard(
                            value = value,
                            durationMs = trip.durationMs,
                            chartOpen = index in open,
                            onToggleChart = { opened = if (index in open) open - index else open + index },
                            plotHeight = plotHeight,
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun Loading() {
    Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
        CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
        Text(stringResource(R.string.trip_view_loading))
    }
}

@Composable
private fun Summary(trip: TripDetails) {
    val units = LocalUnits.current
    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        val rows = pluralStringResource(R.plurals.trips_rows, trip.rows, trip.rows)
        Text("${formatDuration(trip.durationMs / 1000)} · $rows", style = MaterialTheme.typography.bodyMedium)
        if (trip.distanceKm != null) {
            val distance = units.convert(trip.distanceKm, "km")
            Text(
                stringResource(
                    R.string.trip_view_distance,
                    ChartMath.format(distance, if (distance >= 100) 0 else 1),
                    units.symbol("km"),
                ),
                style = MaterialTheme.typography.bodyMedium,
            )
            Note(stringResource(R.string.trip_view_distance_note))
        }
        Note(stringResource(R.string.trip_view_hint))
    }
}

@Composable
private fun Note(text: String) {
    Text(text, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
}

@Composable
private fun ValueCard(
    value: TripValue,
    durationMs: Long,
    chartOpen: Boolean,
    onToggleChart: () -> Unit,
    plotHeight: Dp,
) {
    val units = LocalUnits.current
    val name = remember(value) { TripValueName.of(value.header) }
    val label = name.label?.let { stringResource(it) } ?: name.name
    val unit = units.symbol(name.unit)
    val stats = remember(value, units) { value.stats?.convertedTo(units, name.unit) }
    val lines = remember(value, units) {
        value.lines.map { line ->
            line.map { it.copy(value = units.convert(it.value.toDouble(), name.unit).toFloat()) }
        }
    }
    val decimals = remember(lines) { ChartMath.decimalsOf(lines.flatten().map { it.value }) }
    val containerColor = MaterialTheme.colorScheme.surfaceContainerHigh

    Card(modifier = Modifier.fillMaxWidth(), colors = CardDefaults.cardColors(containerColor = containerColor)) {
        val toggleLabel = stringResource(if (chartOpen) R.string.trip_view_hide_chart else R.string.trip_view_show_chart)
        // Not the whole card: a touch on the chart is for its readings.
        val header = if (stats == null) {
            Modifier
        } else {
            Modifier.clickable(onClickLabel = toggleLabel, role = Role.Button, onClick = onToggleChart)
        }
        Column(
            header
                .fillMaxWidth()
                .padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text(
                if (unit.isEmpty()) label else stringResource(R.string.live_chart_title_with_unit, label, ltr(unit)),
                Modifier.sectionTitle(),
                style = MaterialTheme.typography.titleMedium,
            )
            if (stats != null) StatsRow(stats, unit, decimals)
            if (value.texts.isNotEmpty()) {
                val texts = value.texts.joinToString(" · ") + if (value.moreTexts) "…" else ""
                Note(stringResource(R.string.trip_view_texts, texts))
            }
            if (stats == null && value.texts.isEmpty()) Note(stringResource(R.string.trip_view_no_readings))
            if (stats != null) {
                Text(toggleLabel, style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary)
            }
        }
        if (chartOpen && stats != null) {
            TripLineChart(
                lines = lines,
                durationMs = durationMs,
                unit = unit,
                decimals = decimals,
                description = stringResource(
                    R.string.trip_view_chart_description,
                    label,
                    formatDuration(durationMs / 1000),
                    measureText(stats.min, decimals, unit),
                    measureText(stats.average, decimals, unit),
                    measureText(stats.max, decimals, unit),
                ),
                ringColor = containerColor,
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(start = 16.dp, end = 16.dp, bottom = 16.dp)
                    .height(plotHeight),
            )
        }
    }
}

@Composable
private fun StatsRow(stats: TripStats, unit: String, decimals: Int) {
    // Under each other when a large font leaves no room for the three.
    FlowRow(
        Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(24.dp),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        listOf(
            R.string.live_stat_min to stats.min,
            R.string.live_stat_avg to stats.average,
            R.string.live_stat_max to stats.max,
        ).forEach { (label, value) ->
            Column {
                Text(
                    stringResource(label),
                    style = MaterialTheme.typography.labelMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Text(
                    measureText(value, decimals, unit),
                    // "12.5 %" stays in that order in right-to-left languages.
                    style = MaterialTheme.typography.titleSmall.ltr(),
                    fontWeight = FontWeight.SemiBold,
                )
            }
        }
    }
}

private fun TripStats.convertedTo(units: Units, unit: String): TripStats {
    fun convert(value: Float) = units.convert(value.toDouble(), unit).toFloat()
    return TripStats(convert(min), convert(average), convert(max))
}
