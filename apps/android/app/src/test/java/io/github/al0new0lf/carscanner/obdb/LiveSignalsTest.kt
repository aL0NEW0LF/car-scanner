package io.github.al0new0lf.carscanner.obdb

import io.github.al0new0lf.carscanner.obd.DASHBOARD_PIDS
import io.github.al0new0lf.carscanner.obd.LivePid
import io.github.al0new0lf.carscanner.ui.LiveReading
import io.github.al0new0lf.carscanner.ui.TemperatureUnit
import io.github.al0new0lf.carscanner.ui.Units
import io.github.al0new0lf.carscanner.ui.inEnglish
import io.github.al0new0lf.obd.signalsets.SignalSet
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Which OBDb values can be on the Live tab, and what is kept of the user's choice. */
class LiveSignalsTest {

    // Our own file, not the OBDb's.
    private val set = SignalSet.parse(
        """
        { "commands": [
          { "hdr": "7E0", "cmd": {"22": "20A1"}, "freq": 5,
            "signals": [{"id": "OIL", "name": "Oil temperature", "fmt": {"len": 8, "max": 215, "add": -40, "unit": "celsius"}},
                        {"id": "RAW", "name": "Raw", "hidden": true, "fmt": {"len": 8, "max": 255, "unit": "scalar"}}]},
          { "hdr": "7E1", "cmd": {"22": "210F"}, "freq": 1, "dbg": true,
            "signals": [{"id": "GEAR", "name": "Gear", "fmt": {"len": 8, "map": {"1": "PARK", "3": "1"}}}]},
          { "hdr": "760", "rax": "768", "cmd": {"22": "0001"}, "freq": 1, "din": "03", "dout": "01",
            "signals": [{"id": "ABS", "name": "Brake pressure", "fmt": {"len": 8, "max": 255, "unit": "bars"}}]},
          { "hdr": "760", "rax": "768", "cmd": {"22": "0002"}, "freq": 1, "dout": "01",
            "signals": [{"id": "AFTER", "name": "After", "fmt": {"len": 8, "max": 255, "unit": "bars"}}]},
          { "hdr": "7E0", "cmd": {"22": "0003"}, "freq": 1, "filter": {"from": 2020},
            "signals": [{"id": "NEW", "name": "New", "fmt": {"len": 1, "max": 1, "unit": "offon"}}]},
          { "hdr": "7E0", "cmd": {"22": "F190"}, "freq": 60,
            "signals": [{"id": "VIN", "name": "VIN", "fmt": {"len": 136, "max": 0, "unit": "ascii"}}]}
        ]}
        """.trimIndent(),
    )

    private fun pin(key: Int, id: String, request: String? = null) = LivePin(key, SignalRef(id, request))

    private fun ids(pins: List<LivePin>, year: Int? = 2012, unverified: Boolean = true, set: SignalSet? = this.set) =
        liveSignals(pins, set, year, unverified).map { it.signal.id }

    @Test
    fun onlyPlainReadsCanBeLive() {
        assertEquals(listOf("20A1", "210F", "0003"), set.commands.filter(::canReadLive).map { "%04X".format(it.identifier) })
        // Even if stored by another version of the app.
        assertEquals(emptyList<String>(), ids(listOf(pin(0x2000, "ABS"), pin(0x2001, "AFTER"), pin(0x2002, "VIN"), pin(0x2003, "RAW"))))
    }

    @Test
    fun pinsFollowTheDefinitionsAndTheModelYear() {
        val pins = listOf(pin(0x2002, "GEAR"), pin(0x2000, "OIL"), pin(0x2005, "NEW"), pin(0x2006, "GONE"))
        assertEquals(listOf("GEAR", "OIL"), ids(pins))
        assertEquals(listOf("GEAR", "OIL", "NEW"), ids(pins, year = 2021))
        assertEquals(listOf("OIL"), ids(pins, unverified = false))
        assertEquals(emptyList<String>(), ids(pins, set = null))
        assertEquals(listOf(0x2002, 0x2000), liveSignals(pins, set, 2012, includeUnverified = true).map { it.key })
    }

    @Test
    fun noMoreThanTheLimit() {
        val pins = (0 until MAX_LIVE_SIGNALS).map { pin(0x2000 + it, "ID$it") }
        val all = pins.map { it.key }.toSet()
        val added = pin(0x2100, "OIL")

        assertNull(withPin(pins, added, shown = all))
        assertEquals(pins.drop(1) + added, withPin(pins.drop(1), added, shown = all - 0x2000))
        // One the user can't see, so can't remove, makes room; the others stay.
        assertEquals(pins - pins[3] + added, withPin(pins, added, shown = all - 0x2003))
        assertEquals(pins - pins[3] + added, withPin(pins, added, shown = all - 0x2003 - 0x2005))
    }

    @Test
    fun pinsAreReadBackAsTheyWereStored() {
        val pins = listOf(pin(0x2003, "IBIZA_EOT", "7E0 222011"), pin(0x2004, "IBIZA_EOT", "7E1 222011"), pin(0x2000, "A:B"))
        assertEquals("2003:IBIZA_EOT\t7E0 222011\n2004:IBIZA_EOT\t7E1 222011\n2000:A:B", encodePins(pins))
        assertEquals(pins, decodePins(encodePins(pins)))
        // Never a key of a standard value, nor one twice.
        assertEquals(listOf(pin(0x2000, "A")), decodePins("\nnonsense\nc:SPEED\n2000:A\n2000:B\n2001:A\n2002:"))
    }

    @Test
    fun aPinKeepsToItsModule() {
        // As in a make's shared definitions: the same ID at two modules, at two places of a BMW's gateway, and corrected since.
        fun at(module: String, request: String, id: String = "SYS") = """{ "hdr": $module, "cmd": $request, "freq": 1,
            "signals": [{"id": "$id", "name": "System", "fmt": {"len": 8, "max": 255, "unit": "scalar"}}]}"""
        val shared = SignalSet.parse(
            """{ "commands": [${at("\"7A0\", \"rax\": \"7A8\"", """{"22": "222A"}""")}, ${at("\"760\", \"rax\": \"768\"", """{"22": "F197"}""")},
                ${at("\"6F1\", \"eax\": \"12\", \"rax\": \"612\"", """{"22": "0005"}""")}, ${at("\"6F1\", \"eax\": \"29\", \"rax\": \"629\"", """{"22": "0005"}""")},
                ${at("\"7E1\"", """{"21": "02"}""", id = "MOVED")}] }""",
        )
        val requests = shared.commands.map { it.key }
        assertEquals(listOf("7A0 22222A", "760 22F197", "6F1>12 220005", "6F1>29 220005", "7E1 2102"), requests)
        fun read(pin: LivePin) = liveSignals(listOf(pin), shared, 2012, includeUnverified = false).map { it.command.key }

        requests.take(4).forEach { assertEquals(listOf(it), read(pin(0x2000, "SYS", it))) }
        assertEquals("gone, and which of the others it is nobody knows", emptyList<String>(), read(pin(0x2000, "SYS", "7E0 220001")))
        assertEquals("the only one left", listOf("7E1 2102"), read(pin(0x2000, "MOVED", "7E1 2101")))

        val old = listOf(pin(0x2000, "SYS"), pin(0x2001, "GONE"))
        val now = old.readWith(liveSignals(old, shared, 2012, includeUnverified = false))
        assertEquals(listOf(pin(0x2000, "SYS", "7A0 22222A"), pin(0x2001, "GONE")), now)
        assertFalse(now[0].signal.standsFor(SignalRef("SYS", "760 22F197")))
        assertTrue(now[1].signal.standsFor(SignalRef("GONE", "760 22F197")))
    }

    @Test
    fun aLiveValueIsATileLikeTheOthers() {
        val (oil, gear) = liveSignals(listOf(pin(0x2000, "OIL"), pin(0x2001, "GEAR")), set, 2012, includeUnverified = true).map(::LivePid)
        assertEquals("Oil temperature", oil.title.inEnglish())
        assertEquals("°C", oil.unit)
        assertEquals(LiveReading("194", "°F"), Units(temperature = TemperatureUnit.Fahrenheit).show(LiveReading("90", oil.unit)))
        assertTrue(oil.hasChart)
        assertEquals("", gear.unit)
        assertFalse("a gear is a state, even one named \"1\"", gear.hasChart)
        assertTrue(DASHBOARD_PIDS.none { it.pid >= FIRST_LIVE_SIGNAL_KEY || !it.hasChart })
        assertEquals("Engine speed", DASHBOARD_PIDS.first().title.inEnglish())
    }
}
