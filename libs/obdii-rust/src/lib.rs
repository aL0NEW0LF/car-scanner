//! OBD-II for ELM327-compatible adapters (USB, Bluetooth, Wi-Fi), built for the
//! quirks of cheap clone adapters.
//!
//! Work in progress: nothing is implemented yet. See the
//! [repository](https://github.com/aL0NEW0LF/car-scanner) for the plan.

#[cfg_attr(
    not(test),
    expect(dead_code, reason = "used by the client, which isn't ported yet")
)]
mod frame_parser;
mod hex;
