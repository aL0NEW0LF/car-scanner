package io.github.al0new0lf.obd.simulator

import io.github.al0new0lf.obd.ModuleAddress

/** Built-in simulated adapters, so an app can be developed and demoed without a car. */
public enum class DemoScenario(public val displayName: String, public val description: String) {
    IBIZA_RUNNING(
        displayName = "Demo · Ibiza 1.2 engine running",
        description = "Simulated ELM327 v2.1 and engine ECU: live data on a drive loop, 2 stored + 1 pending fault code; " +
            "gearbox, ABS, airbag, body and cluster modules answer UDS",
    ),
    CODES_CLEARED(
        displayName = "Demo · codes just cleared",
        description = "Same car, but its engine fault codes were cleared just before you connected, as a seller " +
            "might do: the light is off and the self-tests start again. The other modules keep their codes",
    ),
    FLAKY_CLONE(
        displayName = "Demo · flaky clone adapter",
        description = "Same car, but the adapter is slow, drops some replies and rejects some AT commands",
    ),
    IGNITION_OFF(
        displayName = "Demo · ignition off",
        description = "The adapter answers but the car doesn't (tests the error path)",
    ),
    CAN_29_BIT(
        displayName = "Demo · car on 29-bit CAN",
        description = "The same engine in a car with longer module addresses, as many Hondas, Fiats and Volvos have: " +
            "gearbox, ABS and battery modules answer UDS",
    ),
    GEARBOX_FAULT(
        displayName = "Demo · gearbox fault",
        description = "The Ibiza with nothing wrong in its engine: the gearbox ECU turned on the check-engine light, " +
            "with 1 stored + 1 pending fault code of its own",
    ),
    ;

    /**
     * The request / reply address pairs of the simulated car's modules (engine, gearbox, ABS, airbag,
     * body, instrument cluster), to pass to `ObdClient.scanModules`. Outside 7E0-7E7 they are made up
     * for the demo, not taken from a real car.
     *
     * The cars on 11-bit CAN have one module more, not listed here, to try extended addresses with: `6F1:40/640:F1`.
     */
    public val moduleAddresses: List<ModuleAddress>
        get() = if (this == CAN_29_BIT) SimulatedModule.DEMO_CAR_29_BIT_ADDRESSES else SimulatedModule.DEMO_CAR_ADDRESSES
}
