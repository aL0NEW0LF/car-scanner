package io.github.al0new0lf.carscanner.obdb

import io.github.al0new0lf.carscanner.ui.carDataSummaryText
import io.github.al0new0lf.carscanner.ui.inEnglish
import io.github.al0new0lf.obd.AdapterErrorException
import io.github.al0new0lf.obd.ObdClient
import io.github.al0new0lf.obd.ObdOptions
import io.github.al0new0lf.obd.ObdTimeoutException
import io.github.al0new0lf.obd.ObdTransport
import io.github.al0new0lf.obd.UnsupportedAddressException
import io.github.al0new0lf.obd.signalsets.SignalSet
import io.github.al0new0lf.obd.simulator.DemoScenario
import io.github.al0new0lf.obd.simulator.SimulatedElm327
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Assert.fail
import org.junit.Test
import kotlin.random.Random
import kotlin.time.Duration.Companion.milliseconds

/** Reading a signal set's values from the simulated car, as the Car data tab does. */
class CarDataReaderTest {

    // Our own file, written for the simulated car: its modules answer their identification only.
    private val set = SignalSet.parse(
        """
        { "commands": [
          { "hdr": "7E0", "cmd": {"22": "F187"}, "freq": 60,
            "signals": [{"id": "PART", "path": "ECU", "name": "Part number", "fmt": {"len": 88, "max": 0, "unit": "ascii"}},
                        {"id": "RAW", "path": "ECU", "name": "Raw", "hidden": true, "fmt": {"len": 8, "max": 255, "unit": "scalar"}}]},
          { "hdr": "7E0", "cmd": {"22": "1234"}, "freq": 1,
            "signals": [{"id": "OIL", "path": "Engine", "name": "Oil temperature", "fmt": {"len": 8, "max": 215, "add": -40, "unit": "celsius"}}]},
          { "hdr": "760", "rax": "768", "cmd": {"22": "F197"}, "freq": 60, "din": "03", "dout": "01",
            "signals": [{"id": "ABS", "path": "Brakes.ABS", "name": "System", "fmt": {"len": 56, "max": 0, "unit": "ascii"}}]},
          { "hdr": "7A0", "rax": "7A8", "cmd": {"22": "0001"}, "freq": 1,
            "signals": [{"id": "A", "path": "Body", "name": "A", "fmt": {"len": 8, "max": 255, "unit": "scalar"}}]},
          { "hdr": "7A0", "rax": "7A8", "cmd": {"22": "0002"}, "freq": 1,
            "signals": [{"id": "B", "path": "Body", "name": "B", "fmt": {"len": 8, "max": 255, "unit": "scalar"}}]},
          { "hdr": "7E0", "cmd": {"22": "F189"}, "freq": 60, "dbg": true,
            "signals": [{"id": "SW", "path": "ECU", "name": "Software", "fmt": {"len": 32, "max": 0, "unit": "ascii"}}]},
          { "hdr": "7E0", "cmd": {"22": "F18C"}, "freq": 60, "filter": {"from": 2020},
            "signals": [{"id": "SERIAL", "path": "ECU", "name": "Serial", "fmt": {"len": 8, "max": 255, "unit": "scalar"}}]},
          { "hdr": "FC00", "cmd": {"22": "0100"}, "freq": 1,
            "signals": [{"id": "WIDE", "path": "Battery", "name": "Wide", "fmt": {"len": 8, "max": 255, "unit": "scalar"}}]}
        ]}
        """.trimIndent(),
    )

    private val adapter = FaultyAdapter(SimulatedElm327(DemoScenario.IBIZA_RUNNING, Random(1)))

    private suspend fun connected() = ObdClient(adapter, ObdOptions()).also { it.connect() }

    private val commands = readableCommands(set, modelYear = 2012, includeUnverified = false, categories = null)

    /** The simulated car, except that it gives the first requests for [replies]' keys these replies instead. */
    private class FaultyAdapter(private val car: ObdTransport) : ObdTransport by car {
        val replies = mutableMapOf<String, ArrayDeque<String>>()
        val sent = mutableListOf<String>()
        var hangs: (String) -> Boolean = { false }
        private var pending: String? = null

        override suspend fun write(bytes: ByteArray) {
            val command = bytes.decodeToString().trimEnd('\r')
            sent += command
            if (hangs(command)) return
            pending = replies[command]?.removeFirstOrNull()?.let { "$it\r\r>" }
            if (pending == null) car.write(bytes)
        }

        override suspend fun read(buffer: ByteArray): Int {
            val reply = pending ?: return car.read(buffer)
            pending = null
            return reply.encodeToByteArray().copyInto(buffer).let { reply.length }
        }
    }

    private fun faulty(command: String, vararg replies: String) {
        adapter.replies[command] = ArrayDeque(replies.toList())
    }

    @Test
    fun choosesWhatThisAppCanSendForTheCar() {
        // Not the 4-digit header without a reply address, the unverified one, nor the one for 2020 and later.
        val commands = readableCommands(set, modelYear = 2012, includeUnverified = false, categories = null)
        assertEquals(listOf("F187", "1234", "F197", "0001", "0002"), commands.map { "%04X".format(it.identifier) })

        assertEquals(7, readableCommands(set, modelYear = 2021, includeUnverified = true, categories = null).size)
        assertEquals(
            listOf("F197"),
            readableCommands(set, 2012, includeUnverified = false, categories = setOf("Brakes")).map { "%04X".format(it.identifier) },
        )
        // Hidden signals don't count.
        assertEquals(mapOf("Body" to 2, "Brakes" to 1, "ECU" to 1, "Engine" to 1), readableCategories(set, 2012, includeUnverified = false))
    }

    @Test
    fun readsWhatAnswersAndRemembersWhatDoesNot() = runBlocking {
        val client = connected()
        val memory = CarDataMemory()
        val values = mutableListOf<CarDataValue>()
        val progress = mutableListOf<Int>()

        val summary = readCarData(client, commands, memory, onProgress = { done, _ -> progress += done }) { values += it }

        assertEquals(
            listOf(
                CarDataValue("ECU", "Part number", "SIM0ENG0001", "", unverified = false, signal = SignalRef("PART", "7E0 22F187"), live = true),
                // It takes a diagnostic session: not while driving.
                CarDataValue("Brakes.ABS", "System", "ABS ESP", "", unverified = false, signal = SignalRef("ABS", "760 22F197"), live = false),
            ),
            values,
        )
        // 1234 is refused by the engine; nobody is at 7A0, so its second request isn't sent.
        assertEquals(CarDataSummary(answered = 2, refused = 1, notNow = 0, noAnswer = 1, skipped = 1), summary)
        assertEquals(listOf(1, 2, 3, 4, 5), progress)

        // Reading again skips the refused one, and tries 7A0 only once.
        adapter.sent.clear()
        val again = readCarData(client, commands, memory) {}
        assertEquals(CarDataSummary(answered = 2, refused = 0, notNow = 0, noAnswer = 1, skipped = 2), again)
        assertEquals(1, adapter.sent.count { it == "220001" })
        assertEquals(0, adapter.sent.count { it == "221234" || it == "220002" })
    }

    /** One lost reply used to hide every value of the module until the next connection. */
    @Test
    fun aModuleThatMissesOneReplyIsAskedAgain() = runBlocking {
        val client = connected()
        faulty("22F197", "NO DATA")

        val values = mutableListOf<CarDataValue>()
        val summary = readCarData(client, commands, CarDataMemory()) { values += it }

        assertEquals(2, summary.answered)
        assertEquals(listOf("SIM0ENG0001", "ABS ESP"), values.map { it.text })
    }

    @Test
    fun aRefusalForTheMomentIsNotRemembered() = runBlocking {
        val client = connected()
        val memory = CarDataMemory()
        // Busy, then free; and an engine that wants other conditions.
        faulty("22F197", "768037F2221")
        faulty("22F187", "7E8037F2222")

        val summary = readCarData(client, commands, memory) {}
        assertEquals(CarDataSummary(answered = 1, refused = 1, notNow = 1, noAnswer = 1, skipped = 1), summary)
        assertEquals("conditions don't change in an instant", 1, adapter.sent.count { it == "22F187" })

        assertEquals(2, readCarData(client, commands, memory) {}.answered)
    }

    @Test
    fun aModuleThatIgnoresOneRequestIsStillAskedTheOthers() = runBlocking {
        val client = connected()
        faulty("221234", "NO DATA", "NO DATA")
        val engineLast = commands.sortedBy { it.identifier == 0xF187 }
        val memory = CarDataMemory()

        // Known from an earlier read: its silence is about that request.
        readCarData(client, commands.filter { it.identifier == 0xF187 }, memory) {}
        val summary = readCarData(client, engineLast, memory) {}

        assertEquals(2, summary.answered)
    }

    @Test
    fun aBusyModuleThatThenStaysSilentIsStillThere() = runBlocking {
        val client = connected()
        val memory = CarDataMemory()
        faulty("22F187", "7E8037F2221", "NO DATA")
        val engineFirst = commands.sortedBy { it.identifier != 0xF187 }

        val summary = readCarData(client, engineFirst, memory) {}

        assertEquals("only 7A0's second request", 1, summary.skipped)
        assertEquals(1, adapter.sent.count { it == "221234" })
    }

    /** As after a first read with the ignition off. */
    @Test
    fun aModuleThatWasSilentIsFoundAgain() = runBlocking {
        val client = connected()
        val memory = CarDataMemory()
        faulty("22F197", "NO DATA", "NO DATA")

        assertEquals(1, readCarData(client, commands, memory) {}.answered)
        assertEquals(2, readCarData(client, commands, memory) {}.answered)
    }

    /** Our own file too: identification of the simulated car's modules at other kinds of addresses. */
    private fun partNumbers(vararg addresses: String) = SignalSet.parse(
        addresses.joinToString(prefix = """{ "commands": [""", postfix = "]}") {
            """{ $it, "cmd": {"22": "F187"}, "freq": 60, "signals": [{"id": "P", "name": "P", "fmt": {"len": 88, "max": 0, "unit": "ascii"}}]}"""
        },
    ).commands

    private val behindExtendedAddress = """"hdr": "6F1", "rax": "640", "eax": "40""""

    @Test
    fun readsModulesAtOtherKindsOfAddresses() = runBlocking {
        val values = mutableListOf<CarDataValue>()
        readCarData(connected(), partNumbers(""""hdr": "7E1"""", behindExtendedAddress), CarDataMemory()) { values += it }
        assertEquals(listOf("SIM0TCU0001", "SIM0JBE0001"), values.map { it.text })

        values.clear()
        val on29Bit = ObdClient(SimulatedElm327(DemoScenario.CAN_29_BIT, Random(1))).also { it.connect() }
        readCarData(on29Bit, partNumbers(""""hdr": "DA28", "rax": "28""""), CarDataMemory()) { values += it }
        assertEquals(listOf("SIM0ABS0001"), values.map { it.text })
    }

    /** Before, commands with such addresses were left out of the file, and the others read. */
    @Test
    fun anAdapterWithoutExtendedAddressesStillReadsTheOtherModules() = runBlocking {
        val client = connected()
        faulty("ATCEA40", "?", "?")

        val summary = readCarData(client, partNumbers(behindExtendedAddress, behindExtendedAddress, """"hdr": "7E0""""), CarDataMemory()) {}

        assertEquals(CarDataSummary(answered = 1, refused = 0, notNow = 0, noAnswer = 0, skipped = 0, unsupported = 2), summary)
        assertEquals("not asked twice in one read", 1, adapter.sent.count { it == "ATCEA40" })
    }

    @Test
    fun anAdapterThatCanReadNoneOfTheModulesIsToBlame() = runBlocking {
        val client = connected()
        faulty("ATCEA40", "?")
        try {
            readCarData(client, partNumbers(behindExtendedAddress), CarDataMemory()) {}
            fail("Read something")
        } catch (e: UnsupportedAddressException) {
            assertEquals("ATCEA40", e.command)
        }
    }

    @Test
    fun aReplyThatIsTooLongForTheAdapterIsNotTheModulesFault() = runBlocking {
        val client = connected()
        faulty("22F187", "640F1100E62F1875349")

        val summary = readCarData(client, partNumbers(behindExtendedAddress, """"hdr": "7E0""""), CarDataMemory()) {}

        assertEquals(CarDataSummary(answered = 1, refused = 0, notNow = 0, noAnswer = 0, skipped = 0, tooLong = 1), summary)
    }

    /** The app's client may write, for clearing codes. The definitions are downloaded: they may not. */
    @Test
    fun oneRequestThatFailsAtTheAdapterDoesNotStopTheOthers() = runBlocking {
        val client = connected()
        // Another module's reply that came late is only in the way once; a reply too big for the adapter always is.
        for ((replies, failed) in listOf(listOf("7E80562F1890410") to 0, listOf("BUFFER FULL", "BUFFER FULL") to 1)) {
            faulty("22F187", *replies.toTypedArray())
            val values = mutableListOf<CarDataValue>()
            val summary = readCarData(client, commands, CarDataMemory()) { values += it }
            assertEquals(CarDataSummary(answered = 2 - failed, refused = 1, notNow = 0, noAnswer = 1, skipped = 1, failed = failed), summary)
            assertEquals(listOf("SIM0ENG0001", "ABS ESP").drop(failed), values.map { it.text })
        }
    }

    @Test
    fun anAdapterThatOnlyReportsErrorsIsToBlame() = runBlocking {
        val client = connected()
        commands.forEach { faulty("22%04X".format(it.identifier), "CAN ERROR", "CAN ERROR") }
        // Not the one that needs a session first: that request goes through.
        val plain = commands.filter(::canReadLive)
        val error = assertThrows(AdapterErrorException::class.java) {
            runBlocking { readCarData(client, plain, CarDataMemory()) {} }
        }
        assertEquals("CAN ERROR", error.reply)
        assertEquals("each was still tried", 8, adapter.sent.count { it.startsWith("22") })
    }

    @Test
    fun anAdapterThatHangsIsNotAskedEverything() = runBlocking {
        val client = ObdClient(adapter, ObdOptions(commandTimeout = 100.milliseconds)).also { it.connect() }
        val plain = commands.filter(::canReadLive)
        adapter.hangs = { it.startsWith("22") }
        assertThrows(ObdTimeoutException::class.java) { runBlocking { readCarData(client, plain, CarDataMemory()) {} } }
        assertEquals(3, adapter.sent.count { it.startsWith("22") })
    }

    @Test
    fun definitionsNeverStartAProgrammingSession() = runBlocking {
        val client = ObdClient(adapter, ObdOptions(allowWrites = true)).also { it.connect() }
        fun abs(id: String, fields: String) = """{ "hdr": "760", "rax": "768", "cmd": {"22": "F197"}, "freq": 60, $fields
            "signals": [{"id": "$id", "path": "Brakes", "name": "$id", "fmt": {"len": 56, "max": 0, "unit": "ascii"}}]}"""
        val downloaded = SignalSet.parse(
            """{ "commands": [${abs("A", """"din": "02",""")}, ${abs("B", """"dout": "82",""")}, ${abs("C", """"din": "85",""")},
                ${abs("D", """"din": "4F",""")}, ${abs("E", """"din": 2,""")}, ${abs("F", "")}, ${abs("G", """"din": "03",""")}] }""",
        )
        val commands = readableCommands(downloaded, 2012, includeUnverified = true, categories = null)
        assertEquals(listOf("F", "G"), commands.map { it.signals.single().id })
        assertEquals(mapOf("Brakes" to 2), readableCategories(downloaded, 2012, includeUnverified = true))
        assertEquals(listOf("F"), downloaded.commands.filter(::canReadLive).map { it.signals.single().id })
        val pins = "ABCDEFG".mapIndexed { index, id -> LivePin(FIRST_LIVE_SIGNAL_KEY + index, SignalRef(id.toString(), null)) }
        assertEquals(listOf("F"), liveSignals(pins, downloaded, 2012, includeUnverified = true).map { it.signal.id })

        adapter.sent.clear()
        assertEquals(CarDataSummary(answered = 2, refused = 0, notNow = 0, noAnswer = 0, skipped = 0), readCarData(client, commands, CarDataMemory()) {})
        assertEquals(listOf("22F197", "1003", "22F197"), adapter.sent.filterNot { it.startsWith("AT") })
    }

    @Test
    fun saysWhatWasLeftOutBecauseOfTheAddresses() {
        assertEquals(
            "1 value from 1 request. 2 requests not sent: this adapter can't use those modules' kind of address. " +
                "1 reply was too long to receive from that module with this adapter. " +
                "3 requests left out: they are for cars with another kind of data bus.",
            carDataSummaryText(CarDataSummary(1, 0, 0, 0, 0, unsupported = 2, tooLong = 1, forAnotherBus = 3), values = 1).inEnglish(),
        )
    }

    @Test
    fun summarisesARead() {
        assertEquals("1 value from 1 request.", carDataSummaryText(CarDataSummary(1, 0, 0, 0, 0), values = 1).inEnglish())
        assertEquals(
            "12 values from 5 requests. 3 requests refused by the car: those values may not be on this engine or trim. " +
                "2 requests refused for now, as the module was busy or the conditions weren't right: try again. " +
                "1 request got no answer: the module may not be in this car, or doesn't have that value. " +
                "4 requests not sent: to a module that didn't answer, or refused before.",
            carDataSummaryText(CarDataSummary(5, 3, 2, 1, 4), values = 12).inEnglish(),
        )
        assertEquals(
            "No values. 2 requests refused by the car: those values may not be on this engine or trim.",
            carDataSummaryText(CarDataSummary(0, 2, 0, 0, 0), values = 0).inEnglish(),
        )
        assertEquals(
            "No values. 1 request failed: the adapter reported an error, or the reply made no sense.",
            carDataSummaryText(CarDataSummary(0, 0, 0, 0, 0, failed = 1), values = 0).inEnglish(),
        )
    }

    @Test
    fun showsPathsForPeople() {
        assertEquals("Engine › DPF", pathLabel("Engine.DPF"))
        assertEquals("Other", pathLabel(""))
        assertEquals("Engine", categoryOf("Engine.DPF"))
        assertEquals("Other", categoryOf(""))
    }
}
