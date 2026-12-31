package io.github.al0new0lf.obd.signalsets

/*
 * Signal sets are written by many people and downloaded: whatever one says, and whatever the client is allowed
 * to send, reading a value must leave the car as it was. SignalCommand.address has a value only for what passes here.
 */

/** The services that read by identifier, each with its highest one. */
private val READ_SERVICES = mapOf(0x01 to 0xFF, 0x21 to 0xFF, 0x22 to 0xFFFF)

/**
 * The sessions a file may switch a module to: UDS's default (01) and extended ones (03), KWP2000's standard one
 * (81), those that Renault and Nissan (C0) and Mitsubishi (92) read values in, and 00, which is no session but which
 * Ford files name to end one. All the others are refused, not only the programming ones (02, 82, 85): in
 * the makers' own ranges nothing says what a session is for.
 */
private val HARMLESS_SESSIONS = setOf(0x00, 0x01, 0x03, 0x81, 0x92, 0xC0)

/** Whether sending this command, with its sessions, only reads: a request it could be written as, and nothing else. */
internal val SignalCommand.onlyReads: Boolean
    get() = identifier in 0..(READ_SERVICES[service] ?: -1) &&
        listOfNotNull(diagnosticSession, sessionAfter).all { it in HARMLESS_SESSIONS }
