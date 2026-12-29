package io.github.al0new0lf.obd

import kotlinx.coroutines.test.runTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertNotEquals
import kotlin.test.assertTrue

/** Modules at 29-bit CAN identifiers and behind extended addresses: what is sent to reach them, and to leave them. */
class ModuleAddressingTest {

    private val gearbox = ModuleAddress.normalFixed(0x18)

    /** As on Volkswagen's electric cars. */
    private val battery = ModuleAddress(0x17FC007B, 0x17FE007B)

    /** As on BMWs. */
    private val junctionBox = ModuleAddress(0x6F1, 0x640, 0x40)

    /** As on Toyotas: replies carry the module's own address. */
    private val bodyModule = ModuleAddress(0x750, 0x758, 0x2A, 0x2A)

    /** An address that a module which uses no such ones takes for the length of `04 …`. */
    private val risky = ModuleAddress(0x6F1, 0x607, 0x07)

    private val toJunctionBox =
        listOf("ATSH6F1", "ATCRA640", "ATCEA40", "ATFCSH6F1", "ATFCSD40300000", "ATFCSM1")
    private val toAllEcus = listOf("ATSH7DF", "ATAR")

    private val headersOff = mapOf("3E00" to listOf("7E 00"), "010D" to listOf("41 0D 00"))

    // ---- Addresses ----

    @Test
    fun aPairOfIdentifiersIsWhatItWas() {
        val abs = ModuleAddress(0x760, 0x768)
        assertEquals("760/768", abs.toString())
        assertEquals(null, abs.extendedAddress)
        assertEquals(null, abs.extendedReplyAddress)
        assertTrue(abs.isStandardPair)
    }

    @Test
    fun addressesAreWrittenAsTheyAreOnTheBus() {
        assertEquals("18DA18F1/18DAF118", gearbox.toString())
        assertEquals("17FC007B/17FE007B", battery.toString())
        assertEquals("6F1:40/640:F1", junctionBox.toString())
        assertEquals("750:2A/758:2A", bodyModule.toString())
        assertNotEquals(junctionBox, ModuleAddress(0x6F1, 0x640))
    }

    @Test
    fun impossibleAddressesAreRefused() {
        val refused = listOf<() -> ModuleAddress>(
            { ModuleAddress(0x7E0, 0x18DAF110) }, // two kinds
            { ModuleAddress(0x18DA10F1, 0x7E8) },
            { ModuleAddress(0x800, 0x808) },
            { ModuleAddress(0x0CFFFFFF, 0x18DAF110) }, // the car's urgent messages
            { ModuleAddress(0x20000000, 0x18DAF110) },
            { ModuleAddress(-1, 0x7E8) },
            { ModuleAddress(0x18DB33F1, 0x18DAF110) }, // all ECUs
            { ModuleAddress(0x10DBFEF1, 0x18DAF110) },
            { ModuleAddress(0x18DA10F1, 0x18DAF110, 0x10) },
            { ModuleAddress(0x6F1, 0x640, 0x100) },
            { ModuleAddress(0x6F1, 0x640, 0x40, null) },
            { ModuleAddress(0x6F1, 0x640, null, 0xF1) },
            { ModuleAddress.normalFixed(0x100) },
        )
        refused.forEachIndexed { i, create -> assertFailsWith<IllegalArgumentException>("$i") { create() } }
    }

    // ---- 29-bit CAN ----

    @Test
    fun standard29BitModulesNeedNoMoreThanTheirIdentifiers() = runTest {
        val (adapter, client) = connectedOn29Bit()

        client.module(gearbox).testerPresent()
        client.request(0x01, 0x0D)

        assertEquals(
            listOf("ATSHDA18F1", "ATCRA18DAF118", "3E00", "ATCP18", "ATSHDB33F1", "ATAR", "010D"),
            adapter.sent,
        )
    }

    @Test
    fun otherIdentifiersGetTheirPriorityAndFlowControlAndAllEcusGetTheirsBack() = runTest {
        val (adapter, client) = connectedOn29Bit()

        client.module(battery).testerPresent()
        client.module(gearbox).testerPresent()
        client.module(battery).testerPresent()
        client.request(0x01, 0x0D)

        val toBattery = listOf(
            "ATCP17", "ATSHFC007B", "ATCRA17FE007B", "ATFCSH17FC007B", "ATFCSD300000", "ATFCSM1", "3E00",
        )
        assertEquals(
            toBattery + listOf("ATCP18", "ATSHDA18F1", "ATCRA18DAF118", "ATFCSM0", "3E00") +
                toBattery + listOf("ATCP18", "ATSHDB33F1", "ATAR", "ATFCSM0", "010D"),
            adapter.sent,
        )
    }

    /** With another priority, the request would go to an identifier that may mean anything. */
    @Test
    fun withoutItsPriorityA29BitRequestIsNotSent() = runTest {
        val (adapter, client) = connectedOn29Bit(rejected = setOf("ATCP17"))

        val error = assertFailsWith<UnsupportedAddressException> { client.module(battery).testerPresent() }
        assertEquals(battery, error.address)
        assertEquals(listOf("ATCP17"), adapter.sent)
        client.module(gearbox).testerPresent()
    }

    @Test
    fun aPriorityTypedInTheConsoleDoesNotReachAModule() = runTest {
        val (adapter, client) = connectedOn29Bit()

        client.sendRaw("ATSH 17 FC 00 7B")
        adapter.sent.clear()
        client.module(gearbox).testerPresent()

        assertTrue(adapter.sent.indexOf("ATCP18") in 0..<adapter.sent.indexOf("ATSHDA18F1"), "${adapter.sent}")
    }

    @Test
    fun theModulesOfA29BitCarAreThoseThatAnswered() = runTest {
        val (_, client) = connectedOn29Bit()

        assertEquals(listOf(ModuleAddress.normalFixed(0x10), gearbox), client.obdModules)
        assertEquals(ModuleAddress.OBD_ECUS, ObdClient(ScriptedAdapter()).obdModules)
    }

    @Test
    fun addressesForTheOtherKindOfBusAreRefusedBeforeSendingAnything() = runTest {
        val (adapter29, on29Bit) = connectedOn29Bit()
        val adapter11 = ScriptedAdapter(headersOff)
        val on11Bit = ObdClient(adapter11)
        for (address in listOf(ModuleAddress.ENGINE, junctionBox)) {
            assertFalse(on29Bit.canReach(address))
            assertTrue(on11Bit.canReach(address))
            assertFailsWith<IllegalStateException> { on29Bit.module(address).testerPresent() }
        }
        for (address in listOf(gearbox, battery)) {
            assertTrue(on29Bit.canReach(address))
            assertFalse(on11Bit.canReach(address))
            assertFailsWith<IllegalStateException> { on11Bit.module(address).testerPresent() }
        }
        assertEquals(emptyList(), adapter29.sent + adapter11.sent)
    }

    // ---- Extended addresses ----

    @Test
    fun anExtendedAddressIsTakenAwayBeforeAnyOtherRequest() = runTest {
        val adapter = ScriptedAdapter(headersOff)
        val client = ObdClient(adapter)

        client.module(junctionBox).testerPresent()
        client.module(junctionBox).testerPresent()
        client.request(0x01, 0x0D)
        client.module(junctionBox).testerPresent()
        client.module(ModuleAddress.ENGINE).testerPresent()

        assertEquals(
            toJunctionBox + "3E00" + "3E00" + "ATCEA" + toAllEcus + "ATFCSM0" + "010D" +
                toJunctionBox + "3E00" + "ATCEA" + "ATSH7E0" + "ATCRA7E8" + "ATFCSM0" + "3E00",
            adapter.sent,
        )
    }

    @Test
    fun typedCommandsDoNotKeepAModulesExtendedAddress() = runTest {
        val adapter = ScriptedAdapter(headersOff)
        val client = ObdClient(adapter, ObdOptions(allowWrites = true))

        client.module(junctionBox).testerPresent()
        client.sendRaw("04")

        assertEquals(toJunctionBox + "3E00" + "ATCEA" + toAllEcus + "ATFCSM0" + "04", adapter.sent)
    }

    @Test
    fun aTypedExtendedAddressAndAModulesDoNotMix() = runTest {
        val adapter = ScriptedAdapter(headersOff + ("22F197" to listOf("62 F1 97 41")))
        val client = ObdClient(adapter)
        fun addressBefore(request: String) =
            adapter.sent.take(adapter.sent.lastIndexOf(request)).last { it.startsWith("ATCEA") }

        client.sendRaw("ATSH6F1")
        client.sendRaw("ATCEA12")
        client.module(junctionBox).testerPresent()
        assertEquals("ATCEA40", addressBefore("3E00"))
        client.sendRaw("22F197")
        assertEquals("ATCEA12", addressBefore("22F197"))
        client.request(0x01, 0x0D)
        assertEquals("ATCEA", addressBefore("010D"))
    }

    @Test
    fun aReplyForAnotherAddressNeedsTheAdapterToKnow() = runTest {
        val adapter = ScriptedAdapter(headersOff)
        val client = ObdClient(adapter)
        client.module(bodyModule).testerPresent()
        client.request(0x01, 0x0D)
        assertEquals(
            listOf("ATSH750", "ATCRA758", "ATCEA2A", "ATCER2A", "ATFCSH750", "ATFCSD2A300000", "ATFCSM1", "3E00") +
                "ATCEA" + toAllEcus + "ATFCSM0" + "010D",
            adapter.sent,
        )

        // Before version 2.2, the ELM327 takes the tester address for it.
        val older = ScriptedAdapter(headersOff, rejected = setOf("ATCER2A"))
        val olderClient = ObdClient(older)
        olderClient.module(bodyModule).testerPresent()
        olderClient.request(0x01, 0x0D)
        assertEquals(
            listOf("ATSH750", "ATCRA758", "ATCEA2A", "ATCER2A", "ATTA2A", "ATFCSH750", "ATFCSD2A300000", "ATFCSM1", "3E00") +
                "ATCEA" + "ATTAF1" + toAllEcus + "ATFCSM0" + "010D",
            older.sent,
        )
    }

    /** The point of the whole exercise: without the address, the request would be for another module. */
    @Test
    fun anAdapterWithoutExtendedAddressesNeverSendsTheRequest() = runTest {
        val replies = mapOf("?" to listOf("?"), "no prompt" to null, "ERROR" to listOf("ERROR"), "nothing" to emptyList())
        for ((name, reply) in replies) for (address in listOf(junctionBox, bodyModule, risky)) {
            val command = "ATCEA${address.extendedAddress!!.toHex2()}"
            // A risky one is asked for in its harmless form first.
            val asked = if (address == risky) "ATCEA" else command
            val adapter = ScriptedAdapter(headersOff, firstReplies = mapOf(asked to listOf(reply)))
            val client = ObdClient(adapter)

            val error = assertFailsWith<AdapterErrorException>(name) { client.module(address).testerPresent() }
            assertEquals(asked, error.command)
            assertEquals(name == "?" || name == "no prompt", error is UnsupportedAddressException, name)
            assertFalse("3E00" in adapter.sent, "${adapter.sent}")

            // The rest of the car can still be read, without an address in front.
            client.request(0x01, 0x0D)
            assertEquals("010D", adapter.sent.last())
            if (name == "no prompt" && address != risky) assertTrue(adapter.sent.lastIndexOf("ATCEA") > adapter.sent.indexOf(command))
        }
    }

    /** Clones that show nothing at all for a command they don't know. */
    @Test
    fun anAdapterThatIsSilentAboutThemStillReadsTheRest() = runTest {
        for (address in listOf(junctionBox, risky)) {
            val silence = List(4) { null }
            val adapter = ScriptedAdapter(headersOff, firstReplies = mapOf("ATCEA" to silence, "ATCEA40" to silence, "ATCEA07" to silence))
            val client = ObdClient(adapter)

            repeat(2) {
                assertFailsWith<UnsupportedAddressException> { client.module(address).testerPresent() }
                assertEquals(listOf(0x41, 0x0D, 0x00), client.request(0x01, 0x0D).single().data)
            }
            assertFalse("3E00" in adapter.sent)
            assertFalse("ATCEA07" in adapter.sent)
        }
    }

    /** With an address still in front, a request means something else to the modules that get it. */
    @Test
    fun nothingElseIsSentUntilTheAddressIsConfirmedGone() = runTest {
        for (reply in listOf(listOf("?"), listOf("ERROR"), null)) {
            val adapter = ScriptedAdapter(headersOff, firstReplies = mapOf("ATCEA" to listOf(reply, reply)))
            val client = ObdClient(adapter)
            client.module(junctionBox).testerPresent()

            repeat(2) { assertFailsWith<ObdException>("$reply") { client.request(0x01, 0x0D) } }
            assertFalse("010D" in adapter.sent, "${adapter.sent}")
            client.request(0x01, 0x0D) // confirmed this time
        }
    }

    // ---- Flow control and long replies ----

    @Test
    fun noFlowControlIsSentWhereItCouldBeTakenForAWrite() = runTest {
        val adapter = ScriptedAdapter(headersOff)
        val client = ObdClient(adapter)

        client.module(risky).testerPresent()
        client.request(0x01, 0x0D)

        assertEquals(
            listOf("ATSH6F1", "ATCRA607", "ATCEA", "ATCEA07", "ATCFC0", "3E00", "ATCEA", "ATCFC1") + toAllEcus + "ATFCSM0" + "010D",
            adapter.sent,
        )
    }

    @Test
    fun automaticFlowControlIsTurnedOffWhenItCannotBeReplaced() = runTest {
        for (refused in listOf("ATFCSH6F1", "ATFCSD40300000", "ATFCSM1")) {
            val adapter = ScriptedAdapter(headersOff, rejected = setOf(refused))
            ObdClient(adapter).module(junctionBox).testerPresent()
            assertEquals(listOf("ATCFC0", "3E00"), adapter.sent.takeLast(2), refused)
        }
        // Not even that: the adapter would send its own to an address that wasn't asked for.
        val adapter = ScriptedAdapter(headersOff, rejected = setOf("ATFCSM1", "ATCFC0"))
        assertFailsWith<UnsupportedAddressException> { ObdClient(adapter).module(junctionBox).testerPresent() }
        assertFalse("3E00" in adapter.sent)
    }

    @Test
    fun aReplyThatStopsAfterItsFirstFrameIsSaidToBeTooLong() = runTest {
        val replies = mapOf(
            "0100" to listOf("7E8 06 41 00 80 00 00 00"),
            "3E00" to listOf("607 F1 02 7E 00"),
            "22F187" to listOf("607 F1 10 0E 62 F1 87 53 49"),
            "22F189" to listOf("608 F1 03 62 F1 89"), // from another module
        )
        val client = ObdClient(ScriptedAdapter(replies), ObdOptions(protocols = listOf(ObdProtocol.AUTO)))
        client.connect()
        val module = client.module(risky)

        module.testerPresent()
        assertFailsWith<LongReplyException> { module.readIdentifier(0xF187) }
    }

    // ---- The write guard ----

    /** ISO 15765-2: what a module finds in a frame when it takes the first byte for the length, not for an address. */
    private fun misread(address: Int, request: List<Int>): List<Int> {
        val frame = (listOf(address, request.size) + request + List(8) { 0 }).take(8)
        return if (frame[0] in 1..7) frame.subList(1, 1 + frame[0]) else emptyList()
    }

    @Test
    fun requestsThatCouldBeMisreadAsAWriteAreRefusedEvenWithWritesAllowed() = runTest {
        val guard = ObdClient(ScriptedAdapter())
        fun isWrite(request: List<Int>) = request.isNotEmpty() && guard.isWrite(request.joinToString("") { it.toHex2() })
        val requests = listOf(
            listOf(0x3E), listOf(0x3E, 0x00), listOf(0x22, 0xF1, 0x87), listOf(0x19, 0x02, 0xFF), listOf(0x18, 0x00, 0xFF, 0x00),
            listOf(0x22, 0xF1, 0x87, 0xF1, 0x89), listOf(0x19, 0x06, 0x01, 0x02, 0x03, 0xFF),
        )
        var refused = 0
        for (extended in 0x00..0xFF) for (request in requests) {
            val adapter = ScriptedAdapter()
            val module = ObdClient(adapter, ObdOptions(allowWrites = true)).module(ModuleAddress(0x6F1, 0x600, extended))
            val name = "${extended.toHex2()} $request"
            val service = request.first()
            val parameters = request.drop(1).toIntArray()
            if (isWrite(misread(extended, request))) {
                refused++
                assertFailsWith<IllegalArgumentException>(name) { module.request(service, *parameters) }
                assertEquals(emptyList(), adapter.sent, name)
            } else {
                assertFailsWith<NoDataException>(name) { module.request(service, *parameters) }
                assertTrue(request.joinToString("") { it.toHex2() } in adapter.sent, name)
                // Nor may what the adapter adds by itself be one.
                val flowControl = adapter.sent.singleOrNull { it.startsWith("ATFCSD") }?.removePrefix("ATFCSD")
                if (flowControl == null) {
                    assertTrue("ATCFC0" in adapter.sent, name)
                } else {
                    val frame = hexBytes(flowControl)!! + List(5) { 0 }
                    assertFalse(frame[0] in 1..7 && isWrite(frame.subList(1, 1 + frame[0])), "$name $flowControl")
                }
            }
        }
        assertEquals(7, refused) // the four-byte request, behind 01 to 07
    }

    /** A clone that says OK to ATCEA without knowing it sends the bare request, which starts with its length. */
    @Test
    fun requestsThatWouldBeWritesWithoutTheirAddressAreRefused() = runTest {
        val adapter = ScriptedAdapter()
        val module = ObdClient(adapter, ObdOptions(allowWrites = true)).module(junctionBox)

        // Behind address 02, the module would read 04.
        assertFailsWith<IllegalArgumentException> { module.request(0x01, 0x04) }
        assertFailsWith<IllegalArgumentException> { module.request(0x02, 0x11, 0x01) }
        // More doesn't fit in a frame.
        assertFailsWith<IllegalArgumentException> { module.request(0x22, 1, 2, 3, 4, 5, 6) }
        assertEquals(emptyList(), adapter.sent)
    }

    @Test
    fun writesNeedPermissionWhateverTheAddress() = runTest {
        val writes = listOf(listOf(0x14, 0xFF, 0xFF, 0xFF), listOf(0x11, 0x01), listOf(0x2E, 0xF1, 0x90, 0x41), listOf(0x04), listOf(0x10, 0x02))
        val (adapter29, on29Bit) = connectedOn29Bit()
        val adapter11 = ScriptedAdapter()
        val on11Bit = ObdClient(adapter11)
        for (module in listOf(on29Bit.module(gearbox), on29Bit.module(battery), on11Bit.module(junctionBox), on11Bit.module(bodyModule))) {
            for (write in writes) {
                assertFailsWith<WriteNotAllowedException>("${module.address} $write") {
                    module.request(write.first(), *write.drop(1).toIntArray())
                }
            }
            assertFailsWith<WriteNotAllowedException> { module.clearFaultCodes() }
        }
        assertEquals(emptyList(), adapter29.sent + adapter11.sent)
    }

    // ---- Scan ----

    @Test
    fun aScanGoesOnPastAddressesTheAdapterCannotUse() = runTest {
        val adapter = ScriptedAdapter(headersOff, rejected = setOf("ATCEA40"))

        val report = ObdClient(adapter).scanModulesWithReport(listOf(junctionBox, ModuleAddress.ENGINE))

        assertEquals(listOf(ModuleAddress.ENGINE), report.found.map { it.address })
        val (address, attempts) = report.unanswered.single()
        assertEquals(junctionBox, address)
        assertTrue(attempts.single() is UnsupportedAddressException)
    }

    @Test
    fun aScanOf29BitCanAsksOnlyTheEcusThatAnsweredBefore() = runTest {
        val (adapter, client) = connectedOn29Bit()

        val report = client.scanModulesWithReport()

        assertEquals(listOf("18DA10F1", "18DA18F1"), report.found.map { it.address.requestHex })
        assertEquals(setOf("ATSHDA10F1", "ATSHDA18F1"), adapter.sent.filter { it.startsWith("ATSH") }.toSet())
    }

    private suspend fun connectedOn29Bit(rejected: Set<String> = emptySet()): Pair<ScriptedAdapter, ObdClient> {
        val adapter = ScriptedAdapter(
            mapOf(
                "0100" to listOf("18DAF11006410080000000", "18DAF11806410080000000"),
                "010D" to listOf("18DAF11003410D00"),
                "DA10F1 3E00" to listOf("18DAF110027E00"),
                "DA18F1 3E00" to listOf("18DAF118027E00"),
                "FC007B 3E00" to listOf("17FE007B027E00"),
            ),
            rejected,
            firstReplies = mapOf("ATDPN" to listOf(listOf("A7"))),
        )
        val client = ObdClient(adapter, ObdOptions(protocols = listOf(ObdProtocol.AUTO)))
        client.connect()
        adapter.sent.clear()
        return adapter to client
    }
}
