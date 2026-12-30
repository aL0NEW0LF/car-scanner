package io.github.al0new0lf.obd

import kotlinx.coroutines.test.runTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull

/** One reply lost while connecting must not hide the car's values or its VIN until the next connection. */
class LostConnectReplyTest {

    private val vin = "DEMO0ELM327SIM001"
    private val vinReply = listOf("7E8 10 14 49 02 01 44 45 4D", "7E8 21 4F 30 45 4C 4D 33 32", "7E8 22 37 53 49 4D 30 30 31")
    private val cutVinReply = vinReply - vinReply[1]

    private val engine = mapOf(
        "0100" to listOf("7E8 06 41 00 BE 3E B8 11"),
        "0120" to listOf("7E8 06 41 20 80 01 A0 01"),
        "0140" to listOf("7E8 06 41 40 44 00 00 00"),
        "0902" to vinReply,
    )

    private lateinit var adapter: ScriptedAdapter

    private suspend fun connect(replies: Map<String, List<String>> = engine, lost: Map<String, List<List<String>?>> = emptyMap()): AdapterInfo {
        adapter = ScriptedAdapter(replies, firstReplies = lost)
        return ObdClient(adapter).connect()
    }

    private fun asked(command: String) = adapter.sent.count { it == command }

    @Test
    fun everyRangeOfPidsSurvivesALostReply() = runTest {
        val all = connect().supportedPids
        assertEquals(listOf(1, 1, 1), listOf(asked("0120"), asked("0140"), asked("0902")))
        for (reply in listOf(listOf("NO DATA"), listOf("7E8 06 41 20 80"), listOf("CAN ERROR"), null)) {
            assertEquals(all, connect(lost = mapOf("0120" to listOf(reply))).supportedPids, "$reply")
            assertEquals(all, connect(lost = mapOf("0140" to listOf(reply))).supportedPids, "$reply")
        }
    }

    @Test
    fun anotherEcusListIsNotTheEngines() = runTest {
        val both = engine + mapOf(
            "0100" to listOf("7E8 06 41 00 BE 3E B8 11", "7E9 06 41 00 98 18 00 01"),
            "0120" to listOf("7E8 06 41 20 80 01 A0 01", "7E9 06 41 20 80 00 00 00"),
        )
        val info = connect(both, lost = mapOf("0120" to listOf(listOf("7E9 06 41 20 80 00 00 00"))))
        assertEquals(connect(both).supportedPids, info.supportedPids)
    }

    @Test
    fun theEnginesFirstAnswerIsAskedForAgain() = runTest {
        val gearbox = "7E9 06 41 00 98 18 00 01"
        val both = engine + ("0100" to listOf("7E8 06 41 00 BE 3E B8 11", gearbox))
        val whole = connect(both)
        assertEquals(1, asked("0100"))
        for (reply in listOf(listOf(gearbox), listOf("7E8 06 41 00 BE", gearbox))) {
            assertEquals(whole, connect(both, lost = mapOf("0100" to listOf(reply))), "$reply")
            assertEquals(2, asked("0100"))
        }
        assertEquals(listOf("7E8", "7E9"), whole.ecus)
    }

    @Test
    fun aCarWithoutTheEnginesAddressStillConnects() = runTest {
        val info = connect(mapOf("0100" to listOf("7EA 06 41 00 98 18 00 00")), lost = emptyMap())
        assertEquals(listOf("7EA"), info.ecus)
        assertEquals(setOf(0x01, 0x04, 0x05, 0x0C, 0x0D), info.supportedPids)
        assertEquals(2, asked("0100"))
    }

    @Test
    fun aLogWithoutTheEnginesFirstAnswerReplays() = runTest {
        val log = RecordingTransport(ScriptedAdapter(mapOf("0100" to listOf("7E9 06 41 00 98 18 00 00"), "ATDPN" to listOf("6"))))
        val recorded = ObdClient(log).connect()
        val lines = log.transcript().encode().lines()
        val second = lines.indices.filter { "0100" in lines[it] }.last()
        val older = lines.filterIndexed { i, _ -> i != second && i != second + 1 }.joinToString("\n")
        assertEquals(recorded, ObdClient(ReplayTransport(Transcript.parse(older))).connect())
    }

    @Test
    fun theVinSurvivesALostOrCutReply() = runTest {
        for (reply in listOf(listOf("NO DATA"), cutVinReply, listOf("7E8 03 7F 09 22"), null)) {
            assertEquals(vin, connect(lost = mapOf("0902" to listOf(reply))).vin, "$reply")
            assertEquals(2, asked("0902"))
        }
    }

    @Test
    fun aCarWithoutVinIsNotAskedForLong() = runTest {
        assertNull(connect(engine - "0902").vin)
        assertEquals(2, asked("0902"))
        assertNull(connect(engine + ("0902" to listOf("7E8 03 7F 09 11"))).vin)
        assertEquals(1, asked("0902"))
    }
}
