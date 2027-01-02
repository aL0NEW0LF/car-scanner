//! Where a typed request goes. A port of the Android app's `ConsoleSettings.kt`.

use super::plain;
use crate::t;
use crate::words::Text;

/// The library's settings of where requests go and which replies are shown (`client/target.rs`). `ATCFC`
/// comes before `ATCF`, its prefix.
pub(super) const KINDS: [&str; 15] = [
    "ATSH", "ATCRA", "ATAR", "ATSR", "ATRA", "ATCFC", "ATCF", "ATCM", "ATCP", "ATTA", "ATFCSH",
    "ATFCSD", "ATFCSM", "ATCEA", "STCAF",
];

/// OBDLink's `STPX H:7E1, L:4` asks for 4 bytes, typed as the next command: they go to 7E1.
const DATA_ANNOUNCED: &str = "STPX";

/// The others only choose the replies that are shown.
const DIRECTING: [&str; 5] = ["ATSH", "ATCP", "ATCEA", "STCAF", DATA_ANNOUNCED];

/// These put the adapter's defaults back.
const DEFAULTS: [&str; 3] = ["ATCP18", "ATCEA", "STCAF0"];

/// The adapter settings typed on the Console. The library keeps them for one connection only: once that is
/// lost, a request meant for one module would go to every computer of the car. So the first request after
/// that is held back, for the user to know.
///
/// Each is a kind, such as `ATSH`, with the command, in the order typed.
#[derive(Debug, Default, Clone)]
pub struct Settings {
    /// Those of the connection in use, which the adapter confirmed.
    applied: Vec<(&'static str, String)>,
    /// Those of lost connections, until the user was told on trying to send something.
    lost: Vec<(&'static str, String)>,
}

impl Settings {
    /// `command` got this `reply`; `None` if there was none, or if it wasn't sent.
    pub fn after(&mut self, command: &str, reply: Option<&[String]>) {
        let sent = plain(command);
        // What follows an STPX that announced data was that data.
        remove(&mut self.applied, DATA_ANNOUNCED);
        let Some(kind) = kind_of(&sent) else { return };
        let confirmation = if kind == DATA_ANNOUNCED { "DATA" } else { "OK" };
        let mut answers = reply.into_iter().flatten();
        if answers.any(|line| line.trim() == confirmation) {
            remove(&mut self.lost, kind);
            set(&mut self.applied, kind, sent);
        }
    }

    /// The connection is gone, maybe while `sending`, whose effect isn't known then.
    pub fn connection_lost(&mut self, sending: Option<&str>) {
        for (kind, setting) in std::mem::take(&mut self.applied) {
            set(&mut self.lost, kind, setting);
        }
        let sending = sending.map(plain);
        if let Some(sent) = sending
            && let Some(kind) = kind_of(&sent)
        {
            set(&mut self.lost, kind, sent);
        }
    }

    /// Whether the user must first be told that some settings no longer apply to `command`.
    pub fn holds_back(&self, command: &str) -> bool {
        !self.lost.is_empty() && is_request(&plain(command))
    }

    /// Those that no longer apply, as the user would type them. From now on the user knows it.
    pub fn take_lost(&mut self) -> String {
        list(&std::mem::take(&mut self.lost))
    }

    /// Those of this connection, if there are any.
    pub fn applied(&self) -> Option<String> {
        (!self.applied.is_empty()).then(|| list(&self.applied))
    }

    /// Where `command` goes, as a sentence; `None` if it carries its own header, or is for the adapter.
    pub fn destination(&self, command: &str) -> Option<Text> {
        let sent = plain(command);
        if !is_request(&sent) || has_own_header(&sent) {
            return None;
        }
        let directing = self.applied.iter().filter(|(kind, setting)| {
            DIRECTING.contains(kind) && !DEFAULTS.contains(&setting.as_str())
        });
        let directing: Vec<_> = directing.cloned().collect();
        Some(if directing.is_empty() {
            t!("It goes to every computer that takes standard requests: no header (ATSH) is set.")
        } else {
            t!(
                "It goes where the settings typed before send it: {settings}.",
                settings = list(&directing)
            )
        })
    }
}

fn kind_of(sent: &str) -> Option<&'static str> {
    if sent.starts_with(DATA_ANNOUNCED) {
        let has_length = sent.contains("XL:") || sent.contains(",L:");
        return has_length.then_some(DATA_ANNOUNCED);
    }
    KINDS.into_iter().find(|kind| sent.starts_with(kind))
}

/// Whether it is for the car. The other commands that start with AT or ST are for the adapter.
fn is_request(sent: &str) -> bool {
    let carries_one = ["STPX", "STPPMA", "STIFI"];
    carries_one.iter().any(|start| sent.starts_with(start))
        || !(sent.starts_with("AT") || sent.starts_with("ST"))
}

/// STPX without `H:` uses the one of ATSH.
fn has_own_header(sent: &str) -> bool {
    sent.starts_with("STPPMA")
        || sent.starts_with("STIFI")
        || (sent.starts_with("STPX") && sent.contains("H:"))
}

fn remove(settings: &mut Vec<(&'static str, String)>, kind: &str) {
    settings.retain(|(known, _)| *known != kind);
}

/// Each kind counts once, where it was typed last.
fn set(settings: &mut Vec<(&'static str, String)>, kind: &'static str, setting: String) {
    remove(settings, kind);
    settings.push((kind, setting));
}

fn list(settings: &[(&'static str, String)]) -> String {
    let settings: Vec<&str> = settings.iter().map(|(_, setting)| &**setting).collect();
    settings.join(", ")
}
