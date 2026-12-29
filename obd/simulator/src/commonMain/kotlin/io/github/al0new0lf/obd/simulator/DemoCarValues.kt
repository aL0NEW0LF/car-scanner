package io.github.al0new0lf.obd.simulator

/**
 * Manufacturer values the demo car's modules answer beside their identification (UDS service 22), following its
 * drive loop, so an app can try reading values beyond standard OBD-II.
 *
 * The engine and gearbox use a few of the identifiers and encodings the OBDb's Seat-Ibiza definitions describe
 * (https://github.com/OBDb/Seat-Ibiza), so those definitions read them.
 */
internal class DemoCarValues(private val engine: SimulatedEcu) {

    /** Engine at 7E0: null for an identifier it doesn't have. */
    fun engineValue(identifier: Int, nowMs: Long): List<Int>? = when (identifier) {
        // SAE J1979-2: identifiers F400-F4FF mirror the mode 01 PIDs.
        in 0xF400..0xF4FF -> pid(identifier and 0xFF, nowMs)
        0x100D -> listOf(gear(nowMs))
        0x10E0 -> ODOMETER_KM.let { km -> listOf(24, 16, 8, 0).map { (km shr it) and 0xFF } }
        // Oil temperature + 40, a little behind the coolant's, encoded the same way.
        0x20A1 -> pid(COOLANT, nowMs)?.map { (it - OIL_BEHIND_COOLANT).coerceAtLeast(0) }
        else -> null
    }

    /** Gearbox at 7E1. */
    fun gearboxValue(identifier: Int, nowMs: Long): List<Int>? = when (identifier) {
        0x102B -> listOf(CLUTCH_CELSIUS)
        // First gear is 3; neutral has no name in the OBDb.
        0x210F -> listOf(gear(nowMs) + 2)
        else -> null
    }

    private fun gear(nowMs: Long): Int = when (pid(SPEED, nowMs)?.single() ?: 0) {
        in 0..3 -> 0
        in 4..17 -> 1
        in 18..34 -> 2
        in 35..54 -> 3
        in 55..74 -> 4
        else -> 5
    }

    private fun pid(pid: Int, nowMs: Long): List<Int>? =
        (engine.handle(listOf(0x01, pid), nowMs) as? SimulatedEcu.Reply.Positive)?.bytes?.drop(2)

    private companion object {
        const val COOLANT = 0x05
        const val SPEED = 0x0D
        const val ODOMETER_KM = 148_213
        const val OIL_BEHIND_COOLANT = 6
        const val CLUTCH_CELSIUS = 64
    }
}
