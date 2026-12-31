package io.github.al0new0lf.carscanner.ui.screens

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconToggleButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import io.github.al0new0lf.carscanner.R
import io.github.al0new0lf.carscanner.obdb.CarDataValue
import io.github.al0new0lf.carscanner.obdb.LiveSignal
import io.github.al0new0lf.carscanner.obdb.MAX_LIVE_SIGNALS
import io.github.al0new0lf.carscanner.obdb.SignalRef
import io.github.al0new0lf.carscanner.ui.LivePinResult

/** Offered for what the car answered and may be asked while driving; one put on Live before can always go. */
internal fun CarDataValue.hasLivePin(pinned: Set<SignalRef>): Boolean = (live && text != null) || isPinned(pinned)

internal fun CarDataValue.isPinned(pinned: Set<SignalRef>): Boolean = pinned.any { it.standsFor(signal) }

/** Puts [value] on the Live tab, or takes it off. */
@Composable
internal fun LivePinButton(value: CarDataValue, onLive: Boolean, onSet: (signal: SignalRef, onLive: Boolean) -> LivePinResult) {
    var refusal by rememberSaveable { mutableStateOf<LivePinResult?>(null) }
    IconToggleButton(checked = onLive, onCheckedChange = { refusal = onSet(value.signal, it) }) {
        Icon(
            painterResource(if (onLive) R.drawable.ic_pin_filled else R.drawable.ic_pin),
            contentDescription = stringResource(R.string.live_car_pin, value.name),
        )
    }
    LivePinRefusal(refusal, onDismiss = { refusal = null })
}

/** What the pins are for, and why some values have none. */
@Composable
internal fun LivePinHint(values: List<CarDataValue>) {
    Column {
        Text(stringResource(R.string.live_car_hint, MAX_LIVE_SIGNALS), style = MaterialTheme.typography.bodyMedium)
        if (values.any { !it.live && it.text != null }) {
            Text(
                stringResource(R.string.live_car_hint_session),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(top = 4.dp),
            )
        }
    }
}

/** Above the OBDb's values in Live's "Choose values", with the credit its licence asks for. */
@Composable
internal fun CarValuesHeader() {
    HorizontalDivider(Modifier.padding(vertical = 8.dp))
    Text(stringResource(R.string.live_car_header), Modifier.sectionTitle(), style = MaterialTheme.typography.titleSmall)
    ObdbCredit(R.string.live_car_credit)
}

@Composable
internal fun RemoveCarValueButton(signal: LiveSignal, onRemove: (SignalRef) -> LivePinResult) {
    var refusal by rememberSaveable { mutableStateOf<LivePinResult?>(null) }
    IconButton(onClick = { refusal = onRemove(signal.ref) }) {
        Icon(
            painterResource(R.drawable.ic_pin_filled),
            contentDescription = stringResource(R.string.live_car_remove, signal.signal.name),
            tint = MaterialTheme.colorScheme.primary,
        )
    }
    LivePinRefusal(refusal, onDismiss = { refusal = null })
}

@Composable
private fun LivePinRefusal(result: LivePinResult?, onDismiss: () -> Unit) {
    val text = when (result) {
        null, LivePinResult.Done -> return
        LivePinResult.TooMany -> stringResource(R.string.live_car_too_many, MAX_LIVE_SIGNALS)
        LivePinResult.Recorded -> stringResource(R.string.live_car_recorded)
    }
    AlertDialog(
        onDismissRequest = onDismiss,
        text = { DialogText { Text(text) } },
        confirmButton = { TextButton(onClick = onDismiss) { Text(stringResource(R.string.live_done)) } },
    )
}
