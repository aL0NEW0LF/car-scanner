mod layouts;
mod redaction;

use super::*;
use crate::test_support::ms;

fn sample() -> Transcript {
    Transcript::new(vec![
        TranscriptEvent::sent(ms(0), "ATZ\r"),
        TranscriptEvent::received(ms(640), "\r\rELM327 v1.5\r\r>"),
        TranscriptEvent::received(ms(1200), b"\0\"\\\xFF\t\x7F"),
        TranscriptEvent::connection_lost(ms(5000)),
    ])
    .with_metadata("adapter", "OBDII \"mini\"")
    .with_metadata("phone", "Téléphone\u{1}")
}

const SAMPLE: &str = r#"obd-transcript 1
# TX: sent to the adapter. RX: received from it. Times in ms from the start.
meta adapter "OBDII \"mini\""
meta phone "Téléphone\x01"
   0 TX "ATZ\r"
 640 RX "\r\rELM327 v1.5\r\r>"
1200 RX "\x00\"\\\xFF\t\x7F"
5000 LOST
"#;

#[test]
fn it_is_saved_as_readable_text() {
    assert_eq!(sample().to_string(), SAMPLE);
    let empty = "obd-transcript 1\n\
         # TX: sent to the adapter. RX: received from it. Times in ms from the start.\n";
    assert_eq!(Transcript::default().to_string(), empty);
}

#[test]
fn what_was_saved_can_be_read() {
    assert_eq!(SAMPLE.parse(), Ok(sample()));
    let windows = SAMPLE.replace('\n', "\r\n");
    assert_eq!(windows.parse(), Ok(sample()));
}

#[test]
fn every_byte_survives() {
    let bytes: Vec<u8> = (0..=255).collect();
    let transcript = Transcript::new(vec![TranscriptEvent::received(ms(1), bytes)]);
    let text = transcript.to_string();
    assert!(text.is_ascii());
    assert_eq!(text.parse(), Ok(transcript));
}

#[test]
fn comments_blank_lines_and_spaces_are_skipped() {
    let text = "# from issue 12\n\nobd-transcript \t1\n  # note\n  0   TX\t\"0100\\r\"  \n";
    let expected = Transcript::new(vec![TranscriptEvent::sent(ms(0), "0100\r")]);
    assert_eq!(text.parse(), Ok(expected));
}

#[test]
fn metadata_has_one_value_per_key() {
    let text = "obd-transcript 1\nmeta a \"1\"\nmeta b \"2\"\nmeta a \"3\"";
    let transcript: Transcript = text.parse().unwrap();
    assert!(transcript.metadata().eq([("a", "3"), ("b", "2")]));
}

#[test]
#[should_panic(expected = "invalid metadata key: \"app version\"")]
fn a_metadata_key_is_one_word() {
    let _ = Transcript::default().with_metadata("app version", "1");
}

#[test]
fn what_is_wrong_with_a_text_is_told() {
    let error = |text: &str| text.parse::<Transcript>().unwrap_err();
    let nothing = error("# only a comment\n");
    assert_eq!(nothing.line(), None);
    assert_eq!(
        nothing.to_string(),
        "not a transcript: there is no \"obd-transcript\" line"
    );
    for (text, expected) in [
        ("0 TX \"ATZ\\r\"", "line 1: expected \"obd-transcript 1\""),
        ("obd-transcript 2", "line 1: format version 2 is newer than"),
        ("obd-transcript x", "line 1: bad format version \"x\""),
    ] {
        let message = error(text).to_string();
        let expected = format!("transcript {expected}");
        assert!(message.starts_with(&expected), "{message}");
    }
    for (line, expected) in [
        (r#"0 TX "\q""#, r"unknown escape \q"),
        (r#"0 RX "\x4""#, r"bad \x escape"),
        (r#"0 RX "\xG0""#, r"bad \x escape"),
        (r#"0 RX "A\""#, "dangling backslash"),
        (r#"0 RX "a"b""#, "unescaped quote"),
        ("0 RX \"Ω\"", "'Ω' isn't a byte"),
        (r#"99999999999999999999 RX "A""#, "time out of range"),
        ("99999999999999999999 LOST", "time out of range"),
        (r#"meta app/version "1""#, "invalid metadata key"),
        (r#"12 XX "B""#, "unrecognised line"),
        (r#"-1 TX "B""#, "unrecognised line"),
        ("12 TX B", "unrecognised line"),
        ("12 TX \"", "unrecognised line"),
        (r#"12 LOST "B""#, "unrecognised line"),
        ("12 LOST B", "unrecognised line"),
        ("meta app 1", "unrecognised line"),
    ] {
        let error = error(&format!("obd-transcript 1\n\n{line}"));
        assert_eq!(error.line(), Some(3), "{line}");
        let message = error.to_string();
        assert!(message.contains(expected), "{line}: {message}");
    }
}
