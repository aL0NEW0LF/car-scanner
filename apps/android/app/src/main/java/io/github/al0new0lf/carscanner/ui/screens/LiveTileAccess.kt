package io.github.al0new0lf.carscanner.ui.screens

import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import io.github.al0new0lf.carscanner.R

/** The place of a tile among the others: the values before and after it, if any. */
internal data class TilePlace(val before: Int?, val after: Int?) {
    companion object {
        /** [pids]: of all tiles, in the order they are shown in. */
        fun of(pid: Int, pids: List<Int>): TilePlace {
            val index = pids.indexOf(pid)
            return if (index < 0) TilePlace(null, null) else TilePlace(pids.getOrNull(index - 1), pids.getOrNull(index + 1))
        }
    }
}

/**
 * What only the eye and a finger can do otherwise: a screen reader says that the tile's chart is open, which is shown
 * by its colour, and offers to move the tile, which takes a long press and a drag. [onSwap] moves it to the
 * place of another one. Without a chart ([hasChart]), a tap does nothing.
 */
@Composable
internal fun Modifier.tileForScreenReaders(selected: Boolean, hasChart: Boolean, place: TilePlace, onSwap: (pid: Int) -> Unit): Modifier {
    val open = stringResource(R.string.live_chart_is_open)
    val tap = stringResource(if (selected) R.string.live_action_close_chart else R.string.live_action_open_chart)
    val earlier = stringResource(R.string.live_move_earlier)
    val later = stringResource(R.string.live_move_later)
    return semantics(mergeDescendants = true) {
        if (selected) stateDescription = open
        if (hasChart) onClick(label = tap, action = null)
        customActions = listOfNotNull(
            place.before?.let { CustomAccessibilityAction(earlier) { onSwap(it); true } },
            place.after?.let { CustomAccessibilityAction(later) { onSwap(it); true } },
        )
    }
}

/** The first part of [tileForScreenReaders], for the round gauges: they have their own description, and don't move. */
@Composable
internal fun Modifier.gaugeForScreenReaders(selected: Boolean): Modifier {
    val open = stringResource(R.string.live_chart_is_open)
    return if (selected) semantics { stateDescription = open } else this
}
