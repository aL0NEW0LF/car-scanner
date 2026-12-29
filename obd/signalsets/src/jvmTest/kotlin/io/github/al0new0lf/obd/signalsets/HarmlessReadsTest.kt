package io.github.al0new0lf.obd.signalsets

import io.github.al0new0lf.obd.ObdClient
import io.github.al0new0lf.obd.ObdException
import io.github.al0new0lf.obd.ObdOptions
import io.github.al0new0lf.obd.ObdTransport
import io.github.al0new0lf.obd.simulator.DemoScenario
import io.github.al0new0lf.obd.simulator.SimulatedElm327
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestCoroutineScheduler
import kotlinx.coroutines.test.runTest
import kotlin.random.Random
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

/** A signal set is downloaded: whatever it says, and even if the client may write, it only gets harmless reads sent. */
@OptIn(ExperimentalCoroutinesApi::class)
class HarmlessReadsTest {

    private val time = TestCoroutineScheduler()
    private val car = SimulatedElm327(DemoScenario.IBIZA_RUNNING, Random(1), clock = { time.currentTime })
    private val sent = mutableListOf<String>()
    private val adapter = object : ObdTransport by car {
        override suspend fun write(bytes: ByteArray) {
            sent += bytes.decodeToString().trim()
            car.write(bytes)
        }
    }

    private suspend fun connected() = ObdClient(adapter, ObdOptions(allowWrites = true)).also {
        it.connect()
        sent.clear()
    }

    private val signals = """"signals": [{"id": "X", "name": "X", "fmt": {"len": 8, "max": 255, "unit": "scalar"}}]"""

    private fun file(vararg commands: String) = """{ "commands": [${commands.joinToString()}] }"""

    /** An ABS command that nothing is wrong with, but for [fields]. */
    private fun abs(fields: String = "", cmd: String = """{"22": "F197"}""", address: String = """"hdr": "760", "rax": "768"""") =
        """{ $address, "cmd": $cmd, "freq": 60, $fields $signals }"""

    private fun command(json: String) = SignalSet.parse(file(json)).commands.single()

    @Test
    fun onlySessionsForReadingAreStarted() = runTest(time) {
        val client = connected()
        for (field in listOf("din", "dout")) {
            val started = (0x00..0xFF).filter { session ->
                val command = command(abs(""""$field": "${session.toString(16).padStart(2, '0')}","""))
                sent.clear()
                try {
                    client.readSignals(command)
                } catch (_: ObdException) { // the simulated module doesn't have all of them
                } catch (_: IllegalArgumentException) {
                    assertNull(command.address)
                    assertEquals(emptyList(), sent, "a refused command sends nothing")
                }
                assertTrue(sent.none(client::isWrite), "$sent")
                sent.any { it.startsWith("10") }
            }
            assertEquals(listOf(0x00, 0x01, 0x03, 0x81, 0x92, 0xC0), started, field)
        }
    }

    @Test
    fun commandsMadeInCodeAreCheckedToo() = runTest(time) {
        val client = connected()
        val good = command(abs())
        assertNotNull(good.address)
        val bad = listOf(
            good.copy(service = 0x2E), good.copy(service = 0x14), good.copy(service = 0x04, identifier = 0),
            good.copy(service = 0x31), good.copy(service = 0x19), good.copy(service = -1),
            good.copy(identifier = -1), good.copy(identifier = 0x10000), good.copy(service = 0x21, identifier = 0x100),
            good.copy(diagnosticSession = 0x02), good.copy(sessionAfter = 0x82), good.copy(diagnosticSession = 0x103),
        )
        for (command in bad) {
            assertNull(command.address, "$command")
            assertFailsWith<IllegalArgumentException> { client.readSignals(command) }
        }
        assertEquals(emptyList(), sent)
    }

    /** The rest of the file still loads, and the command isn't sent in another way than the file says. */
    @Test
    fun aMalformedCommandIsLeftOutAlone() {
        val malformed = listOf(
            "1", "[]", "{}",
            abs(cmd = """{"22": "F1"}"""), abs(cmd = """{"22": "0F197"}"""), abs(cmd = """{"22": "-197"}"""),
            abs(cmd = """{"22": "+197"}"""), abs(cmd = """{"22": "F1G7"}"""), abs(cmd = """{"22": ""}"""),
            abs(cmd = """{"22": "\u0661\u0662\u0663\u0664"}"""), // 1234 in Arabic digits
            abs(cmd = """{"22": 1234}"""), abs(cmd = """{"22": ["F197"]}"""), abs(cmd = """{"21": "0102"}"""),
            abs(cmd = "{}"), abs(cmd = """{"22": "F197", "21": "01"}"""), abs(cmd = """"22F197""""),
            abs(""""din": "2","""), abs(""""din": "","""), abs(""""din": 3,"""), abs(""""din": "-3","""), abs(""""dout": "001","""),
            abs(address = """"hdr": "7E0", "rax": 768"""), abs(address = """"hdr": 760, "rax": "768""""), abs(address = """"rax": "768""""),
            abs(""""filter": [2012],"""), abs(""""filter": {"from": "new"},"""),
            abs().replace(""""len": 8""", """"len": "all""""), abs().replace(""""len": 8""", """"len": 8, "bix": 99999999999"""),
            abs().replace(""""freq": 60""", """"freq": []"""),
        )
        for (json in malformed) {
            val set = SignalSet.parse(file(abs(), json))
            assertEquals(listOf(0xF197), set.commands.map { it.identifier }, json)
        }
        val set = SignalSet.parse(file(*malformed.toTypedArray(), abs()).dropLast(1) + """, "ecu": [1, {"hdr": 5}, {"hdr": "760", "type": "abs"}] }""")
        assertEquals("abs", set.moduleType(set.commands.single(), null))
        assertFailsWith<IllegalArgumentException>("nothing else in it") { SignalSet.parse(file(*malformed.toTypedArray())) }
    }

    @Test
    fun oddAddressesPointNowhere() {
        val odd = listOf(
            """"hdr": "0A0", "rax": "0A8"""", """"hdr": "1FF", "rax": "768"""", """"hdr": "000", "rax": "768"""", // urgent messages
            """"hdr": "7DF", "rax": "7E8"""", """"hdr": "DB33", "rax": "10"""",
            """"hdr": "+E0"""", """"hdr": "-10", "rax": "768"""", """"hdr": "", "rax": "768"""", """"hdr": "80A", "rax": "768"""",
            """"hdr": "76000", "rax": "768"""", """"hdr": "760", "rax": "FFFFFFFFF"""", """"hdr": "760", "rax": """"",
            """"hdr": "6F1", "eax": "112"""", """"hdr": "6F1", "eax": "-1"""", """"hdr": "6F1", "eax": """"",
            """"hdr": "6F1", "eax": "12", "tst": "1F1"""",
            // Digits too many would run into the rest of the ID.
            """"hdr": "DA10", "rax": "10", "tst": "FFF1"""", """"hdr": "DA10", "rax": "10", "pri": "F8"""",
            """"hdr": "DA10", "rax": "98DAF110"""", """"hdr": "DA10", "rax": "-1"""",
        )
        for (address in odd) assertNull(command(abs(address = address)).address, address)
        assertNotNull(command(abs(address = """"hdr": "241", "rax": "641"""")).address, "GM's lowest")
    }

    @Test
    fun oddFormatsHaveNoValue() {
        val data = List(8) { 0 }
        fun value(fmt: String) = command(abs().replace(""""len": 8, "max": 255""", fmt)).signals.single().decode(data)
        assertEquals("0", value(""""len": 8, "max": 255""").text)
        assertNull(value(""""len": 8, "bix": 2147483647, "max": 255""").text)
        assertNull(value(""""len": 2147483647, "bix": 8, "max": 255""").text)
        assertNull(value(""""len": 8, "max": 255, "div": 0""").text)
        assertNull(value(""""len": 8, "max": 0, "add": 1e999""").text)
    }

    /** Files made of valid and odd pieces, in thousands of combinations. */
    @Test
    fun nothingButReadsEverLeaves() = runTest(time) {
        val client = connected()
        val random = Random(7)
        val pieces = listOf("760", "768", "7E0", "7DF", "6F1", "001", "7FF", "DA10", "01", "03", "04", "05", "07", "12", "F1", "02", "2E", "14", "0", "-1", "FFFF", "", "zz")
        val services = listOf("01", "21", "22", "22", "22", "2E", "04", "14", "31", "11")
        var read = 0
        repeat(20_000) {
            fun piece() = pieces.random(random)
            fun maybe(key: String) = if (random.nextInt(5) == 0) """"$key": "${piece()}",""" else ""
            val identifier = if (random.nextBoolean()) "F197" else piece()
            val json = """{ "hdr": "${piece()}", "rax": "${piece()}", ${listOf("eax", "pri", "tst", "din", "dout").joinToString("") { maybe(it) }}
                "cmd": {"${services.random(random)}": "$identifier"}, "freq": 1, $signals }"""
            for (command in SignalSet.parse(file(json, abs())).commands.dropLast(1)) {
                val address = command.address ?: continue
                if (!client.canReach(address)) continue
                read++
                try {
                    client.readSignals(command)
                } catch (_: ObdException) {
                }
            }
        }
        assertTrue(read > 200, "only $read were sent")
        assertFalse(sent.filterNot { it.startsWith("AT") }.any(client::isWrite))
        val requests = sent.filterNot { it.startsWith("AT") }.map { it.take(2) }.toSet()
        assertEquals(setOf("01", "10", "21", "22"), requests)
    }
}
