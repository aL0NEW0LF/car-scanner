package io.github.al0new0lf.carscanner.ui.screens

import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.AssistChip
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import io.github.al0new0lf.carscanner.R
import io.github.al0new0lf.carscanner.ui.ConsoleLine
import io.github.al0new0lf.carscanner.ui.PendingWrite
import io.github.al0new0lf.carscanner.ui.SendResult
import io.github.al0new0lf.carscanner.ui.UiText
import io.github.al0new0lf.carscanner.ui.asString
import io.github.al0new0lf.carscanner.ui.ltr

private val QUICK_COMMANDS = listOf("ATRV", "ATDP", "ATI", "0100", "0101", "0902")

/**
 * Developer console: send raw AT / OBD commands and see the adapter's raw reply. [onSend] only sends a
 * command that changes the car once the user has confirmed it, which [confirming] asks for.
 */
@Composable
fun ConsoleScreen(
    lines: List<ConsoleLine>,
    connected: Boolean,
    busy: Boolean,
    confirming: PendingWrite.Typed?,
    onSend: (command: String, confirmed: Boolean) -> SendResult,
    onCancel: () -> Unit,
    modifier: Modifier = Modifier,
) {
    var input by rememberSaveable { mutableStateOf("") }
    val canSend = connected && !busy
    val listState = rememberLazyListState()

    // Not on their number, which stays the same once the oldest are dropped.
    LaunchedEffect(lines) {
        if (lines.isNotEmpty()) listState.animateScrollToItem(lines.lastIndex)
    }

    fun send(command: String = input, confirmed: Boolean = false) {
        // The keyboard's send key can't be disabled.
        if (!canSend || command.isBlank()) return
        // Unless it was sent, the command stays in the field: to correct it after cancelling, or to try again.
        if (onSend(command, confirmed) == SendResult.Sent) input = ""
    }

    // Commands and replies read left to right in every language; hints, buttons and our own sentences
    // follow the user's.
    val userDirection = LocalLayoutDirection.current

    Column(modifier.imePadding()) {
        CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Ltr) {
            LazyColumn(
                state = listState,
                modifier = Modifier.weight(1f).fillMaxWidth(),
                contentPadding = PaddingValues(16.dp),
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                if (lines.isEmpty()) {
                    item {
                        CompositionLocalProvider(LocalLayoutDirection provides userDirection) {
                            Text(
                                stringResource(R.string.console_hint),
                                modifier = Modifier.fillMaxWidth(),
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                }
                items(lines) { line ->
                    val direction = if (line.text is UiText.Raw) LayoutDirection.Ltr else userDirection
                    CompositionLocalProvider(LocalLayoutDirection provides direction) {
                        Text(
                            line.text.asString(),
                            // The reply, not the command that the user has just typed.
                            modifier = Modifier.fillMaxWidth().then(
                                if (line === lines.last() && line.kind != ConsoleLine.Kind.Sent) Modifier.announced() else Modifier,
                            ),
                            fontFamily = FontFamily.Monospace,
                            style = MaterialTheme.typography.bodyMedium,
                            color = when (line.kind) {
                                ConsoleLine.Kind.Sent -> MaterialTheme.colorScheme.primary
                                ConsoleLine.Kind.Reply -> MaterialTheme.colorScheme.onSurface
                                ConsoleLine.Kind.Error -> MaterialTheme.colorScheme.error
                            },
                        )
                    }
                }
            }

            Row(
                Modifier
                    .horizontalScroll(rememberScrollState())
                    .padding(horizontal = 16.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                QUICK_COMMANDS.forEach { command ->
                    AssistChip(onClick = { onSend(command, false) }, enabled = canSend, label = { Text(command) })
                }
            }
        }

        Row(
            Modifier
                .fillMaxWidth()
                .padding(16.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Ltr) {
                OutlinedTextField(
                    value = input,
                    onValueChange = { input = it },
                    modifier = Modifier.weight(1f),
                    singleLine = true,
                    placeholder = {
                        CompositionLocalProvider(LocalLayoutDirection provides userDirection) {
                            Text(stringResource(R.string.console_input_hint))
                        }
                    },
                    textStyle = MaterialTheme.typography.bodyLarge.copy(fontFamily = FontFamily.Monospace),
                    keyboardOptions = KeyboardOptions(
                        capitalization = KeyboardCapitalization.Characters,
                        autoCorrectEnabled = false,
                        imeAction = ImeAction.Send,
                    ),
                    keyboardActions = KeyboardActions(onSend = { send() }),
                )
            }
            Button(onClick = { send() }, enabled = canSend && input.isNotBlank()) {
                Text(stringResource(R.string.console_send))
            }
        }
    }

    if (confirming != null) {
        AlertDialog(
            onDismissRequest = onCancel,
            title = { Text(stringResource(R.string.console_confirm_title)) },
            text = {
                DialogText {
                    val text = if (confirming.known) R.string.console_confirm_text else R.string.console_confirm_unknown
                    Text(stringResource(text, ltr(confirming.command)))
                    confirming.destination?.let { Text(it.asString()) }
                }
            },
            confirmButton = {
                TextButton(onClick = { send(confirming.command, confirmed = true) }, enabled = canSend) { Text(stringResource(R.string.console_send)) }
            },
            dismissButton = {
                TextButton(onClick = onCancel) { Text(stringResource(R.string.console_cancel)) }
            },
        )
    }
}
