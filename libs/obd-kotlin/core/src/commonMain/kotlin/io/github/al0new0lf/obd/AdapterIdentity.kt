package io.github.al0new0lf.obd

import kotlin.time.Duration
import kotlin.time.Duration.Companion.seconds

/** What kind of adapter [identifyAdapter] found, judged by how it answers and not by its name. */
public enum class AdapterFamily {
    /**
     * An STN chip (STN11xx, STN21xx, STN22xx: the OBDLink adapters and others), or an adapter that answers like
     * one. They keep to the ELM327's commands and add their own.
     */
    STN,

    /**
     * It answers the way Elm Electronics' ELM327 of the version it claims does. A faithful copy can't be told
     * from the original.
     */
    ELM327,

    /**
     * There is evidence that it isn't the ELM327 it claims to be: Elm Electronics never made that version (such
     * as 1.5), or it refuses a command that version has, or it accepts one no ELM327 has. Most inexpensive
     * adapters are like this. It says nothing about how well the adapter reads the standard OBD-II data.
     */
    CLONE,

    /** It didn't answer enough to tell. */
    UNKNOWN,
}

/**
 * Something an adapter can do or not, that this library makes use of. That an adapter accepts a command is all
 * that can be found out without a car that needs it: a clone may accept one and ignore it.
 */
public enum class AdapterCapability {
    /**
     * CAN extended addressing (`AT CEA`): the first data byte of each frame names the module, as in BMW and Mini
     * cars. Without it, their modules can't be reached, only the standard OBD-II data.
     */
    EXTENDED_ADDRESSING,

    /**
     * Flow control set by hand (`AT FC SM`), which [ObdClient.module] uses for a [ModuleAddress] whose two IDs
     * aren't 8 apart. Without it, such a module's replies longer than one frame (names, part numbers, lists of
     * fault codes) may be missing. Other modules aren't affected.
     */
    CUSTOM_FLOW_CONTROL,

    /** Measuring the voltage at the OBD port: see [ObdClient.readBatteryVoltage]. */
    BATTERY_VOLTAGE,

    /**
     * Showing which ECU sent a reply (`AT H1`). Without it, the replies of several ECUs to one request can't be
     * told apart. Only known after [ObdClient.connect], which turns it on.
     */
    HEADERS,
}

/** What the connected adapter is and can do: see [identifyAdapter]. */
public data class AdapterIdentity(
    val family: AdapterFamily,
    /** The firmware of an [AdapterFamily.STN] adapter, e.g. "STN2120 v5.6.19"; null for the others. */
    val firmware: String?,
    /**
     * What the adapter calls itself: "OBDLink MX+ r3.2.1", or on most others "OBDII to RS232 Interpreter". Null
     * if it doesn't say. Anything in it that could be a serial number is left out.
     */
    val description: String?,
    /** Whether the adapter accepts what each capability needs. One that couldn't be found out is missing. */
    val capabilities: Map<AdapterCapability, Boolean>,
) {
    /** True if the adapter accepts what [capability] needs, false if it refuses it, null if that isn't known. */
    public fun supports(capability: AdapterCapability): Boolean? = capabilities[capability]
}

/**
 * Finds out what the adapter is and can do, by asking it: the version a clone claims says little about the
 * commands it has. Call it once after [ObdClient.connect]. It sends 6 short commands (7 to an STN chip) that
 * the adapter answers itself, without a word to the car, and other requests can run in between.
 *
 * The commands only ask, or turn off what is off already, so nothing is left changed in the adapter: settings
 * typed for [ObdClient.sendRaw] are set again for its next request. Serial numbers are not asked for.
 *
 * Some clones go silent on commands they don't know. The first silence ends the questions, and what is left
 * stays unknown. The next request then waits up to 1.5 seconds longer, to stay in step with the adapter.
 *
 * @throws ConnectionLostException if the link fails. No other [ObdException] is thrown.
 */
public suspend fun ObdClient.identifyAdapter(): AdapterIdentity = AdapterQuestions(this).ask()

/** Adapters answer these commands themselves, well within this. */
private val ANSWER_TIMEOUT: Duration = 1.seconds

/** The commands go from the oldest to those that a clone is least likely to know. */
private class AdapterQuestions(private val client: ObdClient) {
    /** The adapter went silent, or its replies can't be trusted any more. */
    private var stopped = false

    suspend fun ask(): AdapterIdentity {
        val version = reply("ATI")?.firstNotNullOfOrNull { CLAIMED_VERSION.find(it) }?.groupValues?.get(1)?.lowercase()
        val capabilities = LinkedHashMap<AdapterCapability, Boolean>()
        for ((capability, command) in COMMANDS) accepts(command)?.let { capabilities[capability] = it }
        client.headersAccepted?.let { capabilities[AdapterCapability.HEADERS] = it }
        val description = describe("AT@1")

        val unknownToElm = reply("STI")
        val firmware = unknownToElm?.firstNotNullOfOrNull { STN_FIRMWARE.find(it) }?.value
        if (firmware != null) {
            return AdapterIdentity(AdapterFamily.STN, firmware, describe("STDI") ?: description, capabilities)
        }
        // It says OK to anything, so its other OKs mean nothing.
        val acceptsAnything = unknownToElm != null && unknownToElm.any { it == OK }
        if (acceptsAnything) COMMANDS.keys.forEach { if (capabilities[it] == true) capabilities -= it }

        val family = when {
            acceptsAnything || (version != null && isNotWhatItClaims(version, capabilities)) -> AdapterFamily.CLONE
            version != null && unknownToElm?.any { it == REFUSED } == true -> AdapterFamily.ELM327
            else -> AdapterFamily.UNKNOWN
        }
        return AdapterIdentity(family, firmware = null, description, capabilities)
    }

    /** Whether the adapter knows [command]; null if its reply doesn't tell. */
    private suspend fun accepts(command: String): Boolean? {
        val lines = reply(command) ?: return null
        return when {
            lines.any { it == OK } || parseVoltage(lines) != null -> true
            lines.any { it == REFUSED } -> false
            else -> {
                // Maybe the late reply to something else: the next ones could be off by one too.
                client.elm.markDesynchronised()
                stopped = true
                null
            }
        }
    }

    private suspend fun describe(command: String): String? = reply(command)
        ?.firstOrNull { it != REFUSED && it != OK }
        ?.split(' ')?.filterNot { SERIAL_NUMBER.containsMatchIn(it) }?.joinToString(" ")
        ?.takeIf { it.isNotBlank() }

    private suspend fun reply(command: String): List<String>? {
        if (stopped) return null
        return try {
            client.askAdapter(command, ANSWER_TIMEOUT)
        } catch (e: ConnectionLostException) {
            throw e
        } catch (_: ObdException) {
            stopped = true
            null
        }
    }
}

private const val OK = "OK"
private const val REFUSED = "?"

/** The command that shows each capability, harmless on its own: the last two turn off what is off by default. */
private val COMMANDS = linkedMapOf(
    AdapterCapability.BATTERY_VOLTAGE to "ATRV",
    AdapterCapability.CUSTOM_FLOW_CONTROL to "ATFCSM0",
    AdapterCapability.EXTENDED_ADDRESSING to "ATCEA",
)

/** The versions Elm Electronics released, oldest first. There will be no others: the company closed in 2022. */
private val ELM_VERSIONS =
    listOf("1.0", "1.0a", "1.1", "1.2", "1.2a", "1.3", "1.3a", "1.4", "1.4b", "2.0", "2.1", "2.2", "2.3")

/** The version that brought each capability. */
private val AVAILABLE_SINCE = mapOf(
    AdapterCapability.BATTERY_VOLTAGE to "1.0",
    AdapterCapability.HEADERS to "1.0",
    AdapterCapability.CUSTOM_FLOW_CONTROL to "1.1",
    AdapterCapability.EXTENDED_ADDRESSING to "1.4",
)

private fun isNotWhatItClaims(version: String, capabilities: Map<AdapterCapability, Boolean>): Boolean {
    val claimed = ELM_VERSIONS.indexOf(version)
    return claimed < 0 || capabilities.any { (capability, accepted) ->
        !accepted && claimed >= ELM_VERSIONS.indexOf(AVAILABLE_SINCE.getValue(capability))
    }
}

private val CLAIMED_VERSION = Regex("""ELM327\s*v?(\d+\.\d+[a-z]?)""", RegexOption.IGNORE_CASE)
private val STN_FIRMWARE = Regex("""STN\d{4}(\s+v\d+(\.\d+)*)?""", RegexOption.IGNORE_CASE)

/** STN serial numbers have 12 digits; chip names 4, and revisions fewer. */
private val SERIAL_NUMBER = Regex("""\d{5}""")
