package io.github.al0new0lf.obd

/** Base class of every error reported by this library. */
public open class ObdException(message: String, cause: Throwable? = null) : Exception(message, cause)

/** The link to the adapter is gone: Bluetooth dropped, adapter unplugged, socket closed. */
public class ConnectionLostException(
    message: String = "The connection to the adapter was lost",
    cause: Throwable? = null,
) : ObdException(message, cause)

/** The adapter didn't finish its reply (no `>` prompt) in time. */
public class ObdTimeoutException(public val command: String) :
    ObdException("No complete reply to $command in time")

/**
 * The adapter answered `NO DATA`: no ECU replied while it waited (unsupported request, or the ignition is off). One may
 * still have carried out the request, and replied too late.
 */
public class NoDataException(public val command: String) : ObdException("NO DATA for $command")

/**
 * The adapter reported an error instead of data (`CAN ERROR`, `BUS INIT: ...ERROR`, `?`, `STOPPED`…),
 * or the reply could not be understood. [reply] holds the adapter's lines, separated by " / ".
 */
public open class AdapterErrorException(public val command: String, public val reply: String) :
    ObdException("$command: $reply")

/**
 * The adapter refused [command], which only some kinds of [ModuleAddress] need: `ATCEA` for extended
 * addresses, for example. Nothing was sent to the module. Modules at other kinds of address can still answer.
 */
public class UnsupportedAddressException(public val address: ModuleAddress, command: String, reply: String) :
    AdapterErrorException(command, reply)

/**
 * Only the start of a module's reply arrived. The rest needs a flow control message, which isn't sent to
 * this module (see [DiagnosticModule]) or which the adapter can't send as it is needed here.
 */
public class LongReplyException(command: String, reply: String) : AdapterErrorException(command, reply)

/** The ECU refused the request with a negative response (`7F <service> <code>`). */
public class NegativeResponseException(public val service: Int, public val code: Int) :
    ObdException("ECU refused service ${service.toHex2()}: ${describe(code)} (${code.toHex2()})") {

    private companion object {
        fun describe(code: Int): String = when (code) {
            0x10 -> "general reject"
            0x11 -> "service not supported"
            0x12 -> "sub-function not supported"
            0x13 -> "wrong message length or format"
            0x14 -> "response too long"
            0x21 -> "busy, repeat request"
            0x22 -> "conditions not correct"
            0x24 -> "request sequence error"
            0x31 -> "request out of range"
            0x33 -> "security access denied"
            0x7E -> "sub-function not supported in active session"
            0x7F -> "service not supported in active session"
            else -> "negative response"
        }
    }
}

/**
 * [ObdClient.clearTroubleCodes] didn't reach every ECU: those in [cleared] confirmed it, those in [missing] refused, or
 * may not have done it. If none confirmed it, at least one refused while the answer of another got lost.
 */
public class IncompleteClearException(public val cleared: List<String>, public val missing: List<MissingAnswer>) :
    ObdException(
        "Fault codes cleared by ${cleared.joinToString().ifEmpty { "none" }}, not confirmed by " +
            missing.joinToString { "${it.ecu.ifEmpty { "an unknown ECU" }} (${it.reason})" },
    )

/**
 * One attempt by [ObdClient.connect] to reach the car: the protocol selected and why it failed, e.g.
 * [NoDataException] (no ECU replied), [AdapterErrorException] (`BUS INIT: ...ERROR`,
 * `UNABLE TO CONNECT`…) or [ObdTimeoutException] (the adapter itself didn't finish its reply).
 */
public data class ProtocolAttempt(val protocol: ObdProtocol, val error: ObdException)

/**
 * The adapter works, but no ECU gave a usable answer on any protocol tried. Usually the ignition is
 * off.
 *
 * @property attempts every attempt made, in order, to tell a silent car from a bus that failed to
 *   initialise. A protocol is tried more than once.
 */
public class EcuNotRespondingException(public val attempts: List<ProtocolAttempt> = emptyList()) :
    ObdException(
        "The adapter answered but no ECU did. Is the ignition on?" +
            attempts.map { "${it.protocol.displayName}: ${it.error.message}" }.distinct()
                .joinToString("; ").let { if (it.isEmpty()) "" else " ($it)" },
    )

/**
 * A command that can change the car's state (clearing fault codes, writing data, running routines…), or
 * an adapter setting that would hide one, was blocked because [ObdOptions.allowWrites] is false.
 */
public class WriteNotAllowedException(public val command: String) :
    ObdException("$command can change the car's state; enable ObdOptions.allowWrites to send it")
