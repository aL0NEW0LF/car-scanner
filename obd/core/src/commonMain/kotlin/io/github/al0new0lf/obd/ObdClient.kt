package io.github.al0new0lf.obd

import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlin.time.Duration
import kotlin.time.Duration.Companion.seconds

/** What [ObdClient.connect] found out about the adapter and the car. */
public data class AdapterInfo(
    /** e.g. "ELM327 v2.1". Clones often claim a version they don't fully implement. */
    val adapterVersion: String,
    /** The protocol the adapter is using, as it describes it (ATDP). */
    val protocol: String,
    /** Battery voltage at the OBD port ([ObdClient.readBatteryVoltage]); null if not reported. */
    val batteryVoltage: Double?,
    /** Null if the car doesn't report it (mode 09 PID 02). */
    val vin: String?,
    /** Mode 01 PIDs supported by at least one ECU, including the range PIDs 20, 40… */
    val supportedPids: Set<Int>,
    /** Addresses of the ECUs that answered (e.g. "7E8" engine, "7E9" gearbox); empty if headers are off. */
    val ecus: List<String>,
)

/**
 * OBD-II client for ELM327 adapters.
 *
 * ```
 * val client = ObdClient(transport)
 * val info = client.connect()
 * val rpm = client.readPid(0x0C)   // PidValue(name = "Engine speed", text = "812", unit = "rpm")
 * val codes = client.readTroubleCodes()
 * client.close()
 * ```
 *
 * All functions can be called concurrently: requests are queued (see [Elm327]).
 * Errors are [ObdException]s; [ConnectionLostException] means the link is gone and the client
 * should be closed.
 */
public class ObdClient(
    transport: ObdTransport,
    internal val options: ObdOptions = ObdOptions(),
) : AutoCloseable {

    /**
     * The underlying driver, for raw adapter access. Unlike [sendRaw], it accepts commands that change
     * settings this client relies on, such as `ATZ`: reconnect after those. Commands that can change the
     * car's state still need [ObdOptions.allowWrites], and so do settings after which the write guard would
     * misread requests, such as `ATCAF0`.
     */
    public val elm: Elm327 = Elm327(transport, guard = ::checkWriteAllowed)

    private var bus = Bus.CAN_11

    /** Whether the car is on CAN; known after [connect]. */
    internal val isCan: Boolean get() = bus.isCan

    /** The adapter's number for the protocol in use, if it could tell. */
    private var protocolNumber: Char? = null
    private var headers = false

    /** A reply to a multi-PID request held several PIDs: the ECU handles them. */
    private var groupingWorks = false

    /** Times the ECU answered a PID on its own after leaving it out of a multi-PID reply. */
    private var groupingStrikes = 0

    /** Mode 01 PIDs supported by the car; known after [connect]. */
    public var supportedPids: Set<Int> = emptySet()
        private set

    /**
     * Where this car's standard OBD-II ECUs are, for a module scan; known after [connect]. On 11-bit CAN, the 8
     * pairs that ISO 15765-4 reserves ([ModuleAddress.OBD_ECUS]). On 29-bit CAN it reserves none: the ECUs
     * that answered in [connect], none if the adapter can't show their addresses.
     */
    public var obdModules: List<ModuleAddress> = ModuleAddress.OBD_ECUS
        private set

    /** Where the adapter sends requests and which replies it shows. */
    private sealed interface Target {
        /** All ECUs (7DF), replies from the OBD range: the adapter's defaults. */
        data object AllEcus : Target

        data class Module(val address: ModuleAddress) : Target

        /** Where the settings typed for [sendRaw] point. Only its requests use this. */
        data object Custom : Target

        /** A switch was interrupted: anything is possible, so set everything again. */
        data object Unknown : Target
    }

    /** Held from pointing the adapter at a target until the request to that target is answered. */
    private val targetLock = Mutex()
    private var target: Target = Target.AllEcus // guarded by targetLock

    /** The adapter settings that make up [Target.Custom], by kind, in the order typed. Guarded by targetLock. */
    private val typedSettings = LinkedHashMap<String, String>()

    /** Commands that undo what was typed, beyond setting the header and the filter back. Guarded by targetLock. */
    private val undoTyped = LinkedHashSet<String>()

    /**
     * Commands that undo settings made for one module which would spoil any other request, such as an extended
     * address in front of it, each with how sure that setting is. Guarded by targetLock.
     */
    private val undoModule = LinkedHashMap<String, ModuleSetting>()

    private enum class ModuleSetting {
        /** The adapter confirmed it. */
        MADE,

        /** Sent, without an answer. */
        MAYBE_MADE,

        /** The same, and any other request could then change something in the car (see [requireNoHiddenWrite]). */
        MAYBE_MADE_AND_RISKY,
    }

    /**
     * Resets and configures the adapter, finds the car's protocol and reads basic vehicle info.
     * [onStep] receives short progress messages for the UI.
     *
     * @throws EcuNotRespondingException if the adapter works but the car doesn't answer; its
     *   [attempts][EcuNotRespondingException.attempts] say what happened on each protocol.
     * @throws ConnectionLostException if the link fails.
     */
    public suspend fun connect(onStep: (String) -> Unit = {}): AdapterInfo {
        onStep("Resetting adapter…")
        groupingWorks = false
        groupingStrikes = 0
        targetLock.withLock {
            target = Target.Unknown // until the adapter is known to be back at its defaults
            typedSettings.clear()
            undoTyped.clear()
            undoModule.clear()
        }
        val setup = AdapterSetup(elm, options.commandTimeout)
        setup.reset()
        val version = setup.version ?: "ELM327 (version unknown)"

        onStep("Configuring adapter…")
        setup.configure()
        headers = setup.headersOn
        // Even in doubt: which header is the default isn't known before the protocol is.
        targetLock.withLock { target = Target.AllEcus }

        val attempts = mutableListOf<ProtocolAttempt>()
        var firstReply: List<String>? = null
        var answeredOn = ObdProtocol.AUTO
        for (protocol in options.protocols) {
            onStep(
                if (protocol == ObdProtocol.AUTO) "Searching for the car's protocol…"
                else "Contacting the car (${protocol.displayName})…",
            )
            sendOrNull("ATSP${protocol.elmNumber}")
            val timeout = if (protocol == ObdProtocol.AUTO) options.searchTimeout else options.commandTimeout
            firstReply = firstPidRange(timeout) { attempts += ProtocolAttempt(protocol, it) }
            if (firstReply != null) {
                bus = detectBus(protocol, firstReply)
                answeredOn = protocol
                break
            }
        }
        if (!setup.atDefaults) distrustSettings()
        if (firstReply == null) throw EcuNotRespondingException(attempts)

        val firstResponses = FrameParser.parse(firstReply, bus, headers).filter { it.isPositiveFor(0x01, 0x00) }
        supportedPids = readSupportedPids(firstResponses)
        if (supportedPids.isEmpty()) {
            // Something answered, but not with a list of PIDs (a refusal, for example).
            val error = AdapterErrorException("0100", "unexpected reply: " + firstReply.joinToString(" / "))
            throw EcuNotRespondingException(attempts + ProtocolAttempt(answeredOn, error))
        }
        obdModules = if (bus == Bus.CAN_29) firstResponses.mapNotNull { normalFixedAddress(it.ecu) }.distinct() else ModuleAddress.OBD_ECUS

        onStep("Reading vehicle info…")
        val description = sendOrNull("ATDP")?.firstOrNull() ?: "Unknown"
        val voltage = try {
            readBatteryVoltage()
        } catch (e: ConnectionLostException) {
            throw e
        } catch (_: ObdException) {
            null
        }
        return AdapterInfo(
            adapterVersion = version,
            protocol = description,
            batteryVoltage = voltage,
            vin = readVin(),
            supportedPids = supportedPids,
            ecus = firstResponses.map { it.ecu }.filter { it.isNotEmpty() },
        )
    }

    /**
     * Reads a mode 01 PID and decodes it (see [Pids]). With several ECUs answering, the engine
     * ECU's reply (lowest address) is used.
     *
     * @throws IllegalArgumentException if this library has no decoder for [pid] (use [request]).
     * @throws NoDataException if the car doesn't answer this PID.
     */
    public suspend fun readPid(pid: Int): PidValue {
        val spec = Pids[pid] ?: throw IllegalArgumentException("No decoder for PID ${pid.toHex2()}; use request(0x01, pid)")
        val data = primary(request(0x01, pid)).data
        return spec.decode(data.drop(2)) ?: throw AdapterErrorException("01${pid.toHex2()}", "reply too short: $data")
    }

    /**
     * Reads several mode 01 PIDs and decodes them (see [Pids]). On CAN, up to 6 PIDs share one
     * request, so a dashboard refreshes several times faster than with one [readPid] per value;
     * K-line and J1850 only allow one PID per request.
     *
     * The result holds the PIDs that were answered, in the order of [pids]: a PID the car didn't
     * answer is left out rather than failing the others. With several ECUs answering, the engine
     * ECU's value is used, as with [readPid].
     *
     * PIDs missing from a grouped reply are asked again on their own. Some ECUs only answer the
     * first PID of a group: if that keeps happening before any reply has held several PIDs, the
     * client stops grouping until the next [connect].
     *
     * @throws IllegalArgumentException if this library has no decoder for one of [pids].
     * @throws ConnectionLostException if the link fails.
     */
    public suspend fun readPids(pids: Collection<Int>): Map<Int, PidValue> {
        val wanted = pids.distinct()
        for (pid in wanted) {
            require(Pids[pid] != null) { "No decoder for PID ${pid.toHex2()}; use request(0x01, pid)" }
        }
        val values = HashMap<Int, PidValue>()
        if (bus.isCan && groupingStrikes < MAX_GROUPING_STRIKES) {
            for (group in wanted.chunked(MAX_PIDS_PER_REQUEST)) readGroup(group, values)
        } else {
            for (pid in wanted) readPidOrNull(pid)?.let { values[pid] = it }
        }
        return wanted.mapNotNull { pid -> values[pid]?.let { pid to it } }.toMap()
    }

    /**
     * Stored, pending and permanent fault codes from every ECU that answered.
     *
     * No answer isn't taken for "no codes": without one to the stored codes (mode 03), they are only
     * reported as empty if the car confirms it with the number of codes in PID 01.
     *
     * Once the stored codes are read, only a lost connection is an error. If the pending or permanent
     * codes can't be read, because the car doesn't report them or because of an adapter error or a
     * timeout, [TroubleCodes.pendingKnown] is false or [TroubleCodes.permanent] is null.
     *
     * @throws NoDataException if the car doesn't answer, e.g. with the ignition off.
     * @throws NegativeResponseException if it refuses to report its stored codes.
     * @throws AdapterErrorException if the adapter reports an error instead of the stored codes.
     * @throws ObdTimeoutException if the adapter doesn't finish its reply with the stored codes in time.
     * @throws ConnectionLostException if the link is gone.
     */
    public suspend fun readTroubleCodes(): TroubleCodes {
        val stored = try {
            requestCodes(0x03)
        } catch (e: NoDataException) {
            if (!reportsZeroCodes()) throw e
            emptyList()
        } catch (e: NegativeResponseException) {
            if (!reportsZeroCodes()) throw e
            emptyList()
        }
        val pending = try {
            requestCodes(0x07)
        } catch (_: NoDataException) {
            // On K-line and J1850, a car without codes may stay silent. On CAN it has to answer.
            if (bus.isCan) null else emptyList()
        } catch (e: ConnectionLostException) {
            throw e
        } catch (_: ObdException) {
            null
        }
        val permanent = try {
            requestCodes(0x0A)
        } catch (e: ConnectionLostException) {
            throw e
        } catch (_: ObdException) {
            null // usually "service not supported" (typical on cars before ~2010)
        }
        return TroubleCodes(stored, pending.orEmpty(), permanent, pendingKnown = pending != null)
    }

    /**
     * Mode 02 freeze frame [frame] (usually only 0 exists): the code that triggered it and every
     * decodable PID the ECU stored. Null if the ECU doesn't support mode 02.
     *
     * With several ECUs answering, it is the engine's, or if that has none, the one of the next ECU that does.
     */
    public suspend fun readFreezeFrame(frame: Int = 0): FreezeFrame? {
        val ecus = responsesOrEmpty(0x02, 0x02, frame).filter { it.data.size >= 5 }.sortedBy { it.ecu }
        if (ecus.isEmpty()) return null
        // An ECU without a frame answers too, with 00 00 for the code.
        val (ecu, dtc) = ecus.firstNotNullOfOrNull { reply -> decodeDtc(reply.data[3], reply.data[4])?.let { reply.ecu to it } }
            ?: return FreezeFrame(dtc = null, values = emptyList())
        suspend fun storedValue(pid: Int): List<Int>? =
            responsesOrEmpty(0x02, pid, frame).firstOrNull { it.ecu == ecu }?.data?.drop(3)

        val stored = mutableSetOf<Int>()
        var base = 0x00
        while (base <= 0xE0 && (base == 0 || base in stored)) {
            val mask = storedValue(base) ?: break
            stored += SupportedPids.decode(mask, base)
            base += 0x20
        }
        // Some ECUs don't answer "02 00": try the PIDs they support live instead.
        val candidates = stored.ifEmpty { supportedPids }

        val values = Pids.all.filter { it.pid in candidates }.mapNotNull { spec ->
            storedValue(spec.pid)?.let { spec.decode(it) }
        }
        return FreezeFrame(dtc, values)
    }

    /**
     * Readiness monitors (mode 01 PID 01) with warm-ups (PID 30) and distance (PID 31) since the
     * codes were cleared. Null if no ECU answered.
     *
     * With several ECUs answering, the light is on if one of them asks for it, the stored codes are
     * added up, and a monitor is complete if it is in every ECU that has it. Warm-ups and distance are
     * the engine's.
     */
    public suspend fun readReadiness(): Readiness? {
        val ecus = try {
            request(0x01, 0x01)
        } catch (e: ConnectionLostException) {
            throw e
        } catch (_: ObdException) {
            return null
        }
        val statuses = ecus.sortedBy { it.ecu }.map { it.data.drop(2) }.filter { it.size >= 4 }
        if (statuses.isEmpty()) return null
        val warmUps = if (0x30 in supportedPids) dataOrNull(0x01, 0x30)?.getOrNull(2) else null
        val km = if (0x31 in supportedPids) {
            dataOrNull(0x01, 0x31)?.takeIf { it.size >= 4 }?.let { it[2] * 256 + it[3] }
        } else {
            null
        }
        return Readiness.combine(statuses.map { Readiness.parse(it, warmUps, km) })
    }

    /**
     * Mode 04: clears fault codes, freeze frames and readiness monitors on every ECU.
     * Requires [ObdOptions.allowWrites].
     */
    public suspend fun clearTroubleCodes() {
        request(0x04, timeout = maxOf(options.commandTimeout, 10.seconds))
    }

    /** The VIN (mode 09 PID 02), or null if the car doesn't report it. */
    public suspend fun readVin(): String? {
        return decodeVin(dataOrNull(0x09, 0x02) ?: return null)
    }

    /**
     * The battery voltage at the OBD port in volts, as the adapter measures it (`ATRV`), e.g. 12.6
     * with the engine off or about 14 while the alternator charges. The adapter measures it itself,
     * so this works before [connect] and with the ignition off. It is not a precise measurement:
     * expect it to be a few tenths of a volt off.
     *
     * Null if the adapter doesn't measure it: it rejects `ATRV` or answers something else.
     *
     * @throws ObdTimeoutException if the adapter doesn't answer in time.
     * @throws ConnectionLostException if the link fails.
     */
    public suspend fun readBatteryVoltage(): Double? = parseVoltage(elm.sendUnguarded("ATRV", options.commandTimeout))

    /**
     * Sends any OBD / UDS request, e.g. `request(0x01, 0x0C)` or `request(0x22, 0xF1, 0x90)`, and
     * returns the positive reply of every ECU that answered.
     *
     * @throws NoDataException if no ECU answered.
     * @throws NegativeResponseException if the ECUs only refused.
     * @throws WriteNotAllowedException for requests that change the car's state, unless
     *   [ObdOptions.allowWrites] is set.
     */
    public suspend fun request(vararg bytes: Int, timeout: Duration = options.commandTimeout): List<EcuResponse> =
        requestTo(Target.AllEcus, bytes, timeout)

    /**
     * A [DiagnosticModule] for the module at [address], to read its identification and fault codes
     * with UDS. Needs a CAN bus of the kind the address is for: see [canReach].
     */
    public fun module(address: ModuleAddress): DiagnosticModule = DiagnosticModule(this, address)

    /**
     * Whether requests to [address] can be sent on the bus this car uses for OBD-II, known after [connect]:
     * 11-bit addresses need 11-bit CAN and 29-bit ones 29-bit CAN. It says nothing about a module being there.
     */
    // J1939 (A) has 29-bit IDs too, but its messages aren't laid out like these requests.
    public fun canReach(address: ModuleAddress): Boolean = address.bus == bus && protocolNumber != 'A'

    internal suspend fun requestModule(address: ModuleAddress, bytes: IntArray, timeout: Duration): List<EcuResponse> {
        check(canReach(address)) {
            "$address needs ${if (address.bus == Bus.CAN_11) "11" else "29"}-bit CAN, and this car uses another protocol"
        }
        requireNoHiddenWrite(address, bytes.toList(), ::isWrite)
        return requestTo(Target.Module(address), bytes, timeout)
    }

    /** Whether the adapter accepted `ATH1`; null before [connect]. For [identifyAdapter]. */
    internal val headersAccepted: Boolean? get() = if (supportedPids.isEmpty()) null else headers

    /**
     * Sends a question for the adapter itself, for [identifyAdapter]. It is pointed at all ECUs first: turning
     * off a setting that a module or a typed command needs would go unnoticed.
     */
    internal suspend fun askAdapter(command: String, timeout: Duration): List<String> =
        send(command, timeout, Target.AllEcus)

    private suspend fun requestTo(to: Target, bytes: IntArray, timeout: Duration): List<EcuResponse> {
        require(bytes.isNotEmpty() && bytes.all { it in 0..0xFF }) { "Request bytes must be 0..255" }
        val command = bytes.joinToString("") { it.toHex2() }
        if (!options.allowWrites && isWrite(bytes.toList())) throw WriteNotAllowedException(command)

        val lines = send(command, timeout, to)
        val extended = (to as? Target.Module)?.address?.extendedReplyAddress
        val responses = FrameParser.parse(lines, bus, headers, extended)
        if (responses.isEmpty()) {
            val setsFlowControl = to is Target.Module && to.address.needsOwnFlowControl
            if (setsFlowControl && FrameParser.hasFirstFrame(lines, bus, headers, extended)) {
                throw LongReplyException(command, "only the start of a long reply: " + lines.joinToString(" / "))
            }
            throw errorFor(command, lines)
        }

        val positive = responses.filter { it.isPositiveFor(*bytes) }
        if (positive.isNotEmpty()) return positive
        val negative = responses.firstOrNull { it.data.size >= 3 && it.data[0] == 0x7F && it.data[1] == bytes[0] }
        if (negative != null) throw NegativeResponseException(negative.data[1], negative.data[2])
        // Probably the late reply to an earlier request: drop whatever follows it before the next command.
        elm.markDesynchronised()
        throw AdapterErrorException(command, "unexpected reply: " + lines.joinToString(" / "))
    }

    /**
     * Sends a command typed by a user, e.g. `ATRV` or `0902`, and returns the adapter's reply lines
     * joined with '\n'. Requests that change the car's state need [ObdOptions.allowWrites].
     *
     * Requests go to all ECUs, as with [request], even after a module request. A header, filter or other
     * setting of where requests go, e.g. `ATSH7E0`, applies to what is sent here, until [connect]: the
     * client's other requests put the adapter's defaults back first, and the next request sent here sets
     * it again.
     *
     * @throws IllegalArgumentException for adapter commands that would change settings this client
     *   relies on (reset, headers off, protocol): reconnect instead. Also for those after which a
     *   harmless request could change the car's state (raw frames, several commands per line, CAN
     *   extended addresses 01 to 07), and for characters that no command contains, such as control
     *   characters.
     * @throws WriteNotAllowedException for a command that [isWrite], unless [ObdOptions.allowWrites] is set.
     */
    public suspend fun sendRaw(text: String, timeout: Duration = options.commandTimeout): String {
        val command = normalise(text)
        require(command.isNotEmpty()) { "Empty command" }
        requirePlainAscii(command)
        val unsafe = command in UNSAFE_COMMANDS || UNSAFE_PREFIXES.any { command.startsWith(it) }
        require(!unsafe) { "$command changes adapter settings this session relies on; reconnect instead" }
        require(!HIDES_WRITES.matches(command)) { "After $command, a harmless request could change the car's state" }
        checkWriteAllowed(command)
        val setting = TARGET_SETTINGS.keys.firstOrNull { command.startsWith(it) }
        return targetLock.withLock {
            // A module request leaves its header and receive filter in the adapter. A request must not go
            // to that module, and a header typed here must not keep its filter. AT commands about the
            // adapter itself, such as ATRV, depend on neither.
            if (setting != null || !command.startsWith("AT")) {
                pointAt(if (typedSettings.isEmpty()) Target.AllEcus else Target.Custom)
            }
            if (setting == null) elm.sendUnguarded(command, timeout) else changeSetting(setting, command, timeout)
        }.joinToString("\n")
    }

    /**
     * Whether [text], a command as typed for [sendRaw], changes the car's state: `04` clears the fault
     * codes, for example. Also true for adapter commands that carry a message of their own, such as
     * `ATWM`, whatever the message. An app that sets [ObdOptions.allowWrites] can use this to ask the
     * user before sending it.
     */
    public fun isWrite(text: String): Boolean {
        val command = normalise(text)
        if (TRANSMIT_COMMANDS.any { command.startsWith(it) }) return !FLOW_CONTROL.matches(command)
        return command.isHex() && isWrite(hexBytes(command.take(command.length / 2 * 2)).orEmpty())
    }

    /** Closes the transport. */
    override fun close() {
        elm.close()
    }

    // ---- Internals ----

    /**
     * The adapter may still have the header, filter or address of a module from an earlier connection: the next
     * request puts them back first.
     */
    private suspend fun distrustSettings() = targetLock.withLock {
        target = Target.Unknown
        for (undo in TARGET_SETTINGS.values.filterNotNull()) undoModule[undo] = ModuleSetting.MAYBE_MADE
    }

    /**
     * First "PIDs supported" request; null if no ECU answered. Retried once, clones sometimes miss it.
     * [onFailure] receives the reason of each failed attempt.
     */
    private suspend fun firstPidRange(timeout: Duration, onFailure: (ObdException) -> Unit): List<String>? {
        repeat(2) {
            try {
                val lines = send("0100", timeout, Target.AllEcus)
                if (lines.any { line -> line.filterNot { it == ' ' }.let { it.isHex() && it.length >= 6 } }) return lines
                onFailure(errorFor("0100", lines))
            } catch (e: ConnectionLostException) {
                throw e
            } catch (e: ObdException) {
                onFailure(e)
            }
        }
        return null
    }

    private suspend fun detectBus(selected: ObdProtocol, firstReply: List<String>): Bus {
        val number = sendOrNull("ATDPN")?.firstOrNull()?.trim()?.uppercase()
            ?.let { if (it.length == 2 && it[0] == 'A') it[1] else it.lastOrNull() }
            ?.takeIf { it.isHexDigit() && it != '0' }
            ?: selected.elmNumber.takeIf { selected != ObdProtocol.AUTO }
        protocolNumber = number
        if (number != null) return Bus.fromProtocolNumber(number)
        val line = firstReply.map { line -> line.filterNot { it == ' ' } }.firstOrNull { it.isHex() } ?: return Bus.CAN_11
        return if (headers) Bus.guess(line) else Bus.CAN_11
    }

    /** Queries PIDs 00, 20, 40…; the last bit of each range says whether the next range exists. */
    private suspend fun readSupportedPids(first: List<EcuResponse>): Set<Int> {
        val result = first.flatMap { SupportedPids.decode(it.data.drop(2), 0x00) }.toMutableSet()
        var base = 0x20
        while (base <= 0xE0 && base in result) {
            val responses = try {
                request(0x01, base)
            } catch (e: ConnectionLostException) {
                throw e
            } catch (_: ObdException) {
                break
            }
            responses.forEach { result += SupportedPids.decode(it.data.drop(2), base) }
            base += 0x20
        }
        return result
    }

    private suspend fun requestCodes(service: Int): List<String> =
        request(service).flatMap { decodeCodes(it.data) }.distinct()

    /** Whether every ECU that answers PID 01 counts no stored codes there; false if none does. */
    private suspend fun reportsZeroCodes(): Boolean = try {
        request(0x01, 0x01).all { response -> response.data.getOrNull(2)?.let { it and 0x7F } == 0 }
    } catch (e: ConnectionLostException) {
        throw e
    } catch (_: ObdException) {
        false
    }

    /** CAN replies carry a count byte after the service byte; older protocols don't. */
    private fun decodeCodes(data: List<Int>): List<String> {
        val start = if (bus.isCan) 2 else 1
        val count = if (bus.isCan) data.getOrNull(1) ?: 0 else Int.MAX_VALUE
        return data.drop(start).chunked(2)
            .filter { it.size == 2 }
            .mapNotNull { decodeDtc(it[0], it[1]) }
            .take(count)
    }

    /** Reads [group] with one request, then each PID missing from the reply on its own. */
    private suspend fun readGroup(group: List<Int>, into: MutableMap<Int, PidValue>) {
        if (group.size == 1) {
            readPidOrNull(group[0])?.let { into[group[0]] = it }
            return
        }
        val answered = requestPids(group)
        into += answered

        var recovered = false
        for (pid in group) {
            if (pid in answered) continue
            val value = readPidOrNull(pid) ?: continue
            into[pid] = value
            recovered = true
        }
        // Answered alone but not in a group. Once grouping has worked, it's a dropped reply instead.
        if (recovered && !groupingWorks) groupingStrikes++
    }

    /** One mode 01 request for several PIDs: the values in the reply, empty if there were none. */
    private suspend fun requestPids(group: List<Int>): Map<Int, PidValue> {
        val lines = sendOrNull("01" + group.joinToString("") { it.toHex2() }) ?: return emptyMap()
        val values = HashMap<Int, PidValue>()
        // Lowest address first, so the engine ECU's value wins, as with readPid.
        for (response in FrameParser.parse(lines, bus, headers).sortedBy { it.ecu }) {
            if (response.data.firstOrNull() != 0x41) continue
            val decoded = splitMultiPidReply(response.data, group)
            if (decoded == null) {
                // The late reply to an earlier request: this one's reply is still on its way.
                elm.markDesynchronised()
                return emptyMap()
            }
            if (decoded.size >= 2) groupingWorks = true
            for ((pid, value) in decoded) if (pid !in values) values[pid] = value
        }
        return values
    }

    private suspend fun readPidOrNull(pid: Int): PidValue? = try {
        readPid(pid)
    } catch (e: ConnectionLostException) {
        throw e
    } catch (_: ObdException) {
        null
    }

    /** The data of the main ECU's positive reply, or null on any error except a lost connection. */
    private suspend fun dataOrNull(vararg bytes: Int): List<Int>? =
        responsesOrEmpty(*bytes).takeIf { it.isNotEmpty() }?.let { primary(it).data }

    /** Every ECU's positive reply, or none on any error except a lost connection. */
    private suspend fun responsesOrEmpty(vararg bytes: Int): List<EcuResponse> = try {
        request(*bytes)
    } catch (e: ConnectionLostException) {
        throw e
    } catch (_: ObdException) {
        emptyList()
    }

    private suspend fun sendOrNull(command: String, timeout: Duration = options.commandTimeout): List<String>? = try {
        send(command, timeout, Target.AllEcus)
    } catch (e: ConnectionLostException) {
        throw e
    } catch (_: ObdException) {
        null
    }

    /** Points the adapter at [to] if needed, then sends [command], as one step. */
    private suspend fun send(command: String, timeout: Duration, to: Target): List<String> = targetLock.withLock {
        pointAt(to)
        elm.sendUnguarded(command, timeout)
    }

    /** Called with [targetLock] held. */
    private suspend fun pointAt(to: Target) {
        val from = target
        if (from == to) return
        if (to == Target.Custom) return pointAtCustom()
        // Until every setting below is confirmed, the adapter's state is unknown (a timeout, or the
        // caller cancelled between two commands).
        target = Target.Unknown
        val customFlowControlWasOn = when (from) {
            Target.AllEcus, Target.Custom -> false
            is Target.Module -> !from.address.isStandardPair
            Target.Unknown -> true
        }
        if (from == Target.Custom || from == Target.Unknown) {
            // An adapter may not know one of these, but a timeout says nothing: it fails the request.
            for (command in undoTyped) elm.sendUnguarded(command, options.commandTimeout)
        }
        val undone = undoModuleSettings()
        when (to) {
            Target.AllEcus -> {
                // The priority bits come first: a header typed with 8 digits changes them too.
                if (bus == Bus.CAN_29 && RESET_PRIORITY !in undone) setUpOptional(RESET_PRIORITY)
                functionalHeader()?.let { setUp("ATSH$it") }
                setUp("ATAR")
                if (customFlowControlWasOn) setUpOptional("ATFCSM0")
            }
            is Target.Module -> if (to.address.needsOwnFlowControl) {
                pointAtSpecialModule(to.address, customFlowControlWasOn)
            } else {
                // A header typed with 8 digits may have left other priority bits.
                val priorityUnknown = from == Target.Custom || from == Target.Unknown
                if (bus == Bus.CAN_29 && priorityUnknown && RESET_PRIORITY !in undone) setUpOptional(RESET_PRIORITY)
                setUp("ATSH${to.address.headerHex}")
                setUp("ATCRA${to.address.responseHex}")
                if (!to.address.isStandardPair) {
                    // Automatic flow control follows ISO 15765-4, whose ID pairs are 8 apart, so it
                    // may not reach this module. Clones without these commands may then miss
                    // replies longer than one frame.
                    setUpOptional("ATFCSH${to.address.requestHex}")
                    setUpOptional("ATFCSD300000") // clear to send, no block limit, no gap
                    setUpOptional("ATFCSM1")
                } else if (customFlowControlWasOn) {
                    setUpOptional("ATFCSM0")
                }
            }
            Target.Custom, Target.Unknown -> error("Not a target to point at: $to")
        }
        target = to
    }

    /**
     * Points at a module with an extended address or a manufacturer's own 29-bit IDs. Unlike with 11-bit pairs,
     * the adapter's automatic flow control must not be left to guess: it would go to an unrelated ID, or without
     * the address. So it is replaced, or turned off if it can't be.
     */
    private suspend fun pointAtSpecialModule(address: ModuleAddress, customFlowControlWasOn: Boolean) {
        if (address.bus == Bus.CAN_29) setUpForModule(address, "ATCP${address.priorityHex}", undo = RESET_PRIORITY)
        setUp("ATSH${address.headerHex}")
        setUp("ATCRA${address.responseHex}")
        val flowControl = flowControlFor(address, ::isWrite)?.joinToString("") { it.toHex2() }
        address.extendedAddress?.let {
            // No doubt may be left about the addresses that get no flow control, so ask first whether the
            // adapter knows the command, in the form that sets nothing.
            if (flowControl == null) confirmForModule(address, "ATCEA")
            setUpForModule(address, "ATCEA${it.toHex2()}", undo = "ATCEA", risky = flowControl == null)
        }
        // F1 is the default.
        address.extendedReplyAddress?.takeIf { it != ModuleAddress.TESTER }?.toHex2()?.let { reply ->
            try {
                setUpForModule(address, "ATCER$reply", undo = "ATCEA") // which puts back F1 too
            } catch (_: UnsupportedAddressException) {
                // ELM327 before 2.2 and OBDLink take the tester address for this.
                setUpForModule(address, "ATTA$reply", undo = "ATTAF1")
            }
        }

        val custom = flowControl != null && setUpOptional("ATFCSH${address.requestHex}") &&
            setUpOptional("ATFCSD$flowControl") && setUpOptional("ATFCSM1")
        if (custom) return
        setUpForModule(address, "ATCFC0", undo = "ATCFC1")
        if (customFlowControlWasOn) setUpOptional("ATFCSM0")
    }

    /**
     * Sends [command], which the module at [address] can't be reached without and which [undo] takes back before
     * the next request to anything else.
     */
    private suspend fun setUpForModule(address: ModuleAddress, command: String, undo: String, risky: Boolean = false) {
        if (undo !in undoModule) {
            undoModule[undo] = if (risky) ModuleSetting.MAYBE_MADE_AND_RISKY else ModuleSetting.MAYBE_MADE
        }
        try {
            confirmForModule(address, command)
        } catch (e: UnsupportedAddressException) {
            if (e.reply != NO_REPLY && undoModule[undo] != ModuleSetting.MADE) undoModule -= undo // nothing was set
            throw e
        }
        undoModule[undo] = ModuleSetting.MADE
    }

    /** Sends [command] and fails unless the adapter confirms it. */
    private suspend fun confirmForModule(address: ModuleAddress, command: String) {
        val lines = try {
            elm.sendUnguarded(command, options.commandTimeout)
        } catch (_: ObdTimeoutException) {
            // Some clones don't even show a prompt after a command they don't know.
            throw UnsupportedAddressException(address, command, NO_REPLY)
        }
        if (lines.any { it.trim() == "OK" }) return
        val reply = lines.joinToString(" / ").ifEmpty { "(empty reply)" }
        if (lines.any { it.trim() == "?" }) throw UnsupportedAddressException(address, command, reply)
        throw AdapterErrorException(command, reply)
    }

    /**
     * Undoes [setUpForModule]'s settings and returns the commands sent. Fails, and so does the request that needs
     * it, unless the adapter confirms each: with an address still in front, a request would mean something else.
     */
    private suspend fun undoModuleSettings(): Set<String> {
        val undone = undoModule.keys.toSet()
        for (command in undone) {
            val setting = undoModule[command]
            val lines = try {
                elm.sendUnguarded(command, options.commandTimeout)
            } catch (e: ObdTimeoutException) {
                // Silent both times: it doesn't know these commands. Otherwise, or if that would be a risky
                // mistake, only a new connection helps.
                if (setting != ModuleSetting.MAYBE_MADE) throw e
                undoModule -= command
                continue
            }
            val unknown = setting != ModuleSetting.MADE && lines.any { it.trim() == "?" }
            if (!unknown && lines.none { it.trim() == "OK" }) {
                throw AdapterErrorException(command, lines.joinToString(" / ").ifEmpty { "(empty reply)" })
            }
            undoModule -= command
        }
        return undone
    }

    /** Sets again what was typed for [sendRaw], on top of the defaults. */
    private suspend fun pointAtCustom() {
        pointAt(Target.AllEcus)
        target = Target.Unknown
        for (command in typedSettings.values) setUp(command)
        target = Target.Custom
    }

    /** Sends [command], typed for [sendRaw], which changes the [setting] of that kind. */
    private suspend fun changeSetting(setting: String, command: String, timeout: Duration): List<String> {
        target = Target.Unknown // until the adapter confirms it
        TARGET_SETTINGS.getValue(setting)?.let { undoTyped += it }
        val lines = elm.sendUnguarded(command, timeout)
        if (lines.any { it.trim() == "OK" }) {
            typedSettings.remove(setting) // the latest goes last: ATAR and ATCRA replace each other
            typedSettings[setting] = command
            target = Target.Custom
        }
        return lines
    }

    /**
     * The header the adapter uses by default for OBD requests on this protocol. Null if it couldn't say
     * which K-line or J1850 protocol it is: a typed header then stays, as a wrong one would reach no ECU.
     */
    private fun functionalHeader(): String? = when (bus) {
        Bus.CAN_11 -> ModuleAddress.FUNCTIONAL_ID.toHex3()
        Bus.CAN_29 -> "DB33F1"
        Bus.LEGACY -> when (protocolNumber) {
            '1' -> "616AF1"
            '2', '3' -> "686AF1"
            // The adapter puts the length in place of the 1. With a 0 there, it would add a fourth byte for it.
            '4', '5' -> "C133F1"
            else -> null
        }
    }

    /** Sends an AT command that must be accepted. */
    private suspend fun setUp(command: String) {
        val lines = elm.sendUnguarded(command, options.commandTimeout)
        if (lines.none { it.trim() == "OK" }) {
            throw AdapterErrorException(command, lines.joinToString(" / ").ifEmpty { "(empty reply)" })
        }
    }

    /** Sends an AT command that older or clone adapters may not know. False if they don't: carry on without it. */
    private suspend fun setUpOptional(command: String): Boolean = try {
        elm.sendUnguarded(command, options.commandTimeout).any { it.trim() == "OK" }
    } catch (e: ConnectionLostException) {
        throw e
    } catch (_: ObdException) {
        false
    }

    /** A typed command the way adapters read it: spaces and case don't matter. */
    private fun normalise(text: String): String = text.filterNot { it.isWhitespace() }.uppercase()

    /** The write guard for typed commands, from [sendRaw] and [elm]. */
    private fun checkWriteAllowed(text: String) {
        if (options.allowWrites) return
        val command = normalise(text)
        requirePlainAscii(command)
        if (isWrite(command) || HIDES_WRITES.matches(command)) throw WriteNotAllowedException(command)
    }

    /** Adapters skip control characters, so one inside a command would hide it from the write guard. */
    private fun requirePlainAscii(command: String) {
        require(command.all { it in '!'..'~' }) { "Commands can only contain plain ASCII characters" }
    }

    private fun isWrite(request: List<Int>): Boolean {
        val service = request.firstOrNull() ?: return false
        // The programming session is 02 in UDS, where bit 80 only asks the ECU not to confirm it, and 85 in KWP2000.
        val session = if (service == 0x10) request.getOrNull(1) else null
        val programmingSession = session == 0x02 || session == 0x82 || session == 0x85
        return service in WRITE_SERVICES || programmingSession
    }

    private companion object {
        /** The priority bits of standard 29-bit requests (`18DB33F1`), the adapter's default. */
        const val RESET_PRIORITY = "ATCP18"

        const val NO_REPLY = "(no reply)"

        /** SAE J1979 limit for one mode 01 request on CAN (7 data bytes with the service byte). */
        const val MAX_PIDS_PER_REQUEST = 6

        /** Grouping is given up after this many PIDs the ECU only answered on their own. */
        const val MAX_GROUPING_STRIKES = 3

        /**
         * Services that change the car's state: OBD clear codes (04) and on-board tests (08); UDS and
         * KWP2000 ECU reset (11), clear DTCs (14), security access (27), communication control (28),
         * write data (2E, 3B), I/O control (2F, 30), routines (31, 32, 38, 39), downloads, uploads and
         * file transfer (34-38), write memory (3D), DTC settings (85) and the speed of the bus (87). Also secured
         * requests (84): they carry another request, encrypted, so the guard can't tell what it does. In GM's
         * own set, which shares most of these numbers: programming mode (A5) and device control (AE), which
         * moves actuators.
         */
        val WRITE_SERVICES = setOf(
            0x04, 0x08, 0x11, 0x14, 0x27, 0x28, 0x2E, 0x2F, 0x30, 0x31, 0x32,
            0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3B, 0x3D, 0x84, 0x85, 0x87, 0xA5, 0xAE,
        )

        /**
         * Adapter commands that carry a message for the car: the keep-alive message (ATWM), flow control
         * data (ATFCSD), and OBDLink's commands to send any message once (STPX), repeatedly (STPPMA) or to
         * open a K-line connection (STIFI). They count as writes whatever the message, which the guard
         * doesn't read, unless it is [FLOW_CONTROL].
         */
        val TRANSMIT_COMMANDS = listOf("ATWM", "ATFCSD", "STPX", "STPPMA", "STIFI")

        /**
         * Flow control data that really is flow control (it starts with 3), alone or behind a CAN extended
         * address. Not behind 01 to 07, for the same reason as in [HIDES_WRITES].
         */
        val FLOW_CONTROL = Regex("ATFCSD(0[089A-F]|[1-9A-F][0-9A-F])?3.*")

        /** Adapter commands that would break this client's assumptions about the adapter's settings. */
        val UNSAFE_COMMANDS = setOf("ATZ", "ATWS", "ATD", "ATH0", "ATR0")
        val UNSAFE_PREFIXES = listOf("ATSP", "ATTP", "ATPP")

        /**
         * Adapter settings after which the write guard would misread requests: several commands on one line
         * (STBC), raw frames or J1939 (ATCAF0, protocols A to C, and OBDLink's STP presets for them),
         * new defaults, which can turn those on (ATPP and a number; ATPPS only lists them), and the CAN
         * extended addresses 01 to 07 (ATCEA, and OBDLink's STCAF with format 1 or 2). The adapter sends
         * the address in front of the request's length. A module that uses no such addresses takes it for
         * the length, and the length for the service: any request of four bytes becomes 04, clear codes.
         * To such a module, the other addresses are no length, or (10 to 1F) that of a long message, which
         * never gets complete.
         */
        val HIDES_WRITES = Regex(
            "STBC.*|ATCAF0|AT[ST]PA?[ABC]A?|STP(21|31|32|4|51|52|61|62).*|ATPP[0-9A-F].*|" +
                "(ATCEA|STCAF0*[12],?)0*[1-7]",
        )

        /**
         * Adapter commands that change where requests go or which replies are shown, each with the command
         * that undoes it; null if setting the header and ATAR does. ATCFC comes before ATCF, its prefix.
         */
        val TARGET_SETTINGS = mapOf(
            "ATSH" to null, "ATCRA" to null, "ATAR" to null, "ATSR" to null, "ATRA" to null,
            "ATCFC" to "ATCFC1", "ATCF" to "ATCRA", "ATCM" to "ATCRA", "ATCP" to "ATCP18", "ATTA" to "ATTAF1",
            "ATFCSH" to "ATFCSM0", "ATFCSD" to "ATFCSM0", "ATFCSM" to "ATFCSM0",
            "ATCEA" to "ATCEA", "STCAF" to "STCAF0",
        )

        /** The main ECU's response: the engine has the lowest address (7E8, 18DAF110, 10). */
        fun primary(responses: List<EcuResponse>): EcuResponse = responses.minBy { it.ecu }

        /** Turns a reply without any ECU data into the right exception. */
        fun errorFor(command: String, lines: List<String>): ObdException = when {
            lines.isEmpty() -> AdapterErrorException(command, "(empty reply)")
            lines.any { it.startsWith("NO DATA") } -> NoDataException(command)
            else -> AdapterErrorException(command, lines.joinToString(" / "))
        }

        /**
         * A positive reply to [request]: service + 0x40, and for modes 01, 02, 06 and 09 the same PID.
         * Checking the PID also catches a reply that belongs to a different request.
         */
        fun EcuResponse.isPositiveFor(vararg request: Int): Boolean {
            if (data.firstOrNull() != request[0] + 0x40) return false
            return when (request[0]) {
                0x01, 0x02, 0x06, 0x09 -> request.size < 2 || data.getOrNull(1) == request[1]
                0x22 -> request.size < 3 || (data.getOrNull(1) == request[1] && data.getOrNull(2) == request[2])
                // UDS sub-functions are echoed (the suppress-reply bit 80 is not).
                0x10, 0x19, 0x3E -> request.size < 2 || data.getOrNull(1) == (request[1] and 0x7F)
                else -> true
            }
        }
    }
}

/** The voltage in an `ATRV` reply, `12.6V`; null if no line is one. */
internal fun parseVoltage(lines: List<String>): Double? = lines.firstNotNullOfOrNull { line ->
    VOLTAGE.matchEntire(line.trim())?.groupValues?.get(1)?.toDoubleOrNull()
}

/** `12.6V`; whole volts and a space before the unit are tolerated. */
private val VOLTAGE = Regex("""(\d{1,2}(?:\.\d{1,2})?) ?V""", RegexOption.IGNORE_CASE)

/** The VIN in a mode 09 PID 02 reply (`49 02 <count> …`); null if it isn't 17 characters. */
internal fun decodeVin(data: List<Int>): String? {
    val vin = data.drop(3).filter { it in 0x21..0x7E }.map { it.toChar() }.joinToString("")
    return vin.takeLast(17).takeIf { it.length == 17 }
}

/**
 * Splits a reply to a multi-PID request, `41 0C 1A F8 0D 39 …`, into decoded values, in any order.
 * Null if its first PID wasn't asked for: a reply to another request. Stops at a byte that isn't a
 * requested PID (padding from some clones) or at a truncated value.
 */
internal fun splitMultiPidReply(data: List<Int>, requested: Collection<Int>): Map<Int, PidValue>? {
    if (data.size >= 2 && data[1] !in requested) return null
    val values = LinkedHashMap<Int, PidValue>()
    var i = 1
    while (i < data.size) {
        val pid = data[i]
        if (pid !in requested) break
        val spec = Pids[pid] ?: break
        val end = i + 1 + spec.byteCount
        if (end > data.size) break
        values[pid] = spec.decode(data.subList(i + 1, end)) ?: break
        i = end
    }
    return values
}
