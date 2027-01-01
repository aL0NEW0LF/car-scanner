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

    /** Nothing tells their answers apart then, so none may be taken for a repetition of another. */
    @Test
    fun withoutAddressesEveryEcusListCounts() = runTest {
        // None has the engine's speed, so they are asked again.
        val one = "41 00 98 08 00 00"
        val other = "41 00 80 01 00 00"
        val all = setOf(0x01, 0x04, 0x05, 0x0D, 0x10)
        for (protocol in listOf("6", "3")) {
            for (again in listOf(listOf("NO DATA"), listOf("CAN ERROR"), listOf(one), listOf(other), listOf(other, one), null)) {
                adapter = ScriptedAdapter(
                    rejected = setOf("ATH1"),
                    firstReplies = mapOf("0100" to listOf(listOf(one, other), again), "ATDPN" to listOf(listOf(protocol))),
                )
                val info = ObdClient(adapter).connect()
                assertEquals(all, info.supportedPids, "protocol $protocol, then $again")
                assertEquals(emptyList(), info.ecus)
                assertEquals(2, asked("0100"))
            }
            // The second time, more of them answer.
            adapter = ScriptedAdapter(
                rejected = setOf("ATH1"),
                firstReplies = mapOf("0100" to listOf(listOf(one), listOf(one, other)), "ATDPN" to listOf(listOf(protocol))),
            )
            assertEquals(all, ObdClient(adapter).connect().supportedPids, "protocol $protocol")
        }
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

    /** Before CAN it comes in five frames, and a clone that refuses ATH1 shows nothing around them. */
    @Test
    fun theVinOfAKLineCarWithoutHeaders() = runTest {
        val frames = listOf("00 00 00 44", "45 4D 4F 30", "45 4C 4D 33", "32 37 53 49", "4D 30 30 31").mapIndexed { i, data -> "49 02 0${i + 1} $data" }
        suspend fun vin(vararg replies: List<String>): String? {
            val car = mapOf("0100" to listOf("41 00 BE 3E B8 10"), "0902" to replies.last())
            adapter = ScriptedAdapter(car, setOf("ATH1"), firstReplies = mapOf("0902" to replies.dropLast(1), "ATDPN" to listOf(listOf("3"))))
            return ObdClient(adapter).connect().vin
        }
        assertEquals(vin, vin(frames))
        assertEquals(1, asked("0902"))
        assertEquals(vin, vin(listOf("7F 09 78") + frames))

        // The VIN isn't in a log to share either.
        adapter = ScriptedAdapter(mapOf("0100" to listOf("41 00 BE 3E B8 10"), "0902" to frames), setOf("ATH1"), mapOf("ATDPN" to listOf(listOf("3"))))
        val log = RecordingTransport(adapter)
        ObdClient(log).connect()
        assertEquals("DEMXXXXXXXXXXXXXX", ObdClient(ReplayTransport(log.transcript().withVinRedacted())).connect().vin)

        // Not made up from what came, nor from the answers of two ECUs.
        assertEquals(vin, vin(frames - frames[1], frames))
        val other = frames.map { it.replace("30", "39") }
        assertNull(vin(frames.zip(other).flatMap { it.toList() }))
        assertNull(vin(frames.take(3) + other))
    }

    @Test
    fun aCarWithoutVinIsNotAskedForLong() = runTest {
        assertNull(connect(engine - "0902").vin)
        assertEquals(2, asked("0902"))
        assertNull(connect(engine + ("0902" to listOf("7E8 03 7F 09 11"))).vin)
        assertEquals(1, asked("0902"))
    }
}
