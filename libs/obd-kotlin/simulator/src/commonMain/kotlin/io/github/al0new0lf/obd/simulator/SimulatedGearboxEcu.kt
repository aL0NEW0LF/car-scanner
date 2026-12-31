package io.github.al0new0lf.obd.simulator

import io.github.al0new0lf.obd.encodeDtc
import io.github.al0new0lf.obd.simulator.SimulatedEcu.Reply

/**
 * A gearbox ECU that answers standard OBD-II requests beside the engine's, as many automatic gearboxes do:
 * it has a stored fault code and a pending one, a freeze frame, a self-test of its own (components), and it
 * asks for the check-engine light. It has few live values, and no VIN or detailed test results.
 *
 * @param engine for the speeds that both ECUs report, each measured on its own.
 */
internal class SimulatedGearboxEcu(private val engine: SimulatedEcu) {

    private var storedCode: String? = GEAR_RATIO
    private var pendingCode: String? = OUTPUT_SPEED_SENSOR
    private var clearedAtMs: Long? = null

    /** Answers one request, as [SimulatedEcu.handle]. */
    fun handle(request: List<Int>, nowMs: Long): Reply {
        val parameters = request.drop(1)
        return when (val service = request.firstOrNull()) {
            0x01 -> liveData(parameters, nowMs)
            0x02 -> freezeFrame(parameters)
            0x03 -> codes(0x43, storedCode)
            0x07 -> codes(0x47, pendingCode)
            0x04 -> {
                clear(nowMs)
                Reply.Positive(listOf(0x44))
            }
            null -> Reply.NoData
            else -> Reply.Negative(service, NRC_SERVICE_NOT_SUPPORTED)
        }
    }

    /** The same codes through UDS, so that both ways to read and clear them agree. */
    val faultMemory: SimulatedModule.FaultMemory = object : SimulatedModule.FaultMemory {
        override fun codes(nowMs: Long): List<SimulatedModule.Dtc> =
            SimulatedModule.obdCodes(
                listOfNotNull(storedCode),
                listOfNotNull(pendingCode),
                untested = if (hasRun(nowMs)) emptyList() else listOf(GEAR_RATIO, OUTPUT_SPEED_SENSOR),
            )

        override fun clear(nowMs: Long) = this@SimulatedGearboxEcu.clear(nowMs)
    }

    private fun clear(nowMs: Long) {
        storedCode = null
        pendingCode = null
        clearedAtMs = nowMs
    }

    /** Leaves out the PIDs it doesn't have; no answer if it has none of them. */
    private fun liveData(pids: List<Int>, nowMs: Long): Reply {
        if (pids.size > 6) return Reply.NoData
        val data = pids.flatMap { pid -> value(pid, nowMs)?.let { listOf(pid) + it }.orEmpty() }
        return if (data.isEmpty()) Reply.NoData else Reply.Positive(listOf(0x41) + data)
    }

    private fun value(pid: Int, nowMs: Long): List<Int>? = when (pid) {
        0x00 -> SimulatedEcu.supportMask(0x00, LIVE_PIDS)
        0x01 -> monitorStatus(nowMs)
        in LIVE_PIDS -> (engine.handle(listOf(0x01, pid), nowMs) as? Reply.Positive)?.bytes?.drop(2)
        else -> null
    }

    private fun hasRun(nowMs: Long): Boolean = clearedAtMs.let { it == null || nowMs - it >= COMPONENTS_COMPLETE_AFTER_MS }

    private fun monitorStatus(nowMs: Long): List<Int> {
        val lightAndCount = if (storedCode != null) 0x81 else 0x00
        return listOf(lightAndCount, if (hasRun(nowMs)) COMPONENTS else COMPONENTS or COMPONENTS_INCOMPLETE, 0x00, 0x00)
    }

    /** Frame #0, saved with [GEAR_RATIO]: 3150 rpm at 57 km/h, too high for the gear it was in. */
    private fun freezeFrame(parameters: List<Int>): Reply {
        val pid = parameters.firstOrNull() ?: return Reply.NoData
        if ((parameters.getOrNull(1) ?: 0) != 0) return Reply.NoData
        val code = storedCode
        val data = when {
            pid == 0x02 -> code?.let(::encodeDtc) ?: listOf(0x00, 0x00)
            code == null -> null
            pid == 0x00 -> SimulatedEcu.supportMask(0x00, FREEZE_FRAME.keys + 0x02)
            else -> FREEZE_FRAME[pid]
        } ?: return Reply.NoData
        return Reply.Positive(listOf(0x42, pid, 0x00) + data)
    }

    private fun codes(responseService: Int, code: String?): Reply =
        Reply.Positive(listOf(responseService, if (code == null) 0 else 1) + code?.let(::encodeDtc).orEmpty())

    private companion object {
        const val GEAR_RATIO = "P0730"
        const val OUTPUT_SPEED_SENSOR = "P0720"
        const val NRC_SERVICE_NOT_SUPPORTED = 0x11

        /** Monitor status, engine speed, vehicle speed. */
        val LIVE_PIDS = setOf(0x01, 0x0C, 0x0D)

        /** Bits of byte B of PID 01. */
        const val COMPONENTS = 0x04
        const val COMPONENTS_INCOMPLETE = 0x40

        /** Later than the engine's own test of its components: the car's is only complete with both. */
        const val COMPONENTS_COMPLETE_AFTER_MS = 45_000L

        val FREEZE_FRAME = mapOf(0x0C to listOf(0x31, 0x38), 0x0D to listOf(57))
    }
}
