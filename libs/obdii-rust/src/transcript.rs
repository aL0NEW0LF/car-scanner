//! Recorded sessions, and the text format they are saved in.

mod redaction;
#[cfg(test)]
mod tests;
mod typed_vin;
mod vin_replies;

use std::error::Error;
use std::fmt::{self, Write as _};
use std::str::FromStr;
use std::time::Duration;

const HEADER: &str = "obd-transcript";
const FORMAT_VERSION: u32 = 1;

/// One thing that happened on the link to the adapter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranscriptEvent {
    /// When, from the start of the recording. Saved in whole milliseconds.
    pub at: Duration,
    /// What happened.
    pub kind: TranscriptEventKind,
}

/// What happened on the link, and the bytes that went over it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TranscriptEventKind {
    /// Written by the client to the adapter (`TX` in the file).
    Sent(Vec<u8>),
    /// Read from the adapter: one piece, as the transport delivered it (`RX` in the file).
    Received(Vec<u8>),
    /// The transport reported that the link is gone (`LOST` in the file).
    ConnectionLost,
}

impl TranscriptEvent {
    /// `data` was sent to the adapter, for example `"010C\r"`.
    pub fn sent(at: Duration, data: impl Into<Vec<u8>>) -> Self {
        Self {
            at,
            kind: TranscriptEventKind::Sent(data.into()),
        }
    }

    /// `data` came from the adapter.
    pub fn received(at: Duration, data: impl Into<Vec<u8>>) -> Self {
        Self {
            at,
            kind: TranscriptEventKind::Received(data.into()),
        }
    }

    /// The link was lost.
    pub fn connection_lost(at: Duration) -> Self {
        Self {
            at,
            kind: TranscriptEventKind::ConnectionLost,
        }
    }

    pub(crate) fn sent_data(&self) -> Option<&[u8]> {
        match &self.kind {
            TranscriptEventKind::Sent(data) => Some(data),
            _ => None,
        }
    }

    pub(crate) fn received_data(&self) -> Option<&[u8]> {
        match &self.kind {
            TranscriptEventKind::Received(data) => Some(data),
            _ => None,
        }
    }
}

/// A recorded session with an adapter: every byte sent and received, and when.
///
/// Record one with [`RecordingTransport`](crate::RecordingTransport) and replay it with
/// [`ReplayTransport`](crate::ReplayTransport). `to_string()` and `parse()` turn it into text and
/// back. The Kotlin library and the Android app use the same format. It can be read in a bug
/// report:
///
/// ```text
/// obd-transcript 1
/// meta adapter "OBDII v1.5"
///    0 TX "ATZ\r"
///  640 RX "ATZ\r\r\rELM327 v1.5\r\r>"
/// 5000 LOST
/// ```
///
/// Times are milliseconds from the start. `TX` was sent to the adapter, `RX` came from it, and
/// `LOST` is the link failing. In quotes, `\r`, `\n`, `\t`, `\\`, `\"` and `\xHH` stand for the
/// bytes that can't be written as they are. Lines that start with `#` are comments.
///
/// **The VIN is personal data**: call [`with_vin_redacted`](Self::with_vin_redacted) before you
/// share or store a transcript.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Transcript {
    /// What happened, in order.
    pub events: Vec<TranscriptEvent>,
    metadata: Vec<(String, String)>,
}

impl Transcript {
    /// A transcript of `events`, without metadata.
    pub fn new(events: Vec<TranscriptEvent>) -> Self {
        Self {
            events,
            metadata: Vec::new(),
        }
    }

    /// Adds a piece of information about the session, such as the adapter's name or the version of
    /// the program. It takes the place of an earlier one with the same key.
    ///
    /// # Panics
    ///
    /// If `key` is empty or has anything but ASCII letters, digits, `.`, `_` and `-`.
    #[must_use]
    pub fn with_metadata(mut self, key: &str, value: impl Into<String>) -> Self {
        assert!(is_metadata_key(key), "invalid metadata key: {key:?}");
        self.set_metadata(key, value.into());
        self
    }

    fn set_metadata(&mut self, key: &str, value: String) {
        match self.metadata.iter_mut().find(|(known, _)| known == key) {
            Some((_, old)) => *old = value,
            None => self.metadata.push((key.to_owned(), value)),
        }
    }

    /// The information about the session, as keys and values in the order of the file.
    pub fn metadata(&self) -> impl Iterator<Item = (&str, &str)> {
        (self.metadata.iter()).map(|(key, value)| (key.as_str(), value.as_str()))
    }

    /// A copy without the car's VIN. Only its first three characters are kept, which stand for the
    /// manufacturer: `VSSZZZ6JZCR012345` becomes `VSSXXXXXXXXXXXXXX`.
    ///
    /// It is masked wherever it appears once the car reported it (mode 09 PID 02, UDS identifier
    /// F190 or KWP2000 identification 90), and in commands that were sent. Of an incomplete reply
    /// to such a request, whatever arrived is masked: all of its text, if a lost part leaves it
    /// open which characters came first. The serial numbers of modules (UDS identifier F18C,
    /// KWP2000 identification 8C) and of the adapter (`STSN`, `AT@2`) are masked whole.
    ///
    /// Every event keeps its time and its length, so the copy still replays. The client then
    /// reports the masked VIN. Metadata stays as it is.
    #[must_use]
    pub fn with_vin_redacted(&self) -> Self {
        Self {
            events: redaction::redact(&self.events),
            metadata: self.metadata.clone(),
        }
    }
}

/// The text format described on [`Transcript`].
impl fmt::Display for Transcript {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "{HEADER} {FORMAT_VERSION}")?;
        writeln!(
            f,
            "# TX: sent to the adapter. RX: received from it. Times in ms from the start."
        )?;
        for (key, value) in &self.metadata {
            writeln!(f, "meta {key} \"{}\"", escape_text(value))?;
        }
        let times = self.events.iter().map(|event| event.at.as_millis());
        let width = times.max().unwrap_or(0).to_string().len();
        for event in &self.events {
            write!(f, "{:width$} ", event.at.as_millis())?;
            match &event.kind {
                TranscriptEventKind::Sent(data) => writeln!(f, "TX {}", quote(data))?,
                TranscriptEventKind::Received(data) => writeln!(f, "RX {}", quote(data))?,
                TranscriptEventKind::ConnectionLost => writeln!(f, "LOST")?,
            }
        }
        Ok(())
    }
}

/// Reads the format described on [`Transcript`], with either kind of line ending.
impl FromStr for Transcript {
    type Err = ParseTranscriptError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let mut transcript = Self::default();
        let mut has_header = false;
        for (i, line) in text.split('\n').enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let result = if has_header {
                transcript.read_line(line)
            } else {
                has_header = true;
                check_header(line)
            };
            result.map_err(|reason| ParseTranscriptError {
                line: Some(i + 1),
                reason,
            })?;
        }
        if has_header {
            Ok(transcript)
        } else {
            Err(ParseTranscriptError {
                line: None,
                reason: format!("there is no \"{HEADER}\" line"),
            })
        }
    }
}

impl Transcript {
    fn read_line(&mut self, line: &str) -> Result<(), String> {
        let unrecognised = || "unrecognised line".to_owned();
        let (first, rest) = split_word(line);
        if first == "meta" {
            let (key, value) = split_word(rest);
            let value = quoted(value).ok_or_else(unrecognised)?;
            if !is_metadata_key(key) {
                return Err(format!("invalid metadata key {key:?}"));
            }
            self.set_metadata(key, unescape(value)?);
            return Ok(());
        }
        if first.is_empty() || !first.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(unrecognised());
        }
        let time = || {
            let milliseconds = first.parse().map_err(|_| "time out of range".to_owned());
            milliseconds.map(Duration::from_millis)
        };
        let (kind, data) = split_word(rest);
        let event = match (kind, quoted(data)) {
            ("TX", Some(data)) => TranscriptEvent::sent(time()?, unescape_bytes(data)?),
            ("RX", Some(data)) => TranscriptEvent::received(time()?, unescape_bytes(data)?),
            ("LOST", None) if data.is_empty() => TranscriptEvent::connection_lost(time()?),
            _ => return Err(unrecognised()),
        };
        self.events.push(event);
        Ok(())
    }
}

fn check_header(line: &str) -> Result<(), String> {
    let (HEADER, version) = split_word(line) else {
        return Err(format!("expected \"{HEADER} {FORMAT_VERSION}\""));
    };
    match version.parse::<u32>() {
        Ok(version) if version > FORMAT_VERSION => Err(format!(
            "format version {version} is newer than this library supports"
        )),
        Ok(_) => Ok(()),
        Err(_) => Err(format!("bad format version {version:?}")),
    }
}

/// Why a text isn't a [`Transcript`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseTranscriptError {
    line: Option<usize>,
    reason: String,
}

impl ParseTranscriptError {
    /// The number of the line that can't be read, from 1. `None` if the text has nothing of a
    /// transcript.
    pub fn line(&self) -> Option<usize> {
        self.line
    }
}

impl fmt::Display for ParseTranscriptError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.line {
            Some(line) => write!(f, "transcript line {line}: {}", self.reason),
            None => write!(f, "not a transcript: {}", self.reason),
        }
    }
}

impl Error for ParseTranscriptError {}

fn is_metadata_key(key: &str) -> bool {
    let is_allowed = |byte: u8| byte.is_ascii_alphanumeric() || b"._-".contains(&byte);
    !key.is_empty() && key.bytes().all(is_allowed)
}

/// The text up to the first space, and what follows after the spaces.
fn split_word(text: &str) -> (&str, &str) {
    let end = text
        .find(|c: char| c.is_ascii_whitespace())
        .unwrap_or(text.len());
    (&text[..end], text[end..].trim_ascii_start())
}

fn quoted(text: &str) -> Option<&str> {
    text.strip_prefix('"')?.strip_suffix('"')
}

/// Bytes as the file and the error messages show them: `"010C\r"`.
pub(crate) fn quote(data: &[u8]) -> String {
    let mut text = String::from("\"");
    for &byte in data {
        escape(&mut text, char::from(byte), !byte.is_ascii());
    }
    text.push('"');
    text
}

/// Only control characters are escaped: metadata is text, and may be in any language.
fn escape_text(value: &str) -> String {
    let mut text = String::new();
    for c in value.chars() {
        escape(&mut text, c, false);
    }
    text
}

fn escape(text: &mut String, c: char, as_code: bool) {
    match c {
        '\\' => text.push_str("\\\\"),
        '"' => text.push_str("\\\""),
        '\r' => text.push_str("\\r"),
        '\n' => text.push_str("\\n"),
        '\t' => text.push_str("\\t"),
        c if as_code || c.is_ascii_control() => {
            let _ = write!(text, "\\x{:02X}", u32::from(c)); // can't fail
        }
        c => text.push(c),
    }
}

fn unescape(text: &str) -> Result<String, String> {
    let mut result = String::new();
    let mut rest = text.chars();
    while let Some(c) = rest.next() {
        result.push(match c {
            '"' => return Err("unescaped quote".into()),
            '\\' => match rest.next().ok_or("dangling backslash")? {
                c @ ('\\' | '"') => c,
                'r' => '\r',
                'n' => '\n',
                't' => '\t',
                'x' => {
                    let mut digit = || rest.next().and_then(|c| c.to_digit(16));
                    let (high, low) = (digit(), digit());
                    let code = high.zip(low).map(|(high, low)| high << 4 | low);
                    code.and_then(char::from_u32).ok_or("bad \\x escape")?
                }
                c => return Err(format!("unknown escape \\{c}")),
            },
            c => c,
        });
    }
    Ok(result)
}

fn unescape_bytes(text: &str) -> Result<Vec<u8>, String> {
    (unescape(text)?.chars())
        .map(|c| u8::try_from(c).map_err(|_| format!("{c:?} isn't a byte")))
        .collect()
}
