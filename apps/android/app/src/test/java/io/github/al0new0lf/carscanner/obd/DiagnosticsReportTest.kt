package io.github.al0new0lf.carscanner.obd

import io.github.al0new0lf.obd.AdapterCapability
import io.github.al0new0lf.obd.AdapterFamily
import io.github.al0new0lf.obd.AdapterIdentity
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.IOException
import java.net.URI
import java.net.URLDecoder
import java.time.LocalDate

class DiagnosticsReportTest {

    private val info = SessionLogInfo(
        appVersion = "1.0",
        phone = "samsung SM-G990B",
        android = "16",
        adapter = "OBDII",
        link = "Bluetooth Classic",
        date = LocalDate.of(2026, 12, 18),
    )

    private val failed = SessionOutcome.Failed(
        problem = "Couldn't connect to OBDII. Check that it is plugged in.",
        error = "IOException: read failed, socket might closed or timeout, read ret: -1",
    )

    /** The query of [url], decoded, as GitHub will read it. */
    private fun queryOf(url: String): Map<String, String> =
        URI(url).rawQuery.split('&').associate { field ->
            val (key, value) = field.split('=', limit = 2)
            key to URLDecoder.decode(value, Charsets.UTF_8)
        }

    @Test
    fun issueUrlPrefillsTheAdapterReportForm() {
        val report = DiagnosticsReport(info, SessionOutcome.Connected("ELM327 v2.1", "ISO 15765-4 (CAN 11/500)"), hasLog = true)

        val query = queryOf(report.issueUrl())

        assertEquals("adapter_report.yml", query["template"])
        assertEquals("Adapter report: OBDII, connected", query["title"])
        assertEquals("OBDII (Bluetooth Classic)", query["adapter"])
        assertEquals("ISO 15765-4 (CAN 11/500)", query["protocol"])
        assertEquals("samsung SM-G990B, Android 16", query["phone"])
        assertEquals("Car Scanner 1.0", query["version"])
        assertTrue(query.getValue("notes").contains("Adapter reports: ELM327 v2.1"))
    }

    @Test
    fun issueUrlEncodesSpacesAndSymbolsUnambiguously() {
        val url = DiagnosticsReport(info.copy(adapter = "V-LINK & co+"), failed, hasLog = false).issueUrl()

        assertFalse("a '+' could be read as a space", url.substringAfter('?').contains('+'))
        assertFalse(url.contains(' '))
        assertEquals("V-LINK & co+ (Bluetooth Classic)", queryOf(url)["adapter"])
    }

    @Test
    fun failedConnectionReportsProblemAndError() {
        val report = DiagnosticsReport(info, failed, hasLog = false)

        assertEquals("Doesn't connect", report.result)
        assertEquals("Adapter report: OBDII, doesn't connect", report.subject)
        val text = report.text()
        assertTrue(text.contains("Problem: ${failed.problem}"))
        assertTrue(text.contains("Error: ${failed.error}"))
        assertTrue(text.contains("No session log"))
        assertTrue(text.contains(ADAPTER_REPORT_FORM))
        assertFalse("no protocol is known", queryOf(report.issueUrl()).containsKey("protocol"))
    }

    @Test
    fun cancelledConnectionIsNotReportedAsFailed() {
        val text = DiagnosticsReport(info, SessionOutcome.Unfinished, hasLog = false).text()

        assertTrue(text.contains("Result: Didn't finish connecting"))
        assertTrue(text.contains("the link to the adapter wasn't opened"))
    }

    @Test
    fun lostConnectionIsNotReportedAsWorking() {
        val lost = DiagnosticsReport(info, SessionOutcome.Connected("ELM327 v1.5", "AUTO, ISO 9141-2", lost = true), hasLog = true)

        assertEquals("Connected, then lost the connection", lost.result)
        assertTrue(lost.text().contains("attached session log"))
    }

    @Test
    fun adapterTypeAndCapabilitiesAreReported() {
        val capabilities = mapOf(AdapterCapability.EXTENDED_ADDRESSING to true, AdapterCapability.CUSTOM_FLOW_CONTROL to false)
        val stn = AdapterIdentity(AdapterFamily.STN, "STN2232 v5.10.3", "OBDLink MX+ r3.2.1", capabilities)
        val connected = SessionOutcome.Connected("ELM327 v1.4b", "ISO 15765-4 (CAN 11/500)", identity = stn)

        val notes = queryOf(DiagnosticsReport(info, connected, hasLog = true).issueUrl()).getValue("notes")

        assertTrue(notes, notes.contains("Adapter type: STN chip (STN2232 v5.10.3)\nAdapter calls itself: OBDLink MX+ r3.2.1\n"))
        assertTrue(
            notes,
            notes.contains("Adapter supports: extended addressing yes, custom flow control no, battery voltage unknown, headers unknown"),
        )
        val clone = connected.copy(identity = AdapterIdentity(AdapterFamily.CLONE, null, null, emptyMap()))
        assertTrue(DiagnosticsReport(info, clone, hasLog = true).text().contains("Adapter type: looks like an ELM327 clone"))
    }

    @Test
    fun anAdapterWithoutANameKeepsItsAddressToItself() {
        assertEquals("(no name)", adapterNameToShare("00:1D:A5:68:98:8B"))
        assertEquals("OBD XX:XX:XX:XX:XX:XX", adapterNameToShare("OBD 00-1d-a5-68-98-8b"))
        assertEquals("OBDII", adapterNameToShare("OBDII"))
    }

    @Test
    fun errorDetailFollowsCausesAndMasksBluetoothAddresses() {
        val e = IOException("Couldn't open GATT", IllegalStateException("Device 00:1D:A5:68:98:8B disconnected (status 133)"))

        assertEquals(
            "IOException: Couldn't open GATT <- IllegalStateException: Device XX:XX:XX:XX:XX:XX disconnected (status 133)",
            errorDetail(e),
        )
    }
}
