package io.github.al0new0lf.obd

import io.github.al0new0lf.obd.MissingAnswer.Reason
import kotlinx.coroutines.test.runTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

/** With several ECUs, the answer of one must not stand for another's that got lost, was cut short or was a refusal. */
class EveryEcuTest {

    private lateinit var adapter: ScriptedAdapter

    /** Engine and gearbox both say that they have a status (PID 01). */
    private val both = listOf("7E8 06 41 00 BE 3E B8 10", "7E9 06 41 00 98 18 00 00")

    /** The gearbox lists engine speed only. */
    private val gearboxWithoutStatus = listOf("7E8 06 41 00 BE 3E B8 10", "7E9 06 41 00 00 10 00 00")

    private suspend fun car(
        vararg replies: Pair<String, List<String>>,
        first: Map<String, List<List<String>?>> = emptyMap(),
        ecus: List<String> = both,
        protocol: String = "6",
        headers: Boolean = true,
    ): ObdClient {
        adapter = ScriptedAdapter(
            mapOf("0100" to ecus, *replies),
            rejected = if (headers) emptySet() else setOf("ATH1"),
            firstReplies = first + ("ATDPN" to listOf(listOf(protocol))),
        )
        return ObdClient(adapter, ObdOptions(allowWrites = true)).also { it.connect() }
    }

    private val kLineEcus = listOf("86 F1 10 41 00 BE 3E B8 10 00", "86 F1 18 41 00 98 18 00 00 00")

    private fun sent(command: String) = adapter.sent.count { it == command }

    private val threeCodesInTheEngine = "0101" to listOf("7E8 06 41 01 83 07 65 04", "7E9 06 41 01 00 00 00 00")
    private val noCodesCounted = "0101" to listOf("7E8 06 41 01 00 07 65 04", "7E9 06 41 01 00 00 00 00")
    private val noStored = "03" to listOf("7E8 02 43 00", "7E9 02 43 00")
    private val noPending = "07" to listOf("7E8 02 47 00", "7E9 02 47 00")
    private val noPermanent = "0A" to listOf("7E8 02 4A 00", "7E9 02 4A 00")
    private val threeCodes = listOf("7E8 10 08 43 03 03 01 01 71", "7E9 02 43 00", "7E8 21 04 20 00 00 00 00 00")

    @Test
    fun aHealthyCarLacksNothing() = runTest {
        val client = car(noCodesCounted, noStored, noPending, noPermanent)

        assertEquals(TroubleCodes(emptyList(), emptyList(), emptyList()), client.readTroubleCodes())
        assertTrue(assertNotNull(client.readReadiness()).missing.isEmpty())
        for (command in listOf("03", "07", "0A")) assertEquals(1, sent(command), command)
    }

    @Test
    fun theEnginesStoredCodesAreMissing() = runTest {
        val engine = { reason: Reason, code: Int? -> listOf(MissingAnswer("7E8", 0x03, reason, code)) }
        for ((lines, missing) in listOf(
            listOf("7E8 10 08 43 03 03 01 01 71", "7E9 02 43 00") to engine(Reason.Damaged, null),
            listOf("7E9 02 43 00", "7E8 10 08 43 03 03 01 01 71", "BUFFER FULL") to engine(Reason.Damaged, null),
            listOf("7E8 21 04 20 00 00 00 00 00", "7E9 02 43 00") to engine(Reason.Damaged, null),
            listOf("7E8 02 43 <RX ERROR", "7E9 02 43 00") to engine(Reason.Damaged, null),
            listOf("7E8 03 7F 03 78", "7E9 02 43 00") to engine(Reason.Damaged, null),
            listOf("7E8 03 7F 03 22", "7E9 02 43 00") to engine(Reason.Refused, 0x22),
            listOf("7E9 02 43 00") to engine(Reason.NoAnswer, null),
            listOf("7E8 02 43 00", "7E9 02 43 00") to engine(Reason.CodesNotListed, null),
        )) {
            val codes = car(threeCodesInTheEngine, "03" to lines, noPending, noPermanent).readTroubleCodes()
            assertEquals(missing, codes.missing, "$lines")
            assertFalse(codes.storedKnown)
            assertTrue(codes.pendingKnown)
        }
    }

    @Test
    fun askingAgainHealsIt() = runTest {
        for (lost in listOf(listOf("7E9 02 43 00"), listOf("7E8 10 08 43 03 03 01 01 71", "7E9 02 43 00"), listOf("CAN ERROR"), listOf("NO DATA"))) {
            val client = car(threeCodesInTheEngine, "03" to threeCodes, noPending, noPermanent, first = mapOf("03" to listOf(lost)))
            assertEquals(TroubleCodes(listOf("P0301", "P0171", "P0420"), emptyList(), emptyList()), client.readTroubleCodes(), "$lost")
        }
        // Each time, another one's got lost.
        val client = car(threeCodesInTheEngine, "03" to threeCodes.filter { it.startsWith("7E8") }, noPending, noPermanent, first = mapOf("03" to listOf(listOf("7E9 04 43 01 07 30"))))
        assertEquals(listOf("P0730", "P0301", "P0171", "P0420"), client.readTroubleCodes().stored)
        assertTrue(client.readTroubleCodes().storedKnown)
    }

    /** Nobody listed anything: only the counts of all could tell that there is nothing. */
    @Test
    fun aRefusalStandsForNoCodesOnlyIfEveryEcuCountsNone() = runTest {
        val refusal = "03" to listOf("7E8 03 7F 03 22")
        assertEquals(emptyList(), car(refusal, noCodesCounted).readTroubleCodes().stored)
        assertFailsWith<NegativeResponseException> { car(refusal, "0101" to listOf("7E8 06 41 01 00 07 65 04")).readTroubleCodes() }
    }

    /** Another ECU's codes are worth showing, whatever became of the engine's. */
    @Test
    fun theCodesThatCameAreKept() = runTest {
        val codes = car(threeCodesInTheEngine, "03" to listOf("7E9 04 43 01 07 30"), noPending).readTroubleCodes()
        assertEquals(listOf("P0730"), codes.stored)
        assertFalse(codes.storedKnown)
    }

    /** Seen for the first time when it counts a code: its answer to 0100 got lost. */
    @Test
    fun anEcuThatConnectDidNotSee() = runTest {
        val status = "0101" to listOf("7E8 06 41 01 00 07 65 04", "7E9 06 41 01 01 00 00 00")
        val codes = car(status, "03" to listOf("7E8 02 43 00"), "07" to listOf("7E8 02 47 00"), ecus = both.take(1)).readTroubleCodes()
        assertEquals(listOf(MissingAnswer("7E9", 0x03, Reason.NoAnswer)), codes.missing.filter { it.service == 0x03 })
    }

    /** Some ECUs answer live values only, or have no codes and stay silent: nothing is wrong with that. */
    @Test
    fun anEcuWithoutFaultCodesIsNotMissing() = runTest {
        val engineOnly = arrayOf(
            "0101" to listOf("7E8 06 41 01 00 07 65 04"),
            "03" to listOf("7E8 02 43 00"), "07" to listOf("7E8 02 47 00"), "0A" to listOf("7E8 02 4A 00"),
            "020200" to listOf("7E8 05 42 02 00 00 00"), "04" to listOf("7E8 01 44"),
        )
        val client = car(*engineOnly, ecus = gearboxWithoutStatus)
        repeat(2) {
            assertEquals(TroubleCodes(emptyList(), emptyList(), emptyList()), client.readTroubleCodes())
            assertEquals(emptyList(), assertNotNull(client.readReadiness()).missing)
            assertEquals(FreezeFrame(null, emptyList()), client.readFreezeFrame())
        }
        assertEquals(listOf("7E8"), client.ecusWithFaultCodes)
        client.clearTroubleCodes()

        // It counts none, and doesn't answer 03 or refuses it.
        for (gearbox in listOf(emptyList(), listOf("7E9 03 7F 03 11"), listOf("7E9 03 7F 03 22"))) {
            val codes = car(noCodesCounted, "03" to listOf("7E8 02 43 00") + gearbox, "07" to listOf("7E8 02 47 00")).readTroubleCodes()
            assertEquals(emptyList(), codes.missing, "$gearbox")
        }
    }

    /** One that counts no codes and never lists any needn't confirm a clear, once that is known. */
    @Test
    fun aClearDoesNotNeedAnEcuThatNeverListsCodes() = runTest {
        val client = car(noCodesCounted, "03" to listOf("7E8 02 43 00"), "07" to listOf("7E8 02 47 00"), "04" to listOf("7E8 01 44"))
        assertFailsWith<IncompleteClearException> { client.clearTroubleCodes() }
        client.readTroubleCodes()
        client.clearTroubleCodes()
        assertEquals(listOf("7E8"), client.ecusWithFaultCodes)
    }

    @Test
    fun pendingAndPermanentCodesTheEngineRefuses() = runTest {
        val gearboxOnly = arrayOf(noCodesCounted, noStored, "0A" to listOf("7E8 03 7F 0A 11", "7E9 02 4A 00"))
        val codes = car(*gearboxOnly, "07" to listOf("7E8 03 7F 07 22", "7E9 02 47 00")).readTroubleCodes()
        assertFalse(codes.pendingKnown)
        assertNull(codes.permanent)
        // Not having permanent codes is usual.
        assertEquals(listOf(MissingAnswer("7E8", 0x07, Reason.Refused, 0x22)), codes.missing)
    }

    @Test
    fun permanentCodesThatShouldBeThereAreMissing() = runTest {
        val rest = arrayOf(noCodesCounted, noStored, noPending)
        for ((lines, reason) in listOf(listOf("CAN ERROR") to Reason.Damaged, listOf("7E8 03 7F 0A 22", "7E9 02 4A 00") to Reason.Refused)) {
            val codes = car(*rest, "0A" to lines).readTroubleCodes()
            assertNull(codes.permanent)
            assertEquals(reason, codes.missing.single().reason)
        }
        assertEquals(emptyList(), car(*rest).readTroubleCodes().missing, "an older car stays silent")
        // It answered before.
        val client = car(*rest, first = mapOf("0A" to listOf(noPermanent.second)))
        assertEquals(emptyList(), client.readTroubleCodes().permanent)
        val later = client.readTroubleCodes()
        assertNull(later.permanent)
        assertEquals(listOf("7E8", "7E9"), later.missing.map { it.ecu })
    }

    @Test
    fun theLightAndTheSelfTestsOfASilentEngineAreMissing() = runTest {
        for ((engine, reason) in listOf(emptyList<String>() to Reason.NoAnswer, listOf("7E8 03 7F 01 22") to Reason.Refused, listOf("7E8 03 41 01 00") to Reason.Damaged)) {
            val readiness = assertNotNull(car("0101" to engine + "7E9 06 41 01 00 04 00 00").readReadiness())
            assertEquals(listOf("7E8" to reason), readiness.missing.map { it.ecu to it.reason })
            assertFalse(readiness.allComplete)
        }
        val healed = car(threeCodesInTheEngine, first = mapOf("0101" to listOf(listOf("7E9 06 41 01 00 04 00 00"))))
        assertEquals(3, assertNotNull(healed.readReadiness()).storedCodeCount)
    }

    /** The gearbox's distance since a clear must not vouch for the engine's. */
    @Test
    fun warmUpsAndDistanceAreTheEnginesOrNothing() = runTest {
        val ranges = arrayOf(
            "0120" to listOf("7E8 06 41 20 00 01 80 00", "7E9 06 41 20 00 01 80 00"),
            "0130" to listOf("7E9 03 41 30 C8"),
            "0131" to listOf("7E9 04 41 31 13 88", "7E8 04 41 31 00 02"),
        )
        val readiness = assertNotNull(car(noCodesCounted, *ranges, ecus = both.map { it.dropLast(1) + "1" }).readReadiness())
        assertNull(readiness.warmUpsSinceClear)
        assertEquals(2, readiness.kmSinceClear)
    }

    @Test
    fun aLiveValueIsNotAnotherEcus() = runTest {
        val client = car("010C" to listOf("7E9 04 41 0C 0C 00"), "010C04" to listOf("7E9 04 41 0C 0C 00", "7E8 03 41 04 80"))
        assertFailsWith<NoDataException> { client.readPid(0x0C) }
        assertEquals(setOf(0x04), client.readPids(listOf(0x0C, 0x04)).keys)
    }

    @Test
    fun theEnginesFreezeFrameIsMissing() = runTest {
        val gearboxHasNone = listOf("7E9 05 42 02 00 00 00")
        for ((lines, missing) in listOf(
            gearboxHasNone to MissingAnswer("7E8", 0x02, Reason.NoAnswer),
            gearboxHasNone + "7E8 03 7F 02 22" to MissingAnswer("7E8", 0x02, Reason.Refused, 0x22),
            gearboxHasNone + "7E8 03 42 02 00" to MissingAnswer("7E8", 0x02, Reason.Damaged),
            listOf("CAN ERROR") to MissingAnswer("", 0x02, Reason.Damaged),
        )) {
            assertEquals(FreezeFrame(null, emptyList(), listOf(missing)), car("020200" to lines).readFreezeFrame(), "$lines")
        }
        assertNull(car().readFreezeFrame(), "a car without mode 02")
        assertNull(car("020200" to listOf("7E8 03 7F 02 11")).readFreezeFrame())

        // The gearbox's is shown, but the engine's would come first.
        val frame = assertNotNull(car("020200" to listOf("7E9 05 42 02 00 07 30")).readFreezeFrame())
        assertEquals("P0730" to listOf("7E8"), frame.dtc to frame.missing.map { it.ecu })
    }

    /** The gearbox needn't have mode 02, unless it counts a stored code. */
    @Test
    fun aFrameThatAnotherEcuShouldHaveIsMissing() = runTest {
        val engineHasNone = "020200" to listOf("7E8 05 42 02 00 00 00")
        assertEquals(FreezeFrame(null, emptyList()), car(engineHasNone, noCodesCounted).readFreezeFrame())
        val codeInTheGearbox = "0101" to listOf("7E8 06 41 01 00 07 65 04", "7E9 06 41 01 01 00 00 00")
        assertEquals(listOf("7E9"), assertNotNull(car(engineHasNone, codeInTheGearbox).readFreezeFrame()).missing.map { it.ecu })
    }

    @Test
    fun aClearOnlySomeEcusConfirmedIsIncomplete() = runTest {
        for ((lines, reason) in listOf(
            listOf("7E8 01 44", "7E9 03 7F 04 22") to Reason.Refused,
            listOf("7E8 01 44") to Reason.NoAnswer,
            listOf("7E8 01 44", "7E9 01 <RX ERROR") to Reason.Damaged,
        )) {
            val client = car("04" to lines)
            val error = assertFailsWith<IncompleteClearException>("$lines") { client.clearTroubleCodes() }
            assertEquals(listOf("7E8"), error.cleared)
            assertEquals(listOf("7E9" to reason), error.missing.map { it.ecu to it.reason })
            assertEquals(1, sent("04"), "a clear is never repeated")
        }
        car("04" to listOf("7E8 01 44", "7E9 01 44")).clearTroubleCodes()
        car("04" to listOf("7E8 01 44", "7E9 01 44", "BUFFER FULL")).clearTroubleCodes()
    }

    /** The engine refused, but the gearbox may have done it. */
    @Test
    fun aRefusalDoesNotStandForALostAnswer() = runTest {
        val client = car("04" to listOf("7E8 03 7F 04 22"))
        assertEquals(emptyList(), assertFailsWith<IncompleteClearException> { client.clearTroubleCodes() }.cleared)

        val refused = car("04" to listOf("7E8 03 7F 04 22", "7E9 03 7F 04 22"))
        assertFailsWith<NegativeResponseException> { refused.clearTroubleCodes() }
        assertFailsWith<NoDataException> { car().clearTroubleCodes() }
    }

    @Test
    fun onKLineSilenceIsFineIfTheEcuCountsNoCodes() = runTest {
        val engineCodes = "03" to listOf("87 F1 10 43 03 01 00 00 00 00 CF")
        fun status(gearbox: Int) = "0101" to listOf("86 F1 10 41 01 81 07 65 04 00", "86 F1 18 41 01 0$gearbox 00 00 00 00")

        val fine = car(status(0), engineCodes, ecus = kLineEcus, protocol = "5").readTroubleCodes()
        assertEquals(TroubleCodes(listOf("P0301"), emptyList(), null), fine)

        val lost = car(status(1), engineCodes, ecus = kLineEcus, protocol = "5").readTroubleCodes()
        assertEquals(listOf(MissingAnswer("18", 0x03, Reason.NoAnswer)), lost.missing)
    }

    /** Three codes fit in a K-line frame; the second one is damaged, or never shows. */
    @Test
    fun aKLineFrameThatGotLostIsNoticed() = runTest {
        val status = "0101" to listOf("86 F1 10 41 01 84 07 65 04 00")
        val firstFrame = "87 F1 10 43 03 01 01 71 04 20 AA"
        for ((second, reason) in listOf(listOf("87 F1 10 43 01 33 00 00 00 00 BB <DATA ERROR") to Reason.Damaged, emptyList<String>() to Reason.CodesNotListed)) {
            val codes = car(status, "03" to listOf(firstFrame) + second, ecus = kLineEcus.take(1), protocol = "5").readTroubleCodes()
            assertEquals(listOf("P0301", "P0171", "P0420"), codes.stored)
            assertEquals(listOf(MissingAnswer("10", 0x03, reason)), codes.missing)
        }
    }

    @Test
    fun on29BitCanToo() = runTest {
        val client = car(
            "0101" to listOf("18 DA F1 10 06 41 01 81 07 65 04", "18 DA F1 18 06 41 01 00 00 00 00"),
            "03" to listOf("18 DA F1 18 02 43 00"),
            "07" to listOf("18 DA F1 10 02 47 00", "18 DA F1 18 02 47 00"),
            "04" to listOf("18 DA F1 18 01 44"),
            ecus = listOf("18 DA F1 10 06 41 00 BE 3E B8 10", "18 DA F1 18 06 41 00 98 18 00 00"),
            protocol = "7",
        )
        assertEquals(listOf(MissingAnswer("18DAF110", 0x03, Reason.NoAnswer)), client.readTroubleCodes().missing)
        assertEquals(listOf("18DAF110"), assertFailsWith<IncompleteClearException> { client.clearTroubleCodes() }.missing.map { it.ecu })
    }

    /** An adapter that can't show who answers: the number of answers and of codes still tell. */
    @Test
    fun withoutHeadersAMissingAnswerIsNoticedToo() = runTest {
        val ecus = listOf("41 00 BE 3E B8 10", "41 00 98 18 00 00")
        val codeSomewhere = "0101" to listOf("41 01 81 07 65 04", "41 01 00 00 00 00")
        val rest = arrayOf("07" to listOf("47 00", "47 00"), "0A" to listOf("4A 00", "4A 00"), "04" to listOf("44"))

        val client = car(codeSomewhere, "03" to listOf("43 00"), *rest, ecus = ecus, headers = false)
        assertEquals(listOf(MissingAnswer("", 0x03, Reason.NoAnswer)), client.readTroubleCodes().missing)
        assertFailsWith<IncompleteClearException> { client.clearTroubleCodes() }
        assertTrue(client.ecusWithFaultCodes.isEmpty())

        val whole = car(codeSomewhere, "03" to listOf("43 01 03 01", "43 00"), *rest, ecus = ecus, headers = false)
        assertEquals(TroubleCodes(listOf("P0301"), emptyList(), emptyList()), whole.readTroubleCodes())

        val status = car("0101" to listOf("41 01 00 00 00 00"), ecus = ecus, headers = false).readReadiness()
        assertEquals(listOf(MissingAnswer("", 0x01, Reason.NoAnswer)), assertNotNull(status).missing)
    }

    /** The gearbox's list of detailed tests doesn't stand for the engine's. */
    @Test
    fun theEnginesDetailedTestsAreUnread() = runTest {
        val gearbox = arrayOf("0600" to listOf("7E9 06 46 00 80 00 00 00"), "0601" to listOf("7E9 10 0A 46 01 80 01 00 05", "7E9 21 00 00 00 0A 00 00 00"))
        assertEquals(listOf(0x00), assertNotNull(car(*gearbox).readMonitorTests()).unread)

        val healed = car(*gearbox, first = mapOf("0600" to listOf(gearbox[0].second, gearbox[0].second + "7E8 06 46 00 80 00 00 00")))
        assertEquals(listOf(0x01), assertNotNull(healed.readMonitorTests()).unread) // the engine lists 01, but doesn't answer it
    }

    /** For callers that don't know [TroubleCodes.missing] yet. */
    @Test
    fun aCopyKeepsWhatIsMissing() {
        val missing = listOf(MissingAnswer("7E8", 0x03, Reason.NoAnswer))
        val codes = TroubleCodes(emptyList(), emptyList(), null, pendingKnown = true, missing = missing)
        assertEquals(missing, codes.copy(stored = listOf("P0301")).missing)
        assertFalse(codes == TroubleCodes(emptyList(), emptyList(), null))
    }
}
