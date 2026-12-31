package io.github.al0new0lf.obd.simulator

/** Which adapter a [SimulatedElm327] is: what it says it is, and which commands it knows. */
public enum class SimulatedAdapter(internal val version: String) {
    /** Knows the ELM327's commands and answers `?` to the others. */
    ELM327("ELM327 v2.1"),

    /** An STN chip, as in OBDLink adapters: also names its firmware (`STI`) and hardware (`STDI`). */
    STN2120("ELM327 v1.4b"),

    /** Claims to be a v2.1 but refuses extended addressing (`AT CEA`) and custom flow control (`AT FC`). */
    LIMITED_CLONE("ELM327 v2.1"),

    /** Like [LIMITED_CLONE], but a command it doesn't know gets no answer at all, not even the prompt. */
    SILENT_CLONE("ELM327 v2.1"),
}
