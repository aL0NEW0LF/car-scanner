package io.github.al0new0lf.obd.signalsets

import io.github.al0new0lf.obd.ModuleAddress
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue

class SignalSetTest {

    private fun command(fields: String) =
        """{ "hdr": "7E0", "cmd": {"22": "1234"}, "freq": 1, $fields "signals": [{"id": "X", "name": "X", "fmt": {"len": 8, "max": 255, "unit": "scalar"}}] }"""

    private fun set(vararg commands: String, ecu: String = "[]") =
        SignalSet.parse("""{ "notice": "n", "ecu": $ecu, "commands": [${commands.joinToString()}], "synthetics": [] }""")

    @Test
    fun readsACommand() {
        val set = SignalSet.parse(
            """
            { "commands": [
              { "hdr": "714", "rax": "77E", "fcm1": true, "dbg": true, "cmd": {"22": "2203"}, "freq": 30, "din": "03",
                "filter": {"from": 2010, "to": 2017}, "dbgfilter": {"to": 2018},
                "signals": [{"id": "ODO", "path": "Trips", "name": "Odometer", "suggestedMetric": "odometer",
                             "fmt": {"len": 24, "max": 16777215, "unit": "kilometers"}}]}
            ]}
            """.trimIndent(),
        )
        val command = set.commands.single()
        assertEquals(listOf(0x22, 0x22, 0x03), command.request)
        assertEquals(ModuleAddress(0x714, 0x77E), command.address)
        assertEquals(30.0, command.refreshSeconds)
        assertEquals(0x03, command.diagnosticSession)
        assertNull(command.sessionAfter)
        assertTrue(command.debug)
        assertEquals(YearFilter(2010, 2017), command.years)
        val signal = command.signals.single()
        assertEquals("Odometer", signal.name)
        assertEquals("odometer", signal.suggestedMetric)
        assertEquals("km", signal.unitSymbol)
    }

    @Test
    fun whereEachCommandCanBeSent() {
        val set = set(
            command(""""cmd": {"01": "0C"},""").replace(""""cmd": {"22": "1234"}, """, ""),
            command(""""rax": "7E9", """).replace("\"7E0\"", "\"7E1\""),
            command("").replace("\"7E0\"", "\"760\""), // no reply address outside 7E0-7E7
            command(""""eax": "40", """),
            command("").replace("\"7E0\"", "\"7DF\""),
            command("").replace("\"7E0\"", "\"FC00\""),
            command(""""proto": "14230", """),
            command("").replace("1234", "F190"),
        )
        assertEquals(listOf(0x01, 0x0C), set.commands[0].request)
        assertEquals(
            listOf(ModuleAddress(0x7E0, 0x7E8), ModuleAddress(0x7E1, 0x7E9), null, null, null, null, null, null),
            set.commands.map { it.address },
        )
    }

    /** What one command's [fields] say about where it goes, with a value of [bits] bits; null if nothing usable. */
    private fun address(fields: String, bits: Int = 8, did: String = "1234"): String? = SignalSet.parse(
        """{ "commands": [{ $fields, "cmd": {"22": "$did"}, "freq": 1, "signals": [{"id": "X", "name": "X", "fmt": {"len": $bits, "max": 0, "unit": "ascii"}}] }] }""",
    ).commands.single().address?.toString()

    @Test
    fun whereExtendedAddressesPoint() {
        // BMW and MINI: the module's address ends the reply ID.
        assertEquals("6F1:12/612:F1", address(""""hdr": "6F1", "rax": "612", "eax": "12""""))
        assertEquals("6F1:12/612:F1", address(""""hdr": "6F1", "eax": "12""""))
        assertNull(address(""""hdr": "6F1", "rax": "612", "eax": "xx""""))
        assertNull(address(""""hdr": "6F1", "eax": "12"""", did = "F190"), "never the VIN")
        // Toyota's modules reply with their own address, whether the file says so or not.
        assertEquals("750:2A/758:2A", address(""""hdr": "750", "rax": "758", "eax": "2A", "tst": "2A""""))
        assertEquals("750:2A/758:2A", address(""""hdr": "750", "rax": "758", "eax": "2A""""))
        assertNull(address(""""hdr": "750", "eax": "2A""""))
        assertEquals("6C8:F1/628:48", address(""""hdr": "6C8", "rax": "628", "eax": "F1", "tst": "48""""))
    }

    /** They get no flow control, so nothing longer than one frame arrives: 3 bytes of values after `62 12 34`. */
    @Test
    fun lowExtendedAddressesAreForShortValuesOnly() {
        assertEquals("6F1:07/607:F1", address(""""hdr": "6F1", "rax": "607", "eax": "07"""", bits = 24))
        assertNull(address(""""hdr": "6F1", "rax": "607", "eax": "07"""", bits = 32))
        assertEquals("6F1:08/608:F1", address(""""hdr": "6F1", "rax": "608", "eax": "08"""", bits = 32))
    }

    @Test
    fun where29BitHeadersPoint() {
        assertEquals("18DA10F1/18DAF110", address(""""hdr": "DA10""""))
        assertEquals("18DA10F1/18DAF110", address(""""hdr": "DA10", "rax": "10", "proto": "15765-4-29bit""""))
        assertEquals("18DA10F1/18DAF111", address(""""hdr": "DA10", "rax": "11""""))
        assertEquals("18DA10F1/18DAF110", address(""""hdr": "DA10", "rax": "DAF110""""))
        assertEquals("14DA11F1/142AF111", address(""""hdr": "DA11", "rax": "2AF111", "pri": "14""""))
        assertEquals("17FC007B/17FE007B", address(""""hdr": "FC00", "rax": "FE007B", "pri": "17", "tst": "7B""""))
        assertEquals("1DD01602/1EC04E80", address(""""hdr": "D016", "rax": "1EC04E80", "pri": "1D", "tst": "02""""))
    }

    /** Where a file leaves something open, a guess could reach something else in the car. */
    @Test
    fun incomplete29BitHeadersPointNowhere() {
        assertNull(address(""""hdr": "DB33"""")) // a group of modules
        assertNull(address(""""hdr": "DBEF", "rax": "10""""))
        assertNull(address(""""hdr": "DA11", "pri": "14"""")) // the reply comes from another kind of ID there
        assertNull(address(""""hdr": "FC00", "rax": "FE007B", "pri": "17"""")) // which tester?
        assertNull(address(""""hdr": "FC00", "pri": "17", "tst": "7B"""")) // the reply from where?
        assertNull(address(""""hdr": "D016", "rax": "02", "pri": "1D", "tst": "02""""))
        assertNull(address(""""hdr": "DA10", "eax": "10""""))
        assertNull(address(""""hdr": "DA10", "pri": "0C"""")) // the car's urgent messages
        assertNull(address(""""hdr": "DA10", "proto": "15765-4-11bit""""))
        assertNull(address(""""hdr": "18DA10F1"""")) // not how the files write it
        assertNull(address(""""hdr": "DAXX""""))
        assertNull(address(""""hdr": "DA10"""", did = "F190"), "never the VIN")
    }

    @Test
    fun unknownServicesAreLeftOutAndBrokenFilesRefused() {
        val set = set(command("").replace(""""22": "1234"""", """"2C": "12""""), command(""))
        assertEquals(1, set.commands.size)

        assertFailsWith<IllegalArgumentException> { SignalSet.parse("not json") }
        assertFailsWith<IllegalArgumentException> { SignalSet.parse("""{ "ecu": [] }""") }
        assertFailsWith<IllegalArgumentException> { set(command("").replace(""""freq": 1,""", "")) }
    }

    @Test
    fun commandsForAModelYear() {
        val set = set(
            command(""""filter": {"from": 2012, "to": 2015}, """),
            command(""""filter": {"to": 2008, "from": 2017}, """),
            command(""""filter": {"years": [2010]}, """),
            command(""),
        )
        fun indexes(year: Int?) = set.commandsFor(year).map { set.commands.indexOf(it) }

        assertEquals(listOf(0, 3), indexes(2012))
        assertEquals(listOf(1, 3), indexes(2008))
        assertEquals(listOf(1, 3), indexes(2020))
        assertEquals(listOf(2, 3), indexes(2010))
        assertEquals(listOf(3), indexes(null), "an unknown year only gets the unfiltered commands")
    }

    @Test
    fun yearFilters() {
        assertTrue(YearFilter(from = 2015, to = 2015).matches(2015))
        assertFalse(YearFilter(from = 2015, to = 2015).matches(2016))
        assertTrue(YearFilter(from = 2017, to = null).matches(2030))
        assertTrue(YearFilter(from = null, to = 2008).matches(1999))
        assertFalse(YearFilter(from = null, to = null).matches(2010))
        assertTrue(YearFilter(from = null, to = null, years = setOf(2010)).matches(2010))
    }

    @Test
    fun theMostSpecificModuleEntryNamesTheModule() {
        val set = set(
            command(""""rax": "7E8", """),
            command("").replace("\"7E0\"", "\"7E1\""),
            ecu = """[{"hdr": "7E0", "type": "engine"}, {"hdr": "7E0", "rax": "7E8", "filter": {"from": 2015}, "type": "hybridControl"}]""",
        )
        assertEquals("engine", set.moduleType(set.commands[0], 2012))
        assertEquals("hybridControl", set.moduleType(set.commands[0], 2016))
        assertNull(set.moduleType(set.commands[1], 2016))
    }
}
