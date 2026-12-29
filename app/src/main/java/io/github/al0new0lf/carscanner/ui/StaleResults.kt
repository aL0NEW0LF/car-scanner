package io.github.al0new0lf.carscanner.ui

import io.github.al0new0lf.carscanner.R

/*
 * What becomes of results read before the fault codes were cleared, or may have been. The Codes and Modules
 * tabs' are in ConsoleActions.kt.
 */

/** Every tab once [clear] was sent, except the detailed self-tests: their reader also has a read to stop. */
internal fun UiState.after(clear: TypedClear): UiState =
    copy(dtc = dtc.after(clear), modules = modules.after(clear), check = check.after(clear))

/** The detailed self-test results, which any clear resets. */
internal fun MonitorTestsState.after(clear: TypedClear): MonitorTestsState {
    if (results == null && !reading) return this
    return MonitorTestsState(
        message = uiText(if (clear.confirmed) R.string.msg_detailed_tests_cleared else R.string.msg_detailed_tests_maybe_cleared),
    )
}

/**
 * The used-car check. A finished one stays, marked: it is the only trace of what the car reported before,
 * which can't be read again. One still running has read some of it before and some after, and nobody could
 * tell which: it isn't shown.
 */
internal fun CheckState.after(clear: TypedClear?): CheckState {
    if (clear == null || result == null) return this
    if (running) {
        return copy(
            result = null,
            message = uiText(if (clear.confirmed) R.string.msg_check_cleared_during else R.string.msg_check_maybe_cleared_during),
        )
    }
    // Codes that were cleared stay so, whatever became of a later clear.
    if (result.clearedAfter != null && !clear.confirmed) return this
    return copy(
        result = result.copy(
            clearedAfter = uiText(if (clear.confirmed) R.string.check_cleared_after else R.string.check_maybe_cleared_after),
        ),
    )
}
