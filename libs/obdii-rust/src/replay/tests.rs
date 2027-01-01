use std::task::Waker;

use async_io::block_on;

use super::*;
use crate::Elm327;
use crate::test_support::ms;

fn sent(at: u64, data: &str) -> TranscriptEvent {
    TranscriptEvent::sent(ms(at), data)
}

fn received(at: u64, data: &str) -> TranscriptEvent {
    TranscriptEvent::received(ms(at), data)
}

fn replay(events: &[TranscriptEvent]) -> ReplayTransport {
    ReplayTransport::new(Transcript::new(events.to_vec()))
}

fn driver(replay: ReplayTransport) -> (Elm327, ReplayProgress) {
    let progress = replay.progress();
    (Elm327::new(replay), progress)
}

/// What is wrong with what was sent.
#[track_caller]
fn mismatch<T: std::fmt::Debug>(result: Result<T, ObdError>) -> String {
    match result {
        Err(ObdError::ReplayMismatch { problem }) => problem,
        other => panic!("{other:?}"),
    }
}

fn write(replay: &mut ReplayTransport, data: &str) -> Result<(), ObdError> {
    let mut cx = Context::from_waker(Waker::noop());
    match replay.poll_write(&mut cx, data.as_bytes()) {
        Poll::Ready(result) => result.map(|count| assert_eq!(count, data.len())),
        Poll::Pending => panic!("a write has to wait"),
    }
}

/// What can be read now, at most `most` bytes; `None` if nothing.
fn read(replay: &mut ReplayTransport, most: usize) -> Option<String> {
    let mut cx = Context::from_waker(Waker::noop());
    let mut buffer = vec![0; most];
    match replay.poll_read(&mut cx, &mut buffer) {
        Poll::Ready(count) => Some(String::from_utf8(buffer[..count.unwrap()].to_vec()).unwrap()),
        Poll::Pending => None,
    }
}

/// 010C takes too long, and the link drops after 010D.
fn session() -> Vec<TranscriptEvent> {
    vec![
        sent(0, "ATI\r"),
        received(20, "ELM327 v1.5\r\r>"),
        sent(600, "0100\r"),
        received(650, "41 00 BE 3F"),
        received(700, " A8 13\r\r>"),
        sent(700, "010C\r"),
        received(6200, "41 0C 0C 80\r\r>"),
        sent(6200, "010D\r"),
        TranscriptEvent::connection_lost(ms(6250)),
    ]
}

#[test]
fn it_answers_as_recorded() {
    let (elm, progress) = driver(replay(&session()));
    block_on(async {
        assert_eq!(elm.send("ATI").await.unwrap(), ["ELM327 v1.5"]);
        assert_eq!(elm.send("0100").await.unwrap(), ["41 00 BE 3F A8 13"]);
        // At once: the delays aren't kept.
        assert_eq!(elm.send("010C").await.unwrap(), ["41 0C 0C 80"]);
        assert!(!progress.is_complete());
        // For good.
        for command in ["010D", "010D", "ATI"] {
            let error = elm.send(command).await.unwrap_err();
            assert!(matches!(error, ObdError::ConnectionLost { .. }));
        }
        assert!(progress.is_complete());
    });
}

#[test]
fn recorded_delays_take_no_real_time() {
    let start = Instant::now();
    let replay = replay(&session()).with_recorded_delays();
    let clock = replay.now();
    let (elm, _) = driver(replay);
    block_on(async {
        elm.send("ATI").await.unwrap();
        elm.send("0100").await.unwrap();
        let error = elm.send("010C").await.unwrap_err();
        assert!(matches!(error, ObdError::Timeout { .. }));
    });
    assert!(start.elapsed() < Duration::from_secs(2));
    assert!(clock.elapsed() < Duration::from_secs(2));
}

/// The time between two requests isn't part of it.
#[test]
fn delays_count_from_the_request_before() {
    let mut replay = replay(&session()).with_recorded_delays();
    let start = replay.now();
    let mut cx = Context::from_waker(Waker::noop());
    let mut wait = |replay: &mut ReplayTransport, until: u64| {
        let time = replay.poll_time(&mut cx, start + ms(until));
        time.is_some_and(|time| time.is_ready())
    };
    assert!(wait(&mut replay, 1000)); // nothing was asked yet
    write(&mut replay, "ATI\r").unwrap();
    assert_eq!(read(&mut replay, 64), None);
    assert!(wait(&mut replay, 1019));
    assert_eq!(read(&mut replay, 64), None);
    assert!(!wait(&mut replay, 1500)); // something came before that
    assert_eq!(replay.now(), start + ms(1020));
    assert_eq!(read(&mut replay, 6).unwrap(), "ELM327");
    assert_eq!(read(&mut replay, 64).unwrap(), " v1.5\r\r>"); // the rest is there already
    write(&mut replay, "0100\r").unwrap();
    assert!(!wait(&mut replay, 9000));
    assert_eq!(read(&mut replay, 64).unwrap(), "41 00 BE 3F");
    assert!(!wait(&mut replay, 9000));
    assert_eq!(replay.now(), start + ms(1120));
}

#[test]
fn a_different_request_is_a_mismatch_for_good() {
    let (elm, progress) = driver(replay(&session()));
    block_on(elm.send("ATI")).unwrap();
    let problem = mismatch(block_on(elm.send("0101")));
    assert_eq!(
        problem,
        r#""0101\r" was sent, but event 3 at 600 ms is "0100\r": byte 4 differs"#
    );
    // Nothing that is sent later can hide it.
    assert_eq!(mismatch(block_on(elm.send("0100"))), problem);
    assert!(!progress.is_complete());
    let error = ObdError::ReplayMismatch { problem };
    assert!(error.to_string().starts_with("not as recorded: \"0101"));
}

#[test]
fn a_request_past_the_end_is_a_mismatch() {
    let (elm, progress) = driver(replay(&session()[..2]));
    assert!(!progress.is_complete());
    block_on(elm.send("ATI")).unwrap();
    assert!(progress.is_complete());
    let problem = mismatch(block_on(elm.send("ATRV")));
    assert_eq!(
        problem,
        r#""ATRV\r" was sent, but the recording has no more requests"#
    );
}

#[test]
fn a_recording_without_requests_is_complete() {
    let lost = TranscriptEvent::connection_lost(ms(0));
    for events in [vec![], vec![received(0, "x")], vec![lost]] {
        assert!(replay(&events).progress().is_complete());
    }
}

/// 010C never gets its prompt, recorded by a version that interrupts the adapter after that or
/// one that doesn't.
#[test]
fn a_timeout_replays_with_or_without_the_interruption() {
    for interrupts in [true, false] {
        let mut events = vec![sent(0, "010C\r")];
        if interrupts {
            events.extend([sent(6000, " "), received(6050, "STOPPED\r\r>")]);
        }
        events.extend([sent(6100, "010D\r"), received(6150, "41 0D 39\r\r>")]);
        for keeps_delays in [true, false] {
            let mut replay = replay(&events);
            if keeps_delays {
                replay = replay.with_recorded_delays();
            }
            let (elm, progress) = driver(replay);
            let error = block_on(elm.send("010C")).unwrap_err();
            assert!(matches!(error, ObdError::Timeout { .. }));
            assert_eq!(block_on(elm.send("010D")).unwrap(), ["41 0D 39"]);
            assert!(progress.is_complete());
        }
    }
}

#[test]
fn only_a_space_alone_is_ignored() {
    let events = [sent(0, "010C\r")];
    mismatch(write(&mut replay(&events), " 010C\r"));

    let mut inside = replay(&events);
    write(&mut inside, "01").unwrap();
    mismatch(write(&mut inside, " "));

    let mut after = replay(&events);
    write(&mut after, "010C\r").unwrap();
    write(&mut after, " ").unwrap();
    assert!(mismatch(write(&mut after, "010D\r")).contains("sent, but the recording has no more"));
}

#[test]
fn what_is_sent_is_compared_byte_by_byte() {
    // Recorded in two pieces and sent in one, and the other way round.
    let mut replay = replay(&[
        sent(0, "01"),
        sent(1, "0C\r"),
        received(30, "410C1AF8\r\r>"),
        sent(31, ""), // edited by hand
        sent(31, "010D\r"),
    ]);
    write(&mut replay, "010C\r").unwrap();
    assert_eq!(read(&mut replay, 64).unwrap(), "410C1AF8\r\r>");
    write(&mut replay, "01").unwrap();
    assert!(!replay.progress().is_complete());
    write(&mut replay, "0D\r").unwrap();
    assert!(replay.progress().is_complete());
}

#[test]
fn a_reply_waits_for_the_request_before_it() {
    let mut replay = replay(&[sent(0, "A\r"), received(1, ""), received(1, "123456")]);
    assert_eq!(read(&mut replay, 4), None);
    write(&mut replay, "A\r").unwrap();
    assert_eq!(read(&mut replay, 4).unwrap(), "1234");
    assert_eq!(read(&mut replay, 4).unwrap(), "56");
    assert_eq!(read(&mut replay, 4), None); // silent from now on
}

// ---- Older recordings ----

#[test]
fn a_request_repeated_at_once_gets_the_recorded_answer_again() {
    let events = [
        sent(0, "0902\r"),
        received(50, "NO DATA\r"),
        received(60, "\r>"),
        sent(100, "04\r"),
        received(150, "44\r\r>"),
        sent(200, "010C\r"),
    ];
    let (elm, _) = driver(replay(&events));
    block_on(async {
        for _ in 0..3 {
            assert_eq!(elm.send("0902").await.unwrap(), ["NO DATA"]);
        }
        assert_eq!(elm.send("04").await.unwrap(), ["44"]);
        mismatch(elm.send("04").await); // this changes something in the car
    });

    // Also if the recording ends there.
    let (elm, _) = driver(replay(&events[..3]));
    for _ in 0..2 {
        assert_eq!(block_on(elm.send("0902")).unwrap(), ["NO DATA"]);
    }
    // Not if something else was sent in between.
    let (elm, _) = driver(replay(&[&events[..3], &[sent(70, "ATDPN\r")]].concat()));
    block_on(elm.send("0902")).unwrap();
    block_on(elm.send_timeout("ATDPN", ms(1))).unwrap_err();
    mismatch(block_on(elm.send("0902")));
}

/// The client may have asked for the protocol in between.
#[test]
fn the_first_request_can_be_repeated_after_the_protocol() {
    let events = [
        sent(0, "0100\r"),
        received(50, "7E906410098180000\r\r>"),
        sent(60, "ATDPN\r"),
        received(70, "6\r\r>"),
        sent(80, "ATDP\r"),
    ];
    let (elm, _) = driver(replay(&events));
    let first = block_on(elm.send("0100")).unwrap();
    block_on(elm.send("ATDPN")).unwrap();
    assert_eq!(block_on(elm.send("0100")).unwrap(), first);
}

#[test]
fn a_repeated_request_that_was_recorded_gets_its_own_answer() {
    let events = [
        sent(0, "0902\r"),
        received(50, "NO DATA\r\r>"),
        sent(60, "0902\r"),
        received(90, "7E8037F0912\r\r>"),
    ];
    let (elm, progress) = driver(replay(&events));
    assert_eq!(block_on(elm.send("0902")).unwrap(), ["NO DATA"]);
    assert_eq!(block_on(elm.send("0902")).unwrap(), ["7E8037F0912"]);
    assert!(progress.is_complete());
}

#[test]
fn only_requests_that_read_are_repeated() {
    for request in ["0100\r", "020C00\r", "03\r", "07\r", "0902\r", "0A\r"] {
        assert!(only_reads(request.as_bytes()), "{request}");
    }
    for request in [
        "04\r", "0801\r", "0B\r", "22F190\r", "1003\r", "ATRV\r", "0100", "01 00\r", "0\r", "\r",
    ] {
        assert!(!only_reads(request.as_bytes()), "{request}");
    }
}

#[test]
fn the_set_up_may_send_more_than_was_recorded() {
    let events = [
        sent(0, "ATZ\r"),
        received(600, "STOPPED\r\r>"),
        sent(610, "ATSP6\r"),
        received(620, "OK\r\r>"),
        sent(630, "0100\r"),
    ];
    let (elm, _) = driver(replay(&events));
    block_on(async {
        assert_eq!(elm.send("ATZ").await.unwrap(), ["STOPPED"]);
        assert_eq!(elm.send("ATZ").await.unwrap(), [""; 0]); // nothing new
        assert_eq!(elm.send("ATD").await.unwrap(), ["OK"]);
        assert_eq!(elm.send("ATE0").await.unwrap(), ["OK"]);
        assert_eq!(elm.send("ATSP6").await.unwrap(), ["OK"]);
        mismatch(elm.send("ATD").await); // the set-up is over
    });
}
