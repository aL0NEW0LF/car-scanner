package io.github.al0new0lf.obd

import kotlinx.coroutines.test.runTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertTrue

/** Which commands need [ObdOptions.allowWrites]. */
class WriteGuardTest {

    private val writes = listOf(
        "04", " 0 4 ", "041", // 1: how many replies the adapter waits for
        "08 01", "11 01", "14 FF FF FF", "27 01", "28 03 01", "2e f1 90 41", "2F 01 00 03", "31 01 FF 00",
        "34 00 44", "35 00 44", "36 01", "37", "38 02", "3B 01", "3D 14", "85 02",
        // A secured request, whatever it carries, and another speed for the bus.
        "84 00 11 01", "84", "87 01 12", "87 03",
        // Rights given or taken, and messages that a module goes on sending by itself.
        "29 00", "29 01 00", "86 05", "86 01 02",
        // Only in KWP2000.
        "30 01 07", "32 01", "39 01",
        // Only on GM cars: device control and programming mode.
        "AE 01 00", "AE", "A5 01", "A5 03",
        // The programming session, asked to confirm it or not, and KWP2000's.
        "10 02", "10 82", "10 85",
        // Adapter commands that carry a message of their own: keep-alive, flow control and OBDLink's.
        "AT WM C1 33 F1 04", "AT FC SD 01 04", "STPX H:7DF, D:04", "STPPMA 250, 7DF, 04", "STIFI 25, 25, C133F104E9",
        // Flow control data that is a request: to the module at extended address 12, the start of a longer one,
        // and 30 00 00 to modules that use no such addresses.
        "AT FC SD 12 02 11 01", "AT FC SD 10 08 2E F1 90", "AT FC SD 07 30 00 00",
    )

    /** Services that no standard describes, or answers sent as a request, and commands of other adapters. */
    private val unknown = listOf(
        "00", "0B 01", "0F", "15 00", "26", "3C", "40 01", "7F 22 11", "88", "A0", "B0 01 02", "BA 4", "C1 33", "FF",
        "VT SET", "VTP6", "HELLO",
    )

    private val reads = listOf(
        "0100", "010C", "02 0C 00", "03", "06 00", "06 21", "07", "09 02", "0A", "10 01", "10 03", "10 81", "10 83", "10 89", "18 00 FF 00", "19 02 FF",
        "1A 90", "21 01", "22 F1 90", "33 01", "3A 01", "3E 00", "A9 81 12", "AA 01 01", "ATRV", "AT SH 7E0",
        "AT FC SD 30 00 00", "AT FC SD 12 30 08 00", "AT FC SD 00 30 00 00", // the last two with an address
        "AT CEA", "AT CEA 12", "AT CEA F1", "STDI", "STPR", "STPRS", "STPBRR", "STCAF 0", "STCAF 1, 12", "STCAF 2, F1",
        "STCAFCP 7E0, 7E8", "STCAFCP 6F1 12, 612 F1", "STCAFCP 18DA10F1, 18DAF110", "STCCFCP", "AT D0", "AT DP",
    )

    /** The next replies would not be understood, or not come. */
    private val settingsThatEndTheSession = listOf(
        "AT Z", "AT D", "AT D1", "AT H0", "AT LP", "AT BRD 23", "STBR 115200", "STSBR 115200", "STSLEEP", "STSLEEP 5",
        // Another protocol, or another speed for it.
        "AT SP 6", "AT TP 0", "STP 33", "STP 34", "STP 53", "STP 11", "STPBR 125000", "AT IB 10", "AT IB 96",
    )

    /**
     * After these the guard would misread what follows: `0100|04`, `0104` as a raw frame, or any four bytes
     * behind an extended address of 01 to 07 clear the codes.
     */
    private val settingsThatHideWrites = listOf(
        "AT CAF0", "AT SP B", "AT SP AC", "AT TP A", "AT PP 2C SV 81", "AT PP FF ON",
        "STBC 1", "STP 21", "STP 31", "STP 41", "STP 52", "STP 61", "STP 031",
        "STCAFCP 7E0 07, 7E8 F1", "STCFCPA 7E0 01, 7E8 F1", "STCAFCP 18DA10F1 04, 18DAF110 F1",
        "AT CEA 01", "AT CEA 04", "STCAF 1, 04", "STCAF 2, 07",
        "AT CEA 7", "AT CEA 004", "STCAF 1, 7", "STCAF 01 04", // not as documented, in case an adapter takes them
    )

    @Test
    fun commandsThatChangeTheCarAreRefusedByDefault() = runTest {
        for (command in writes) {
            val adapter = ScriptedAdapter()
            val client = ObdClient(adapter)

            assertTrue(client.isWrite(command), command)
            assertFailsWith<WriteNotAllowedException>(command) { client.sendRaw(command) }
            assertFailsWith<WriteNotAllowedException>(command) { client.elm.send(command) }
            assertEquals(emptyList(), adapter.sent, command)
        }
    }

    @Test
    fun commandsThatChangeTheCarAreSentWhenAllowed() = runTest {
        for (command in writes) {
            val adapter = ScriptedAdapter()
            val client = ObdClient(adapter, ObdOptions(allowWrites = true))

            assertTrue(client.isWrite(command), "$command is still a write") // so an app can ask first
            client.sendRaw(command)
            client.elm.send(command)
            assertEquals(2, adapter.sent.size, command)
        }
    }

    @Test
    fun readingIsAlwaysAllowed() = runTest {
        for (command in reads) {
            val adapter = ScriptedAdapter()
            val client = ObdClient(adapter)

            assertFalse(client.isWrite(command), command)
            assertFalse(client.isUnknown(command), command)
            client.sendRaw(command)
            client.elm.send(command)
            assertEquals(2, adapter.sent.size, command)
        }
    }

    @Test
    fun whatIsNotKnownIsSaid() = runTest {
        for (command in unknown) {
            val adapter = ScriptedAdapter()
            val client = ObdClient(adapter)

            assertTrue(client.isUnknown(command), command)
            assertTrue(client.isUnknown(command.lowercase()), command)
            assertFalse(client.isWrite(command), command)
            client.sendRaw(command)
            assertEquals(1, adapter.sent.size, command)
        }
        for (command in listOf("", " ", "4")) assertFalse(ObdClient(ScriptedAdapter()).isUnknown(command), command)
    }

    /** So that an app has to ask one question at most, and a service can't be forgotten in both lists. */
    @Test
    fun aServiceIsAWriteOrAReadOrUnknown() {
        val client = ObdClient(ScriptedAdapter())
        for (service in 0x00..0xFF) {
            val request = service.toHex2()
            assertFalse(client.isWrite(request) && client.isUnknown(request), request)
        }
        for (request in writes) assertFalse(client.isUnknown(request), request)
    }

    @Test
    fun requestsGoThroughTheSameGuard() = runTest {
        val adapter = ScriptedAdapter()
        val client = ObdClient(adapter)

        assertFailsWith<WriteNotAllowedException> { client.request(0x10, 0x82) }
        assertFailsWith<WriteNotAllowedException> { client.request(0x30, 0x01, 0x07) }
        assertEquals(emptyList(), adapter.sent)
    }

    @Test
    fun settingsThatWouldHideAWriteAreRefused() = runTest {
        for (command in settingsThatHideWrites) {
            val adapter = ScriptedAdapter()
            val client = ObdClient(adapter, ObdOptions(allowWrites = true))

            assertFailsWith<IllegalArgumentException>(command) { client.sendRaw(command) }
            assertEquals(emptyList(), adapter.sent, command)
        }
    }

    @Test
    fun settingsThatEndTheSessionAreRefused() = runTest {
        for (command in settingsThatEndTheSession) {
            val adapter = ScriptedAdapter()
            val error = assertFailsWith<IllegalArgumentException>(command) { ObdClient(adapter).sendRaw(command) }
            assertTrue("reconnect instead" in error.message.orEmpty(), command)
            assertEquals(emptyList(), adapter.sent, command)
        }
    }

    @Test
    fun theDriverTakesThemOnlyWhenWritesAreAllowed() = runTest {
        for (command in settingsThatHideWrites) {
            val adapter = ScriptedAdapter()

            assertFailsWith<WriteNotAllowedException>(command) { ObdClient(adapter).elm.send(command) }
            assertEquals(emptyList(), adapter.sent, command)

            ObdClient(adapter, ObdOptions(allowWrites = true)).elm.send(command)
            assertEquals(1, adapter.sent.size, command)
        }
    }

    /**
     * With ATCEA or STCAF a frame holds an address, the request's length and the request. A module that uses
     * no such addresses reads it from the address on, and may find a service there that the guard hasn't seen.
     */
    @Test
    fun exactlyTheExtendedAddressesThatHideAWriteAreRefused() = runTest {
        val guard = ObdClient(ScriptedAdapter())
        fun isWrite(request: List<Int>) = guard.isWrite(request.joinToString("") { it.toHex2() })
        val readServices = (0x00..0xFF).filterNot { isWrite(listOf(it)) }

        for (address in 0x00..0xFF) {
            // The address and the length leave room for six bytes.
            val hidesAWrite = (1..6).any { length ->
                readServices.any { service -> isWrite(messageIn(listOf(address, length, service, 0, 0, 0, 0, 0))) }
            }
            for (setAddress in listOf("ATCEA", "STCAF1,", "STCAF2,")) {
                val command = setAddress + address.toHex2()
                val adapter = ScriptedAdapter()
                val client = ObdClient(adapter)

                if (hidesAWrite) {
                    assertFailsWith<WriteNotAllowedException>(command) { client.elm.send(command) }
                    assertFailsWith<IllegalArgumentException>(command) { client.sendRaw(command) }
                } else {
                    client.elm.send(command)
                    client.sendRaw(command)
                }
                assertEquals(if (hidesAWrite) 0 else 2, adapter.sent.size, command)
            }
        }
    }

    /** What a module that uses no extended addresses finds in a CAN frame (ISO 15765-2): a message or its start. */
    private fun messageIn(frame: List<Int>): List<Int> {
        val low = frame[0] and 0x0F
        return when (frame[0] shr 4) {
            0 -> if (low in 1..7) frame.subList(1, 1 + low) else emptyList()
            1 -> if ((low shl 8) + frame[1] > 7) frame.drop(2) else emptyList() // shorter ones fit in one frame
            else -> emptyList() // the rest of a longer message (2), flow control (3), or undefined
        }
    }

    /** That is what direct access is for: [ObdClient.sendRaw] refuses most of these. */
    @Test
    fun theDriverTakesOtherSettings() = runTest {
        for (command in listOf("ATZ", "AT D", "AT H0", "AT CAF1", "AT SP 0", "AT SP A6", "AT SP 6A", "AT TP 7", "AT PPS", "STP 33", "STPBR 125000", "AT IB 96")) {
            val adapter = ScriptedAdapter()

            ObdClient(adapter).elm.send(command)
            assertEquals(1, adapter.sent.size, command)
        }
    }

    /** The options belong to a client. */
    @Test
    fun aDriverWithoutAClientHasNoGuard() = runTest {
        val adapter = ScriptedAdapter()

        Elm327(adapter).send("04")
        assertEquals(listOf("04"), adapter.sent)
    }

    /** Adapters skip control characters: with one inside, the guard wouldn't see what they carry out. */
    @Test
    fun invisibleCharactersAreRefused() = runTest {
        for (command in listOf("0\u00004", "0\u00014", "AT\u0007Z", "0\u200B4")) {
            val adapter = ScriptedAdapter()

            assertFailsWith<IllegalArgumentException> { ObdClient(adapter).sendRaw(command) }
            assertFailsWith<IllegalArgumentException> { ObdClient(adapter).elm.send(command) }
            assertEquals(emptyList(), adapter.sent)
        }
    }
}
