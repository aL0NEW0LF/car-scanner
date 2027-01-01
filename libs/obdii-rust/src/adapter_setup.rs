use std::time::Duration;

use crate::{Elm327, ObdError};

// Headers show which ECU sent each reply; needed to tell apart engine, gearbox, ABS… replies.
const HEADERS_ON: &str = "ATH1";
const SETTINGS: [&str; 5] = ["ATE0", "ATL0", "ATS0", "ATAT1", HEADERS_ON];

const RESET_TIMEOUT: Duration = Duration::from_secs(5);

/// A reset takes 0.5 to 2 s. If it takes longer than this, its banner is recognised later.
const LATE_REPLY_WAIT: Duration = Duration::from_millis(1_500);
const RESET_ATTEMPTS: usize = 2;
const SETTINGS_ATTEMPTS: usize = 3;
const MAX_OLD_REPLIES: usize = 4;

/// What a [`ReplayTransport`](crate::ReplayTransport) answers to `command` where the recorded client
/// didn't send it. These go out more often, or at all, only if a reply leaves a doubt. The answers
/// say nothing new, so that the connection goes on as recorded.
pub(crate) fn reply_in_replay(command: &[u8]) -> Option<&'static str> {
    let command = std::str::from_utf8(command).ok()?.trim_ascii();
    match command {
        "ATZ" => Some("\r>"),
        "ATD" => Some("OK\r\r>"),
        _ => SETTINGS.contains(&command).then_some("OK\r\r>"),
    }
}

/// The start of connecting: brings the adapter to its defaults, whatever an earlier connection
/// left it doing, and then to the settings that the client reads replies with.
///
/// An adapter keeps working after its link is closed. It may still be searching for the
/// protocol, its last reply may still be on the way, and it keeps the header of the module it
/// was pointed at. So a reply to `ATZ` only counts if it looks like one. An adapter answers in
/// order: once the banner of the last `ATZ` is there, nothing older can follow. If it was that
/// of an earlier one, another comes, and shows up among the settings.
///
/// An adapter that answers as expected gets no more commands than it needs.
pub(crate) struct AdapterSetup<'a> {
    elm: &'a Elm327,
    command_timeout: Duration,
    /// What the adapter calls itself, e.g. "ELM327 v2.1"; `None` if it didn't say.
    pub version: Option<String>,
    /// Whether the adapter confirmed that it is at its defaults: no header, filter or address of
    /// a module.
    pub at_defaults: bool,
    /// Whether the adapter accepted `ATH1`.
    pub headers_on: bool,
    /// Whether the adapter has finished a reply yet.
    answers: bool,
}

impl<'a> AdapterSetup<'a> {
    pub fn new(elm: &'a Elm327, command_timeout: Duration) -> Self {
        Self {
            elm,
            command_timeout,
            version: None,
            at_defaults: false,
            headers_on: false,
            answers: false,
        }
    }

    pub async fn reset(&mut self) -> Result<(), ObdError> {
        self.elm.settle().await?;
        for _ in 0..RESET_ATTEMPTS {
            let Some(mut reply) = self.ask_within("ATZ", RESET_TIMEOUT).await? else {
                // Some adapters never finish their reply to it.
                if let Some(reply) = self.ask("ATI").await? {
                    self.read_version(&reply);
                }
                return if self.answers {
                    self.restore_defaults().await
                } else {
                    Ok(())
                };
            };
            let mut old_replies = 0;
            loop {
                if is_banner(&reply) {
                    self.note_reset(&reply);
                    return Ok(());
                }
                // An old reply, or that to what was left of the command when the adapter was too
                // busy to read it.
                if old_replies == MAX_OLD_REPLIES {
                    break;
                }
                old_replies += 1;
                match self.elm.next_reply(LATE_REPLY_WAIT).await? {
                    Some(next) => reply = next,
                    None => break,
                }
            }
        }
        self.restore_defaults().await // maybe a clone without a banner
    }

    /// Fails with a timeout if the adapter hasn't answered anything by then.
    pub async fn configure(&mut self) -> Result<(), ObdError> {
        let was_silent = !self.answers;
        self.send_settings().await?;
        if was_silent && self.answers && !self.at_defaults {
            self.restore_defaults().await?; // it is back
            if self.at_defaults {
                self.send_settings().await?;
            }
        }
        Ok(())
    }

    async fn send_settings(&mut self) -> Result<(), ObdError> {
        for attempt in 1..=SETTINGS_ATTEMPTS {
            let mut applied = true;
            for command in SETTINGS {
                applied = self.apply_setting(command).await? || attempt == SETTINGS_ATTEMPTS;
                if !applied {
                    break;
                }
            }
            if applied {
                break;
            }
        }
        Ok(())
    }

    /// False if the adapter turned out to be still resetting: the settings before this one are
    /// lost.
    async fn apply_setting(&mut self, command: &str) -> Result<bool, ObdError> {
        let reply = self.ask(command).await?;
        // Three commands without a reply, the reset among them: each of the many to come would
        // take as long again.
        if !self.answers {
            return Err(ObdError::Timeout {
                command: command.to_owned(),
            });
        }
        if let Some(reply) = reply.as_ref().filter(|reply| is_banner(reply)) {
            self.note_reset(reply);
            self.reply_after_banner().await?;
            return Ok(false);
        }
        if command == HEADERS_ON {
            self.headers_on = reply.is_some_and(|reply| is_ok(&reply));
        }
        Ok(true)
    }

    /// `ATD` does what a reset does to the settings.
    async fn restore_defaults(&mut self) -> Result<(), ObdError> {
        for _ in 0..RESET_ATTEMPTS {
            let Some(mut reply) = self.ask("ATD").await? else {
                return Ok(());
            };
            if is_banner(&reply) {
                self.read_version(&reply);
                reply = self.reply_after_banner().await?.unwrap_or_default();
            }
            if is_ok(&reply) {
                self.at_defaults = true;
                return Ok(());
            }
        }
        Ok(())
    }

    /// The reply to the command that got the banner of an earlier one; `None` if the adapter
    /// seems to have missed it.
    async fn reply_after_banner(&self) -> Result<Option<Vec<String>>, ObdError> {
        for _ in 0..MAX_OLD_REPLIES {
            match self.elm.next_reply(LATE_REPLY_WAIT).await? {
                Some(reply) if is_banner(&reply) => {}
                Some(reply) => return Ok(Some(reply)),
                None => {
                    self.elm.mark_desynchronised().await; // in case it does come
                    return Ok(None);
                }
            }
        }
        Ok(None)
    }

    fn note_reset(&mut self, reply: &[String]) {
        self.at_defaults = true;
        self.read_version(reply);
    }

    fn read_version(&mut self, reply: &[String]) {
        if let Some(version) = reply.iter().find_map(|line| elm_version(line)) {
            self.version = Some(version.to_owned());
        }
    }

    async fn ask(&mut self, command: &str) -> Result<Option<Vec<String>>, ObdError> {
        self.ask_within(command, self.command_timeout).await
    }

    /// The reply to `command`; `None` if the adapter doesn't finish one.
    async fn ask_within(
        &mut self,
        command: &str,
        timeout: Duration,
    ) -> Result<Option<Vec<String>>, ObdError> {
        match self.elm.send_timeout(command, timeout).await {
            Ok(reply) => {
                self.answers = true;
                Ok(Some(reply))
            }
            Err(ObdError::Timeout { .. }) => Ok(None),
            Err(error) => Err(error),
        }
    }
}

fn is_ok(reply: &[String]) -> bool {
    reply.iter().any(|line| line == "OK")
}

/// Clones have their own: "OBDII v1.5", "ELM 327". No reply to another command that matters
/// looks like it.
fn is_banner(reply: &[String]) -> bool {
    reply.iter().any(|line| {
        let line = line.to_ascii_uppercase();
        line.contains("ELM") || line.contains("OBD") || has_version_number(&line)
    })
}

/// A word that starts like "V1.5" or "V 2.1".
fn has_version_number(line: &str) -> bool {
    line.match_indices('V').any(|(at, _)| {
        let starts_a_word = !line[..at].ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_');
        let rest = &line[at + 1..];
        let rest = rest.strip_prefix(char::is_whitespace).unwrap_or(rest);
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        let decimals = rest[digits..].strip_prefix('.');
        starts_a_word
            && digits > 0
            && decimals.is_some_and(|decimals| decimals.starts_with(|c: char| c.is_ascii_digit()))
    })
}

/// "ELM327 v2.1" in a line that holds it.
fn elm_version(line: &str) -> Option<&str> {
    // The same length as `line`, as only ASCII letters change.
    let start = line.to_ascii_uppercase().find("ELM327")?;
    let found = &line[start..];
    let number = found["ELM327".len()..].trim_start();
    let number = number.strip_prefix(['v', 'V']).unwrap_or(number);
    let digits = number
        .bytes()
        .take_while(|b| b.is_ascii_digit() || *b == b'.')
        .count();
    let end = found.len() - number.len() + digits;
    (digits > 0).then(|| &found[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn banners_are_recognised() {
        for banner in [
            "ELM327 v1.5",
            "OBDII v1.5",
            "ELM 327",
            "vLinker v 2.2",
            "elm327",
        ] {
            assert!(is_banner(&[banner.to_owned()]), "{banner}");
        }
        for other in [
            "OK",
            "?",
            "NO DATA",
            "12.4V",
            "V",
            "7E803410D39",
            "STOPPED",
            "AV1.5",
            "V12",
        ] {
            assert!(!is_banner(&[other.to_owned()]), "{other}");
        }
    }

    #[test]
    fn versions_are_found() {
        assert_eq!(elm_version("ELM327 v2.1"), Some("ELM327 v2.1"));
        assert_eq!(elm_version("Ω elm327v1.5 clone"), Some("elm327v1.5"));
        assert_eq!(elm_version("ELM327 v1.4b"), Some("ELM327 v1.4"));
        assert_eq!(elm_version("ELM327"), None);
        assert_eq!(elm_version("OBDII v1.5"), None);
    }
}
