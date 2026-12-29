package io.github.al0new0lf.obd.simulator

/**
 * The adapter's settings of where requests go and which replies come back, and what they mean for the simulated
 * car's modules. New ones are the adapter's defaults.
 */
internal class SimulatedAddressing(private val on29Bit: Boolean) {

    private var header = if (on29Bit) 0xDB33F1 else 0x7DF
    private var priority = 0x18
    private var receiveFilter: String? = null // AT CRA pattern, X = any digit; null = automatic
    private var extendedAddress: Int? = null
    private var extendedReceiveAddress = TESTER
    private var testerAddress = TESTER
    private var flowControl = true
    private var flowControlMode = 0
    private var flowControlHeader: Int? = null
    private var flowControlData: List<Int>? = null

    /** The CAN ID of requests. An 11-bit one takes the last 11 bits of the header. */
    private val requestId: Int get() = if (on29Bit) (priority shl 24) or header else header and 0x7FF

    /** Requests go to every OBD-II ECU, not to one module. */
    val isFunctional: Boolean get() = requestId == if (on29Bit) 0x18DB33F1 else 0x7DF

    /** Carries out [cmd], an AT command without the AT. False if it is another command, or can't be done now. */
    fun set(cmd: String): Boolean {
        fun number(prefix: Int) = cmd.substring(prefix).toLong(16).toInt()
        when {
            SET_HEADER.matches(cmd) -> {
                header = number(2) and 0xFFFFFF
                if (cmd.length == 10) priority = number(2) ushr 24 and 0x1F
            }
            PRIORITY.matches(cmd) -> priority = number(2) and 0x1F
            cmd == "CRA" || cmd == "AR" -> receiveFilter = null
            RECEIVE_ADDRESS.matches(cmd) -> receiveFilter = cmd.substring(3)
            cmd == "CEA" -> {
                extendedAddress = null
                extendedReceiveAddress = TESTER
            }
            EXTENDED_ADDRESS.matches(cmd) -> extendedAddress = number(3)
            FLOW_CONTROL.matches(cmd) -> flowControl = cmd.last() == '1'
            TESTER_ADDRESS.matches(cmd) -> {
                testerAddress = number(2)
                extendedReceiveAddress = testerAddress // a v2.1 has no command of its own for it (AT CER)
            }
            FLOW_CONTROL_HEADER.matches(cmd) -> flowControlHeader = number(4)
            FLOW_CONTROL_DATA.matches(cmd) -> flowControlData = cmd.substring(4).chunked(2).map { it.toInt(16) }
            FLOW_CONTROL_MODE.matches(cmd) -> {
                // Mode 1 sends a user-defined frame, so it needs its header and data first.
                if (cmd.last() == '1' && (flowControlHeader == null || flowControlData == null)) return false
                flowControlMode = cmd.last().digitToInt()
            }
            else -> return false
        }
        return true
    }

    /**
     * The message [module] finds in the frame that carries [request]; null if none. That is another one than
     * [request] when only one of them, the adapter or the module, uses an extended address.
     */
    fun receivedBy(module: SimulatedModule, request: List<Int>): List<Int>? {
        if (module.requestId != requestId && !(module.isObdEcu && isFunctional)) return null
        val frame = listOfNotNull(extendedAddress) + request.size + request
        val address = module.extendedAddress
        if (address != null && frame.first() != address) return null
        val message = if (address == null) frame else frame.drop(1)
        val length = message.firstOrNull()?.takeIf { it in 1..7 } ?: return null
        return (message.drop(1) + List(8) { 0 }).take(length)
    }

    /** Whether the receive filters let through [module]'s replies. */
    fun shows(module: SimulatedModule): Boolean {
        val passesExtended = extendedAddress == null || (module.extendedAddress != null && extendedReceiveAddress == TESTER)
        val digits = idDigits(module.responseId)
        val pattern = receiveFilter ?: if (on29Bit) "18DAF1XX" else return passesExtended && module.responseId in 0x7E8..0x7EF
        return passesExtended && pattern.length == digits.length &&
            pattern.indices.all { pattern[it] == 'X' || pattern[it] == digits[it] }
    }

    /** Whether [module] gets the message that makes it send the rest of a long reply. */
    fun flowControlReaches(module: SimulatedModule): Boolean = flowControl && when (flowControlMode) {
        1 -> {
            val data = flowControlData.orEmpty()
            flowControlHeader == module.requestId &&
                (module.extendedAddress?.let { data.firstOrNull() == it && data.getOrNull(1) == 0x30 } ?: (data.firstOrNull() == 0x30))
        }
        // Automatic: to the ID that belongs to the reply's in the standard, without an address in front.
        else -> module.extendedAddress == null && module.requestId == if (on29Bit) {
            val ecu = module.responseId and 0xFF
            0x18DA0000 or (ecu shl 8) or TESTER
        } else {
            module.responseId - 8
        }
    }

    companion object {
        const val TESTER = 0xF1

        /** 7E8, or 18DAF110. */
        fun idDigits(id: Int): String = id.toString(16).uppercase().padStart(3, '0')

        private val SET_HEADER = Regex("SH([0-9A-F]{3}|[0-9A-F]{6}|[0-9A-F]{8})")
        private val PRIORITY = Regex("CP[0-9A-F]{2}")
        private val RECEIVE_ADDRESS = Regex("CRA([0-9A-FX]{3}|[0-9A-FX]{8})")
        private val EXTENDED_ADDRESS = Regex("CEA[0-9A-F]{2}")
        private val TESTER_ADDRESS = Regex("TA[0-9A-F]{2}")
        private val FLOW_CONTROL = Regex("CFC[01]")
        private val FLOW_CONTROL_HEADER = Regex("FCSH([0-9A-F]{3}|[0-9A-F]{8})")
        private val FLOW_CONTROL_DATA = Regex("FCSD([0-9A-F]{2}){1,5}")
        private val FLOW_CONTROL_MODE = Regex("FCSM[0-2]")
    }
}
