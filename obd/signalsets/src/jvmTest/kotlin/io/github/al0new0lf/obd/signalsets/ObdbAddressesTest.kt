package io.github.al0new0lf.obd.signalsets

import io.github.al0new0lf.obd.ObdClient
import io.github.al0new0lf.obd.ObdOptions
import io.github.al0new0lf.obd.ObdProtocol
import io.github.al0new0lf.obd.ObdTransport
import kotlinx.coroutines.runBlocking
import java.io.File
import kotlin.math.abs
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

/**
 * Commands of cars whose modules aren't at plain 11-bit addresses, sent to an adapter that gives the replies recorded
 * by OBDb contributors (resources/obdb, CC BY-SA 4.0: see the README there). The commands that point the
 * adapter there can't be checked against a recording: they follow the ELM327's documentation.
 */
class ObdbAddressesTest {

    @Test
    fun bmwModulesBehindExtendedAddresses() = replay(
        "bmw-x5", on29Bit = false, replies = 8,
        "ATSH6F1", "ATCRA612", "ATCEA12", "ATFCSH6F1", "ATFCSD12300000", "ATFCSM1",
    )

    @Test
    fun toyotaTyrePressures() = replay(
        "toyota-camry", on29Bit = false, replies = 15,
        "ATSH750", "ATCRA758", "ATCEA2A", "ATCER2A", "ATFCSH750", "ATFCSD2A300000", "ATFCSM1",
    )

    @Test
    fun hondaModulesAtTheStandards29BitAddresses() = replay(
        "honda-civic", on29Bit = true, replies = 1,
        "ATSHDA10F1", "ATCRA18DAF110",
    )

    @Test
    fun volkswagensOwn29BitAddresses() = replay(
        "volkswagen-id4", on29Bit = true, replies = 6,
        "ATCP17", "ATSHFC007B", "ATCRA17FE007B", "ATFCSH17FC007B", "ATFCSD300000", "ATFCSM1",
    )

    @Test
    fun generalMotors29BitAddresses() = replay(
        "chevrolet-silverado-1500", on29Bit = true, replies = 4,
        "ATCP14", "ATSHDA11F1", "ATCRA142AF111", "ATFCSH14DA11F1", "ATFCSD300000", "ATFCSM1",
    )

    @Test
    fun polestars29BitAddresses() = replay(
        "polestar-2", on29Bit = true, replies = 6,
        "ATCP1D", "ATSHD01602", "ATCRA1EC04E80", "ATFCSH1DD01602", "ATFCSD300000", "ATFCSM1",
    )

    private fun replay(car: String, on29Bit: Boolean, replies: Int, vararg setup: String) = runBlocking {
        val dir = File(assertNotNull(javaClass.getResource("/obdb/$car")).toURI())
        val signalSet = SignalSet.parse(File(dir, "default-excerpt.json").readText())
        var checked = 0
        for (file in File(dir, "test_cases").listFiles().orEmpty()) {
            val (header, reply, request) = file.name.substringAfter('-').removeSuffix(".yaml").split('.')
            val command = signalSet.commands.single {
                it.header == header && it.receiveAddress == reply && it.request.toHex() == request
            }
            for ((expected, frames) in parseCases(file.readText())) {
                val adapter = RecordedCar(on29Bit, request, frames)
                val client = ObdClient(adapter, ObdOptions(protocols = listOf(ObdProtocol.AUTO)))
                client.connect()
                adapter.sent.clear()

                val values = client.readSignals(command).associateBy { it.signal.id }

                assertEquals(setup.toList() + request, adapter.sent)
                for ((id, value) in expected) {
                    val actual = assertNotNull(values[id], id).value
                    if (value == null) {
                        assertNull(actual, "$file $frames $id")
                    } else {
                        assertTrue(actual != null && abs(actual - value) <= 1e-4 * maxOf(1.0, abs(value)), "$file $frames $id: $actual != $value")
                    }
                }
                checked++
            }
        }
        assertEquals(replies, checked)
    }

    /** An adapter that takes every setting, connected to a car that answers [request] with [frames]. */
    private class RecordedCar(on29Bit: Boolean, request: String, frames: List<String>) : ObdTransport {
        private val replies = mapOf(
            "0100" to listOf(if (on29Bit) "18DAF11006410080000000" else "7E806410080000000"),
            "ATDPN" to listOf(if (on29Bit) "A7" else "A6"),
            request to frames,
        )
        val sent = mutableListOf<String>()
        private var pending = byteArrayOf()

        override suspend fun write(bytes: ByteArray) {
            val command = bytes.decodeToString().trimEnd('\r')
            sent += command
            val lines = replies[command] ?: listOf(if (command.startsWith("AT")) "OK" else "NO DATA")
            pending += (lines.joinToString("") { "$it\r" } + "\r>").encodeToByteArray()
        }

        override suspend fun read(buffer: ByteArray): Int {
            val count = minOf(buffer.size, pending.size)
            pending.copyInto(buffer, endIndex = count)
            pending = pending.copyOfRange(count, pending.size)
            return count
        }

        override fun close() = Unit
    }

    /** Just enough of YAML for these files: `expected_values` maps, each with a `response` of one or more lines. */
    private fun parseCases(yaml: String): List<Pair<Map<String, Double?>, List<String>>> =
        yaml.substringAfter("test_cases:").split("- expected_values:").drop(1).map { case ->
            val (values, response) = case.split("response:")
            val expected = values.lines().map { it.trim() }.filter { it.isNotEmpty() }
                .associate { it.substringBefore(':') to it.substringAfter(':').trim().toDoubleOrNull() }
            expected to response.lines().map { it.trim() }.filter { it.isNotEmpty() && it != "|-" }
        }

    private fun List<Int>.toHex() = joinToString("") { it.toString(16).uppercase().padStart(2, '0') }
}
