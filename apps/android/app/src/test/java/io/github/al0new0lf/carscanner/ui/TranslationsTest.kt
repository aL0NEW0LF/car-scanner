package io.github.al0new0lf.carscanner.ui

import io.github.al0new0lf.carscanner.R
import io.github.al0new0lf.carscanner.obd.AdapterLink
import io.github.al0new0lf.obd.DtcDescriptions
import io.github.al0new0lf.obd.ObdOptions
import io.github.al0new0lf.obd.Pids
import io.github.al0new0lf.obd.Readiness
import io.github.al0new0lf.obd.simulator.DemoScenario
import io.github.al0new0lf.obd.simulator.SimulatedElm327
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.IOException

class TranslationsTest {

    private val english = XmlResources("values")
    private val translations = listOf("fr", "ar").map { XmlResources("values-$it") }

    private val placeholder = Regex("""%(?:(\d+)\$)?([-#+ 0,(]*\d*(?:\.\d+)?[a-zA-Z%])""")

    /** The argument numbers a text uses, e.g. {1, 2}; fails on anything but %n$s and %%. */
    private fun arguments(text: String, where: String): Set<Int> = placeholder.findAll(text).mapNotNull { match ->
        val (position, conversion) = match.destructured
        if (conversion == "%") return@mapNotNull null
        // %d and %f would format numbers for the language (Arabic-Indic digits, decimal commas).
        assertTrue("$where: \"${match.value}\" must be %n\$s (positional, as text)", position.isNotEmpty() && conversion == "s")
        position.toInt()
    }.toSet()

    @Test
    fun everyLanguageHasTheSameTexts() {
        val strings = english.strings.keys - english.untranslatable
        for (language in translations) {
            assertEquals("strings in ${language.folder}", strings.sorted(), language.strings.keys.sorted())
            assertEquals("plurals in ${language.folder}", english.plurals.keys.sorted(), language.plurals.keys.sorted())
        }
    }

    @Test
    fun placeholdersMatchAcrossLanguages() {
        for ((name, text) in english.strings) {
            val expected = arguments(text, "values/$name")
            for (language in translations) {
                val translated = language.strings[name] ?: continue
                assertEquals("${language.folder}/$name", expected, arguments(translated, "${language.folder}/$name"))
            }
        }
        for ((name, forms) in english.plurals) {
            val expected = forms.entries.flatMap { (q, text) -> arguments(text, "values/$name[$q]") }.toSet()
            for (language in listOf(english) + translations) {
                val used = language.plurals.getValue(name).map { (q, text) ->
                    val args = arguments(text, "${language.folder}/$name[$q]")
                    // A form may leave the number out ("one value"), but never use an argument English doesn't have.
                    assertTrue("${language.folder}/$name[$q] uses $args, English has $expected", expected.containsAll(args))
                    args
                }
                assertEquals("${language.folder}/$name uses its arguments", expected, used.flatten().toSet())
            }
        }
    }

    @Test
    fun pluralsHaveEveryFormTheLanguageNeeds() {
        val needed = mapOf(
            "values" to setOf("one", "other"),
            "values-fr" to setOf("one", "many", "other"),
            "values-ar" to setOf("zero", "one", "two", "few", "many", "other"),
        )
        for (language in listOf(english) + translations) {
            for ((name, forms) in language.plurals) {
                assertEquals("${language.folder}/$name", needed.getValue(language.folder), forms.keys)
            }
        }
    }

    @Test
    fun textsAreNotLeftEmpty() {
        for (language in listOf(english) + translations) {
            for ((name, text) in language.strings) assertTrue("${language.folder}/$name is empty", text.isNotBlank())
            for ((name, forms) in language.plurals) {
                forms.forEach { (q, text) -> assertTrue("${language.folder}/$name[$q] is empty", text.isNotBlank()) }
            }
        }
    }

    /** A new monitor name in the OBD library would otherwise show in English in every language. */
    @Test
    fun everyReadinessMonitorOfTheLibraryIsTranslated() {
        val spark = Readiness.parse(listOf(0x00, 0x07, 0xFF, 0x00))
        val compression = Readiness.parse(listOf(0x00, 0x0F, 0xFF, 0x00))
        val names = (spark.monitors + compression.monitors).map { it.name }.toSet()
        assertTrue(names.size > 10)
        for (name in names) assertTrue("\"$name\" isn't translated", monitorLabel(name) !is UiText.Raw)
        assertEquals("Catalyst", monitorLabel("Catalyst").inEnglish())
    }

    @Test
    fun everyCodeSystemOfTheLibraryIsTranslated() {
        val digits = "0123456789ABCDEF"
        val codes = "PCBUX".flatMap { letter -> "0123".flatMap { first -> digits.map { "$letter$first${it}00" } } } + "P1"
        val systems = codes.map { DtcDescriptions.describe(it).system }.toSet()
        assertTrue(systems.size > 14)
        for (system in systems) {
            assertTrue("\"$system\" isn't translated", codeSystemLabel(system) !is UiText.Raw)
            assertEquals(system, codeSystemLabel(system).inEnglish())
        }
    }

    /** A freeze frame can hold any value that the library decodes. */
    @Test
    fun everyValueOfAFreezeFrameIsTranslated() {
        for (spec in Pids.all) assertTrue("\"${spec.name}\" isn't translated", pidLabel(spec.pid, spec.name) !is UiText.Raw)
        assertEquals("Régime moteur", pidLabel(0x0C, "Engine speed").resolve(XmlStrings("fr")))
        for (status in listOf(0x00, 0x01, 0x02, 0x04, 0x08, 0x10)) {
            val text = Pids.fuelSystemStatus(status)
            assertTrue("\"$text\" isn't translated", stateText(text) !is UiText.Raw)
            assertEquals(text, stateText(text).inEnglish())
        }
    }

    @Test
    fun whyABluetoothLeAdapterCantBeUsed() {
        assertEquals("erreur Bluetooth 133", bleFailureReason("Service discovery failed (status 133)").resolve(XmlStrings("fr")))
        assertEquals(
            "it doesn't look like an ELM327 adapter",
            bleFailureReason("This Bluetooth LE device doesn't look like an ELM327 adapter (no serial service)").inEnglish(),
        )
        assertEquals(
            "it has to be paired with the phone first",
            bleFailureReason("The adapter has to be paired with the phone first (status 5)").inEnglish(),
        )
        assertEquals("the adapter can't be reached", bleFailureReason("Couldn't start service discovery").inEnglish())
        assertEquals("le Bluetooth est désactivé", bleScanFailureReason(IOException("Bluetooth is off")).resolve(XmlStrings("fr")))
        assertEquals("erreur Bluetooth 2", bleScanFailureReason(IOException("Bluetooth LE scan failed (error 2)")).resolve(XmlStrings("fr")))
    }

    /** Same for the steps the library reports while connecting. */
    @Test
    fun everyConnectionStepOfTheLibraryIsTranslated() {
        val steps = mutableListOf<String>()
        val link = AdapterLink(ObdOptions()) { SimulatedElm327(DemoScenario.IBIZA_RUNNING) }
        runBlocking { link.connect { steps += it } }
        link.close()
        assertTrue(steps.size >= 4)
        for (step in steps) assertTrue("\"$step\" isn't translated", connectStepText(step) !is UiText.Raw)
        assertEquals("Contacting the car (CAN 11/500)…", connectStepText("Contacting the car (CAN 11/500)…").inEnglish())
    }

    @Test
    fun argumentsKeepTheirDigitsInEveryLanguage() {
        val arabic = XmlStrings("ar")
        assertEquals("إعادة المحاولة بعد 12 ث…", uiText(R.string.msg_reconnect_waiting, 12).resolve(arabic))
        assertEquals("قيمتان", uiPlural(R.plurals.msg_car_data_values, 2).resolve(arabic))
        assertEquals("15 قيمة", uiPlural(R.plurals.msg_car_data_values, 15).resolve(arabic))
    }
}
