use std::task::{Poll, Waker, ready};

use async_io::block_on;

use super::*;
use crate::test_support::{ScriptedTransport, echo, ms};
use crate::transcript::TranscriptEventKind;
use crate::{Elm327, ReplayTransport};

/// What was sent and received, without the time.
fn recorded(recording: &Recording) -> Vec<String> {
    let events = recording.transcript().events.into_iter();
    events
        .map(|event| match event.kind {
            TranscriptEventKind::Sent(data) | TranscriptEventKind::Received(data) => {
                String::from_utf8(data).unwrap()
            }
            TranscriptEventKind::ConnectionLost => "LOST".into(),
        })
        .collect()
}

#[test]
fn everything_is_recorded_with_its_time() {
    let (adapter, _) = ScriptedTransport::new(|command| {
        let piece = |delay, text: &str| (Duration::from_micros(delay), text.to_owned());
        match command {
            "ATZ" => vec![piece(600_900, "\r\rELM327 v1.5\r\r>")],
            _ => vec![piece(50_000, "41 00 BE 3F"), piece(100_000, " A8 13\r\r>")],
        }
    });
    let recorder = RecordingTransport::new(adapter);
    let recording = recorder.recording();
    assert_eq!(recording.transcript(), Transcript::default());

    let elm = Elm327::new(recorder);
    block_on(elm.send("ATZ")).unwrap();
    assert_eq!(recording.transcript().events.len(), 2); // it can be looked at meanwhile
    block_on(elm.send("0100")).unwrap();
    drop(elm);

    let expected = Transcript::new(vec![
        TranscriptEvent::sent(ms(0), "ATZ\r"),
        TranscriptEvent::received(ms(600), "\r\rELM327 v1.5\r\r>"),
        TranscriptEvent::sent(ms(600), "0100\r"),
        TranscriptEvent::received(ms(650), "41 00 BE 3F"),
        TranscriptEvent::received(ms(700), " A8 13\r\r>"),
    ]);
    assert_eq!(recording.transcript(), expected);
    assert_eq!(expected.to_string().parse(), Ok(expected));
    assert!(!recording.is_truncated());
}

/// The masking of the VIN goes by whole commands.
#[test]
fn a_command_written_in_pieces_is_one_event() {
    let (adapter, _) = ScriptedTransport::new(|command| echo(command, ms(5)));
    let recorder = RecordingTransport::new(adapter.slow_writes());
    let recording = recorder.recording();
    block_on(Elm327::new(recorder).send("0902")).unwrap();
    assert_eq!(recorded(&recording), ["0902\r", "0902-reply\r\r>"]);
}

/// Loses the link at a step of an exchange.
struct Failing {
    at: &'static str,
}

impl Failing {
    fn step(&self, step: &str) -> Poll<Result<(), ObdError>> {
        Poll::Ready(if self.at == step {
            Err(ObdError::closed())
        } else {
            Ok(())
        })
    }
}

impl ObdTransport for Failing {
    fn poll_read(&mut self, _: &mut Context<'_>, _: &mut [u8]) -> Poll<Result<usize, ObdError>> {
        ready!(self.step("read"))?;
        Poll::Ready(Ok(0)) // closed at the other end
    }

    fn poll_write(&mut self, _: &mut Context<'_>, bytes: &[u8]) -> Poll<Result<usize, ObdError>> {
        ready!(self.step("write"))?;
        Poll::Ready(Ok(bytes.len()))
    }

    fn poll_flush(&mut self, _: &mut Context<'_>) -> Poll<Result<(), ObdError>> {
        self.step("flush")
    }
}

#[test]
fn a_lost_link_is_recorded() {
    for (at, expected) in [
        ("write", vec!["LOST"]),
        ("flush", vec!["LOST"]),
        ("read", vec!["ATI\r", "LOST"]),
        ("end", vec!["ATI\r", "LOST"]),
    ] {
        let recorder = RecordingTransport::new(Failing { at });
        let recording = recorder.recording();
        let error = block_on(Elm327::new(recorder).send("ATI")).unwrap_err();
        assert!(matches!(error, ObdError::ConnectionLost { .. }), "{at}");
        assert_eq!(recorded(&recording), expected, "{at}");
    }
}

/// A driver that never flushes.
#[test]
fn what_was_sent_is_recorded_before_the_reply() {
    let (adapter, _) = ScriptedTransport::new(|command| echo(command, ms(0)));
    let mut recorder = RecordingTransport::new(adapter);
    let mut cx = Context::from_waker(Waker::noop());
    assert!(recorder.poll_write(&mut cx, b"ATI\r").is_ready());
    assert!(recorder.poll_read(&mut cx, &mut [0; 64]).is_ready());
    assert_eq!(recorded(&recorder.recording()), ["ATI\r", "ATI-reply\r\r>"]);
}

/// An adapter that answers in two pieces, so that an exchange is three events.
fn in_two_pieces(first: usize, latest: usize) -> (Elm327, Recording) {
    let (adapter, _) =
        ScriptedTransport::new(|_| vec![(ms(0), "O".into()), (ms(0), "K\r\r>".into())]);
    let recorder = RecordingTransport::new(adapter).with_limit(first, latest);
    let recording = recorder.recording();
    (Elm327::new(recorder), recording)
}

fn exchanges(numbers: impl IntoIterator<Item = u32>) -> Vec<String> {
    let numbers = numbers.into_iter();
    numbers
        .flat_map(|i| [format!("ATSH{i}\r"), "O".into(), "K\r\r>".into()])
        .collect()
}

#[test]
fn a_long_recording_keeps_its_start_and_its_end() {
    let (elm, recording) = in_two_pieces(5, 7);
    for i in 1..=4 {
        block_on(elm.send(&format!("ATSH{i}"))).unwrap();
    }
    assert!(!recording.is_truncated());
    assert_eq!(recorded(&recording), exchanges(1..=4));

    for i in 5..=9 {
        block_on(elm.send(&format!("ATSH{i}"))).unwrap();
    }
    assert!(recording.is_truncated());
    // The second and the seventh are only there in part.
    assert_eq!(recorded(&recording), exchanges([1, 8, 9]));
}

#[test]
fn a_recording_can_stop_at_a_limit() {
    let (elm, recording) = in_two_pieces(4, 0);
    block_on(elm.send("ATSH1")).unwrap();
    assert!(!recording.is_truncated());
    assert_eq!(block_on(elm.send("ATSH2")).unwrap(), ["OK"]); // the session goes on regardless
    assert!(recording.is_truncated());
    assert_eq!(recorded(&recording), exchanges([1, 2])[..4]);
}

#[test]
fn a_recording_can_keep_only_its_end() {
    let (elm, recording) = in_two_pieces(0, 4);
    for i in 1..=3 {
        block_on(elm.send(&format!("ATSH{i}"))).unwrap();
    }
    assert!(recording.is_truncated());
    assert_eq!(recorded(&recording), exchanges([3]));
}

/// It has the VIN.
#[test]
fn debug_output_hides_what_was_recorded() {
    let (elm, recording) = in_two_pieces(9, 0);
    block_on(elm.send("TESTVIN0123456789")).unwrap();
    assert_eq!(
        format!("{recording:?}"),
        "Recording { events: 3, is_truncated: false }"
    );
}

/// The same times, a timeout and the loss of the link included.
#[test]
fn a_recorded_replay_is_the_same_transcript() {
    let session = Transcript::new(vec![
        TranscriptEvent::sent(ms(0), "ATZ\r"),
        TranscriptEvent::received(ms(600), "\r\rELM327 v1.5\r\r>"),
        TranscriptEvent::sent(ms(600), "0100\r"),
        TranscriptEvent::received(ms(650), "41 00 BE 3F"),
        TranscriptEvent::received(ms(700), " A8 13\r\r>"),
        TranscriptEvent::sent(ms(700), "010C\r"),
        // After the timeout, but before the adapter is interrupted.
        TranscriptEvent::received(ms(6200), "41 0C 0C 80\r\r>"),
        TranscriptEvent::sent(ms(6200), "010D\r"),
        TranscriptEvent::connection_lost(ms(6250)),
    ]);
    let replay = ReplayTransport::new(session.clone()).with_recorded_delays();
    let recorder = RecordingTransport::new(replay);
    let recording = recorder.recording();
    let elm = Elm327::new(recorder);
    block_on(async {
        elm.send("ATZ").await.unwrap();
        elm.send("0100").await.unwrap();
        assert!(matches!(
            elm.send("010C").await,
            Err(ObdError::Timeout { .. })
        ));
        let error = elm.send("010D").await.unwrap_err();
        assert!(matches!(error, ObdError::ConnectionLost { .. }));
    });
    assert_eq!(recording.transcript(), session);
}
