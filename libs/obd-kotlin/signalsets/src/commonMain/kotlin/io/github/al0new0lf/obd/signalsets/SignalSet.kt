package io.github.al0new0lf.obd.signalsets

import io.github.al0new0lf.obd.ModuleAddress
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.doubleOrNull
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

/**
 * An OBDb signal set: the requests a car's modules answer beyond standard OBD-II, and how to decode
 * the values in their replies. Read one with [parse]; the files are the JSON files in `signalsets/v3` of the
 * make-and-model repositories at https://github.com/OBDb (licensed CC BY-SA 4.0 by the OBDb
 * contributors, who ask to be told before a product using them launches).
 *
 * Not every command can be sent by this library: see [SignalCommand.address].
 */
public class SignalSet(
    /** Every command in the file, in its order, including those for other model years. */
    public val commands: List<SignalCommand>,
    /** The kind of module behind each request header, see [moduleType]. */
    public val modules: List<ModuleEntry>,
) {
    /** The commands for a car of [modelYear]: those without a year filter, and those whose filter matches it. */
    public fun commandsFor(modelYear: Int?): List<SignalCommand> =
        commands.filter { it.years?.matches(modelYear) ?: true }

    /**
     * The kind of module [command] is sent to ("engine", "transmission", "gateway"…), or null if the
     * file doesn't say. Of the entries for its header, the most specific one that matches wins.
     */
    public fun moduleType(command: SignalCommand, modelYear: Int?): String? = modules
        .filter { entry ->
            entry.header.equals(command.header, ignoreCase = true) &&
                (entry.extendedAddress == null || entry.extendedAddress.equals(command.extendedAddress, ignoreCase = true)) &&
                (entry.receiveAddress == null || entry.receiveAddress.equals(command.receiveAddress, ignoreCase = true)) &&
                (entry.years == null || entry.years.matches(modelYear))
        }
        .maxByOrNull { listOfNotNull(it.extendedAddress, it.receiveAddress, it.years).size }
        ?.type

    public companion object {
        /**
         * Reads a signal set from its JSON text. Commands for services this library doesn't know are
         * left out, so a file written for a newer schema still loads. So are those that aren't written as
         * the schema says: nothing is guessed about a request.
         *
         * @throws IllegalArgumentException if [json] isn't a signal set, or no command in it is well formed.
         */
        public fun parse(json: String): SignalSet {
            val root = try {
                Json.parseToJsonElement(json).jsonObject
            } catch (e: IllegalArgumentException) {
                throw IllegalArgumentException("Not a signal set: ${e.message}", e)
            }
            var malformed: IllegalArgumentException? = null
            fun <T : Any> wellFormed(element: JsonElement, parse: (JsonObject) -> T?): T? = try {
                parse(element.jsonObject)
            } catch (e: IllegalArgumentException) {
                malformed = e
                null
            }
            val commands = (root["commands"] as? JsonArray)?.mapNotNull { wellFormed(it, ::parseCommand) }
                ?: throw IllegalArgumentException("Not a signal set: no \"commands\"")
            if (commands.isEmpty()) malformed?.let { throw IllegalArgumentException("Not a signal set: ${it.message}", it) }
            val modules = (root["ecu"] as? JsonArray).orEmpty().mapNotNull { wellFormed(it, ::parseModule) }
            return SignalSet(commands, modules)
        }

        private fun parseModule(entry: JsonObject) = ModuleEntry(
            header = entry.requireString("hdr"),
            extendedAddress = entry.string("eax"),
            receiveAddress = entry.string("rax"),
            years = entry.obj("filter")?.let(::parseFilter),
            type = entry.requireString("type"),
        )

        private fun parseCommand(command: JsonObject): SignalCommand? {
            val cmd = command.obj("cmd") ?: throw IllegalArgumentException("A command has no \"cmd\"")
            val serviceKey = cmd.keys.singleOrNull()
                ?: throw IllegalArgumentException("A command's \"cmd\" must name one service")
            val service = SERVICES[serviceKey] ?: return null
            return SignalCommand(
                header = command.requireString("hdr"),
                receiveAddress = command.string("rax"),
                extendedAddress = command.string("eax"),
                service = service,
                identifier = cmd.requireString(serviceKey).toHexNumber(digits = if (service == 0x22) 4 else 2),
                refreshSeconds = command.number("freq") ?: throw IllegalArgumentException("A command has no \"freq\""),
                diagnosticSession = command.string("din")?.toHexNumber(digits = 2),
                sessionAfter = command.string("dout")?.toHexNumber(digits = 2),
                protocol = command.string("proto"),
                years = command.obj("filter")?.let(::parseFilter),
                debug = command.boolean("dbg") ?: false,
                signals = command.array("signals").orEmpty().map { parseSignal(it.jsonObject) },
                priority = command.string("pri"),
                testerAddress = command.string("tst"),
            )
        }

        private fun parseSignal(signal: JsonObject): Signal {
            val fmt = signal.obj("fmt") ?: throw IllegalArgumentException("A signal has no \"fmt\"")
            val offset = fmt.int("bix") ?: 0
            val length = fmt.int("len") ?: throw IllegalArgumentException("A signal has no \"len\"")
            val map = fmt.obj("map")
            val format = if (map != null) {
                SignalFormat.Enumerated(
                    bitOffset = offset,
                    bitLength = length,
                    values = map.entries.associate { (raw, value) ->
                        // An entry is either the text or {"value": text, "description": …}.
                        val text = (value as? JsonObject)?.string("value") ?: value.jsonPrimitive.content
                        raw.toLong() to text
                    },
                )
            } else {
                SignalFormat.Scaled(
                    bitOffset = offset,
                    bitLength = length,
                    lsbFirst = fmt.boolean("blsb") ?: false,
                    signed = fmt.boolean("sign") ?: false,
                    min = fmt.number("min") ?: 0.0,
                    max = fmt.number("max") ?: throw IllegalArgumentException("A signal has no \"max\""),
                    add = fmt.number("add") ?: 0.0,
                    mul = fmt.number("mul") ?: 1.0,
                    div = fmt.number("div") ?: 1.0,
                    unit = fmt.requireString("unit"),
                    nullMin = fmt.number("nullmin"),
                    nullMax = fmt.number("nullmax"),
                )
            }
            return Signal(
                id = signal.requireString("id"),
                name = signal.requireString("name"),
                description = signal.string("description"),
                path = signal.string("path"),
                hidden = signal.boolean("hidden") ?: false,
                suggestedMetric = signal.string("suggestedMetric"),
                format = format,
            )
        }

        private fun parseFilter(filter: JsonObject) = YearFilter(
            from = filter.int("from"),
            to = filter.int("to"),
            years = filter.array("years").orEmpty().mapNotNull { it.jsonPrimitive.intOrNull }.toSet(),
        )

        private val SERVICES = mapOf("01" to 0x01, "21" to 0x21, "22" to 0x22)
    }
}

/** Names the kind of module behind a request header (the file's `ecu` list). */
public data class ModuleEntry(
    val header: String,
    val extendedAddress: String?,
    val receiveAddress: String?,
    val years: YearFilter?,
    /** "engine", "transmission", "abs", "gateway"… */
    val type: String,
)

/**
 * One request and the signals its reply holds.
 *
 * Headers and addresses are kept as the file writes them, in hex: 3 digits for an 11-bit CAN
 * header, 4 for a 29-bit one.
 */
public data class SignalCommand(
    val header: String,
    /**
     * The CAN ID the reply comes from; null if the file doesn't say. For a 29-bit header, 8 digits are the whole ID,
     * 6 its end, after the [priority], and 2 the module's address in it.
     */
    val receiveAddress: String?,
    /** The module's address in front of the request, in the first data byte (ISO 15765-2); null for normal addressing. */
    val extendedAddress: String?,
    /** 0x01 (OBD-II), 0x21 (KWP read by local identifier) or 0x22 (UDS read by identifier). */
    val service: Int,
    /** The PID, local identifier or data identifier. */
    val identifier: Int,
    /** How often its values are worth reading again, in seconds. */
    val refreshSeconds: Double,
    /** The diagnostic session (UDS service 10) the module must be in first, e.g. 0x03; null for none. */
    val diagnosticSession: Int?,
    /** The session to switch back to afterwards; null to leave it. */
    val sessionAfter: Int?,
    /** "15765-4-11bit", "15765-4-29bit", "14230", "9141-2"; null when the file doesn't say (CAN). */
    val protocol: String?,
    /** The model years it applies to; null for all. */
    val years: YearFilter?,
    /** Its values are still being verified by the OBDb contributors. */
    val debug: Boolean,
    val signals: List<Signal>,
    /** The first two digits of a 29-bit CAN ID; null for the usual 18. */
    val priority: String?,
    /** The scan tool's address, at the end of a 29-bit header or in front of an extended reply; null for the usual F1. */
    val testerAddress: String?,
) {
    /** A command with the usual [priority] and [testerAddress]. */
    public constructor(
        header: String,
        receiveAddress: String?,
        extendedAddress: String?,
        service: Int,
        identifier: Int,
        refreshSeconds: Double,
        diagnosticSession: Int?,
        sessionAfter: Int?,
        protocol: String?,
        years: YearFilter?,
        debug: Boolean,
        signals: List<Signal>,
    ) : this(
        header, receiveAddress, extendedAddress, service, identifier, refreshSeconds, diagnosticSession, sessionAfter,
        protocol, years, debug, signals, priority = null, testerAddress = null,
    )

    /** For callers built before [priority] and [testerAddress] were added. */
    @Deprecated("Kept for binary compatibility", level = DeprecationLevel.HIDDEN)
    public fun copy(
        header: String = this.header,
        receiveAddress: String? = this.receiveAddress,
        extendedAddress: String? = this.extendedAddress,
        service: Int = this.service,
        identifier: Int = this.identifier,
        refreshSeconds: Double = this.refreshSeconds,
        diagnosticSession: Int? = this.diagnosticSession,
        sessionAfter: Int? = this.sessionAfter,
        protocol: String? = this.protocol,
        years: YearFilter? = this.years,
        debug: Boolean = this.debug,
        signals: List<Signal> = this.signals,
    ): SignalCommand = SignalCommand(
        header, receiveAddress, extendedAddress, service, identifier, refreshSeconds, diagnosticSession, sessionAfter,
        protocol, years, debug, signals, priority, testerAddress,
    )

    /** The request bytes, e.g. `22 20 2F`. */
    public val request: List<Int>
        get() = if (service == 0x22) {
            listOf(service, identifier shr 8, identifier and 0xFF)
        } else {
            listOf(service, identifier)
        }

    /**
     * Where this library sends the command, on 11-bit or 29-bit CAN. Null if it can't: K-line commands aren't
     * supported, the functional headers 7DF and DB33 don't reach one module, the file may not say where the
     * reply comes from, and the VIN (22 F190) is never read this way because it is personal data. Also null for
     * the extended addresses 01 to 07 if the values don't fit in a reply of one frame: the rest of a
     * longer one can't be asked for safely (see [io.github.al0new0lf.obd.DiagnosticModule]).
     *
     * Null, too, for anything but a harmless read, even if the client may write
     * ([io.github.al0new0lf.obd.ObdOptions.allowWrites]): another [service], a [diagnosticSession] or
     * [sessionAfter] that isn't known to be for reading (such as 02, for programming), or an 11-bit [header]
     * below 200, among the car's own urgent messages. Whoever wrote the file can't answer for the user.
     *
     * A car's bus carries one kind of address only: see [io.github.al0new0lf.obd.ObdClient.canReach].
     */
    public val address: ModuleAddress?
        get() = if (!onlyReads || (service == 0x22 && identifier == VIN_IDENTIFIER)) null else canAddress(this)

    private companion object {
        const val VIN_IDENTIFIER = 0xF190
    }
}

/**
 * Model years: [from] to [to] inclusive, and any of [years]. When [from] is after [to], it means the
 * years outside the gap between them: up to [to], and from [from] on.
 */
public data class YearFilter(val from: Int?, val to: Int?, val years: Set<Int> = emptySet()) {
    /** False for an unknown model year: a filtered command isn't for every car. */
    public fun matches(modelYear: Int?): Boolean {
        if (modelYear == null) return false
        if (modelYear in years) return true
        return when {
            from != null && to != null ->
                if (from <= to) modelYear in from..to else modelYear >= from || modelYear <= to
            from != null -> modelYear >= from
            to != null -> modelYear <= to
            else -> false
        }
    }
}

/**
 * What [read] makes of the value of [key]; null if there is none. One of another type is an error, not a missing
 * one: without its session or its reply address, a command would be sent in another way than the file says.
 */
private fun <T : Any> JsonObject.typed(key: String, read: (JsonElement) -> T?): T? {
    val value = this[key]?.takeIf { it != JsonNull } ?: return null
    return read(value) ?: throw IllegalArgumentException("\"$key\" can't be $value")
}

private fun JsonObject.obj(key: String): JsonObject? = typed(key) { it as? JsonObject }
private fun JsonObject.array(key: String): JsonArray? = typed(key) { it as? JsonArray }
private fun JsonObject.string(key: String): String? = typed(key) { value -> (value as? JsonPrimitive)?.takeIf { it.isString }?.content }
private fun JsonObject.number(key: String): Double? = typed(key) { (it as? JsonPrimitive)?.doubleOrNull }
private fun JsonObject.int(key: String): Int? = typed(key) { (it as? JsonPrimitive)?.intOrNull }
private fun JsonObject.boolean(key: String): Boolean? = typed(key) { (it as? JsonPrimitive)?.booleanOrNull }

private fun String.toHexNumber(digits: Int): Int =
    takeIf { it.length == digits }?.let(::hex) ?: throw IllegalArgumentException("Not $digits hex digits: \"$this\"")

private fun JsonObject.requireString(key: String): String =
    string(key) ?: throw IllegalArgumentException("Missing \"$key\" in $this")
