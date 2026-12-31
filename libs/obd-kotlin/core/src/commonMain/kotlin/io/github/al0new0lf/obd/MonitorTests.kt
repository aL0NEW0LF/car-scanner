package io.github.al0new0lf.obd

import kotlinx.coroutines.delay
import kotlin.time.Duration.Companion.milliseconds

/** What a [MonitorTest]'s numbers say. */
public enum class MonitorTestStatus {
    /** The value is within the limits the car gives. */
    Passed,

    /** The value is outside them. */
    Failed,

    /** The value and both limits are zero: how a car reports a test without a result since the codes were cleared. */
    NotRun,

    /**
     * There is nothing to compare the value with: the car gives no limit, or limits that make no sense (the
     * lowest above the highest, or both zero next to a value that isn't).
     */
    NoLimits,
}

/**
 * One result of the ECU's on-board tests (mode 06): what it measured last, and the limits it compared that with.
 *
 * What is certain: the numbers, as the ECU sent them, and how they compare ([status] uses the raw ones, so
 * nothing is lost to rounding). What isn't:
 * - Whether a test has run. The standard asks for zeros in all three numbers until it has, which
 *   [MonitorTestStatus.NotRun] looks for. A car that sends real limits with a value of 0 instead reads as
 *   [MonitorTestStatus.Passed] or [MonitorTestStatus.Failed], most likely soon after its codes were cleared.
 * - What a test from `80` on measures: the car maker decides, and only its documentation says.
 * - What it means for the car. A failed test usually comes before a fault code, as most codes need the
 *   failure to be seen again, but this isn't a code.
 */
public data class MonitorTest(
    /** The ECU that sent it, as in [EcuResponse.ecu]. */
    val ecu: String,
    /** The system tested (OBDMID), e.g. `21` for the first catalyst. See [MonitorTestNames.monitor]. */
    val monitorId: Int,
    /** Which test of that system (TID). See [MonitorTestNames.test]. */
    val testId: Int,
    /** The unit and scaling ID that says how to read the numbers. */
    val scalingId: Int,
    /** The two bytes of the value, as sent: 0 to FFFF, also for a scaling with negative values. */
    val rawValue: Int,
    /** The two bytes of the lowest value allowed, as sent. */
    val rawMin: Int,
    /** The two bytes of the highest value allowed, as sent. */
    val rawMax: Int,
) {
    private val scaling: Scaling? get() = SCALINGS[scalingId]

    /**
     * False if this library doesn't know [scalingId]: [value], [min], [max] and their texts are then the raw
     * numbers. How they compare holds all the same, as all three share the scaling.
     */
    public val scalingKnown: Boolean get() = scaling != null

    /** "V", "°C", "ms"… Empty for a plain number, and if the scaling isn't known. */
    public val unit: String get() = scaling?.unit.orEmpty()

    /** The value in [unit]. */
    public val value: Double get() = decode(rawValue)

    /** The lowest value allowed, in [unit]. Null if there is no such limit: every value is above it. */
    public val min: Double? get() = if (number(rawMin) == lowest) null else decode(rawMin)

    /** The highest value allowed, in [unit]. Null if there is no such limit: every value is below it. */
    public val max: Double? get() = if (number(rawMax) == highest) null else decode(rawMax)

    /** [value], ready to display, with a '.' decimal separator whatever the locale. */
    public val valueText: String get() = format(rawValue)

    /** [min], like [valueText]. */
    public val minText: String? get() = min?.let { format(rawMin) }

    /** [max], like [valueText]. */
    public val maxText: String? get() = max?.let { format(rawMax) }

    /** How the value compares with the limits; exactly at a limit is still within it. */
    public val status: MonitorTestStatus
        get() {
            val value = number(rawValue)
            val min = number(rawMin)
            val max = number(rawMax)
            return when {
                rawMin == 0 && rawMax == 0 -> if (rawValue == 0) MonitorTestStatus.NotRun else MonitorTestStatus.NoLimits
                min == lowest && max == highest -> MonitorTestStatus.NoLimits
                min > max || min == highest || max == lowest -> MonitorTestStatus.NoLimits
                value < min || value > max -> MonitorTestStatus.Failed
                else -> MonitorTestStatus.Passed
            }
        }

    // The IDs from 80 on are for numbers with a sign (two's complement), also those this library doesn't know.
    private val signed: Boolean get() = scalingId >= 0x80
    private val lowest: Int get() = if (signed) -0x8000 else 0
    private val highest: Int get() = if (signed) 0x7FFF else 0xFFFF

    private fun number(raw: Int): Int = if (signed && raw >= 0x8000) raw - 0x10000 else raw

    private fun decode(raw: Int): Double = scaling?.let { number(raw) * it.factor + it.offset } ?: number(raw).toDouble()

    private fun format(raw: Int): String = decode(raw).toFixed(scaling?.decimals ?: 0)
}

/** The outcome of [readMonitorTests]. */
public data class MonitorTests(
    /** Every result that was read, in the order of the monitor IDs. */
    val results: List<MonitorTest>,
    /**
     * Monitors the car lists but whose results are missing or cut short, for an adapter error for example.
     * `00`, `20`, `40`… stand for the list of the 32 IDs that follow, which couldn't be read.
     */
    val unread: List<Int> = emptyList(),
)

/**
 * Reads the results of the ECUs' on-board tests (mode 06), from every ECU that answers: more detail than
 * [ObdClient.readReadiness], which only says whether the tests have run. Reading only.
 *
 * Null if the car doesn't report them, or not in the standard way: before CAN (K-line and J1850), each car
 * maker had its own layout, so nothing is asked there. A car that stays silent counts as not reporting them
 * only if it still answers something else.
 *
 * It takes one request per monitor, often dozens. [onProgress] is called after each with the number read so
 * far and the total. Cancelling the calling coroutine stops after the current request.
 *
 * Once the car has listed its monitors, one that can't be read is reported in [MonitorTests.unread], unless
 * that goes for all of them: the first error is then thrown.
 *
 * @throws NoDataException if the car doesn't answer at all, e.g. with the ignition off.
 * @throws NegativeResponseException if it refuses for the moment.
 * @throws AdapterErrorException if the adapter reports an error, or the reply is unusable.
 * @throws ObdTimeoutException if the adapter doesn't finish its reply in time.
 * @throws ConnectionLostException if the link is gone.
 */
public suspend fun ObdClient.readMonitorTests(
    onProgress: (done: Int, total: Int) -> Unit = { _, _ -> },
): MonitorTests? {
    if (!isCan) return null
    val unread = mutableListOf<Int>()
    val listed = listMonitors(unread) ?: return null

    val results = mutableListOf<MonitorTest>()
    var firstError: ObdException? = null
    val monitors = listed.filterKeys { it % RANGE != 0 }.toList().sortedBy { it.first }
    monitors.forEachIndexed { index, (id, ecus) ->
        try {
            val replies = requestPatiently(id)
            val parsed = replies.map { parseMonitorTests(it) }
            results += parsed.flatMap { it.tests }
            if (parsed.any { !it.complete } || !replies.map { it.ecu }.containsAll(ecus)) unread += id
        } catch (e: ConnectionLostException) {
            throw e
        } catch (e: ObdException) {
            unread += id
            if (firstError == null) firstError = e
        }
        onProgress(index + 1, monitors.size)
    }
    if (results.isEmpty()) firstError?.let { throw it }
    return MonitorTests(results, unread.sorted())
}

/** Monitor IDs per range: `06 00` lists 01 to 20, `06 20` lists 21 to 40… */
private const val RANGE = 0x20

private const val BUSY = 0x21
private val BUSY_WAIT = 200.milliseconds

/** Refusals that mean "I don't do that", as opposed to "not now". */
private val NOT_SUPPORTED = setOf(0x10, 0x11, 0x12, 0x13, 0x31, 0x7E, 0x7F)

/**
 * The IDs the car lists, ranges included, each with the ECUs that list it; null if it doesn't do mode 06.
 * Ranges that couldn't be read are added to [unread].
 */
private suspend fun ObdClient.listMonitors(unread: MutableList<Int>): Map<Int, Set<String>>? {
    val first = try {
        requestPatiently(0x00)
    } catch (e: NegativeResponseException) {
        if (e.code in NOT_SUPPORTED) return null
        throw e
    } catch (_: NoDataException) {
        // To a request for all ECUs, silence is also how an ECU says that it doesn't support it.
        requestPatiently(0x00, service = 0x01)
        return null
    }
    if (first.none { it.hasMask() }) {
        throw AdapterErrorException("0600", "unexpected reply: " + first.joinToString(" / ") { reply -> reply.data.joinToString(" ") { it.toHex2() } })
    }

    val listed = HashMap<Int, MutableSet<String>>()
    var base = 0x00
    var replies = first
    // Another ECU's list doesn't stand for the engine's.
    val engine = mainEcu
    if (engine != null && first.none { it.ecu == engine }) {
        val again = askOrNull(0x06, 0x00)
        replies = again?.positive.orEmpty().filter { it.ecu == engine } + first
        if (replies.none { it.ecu == engine } && again?.refusal(engine) !in NOT_SUPPORTED) unread += base
    }
    while (true) {
        for (reply in replies) {
            for (id in SupportedPids.decode(reply.data.drop(2), base)) {
                if (id <= 0xFF) listed.getOrPut(id) { mutableSetOf() } += reply.ecu
            }
        }
        val expected = listed[base].orEmpty()
        if (replies.any { !it.hasMask() } || !replies.map { it.ecu }.containsAll(expected)) {
            if (base !in unread) unread += base
        }
        base += RANGE
        if (base !in listed) return listed
        replies = try {
            requestPatiently(base)
        } catch (e: ConnectionLostException) {
            throw e
        } catch (_: ObdException) {
            unread += base
            return listed
        }
    }
}

private fun EcuResponse.hasMask(): Boolean = data.size >= 6

/** Asks once more after a lost or garbled reply, or if the ECU is busy: with dozens of requests, it happens. */
private suspend fun ObdClient.requestPatiently(id: Int, service: Int = 0x06): List<EcuResponse> {
    try {
        return request(service, id)
    } catch (_: NoDataException) {
    } catch (_: AdapterErrorException) {
    } catch (e: NegativeResponseException) {
        if (e.code != BUSY) throw e
        delay(BUSY_WAIT)
    }
    return request(service, id)
}

internal class ParsedMonitorTests(val tests: List<MonitorTest>, val complete: Boolean)

/** Monitor ID, test ID, scaling ID, then value, lowest and highest allowed with two bytes each. */
private const val RECORD_SIZE = 9

/** Splits `46`, then records of 9 bytes that all start with the monitor ID. What doesn't fit that is left out. */
internal fun parseMonitorTests(reply: EcuResponse): ParsedMonitorTests {
    val records = reply.data.drop(1).chunked(RECORD_SIZE)
    val tests = records.filter { it.size == RECORD_SIZE && it[0] == reply.data[1] }.map {
        MonitorTest(
            ecu = reply.ecu,
            monitorId = it[0],
            testId = it[1],
            scalingId = it[2],
            rawValue = it[3] * 256 + it[4],
            rawMin = it[5] * 256 + it[6],
            rawMax = it[7] * 256 + it[8],
        )
    }
    return ParsedMonitorTests(tests, complete = tests.isNotEmpty() && tests.size == records.size)
}

/** The number sent times [factor], plus [offset], is in [unit]. [decimals] tell one step from the next. */
private class Scaling(val factor: Double, val unit: String, val decimals: Int, val offset: Double = 0.0)

/** SAE J1979 / ISO 15031-5 unit and scaling IDs. Metric, as everywhere in this library, but for 32 (inches). */
private val SCALINGS: Map<Int, Scaling> = mapOf(
    0x01 to Scaling(1.0, "", 0),
    0x02 to Scaling(0.1, "", 1),
    0x03 to Scaling(0.01, "", 2),
    0x04 to Scaling(0.001, "", 3),
    0x05 to Scaling(1.0 / 32768, "", 5),
    0x06 to Scaling(10.0 / 32768, "", 4),
    0x07 to Scaling(0.25, "rpm", 2),
    0x08 to Scaling(0.01, "km/h", 2),
    0x09 to Scaling(1.0, "km/h", 0),
    0x0A to Scaling(4000.0 / 32768, "mV", 1),
    0x0B to Scaling(0.001, "V", 3),
    0x0C to Scaling(0.01, "V", 2),
    0x0D to Scaling(1.0 / 256, "mA", 3),
    0x0E to Scaling(0.001, "A", 3),
    0x0F to Scaling(0.01, "A", 2),
    0x10 to Scaling(1.0, "ms", 0),
    0x11 to Scaling(0.1, "s", 1),
    0x12 to Scaling(1.0, "s", 0),
    0x13 to Scaling(1.0, "mΩ", 0),
    0x14 to Scaling(1.0, "Ω", 0),
    0x15 to Scaling(1.0, "kΩ", 0),
    0x16 to Scaling(0.1, "°C", 1, offset = -40.0),
    0x17 to Scaling(0.01, "kPa", 2),
    0x18 to Scaling(0.0117, "kPa", 2),
    0x19 to Scaling(0.079, "kPa", 2),
    0x1A to Scaling(1.0, "kPa", 0),
    0x1B to Scaling(10.0, "kPa", 0),
    0x1C to Scaling(0.01, "°", 2),
    0x1D to Scaling(0.5, "°", 1),
    0x1E to Scaling(1.0 / 32768, "λ", 5),
    0x1F to Scaling(0.05, "A/F", 2), // air to fuel, by mass
    0x20 to Scaling(1.0 / 256, "", 3),
    0x21 to Scaling(0.001, "Hz", 3),
    0x22 to Scaling(1.0, "Hz", 0),
    0x23 to Scaling(1.0, "kHz", 0),
    0x24 to Scaling(1.0, "", 0),
    0x25 to Scaling(1.0, "km", 0),
    0x26 to Scaling(0.1, "mV/ms", 1),
    0x27 to Scaling(0.01, "g/s", 2),
    0x28 to Scaling(1.0, "g/s", 0),
    0x29 to Scaling(0.25, "Pa/s", 2),
    0x2A to Scaling(0.001, "kg/h", 3),
    0x2B to Scaling(1.0, "", 0), // switches
    0x2C to Scaling(0.01, "g/cyl", 2),
    0x2D to Scaling(0.01, "mg/stroke", 2),
    0x2E to Scaling(1.0, "", 0), // no or yes
    0x2F to Scaling(0.01, "%", 2),
    0x30 to Scaling(100.0 / 65535, "%", 3),
    0x31 to Scaling(0.001, "L", 3),
    0x32 to Scaling(1.0 / 32768, "in", 5),
    0x33 to Scaling(1.0 / 4096, "λ", 4),
    0x34 to Scaling(1.0, "min", 0),
    0x35 to Scaling(10.0, "ms", 0),
    0x36 to Scaling(0.01, "g", 2),
    0x37 to Scaling(0.1, "g", 1),
    0x38 to Scaling(1.0, "g", 0),
    0x39 to Scaling(0.01, "%", 2, offset = -327.68),
    0x3A to Scaling(0.001, "g", 3),
    0x3B to Scaling(0.0001, "g", 4),
    0x3C to Scaling(0.1, "µs", 1),
    0x3D to Scaling(0.01, "mA", 2),
    0x3E to Scaling(4.0 / 65536, "mm²", 5),
    0x3F to Scaling(0.01, "L", 2),
    0x40 to Scaling(1.0, "ppm", 0),
    0x41 to Scaling(0.01, "µA", 2),

    0x81 to Scaling(1.0, "", 0),
    0x82 to Scaling(0.1, "", 1),
    0x83 to Scaling(0.01, "", 2),
    0x84 to Scaling(0.001, "", 3),
    0x85 to Scaling(1.0 / 32768, "", 5),
    0x86 to Scaling(10.0 / 32768, "", 4),
    0x87 to Scaling(1.0, "ppm", 0),
    0x8A to Scaling(4000.0 / 32768, "mV", 1),
    0x8B to Scaling(0.001, "V", 3),
    0x8C to Scaling(0.01, "V", 2),
    0x8D to Scaling(1.0 / 256, "mA", 3),
    0x8E to Scaling(0.001, "A", 3),
    0x90 to Scaling(1.0, "ms", 0),
    0x96 to Scaling(0.1, "°C", 1),
    0x99 to Scaling(0.1, "kPa", 1),
    0x9C to Scaling(0.01, "°", 2),
    0x9D to Scaling(0.5, "°", 1),
    0xA8 to Scaling(1.0, "g/s", 0),
    0xA9 to Scaling(0.25, "Pa/s", 2),
    0xAD to Scaling(0.01, "mg/stroke", 2),
    0xAE to Scaling(0.1, "mg/stroke", 1),
    0xAF to Scaling(0.01, "%", 2),
    0xB0 to Scaling(100.0 / 32768, "%", 3),
    0xB1 to Scaling(2.0, "mV/s", 0),
    0xFC to Scaling(0.01, "kPa", 2),
    0xFD to Scaling(0.001, "kPa", 3),
    0xFE to Scaling(0.25, "Pa", 2),
)
