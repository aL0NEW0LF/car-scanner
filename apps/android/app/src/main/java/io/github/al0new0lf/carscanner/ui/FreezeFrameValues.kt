package io.github.al0new0lf.carscanner.ui

import io.github.al0new0lf.obd.FreezeFrame
import io.github.al0new0lf.obd.Pids

/**
 * Some cars save only the fault code, and answer with zero bytes for every value. Decoded, they look like engine
 * conditions: a coolant at -40 °C, fuel trims of -100 %. Zeros alone don't tell, since a few values can all be 0 at a
 * standstill: one of them has to be impossible.
 */
internal val FreezeFrame.hasOnlyZeros: Boolean
    get() = values.any { it.pid in NEVER_ZERO } && values.all { value ->
        Pids[value.pid]?.let { it.decode(List(it.byteCount) { 0 }) } == value
    }

/** Coolant and intake temperature, fuel trims, timing advance, barometric pressure and the ECU's voltage. */
private val NEVER_ZERO = setOf(0x05, 0x06, 0x07, 0x08, 0x09, 0x0E, 0x0F, 0x33, 0x42)
