package io.github.al0new0lf.obd

import kotlinx.coroutines.test.runTest
import kotlin.math.abs
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlin.time.Duration.Companion.milliseconds

class MonitorTestsTest {

    private fun test(scaling: Int, value: Int, min: Int, max: Int) = MonitorTest("7E8", 0x21, 0x81, scaling, value, min, max)

    private fun status(value: Int, min: Int, max: Int, scaling: Int = 0x24) = test(scaling, value, min, max).status

    // ---- Comparing ----

    @Test
    fun aValueAtItsLimitIsStillWithinIt() {
        assertEquals(MonitorTestStatus.Passed, status(value = 100, min = 100, max = 200))
        assertEquals(MonitorTestStatus.Passed, status(value = 200, min = 100, max = 200))
        assertEquals(MonitorTestStatus.Failed, status(value = 99, min = 100, max = 200))
        assertEquals(MonitorTestStatus.Failed, status(value = 201, min = 100, max = 200))
    }

    @Test
    fun allZerosMeanThatTheTestHasNotRun() {
        assertEquals(MonitorTestStatus.NotRun, status(value = 0, min = 0, max = 0))
        assertEquals(MonitorTestStatus.NotRun, status(value = 0, min = 0, max = 0, scaling = 0x96))
        // With limits, 0 can be a real value: no misfire.
        assertEquals(MonitorTestStatus.Passed, status(value = 0, min = 0, max = 50))
    }

    @Test
    fun aLimitThatNothingCanCrossIsNone() {
        val noMin = test(0x24, value = 51, min = 0, max = 50)
        assertNull(noMin.min)
        assertNull(noMin.minText)
        assertEquals(50.0, noMin.max)
        assertEquals(MonitorTestStatus.Failed, noMin.status)

        val noMax = test(0x24, value = 60_000, min = 50, max = 0xFFFF)
        assertNull(noMax.max)
        assertEquals(MonitorTestStatus.Passed, noMax.status)

        // With a sign, 0 and FFFF (-1) are ordinary limits.
        val signed = test(0x81, value = 0xFFFE, min = 0xFFFF, max = 0)
        assertEquals(-1.0, signed.min)
        assertEquals(0.0, signed.max)
        assertEquals(MonitorTestStatus.Failed, signed.status)
        val signedNoMin = test(0x81, value = 0x8001, min = 0x8000, max = 0)
        assertNull(signedNoMin.min)
        assertEquals(MonitorTestStatus.Passed, signedNoMin.status)
        assertNull(test(0x81, value = 0, min = 0, max = 0x7FFF).max)
    }

    @Test
    fun withoutUsableLimitsNothingPassesOrFails() {
        assertEquals(MonitorTestStatus.NoLimits, status(value = 7, min = 0, max = 0xFFFF))
        assertEquals(MonitorTestStatus.NoLimits, status(value = 0, min = 0x8000, max = 0x7FFF, scaling = 0x81))
        assertEquals(MonitorTestStatus.NoLimits, status(value = 7, min = 0, max = 0))
        assertEquals(MonitorTestStatus.NoLimits, status(value = 7, min = 200, max = 100))
        assertEquals(MonitorTestStatus.NoLimits, status(value = 0xFFFF, min = 0xFFFF, max = 0xFFFF))
        assertEquals(MonitorTestStatus.NoLimits, status(value = 7, min = 0xFFFF, max = 0xFFFF))
    }

    @Test
    fun rawNumbersAreComparedNotRoundedOnes() {
        val barelyFailed = test(0x18, value = 1000, min = 1001, max = 0xFFFF) // 0.0117 kPa a step
        assertEquals(MonitorTestStatus.Failed, barelyFailed.status)
        // The texts have to show it too: one step is never rounded away.
        for (id in 0x01..0xFE) {
            val step = test(id, value = 1000, min = 1001, max = 1002)
            assertTrue(step.valueText != step.minText, "scaling ${id.toHex2()}: ${step.valueText}")
        }
    }

    // ---- Scaling ----

    private fun assertScaled(value: Double, text: String, unit: String, scaling: Int, raw: Int) {
        val test = test(scaling, raw, 0, 0)
        assertTrue(test.scalingKnown)
        assertTrue(abs(test.value - value) < 0.0005, "${test.value}")
        assertEquals(text, test.valueText)
        assertEquals(unit, test.unit)
    }

    @Test
    fun valuesAreScaled() {
        assertScaled(1.0, "1.00000", "", scaling = 0x05, raw = 0x8000)
        assertScaled(812.0, "812.00", "rpm", scaling = 0x07, raw = 3248)
        assertScaled(450.073, "450.1", "mV", scaling = 0x0A, raw = 3687)
        assertScaled(0.745, "0.745", "V", scaling = 0x0B, raw = 745)
        assertScaled(1.2, "1.2", "s", scaling = 0x11, raw = 12)
        assertScaled(-40.0, "-40.0", "°C", scaling = 0x16, raw = 0)
        assertScaled(0.0, "0.00", "%", scaling = 0x39, raw = 0x8000)
        assertScaled(100.0, "100.000", "%", scaling = 0x30, raw = 0xFFFF)
    }

    @Test
    fun signedValuesAreScaled() {
        assertScaled(-1.0, "-1", "", scaling = 0x81, raw = 0xFFFF)
        assertScaled(-12.5, "-12.5", "°C", scaling = 0x96, raw = 0xFF83)
        assertScaled(-8192.0, "-8192.00", "Pa", scaling = 0xFE, raw = 0x8000)
        assertScaled(327.67, "327.67", "%", scaling = 0xAF, raw = 0x7FFF)
    }

    @Test
    fun anUnknownScalingGivesRawNumbersAndTheSameVerdict() {
        val unsigned = test(0x7E, value = 0xFFF0, min = 0, max = 0xFFEF)
        assertFalse(unsigned.scalingKnown)
        assertEquals("65520", unsigned.valueText)
        assertEquals("", unsigned.unit)
        assertEquals(MonitorTestStatus.Failed, unsigned.status)

        val signed = test(0xC0, value = 0xFFF0, min = 0xFFE0, max = 100)
        assertFalse(signed.scalingKnown)
        assertEquals("-16", signed.valueText)
        assertEquals(MonitorTestStatus.Passed, signed.status)
    }

    // ---- Names ----

    @Test
    fun monitorsHaveNames() {
        assertEquals("Oxygen sensor, bank 1, sensor 1", MonitorTestNames.monitor(0x01))
        assertEquals("Oxygen sensor, bank 2, sensor 1", MonitorTestNames.monitor(0x05))
        assertEquals("Oxygen sensor, bank 4, sensor 4", MonitorTestNames.monitor(0x10))
        assertEquals("Oxygen sensor heater, bank 1, sensor 2", MonitorTestNames.monitor(0x42))
        assertEquals("Catalyst, bank 1", MonitorTestNames.monitor(0x21))
        assertEquals("Misfires, cylinder 1", MonitorTestNames.monitor(0xA2))
        assertEquals("Misfires, cylinder 12", MonitorTestNames.monitor(0xAD))
        for (unknown in listOf(0x00, 0x11, 0x20, 0x40, 0xAE, 0xE1, 0xFF)) assertNull(MonitorTestNames.monitor(unknown))
        assertNotNull(MonitorTestNames.test(0x01))
        assertNotNull(MonitorTestNames.test(0x0C))
        for (unknown in listOf(0x00, 0x0D, 0x80, 0xFF)) assertNull(MonitorTestNames.test(unknown))
    }

    // ---- Reading ----

    /** Lists the catalyst (21), and that there is nothing after 40. */
    private val catalystOnly = arrayOf("0600" to listOf("46 00 00 00 00 01"), "0620" to listOf("46 20 80 00 00 00"))

    private val catalystReply = listOf("00A", "0: 46 21 80 05 59 9A", "1: 66 66 FF FF 00 00 00")

    private fun can(vararg replies: Pair<String, List<String>>) = ObdClient(ScriptedAdapter(mapOf(*replies)))

    /** Connected with headers on, on [protocol]. */
    private suspend fun connected(protocol: String, first: String, vararg replies: Pair<String, List<String>>): Pair<ObdClient, ScriptedAdapter> {
        val adapter = ScriptedAdapter(
            replies = mapOf("0100" to listOf(first), *replies),
            firstReplies = mapOf("ATDPN" to listOf(listOf(protocol))),
        )
        return ObdClient(adapter).also { it.connect() } to adapter
    }

    @Test
    fun readsEveryMonitorTheCarLists() = runTest {
        val progress = mutableListOf<Pair<Int, Int>>()
        val tests = can(
            "0600" to listOf("46 00 80 00 00 01"),
            "0601" to listOf("013", "0: 46 01 05 10 00 30", "1: 00 00 00 78 01 06 10", "2: 00 7D 00 00 00 78 00"),
            "0620" to listOf("46 20 80 00 00 00"),
            "0621" to catalystReply,
        ).readMonitorTests { done, total -> progress += done to total }!!

        assertEquals(
            listOf(
                MonitorTest("", 0x01, 0x05, 0x10, 48, 0, 120),
                MonitorTest("", 0x01, 0x06, 0x10, 125, 0, 120),
                MonitorTest("", 0x21, 0x80, 0x05, 0x599A, 0x6666, 0xFFFF),
            ),
            tests.results,
        )
        assertEquals(listOf(MonitorTestStatus.Passed, MonitorTestStatus.Failed, MonitorTestStatus.Failed), tests.results.map { it.status })
        assertEquals(emptyList(), tests.unread)
        assertEquals(listOf(1 to 2, 2 to 2), progress)
    }

    @Test
    fun everyEcuIsRead() = runTest {
        val (client, _) = connected(
            "6", "7E8 06 41 00 BE 3E B8 10",
            "0600" to listOf("7E8 06 46 00 80 00 00 00", "7E9 06 46 00 80 00 00 00"),
            "0601" to listOf(
                "7E8 10 0A 46 01 05 10 00 30", "7E9 10 0A 46 01 81 24 00 01",
                "7E8 21 00 00 00 78", "7E9 21 00 02 00 09",
            ),
        )
        val tests = client.readMonitorTests()!!
        assertEquals(listOf("7E8", "7E9"), tests.results.map { it.ecu })
        assertEquals(MonitorTestStatus.Failed, tests.results[1].status)
        assertEquals(emptyList(), tests.unread)
    }

    @Test
    fun anEcuThatStaysSilentLeavesItsMonitorUnread() = runTest {
        val (client, _) = connected(
            "6", "7E8 06 41 00 BE 3E B8 10",
            "0600" to listOf("7E8 06 46 00 80 00 00 00", "7E9 06 46 00 80 00 00 00"),
            "0601" to listOf("7E8 10 0A 46 01 05 10 00 30", "7E8 21 00 00 00 78"),
        )
        val tests = client.readMonitorTests()!!
        assertEquals(1, tests.results.size)
        assertEquals(listOf(0x01), tests.unread)
    }

    /** Before CAN, 06 answers in the car maker's own layout: it must not be read as this one. */
    @Test
    fun beforeCanNothingIsAsked() = runTest {
        val (client, adapter) = connected("3", "48 6B 10 41 00 BE 3E B8 10 00", "0600" to listOf("48 6B 10 46 00 FF 00 00 00 01 00"))
        assertNull(client.readMonitorTests())
        assertTrue(adapter.sent.none { it.startsWith("06") })
    }

    private val awake = "0100" to listOf("41 00 BE 3E B8 10")

    @Test
    fun aCarWithoutThemIsNotAnError() = runTest {
        assertNull(can("0600" to listOf("7F 06 11")).readMonitorTests())
        assertNull(can(awake).readMonitorTests(), "silent for 06, answers 01")
        assertEquals(MonitorTests(emptyList()), can("0600" to listOf("46 00 00 00 00 00")).readMonitorTests())
    }

    @Test
    fun whatIsNotAnAnswerIsAnError() = runTest {
        assertFailsWith<NoDataException> { can().readMonitorTests() }
        assertEquals(0x22, assertFailsWith<NegativeResponseException> { can("0600" to listOf("7F 06 22")).readMonitorTests() }.code)
        assertFailsWith<AdapterErrorException> { can(awake, "0600" to listOf("CAN ERROR")).readMonitorTests() }
        assertFailsWith<AdapterErrorException> { can(awake, "0600" to listOf("46 00 80")).readMonitorTests() }
        // Listed, but then the car goes silent, or the adapter fails.
        assertFailsWith<NoDataException> { can(*catalystOnly).readMonitorTests() }
        assertFailsWith<AdapterErrorException> { can(*catalystOnly, "0621" to listOf("BUFFER FULL")).readMonitorTests() }
    }

    @Test
    fun aLostOrGarbledReplyIsAskedAgain() = runTest {
        for (first in listOf(listOf("NO DATA"), listOf("<RX ERROR"), listOf("7F 06 21"), listOf("46 01 05 10 00 30"))) {
            val adapter = ScriptedAdapter(
                mapOf(*catalystOnly, "0621" to catalystReply),
                firstReplies = mapOf("0621" to listOf(first), "0600" to listOf(listOf("NO DATA"))),
            )
            val tests = ObdClient(adapter).readMonitorTests()!!
            assertEquals(1, tests.results.size, "$first")
            assertEquals(emptyList(), tests.unread, "$first")
        }
    }

    @Test
    fun whatCouldNotBeReadIsReported() = runTest {
        val tests = can(
            "0600" to listOf("46 00 C0 00 00 01"),
            "0601" to listOf("CAN ERROR"),
            // Cut short: the second record isn't complete.
            "0602" to listOf("00F", "0: 46 02 07 0B 00 5F", "1: 00 00 00 FA 02 08 0B", "2: 02 E6 00 00 00 00 00"),
        ).readMonitorTests()!!

        assertEquals(listOf(0x07), tests.results.map { it.testId })
        assertEquals(listOf(0x01, 0x02, 0x20), tests.unread)
    }

    @Test
    fun aRecordOfAnotherMonitorIsLeftOut() {
        val parsed = parseMonitorTests(EcuResponse("7E8", listOf(0x46, 0x21, 0x80, 5, 0, 1, 0, 0, 0, 2, 0x22, 0x80, 5, 0, 1, 0, 0, 0, 2)))
        assertEquals(listOf(0x21), parsed.tests.map { it.monitorId })
        assertFalse(parsed.complete)
        assertFalse(parseMonitorTests(EcuResponse("7E8", listOf(0x46, 0x21))).complete)
        assertFalse(parseMonitorTests(EcuResponse("7E8", listOf(0x46))).complete)
    }

    @Test
    fun aTimeoutLeavesTheMonitorUnread() = runTest {
        val adapter = ScriptedAdapter(
            mapOf("0600" to listOf("46 00 00 00 00 01"), "0620" to listOf("46 20 C0 00 00 00"), "0622" to listOf("NO DATA"), "0621" to catalystReply),
            firstReplies = mapOf("0622" to listOf(null)),
        )
        val tests = ObdClient(adapter, ObdOptions(commandTimeout = 50.milliseconds)).readMonitorTests()!!
        assertEquals(listOf(0x21), tests.results.map { it.monitorId })
        assertEquals(listOf(0x22), tests.unread)
    }

    @Test
    fun aLostConnectionIsThrown() = runTest {
        val scripted = ScriptedAdapter(mapOf(*catalystOnly))
        val dropping = object : ObdTransport by scripted {
            override suspend fun write(bytes: ByteArray) {
                if (bytes.decodeToString().startsWith("0621")) throw ConnectionLostException()
                scripted.write(bytes)
            }
        }
        assertFailsWith<ConnectionLostException> { ObdClient(dropping).readMonitorTests() }
    }

    /** Read-only: allowed without [ObdOptions.allowWrites]. */
    @Test
    fun itIsNotAWrite() {
        assertFalse(can().isWrite("0600"))
        assertFalse(can().isWrite("06 21"))
    }
}
