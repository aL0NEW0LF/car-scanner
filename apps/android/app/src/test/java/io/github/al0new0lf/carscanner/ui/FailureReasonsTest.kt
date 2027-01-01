package io.github.al0new0lf.carscanner.ui

import io.github.al0new0lf.carscanner.R
import io.github.al0new0lf.carscanner.obd.AdapterLink
import io.github.al0new0lf.obd.AdapterErrorException
import io.github.al0new0lf.obd.EcuNotRespondingException
import io.github.al0new0lf.obd.LongReplyException
import io.github.al0new0lf.obd.ModuleAddress
import io.github.al0new0lf.obd.ModuleScanReport
import io.github.al0new0lf.obd.ModuleScanResult
import io.github.al0new0lf.obd.NegativeResponseException
import io.github.al0new0lf.obd.NoDataException
import io.github.al0new0lf.obd.ObdClient
import io.github.al0new0lf.obd.ObdException
import io.github.al0new0lf.obd.ObdOptions
import io.github.al0new0lf.obd.ObdProtocol
import io.github.al0new0lf.obd.ObdTimeoutException
import io.github.al0new0lf.obd.ProtocolAttempt
import io.github.al0new0lf.obd.UnansweredModule
import io.github.al0new0lf.obd.UnsupportedAddressException
import io.github.al0new0lf.obd.simulator.DemoScenario
import io.github.al0new0lf.obd.simulator.SimulatedElm327
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.currentTime
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test

class FailureReasonsTest {

    private val can = ObdProtocol.ISO_15765_4_CAN_11_500
    private val noData = NoDataException("0100")
    private val timeout = ObdTimeoutException("0100")
    private val busError = AdapterErrorException("0100", "BUS INIT: ...ERROR")

    private fun notReached(vararg attempts: Pair<ObdProtocol, ObdException>) =
        EcuNotRespondingException(attempts.map { (protocol, error) -> ProtocolAttempt(protocol, error) })

    private fun unanswered(request: Int, vararg errors: ObdException) =
        UnansweredModule(ModuleAddress(request, request + 8), errors.toList())

    @OptIn(ExperimentalCoroutinesApi::class)
    @Test
    fun aCarWithTheIgnitionOffIsJustSilent() = runTest {
        val link = AdapterLink(ObdOptions(), timeSource = testScheduler.timeSource) {
            SimulatedElm327(DemoScenario.IGNITION_OFF, clock = { currentTime })
        }
        try {
            link.connect { }
            fail("Connected with the ignition off")
        } catch (e: EcuNotRespondingException) {
            assertEquals(uiText(R.string.msg_connect_car_silent), carNotReachedMessage(e))
            assertEquals(uiText(R.string.msg_reason_car_silent), carNotReachedReason(e))
        } finally {
            link.close()
        }
    }

    @Test
    fun withoutDetailsTheCarIsSilent() {
        assertEquals(uiText(R.string.msg_connect_car_silent), carNotReachedMessage(notReached()))
        assertEquals(uiText(R.string.msg_reason_car_silent), carNotReachedReason(notReached()))
    }

    @Test
    fun anAdapterThatNeverFinishesIsNotBlamedOnTheCar() {
        val e = notReached(can to timeout, can to timeout, ObdProtocol.AUTO to timeout)
        assertEquals(uiText(R.string.msg_connect_adapter_unfinished), carNotReachedMessage(e))
        assertEquals("the adapter didn't finish its reply", carNotReachedReason(e).inEnglish())
    }

    /** The reply of an adapter that calls itself ELM327 v2.1, to the request for a SIMOS11.1's fault codes. */
    @Test
    fun anAnswerThatWasOnlyAnnouncedIsNotGarbage() {
        val lost = AdapterErrorException("1902AF", "7E8037F1978AAAAAAAA")
        assertEquals("the car asked for more time, but its answer never came", failureReason(lost).inEnglish())
        assertTrue(AdapterErrorException("1902AF", "7E8 03 7F 19 78 / 7E8 03 7F 19 78").answerNeverCame)
        // Something else went wrong as well, or it was about another request.
        assertFalse(AdapterErrorException("1902AF", "7E8037F1978AAAAAAAA / CAN ERROR").answerNeverCame)
        assertFalse(AdapterErrorException("22F187", "7E8037F1978AAAAAAAA").answerNeverCame)
        assertFalse(ObdTimeoutException("1902AF").answerNeverCame)
    }

    @Test
    fun onlyANegativeResponseIsTheCarRefusing() {
        fun message(e: ObdException) = requestFailedMessage(e, R.string.msg_car_refused_the_request).inEnglish()

        assertEquals(
            "The car refused the request: conditions not correct (service 03, code 22)",
            message(NegativeResponseException(0x03, 0x22)),
        )
        assertEquals("A request to the car failed: the adapter didn't finish its reply", message(ObdTimeoutException("03")))
        assertEquals(
            "The car can't be reached: the adapter replied \"CAN ERROR\". The ignition is probably off: turn it ON " +
                "(or start the engine) and retry.",
            message(AdapterErrorException("03", "CAN ERROR")),
        )
    }

    @Test
    fun onlyAnUnknownCommandIsTheAdapterRefusing() {
        fun message(e: ObdException) = moduleRequestFailedMessage(e, R.string.msg_check_adapter_refused_module_command).inEnglish()

        assertEquals(
            "The adapter refused a command needed to address a single module (ATCRA7E8: ?).",
            message(AdapterErrorException("ATCRA7E8", "?")),
        )
        assertEquals("A request to the car failed: the adapter didn't finish its reply", message(ObdTimeoutException("ATSH7E0")))
        assertEquals(
            "A request to the car failed: the adapter replied \"STOPPED\"",
            message(AdapterErrorException("ATSH7E0", "STOPPED")),
        )
        assertEquals(
            "The car can't be reached: the adapter replied \"CAN ERROR\". The ignition is probably off: turn it ON " +
                "(or start the engine) and retry.",
            message(AdapterErrorException("22F190", "CAN ERROR")),
        )
        // Not a command to address a module, but the request itself.
        assertEquals("A request to the car failed: the adapter replied \"?\"", message(AdapterErrorException("22F190", "?")))
    }

    @Test
    fun aCanErrorIsShownUnlessTheSearchHeardNothingEither() {
        val canError = AdapterErrorException("0100", "CAN ERROR")
        val asleep = notReached(can to canError, ObdProtocol.AUTO to AdapterErrorException("0100", "UNABLE TO CONNECT"))
        assertEquals(uiText(R.string.msg_connect_car_silent), carNotReachedMessage(asleep))

        val broken = notReached(can to canError, ObdProtocol.AUTO to canError)
        assertEquals("the adapter replied \"CAN ERROR\"", carNotReachedReason(broken).inEnglish())
    }

    @Test
    fun differentFailuresAreListedOncePerProtocol() {
        val e = notReached(can to noData, can to noData, ObdProtocol.AUTO to busError)
        assertEquals(
            "The adapter works, but it couldn't reach the car. Turn the ignition ON (or start the engine) and retry. " +
                "What was tried: ISO 15765-4 CAN (11 bit, 500 kbps): no answer; " +
                "automatic search: the adapter replied \"BUS INIT: ...ERROR\".",
            carNotReachedMessage(e).inEnglish(),
        )
        assertEquals("the adapter replied \"BUS INIT: ...ERROR\"", carNotReachedReason(e).inEnglish())
    }

    @Test
    fun theAdaptersWordsStayAsTheyAreInEveryLanguage() {
        val odd = AdapterErrorException("0100", "unexpected reply: 7F 01 12")
        assertEquals("the adapter replied \"7F 01 12\"", failureReason(odd).inEnglish())
        assertEquals("l’adaptateur a répondu «\u00A07F 01 12\u00A0»", failureReason(odd).resolve(XmlStrings("fr")))
        assertEquals("ردّ المحوّل بـ «7F 01 12»", failureReason(odd).resolve(XmlStrings("ar")))
    }

    @Test
    fun theLibrarysWordsAreTranslated() {
        val empty = AdapterErrorException("0100", "(empty reply)")
        assertEquals("the adapter sent an empty reply", failureReason(empty).inEnglish())
        assertEquals("l’adaptateur a envoyé une réponse vide", failureReason(empty).resolve(XmlStrings("fr")))

        val refused = NegativeResponseException(0x04, 0x22)
        assertEquals("conditions non remplies (service 04, code 22)", failureReason(refused).resolve(XmlStrings("fr")))
        assertEquals("الشروط غير مستوفاة (الخدمة 04، الرمز 22)", failureReason(refused).resolve(XmlStrings("ar")))
        assertEquals("unknown reason (service 22, code 9F)", failureReason(NegativeResponseException(0x22, 0x9F)).inEnglish())
    }

    /** A code that the library learns to describe needs a translation here. */
    @Test
    fun everyRefusalTheLibraryDescribesIsTranslated() {
        val unknown = NegativeResponseException(0x22, 0x00).message!!.substringAfter(": ").substringBefore(" (")
        for (code in 0x01..0xFF) {
            val described = unknown !in NegativeResponseException(0x22, code).message!!
            val translated = "unknown reason" !in failureReason(NegativeResponseException(0x22, code)).inEnglish()
            assertEquals("code %02X".format(code), described, translated)
        }
    }

    @Test
    fun aFailedConsoleCommandDoesNotBlameTheCar() {
        assertEquals("The command failed: the adapter didn't finish its reply", consoleFailedMessage(ObdTimeoutException("ATRV")).inEnglish())
        assertEquals(
            "The car refused the request: request out of range (service 22, code 31)",
            consoleFailedMessage(NegativeResponseException(0x22, 0x31)).inEnglish(),
        )
    }

    /** Matches the library's own texts: if one changes there, it would silently show in English. */
    @Test
    fun commandsTheLibraryDoesNotSendAreExplainedInTheUsersLanguage() = runTest {
        val client = ObdClient(SimulatedElm327(DemoScenario.IBIZA_RUNNING), ObdOptions(allowWrites = true))
        suspend fun notSent(command: String): UiText = try {
            client.sendRaw(command)
            error("$command was sent")
        } catch (e: IllegalArgumentException) {
            commandNotSentText(e.message!!)
        }
        assertEquals(uiText(R.string.msg_console_changes_settings, "ATZ"), notSent("ATZ"))
        assertEquals(uiText(R.string.msg_console_hides_writes, "ATCAF0"), notSent("ATCAF0"))
        assertEquals(uiText(R.string.msg_console_not_ascii), notSent("01É0"))
    }

    @Test
    fun addressesAreGroupedByReason() {
        val groups = groupByReason(
            listOf(
                unanswered(0x7E1, noData, noData),
                unanswered(0x7E2, timeout, noData),
                unanswered(0x7E3, noData, noData),
            ),
        )
        assertEquals(listOf("no answer", "the adapter didn't finish its reply, no answer"), groups.map { it.reason.inEnglish() })
        assertEquals(listOf(listOf("7E1/7E9", "7E3/7EB"), listOf("7E2/7EA")), groups.map { g -> g.addresses.map(::formatModuleAddress) })
    }

    /** It answered when the app connected: unplugging the adapter doesn't wake it. */
    @Test
    fun anIgnitionSwitchedOffLaterIsNotBlamedOnTheAdapter() {
        val canError = AdapterErrorException("3E00", "CAN ERROR")
        val asleep = List(3) { unanswered(0x7E0 + it, canError, canError) }
        assertEquals(
            "The addresses couldn't be checked: the adapter replied \"CAN ERROR\". The ignition is probably off: turn it ON and " +
                "scan again. If it is on, disconnect, unplug the adapter, plug it back in and scan again.",
            moduleScanMessage(ModuleScanReport(emptyList(), asleep))!!.inEnglish(),
        )
        for (reply in listOf("BUS INIT: ...ERROR", "BUS INIT: ERROR", "UNABLE TO CONNECT", "CAN ERROR")) {
            assertTrue(reply, AdapterErrorException("03", reply).carMayBeAsleep)
        }
        for (reply in listOf("STOPPED", "BUFFER FULL", "BUS INIT: OK", "?", "DATA ERROR")) {
            assertFalse(reply, AdapterErrorException("03", reply).carMayBeAsleep)
        }
    }

    @Test
    fun aScanTheAdapterSpoiledDoesNotSayThatNoModuleAnswered() {
        val spoiled = listOf(unanswered(0x7E0, timeout, busError), unanswered(0x7E1, timeout, timeout))
        assertEquals(uiText(R.string.msg_modules_not_checked), moduleScanMessage(ModuleScanReport(emptyList(), spoiled)))

        val oneSilent = spoiled + unanswered(0x7E2, timeout, noData)
        assertEquals(uiText(R.string.msg_modules_none_answered), moduleScanMessage(ModuleScanReport(emptyList(), oneSilent)))

        val engine = ModuleScanResult(ModuleAddress.ENGINE, identification = null, faultCodes = null)
        assertNull(moduleScanMessage(ModuleScanReport(listOf(engine), spoiled)))

        assertEquals(
            "Not checked, because they are for cars with another kind of data bus: 18DA28F1/18DAF128, 18DA18F1/18DAF118",
            moduleScanMessage(
                ModuleScanReport(listOf(engine), spoiled),
                forAnotherBus = listOf(ModuleAddress.normalFixed(0x28), ModuleAddress.normalFixed(0x18)),
            )?.inEnglish(),
        )
    }

    @Test
    fun anAdapterThatCannotUseAnAddressSaysSo() {
        val unsupported = UnsupportedAddressException(ModuleAddress(0x6F1, 0x612, 0x12), "ATCEA12", "?")
        assertEquals("the adapter doesn't know the command ATCEA12, needed for this kind of address", failureReason(unsupported).inEnglish())
        assertEquals("only the start of a long reply arrived", failureReason(LongReplyException("22F187", "607F1100E62F1875349")).inEnglish())

        val report = ModuleScanReport(emptyList(), listOf(UnansweredModule(unsupported.address, listOf(unsupported))))
        assertEquals("nobody was asked", uiText(R.string.msg_modules_not_checked), moduleScanMessage(report))
    }

    @Test
    fun aScanWithoutAnyAddressSaysWhy() {
        assertEquals(uiText(R.string.msg_module_scan_needs_can), nothingToScanMessage { false })
        assertEquals(uiText(R.string.addressing_no_addresses), nothingToScanMessage { it.request > 0x7FF })
    }
}
