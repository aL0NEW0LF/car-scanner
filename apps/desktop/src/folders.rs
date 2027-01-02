//! Where the system wants an app to keep its files.

use std::path::PathBuf;

const NAME: &str = if cfg!(any(windows, target_os = "macos")) {
    "Car Scanner"
} else {
    "car-scanner"
};

/// Not in tests: they must not see or touch what the user has.
#[cfg(not(test))]
pub fn trips() -> PathBuf {
    // Without such a folder, which is hardly possible, recording says that it can't write.
    dirs::data_local_dir()
        .unwrap_or_default()
        .join(NAME)
        .join("trips")
}

pub fn settings_file() -> Option<PathBuf> {
    Some(dirs::config_local_dir()?.join(NAME).join("settings.json"))
}
