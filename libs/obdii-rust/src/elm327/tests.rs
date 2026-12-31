use std::sync::Arc;
use std::thread;

use async_io::block_on;

use super::*;
use crate::frame_parser::{Bus, announces_answer};
use crate::test_support::{BusyAdapter, ScriptedTransport, cancel_after, echo, ms};

type Lines = Result<Vec<String>, ObdError>;

fn timed_out(result: &Lines) -> bool {
    matches!(result, Err(ObdError::Timeout { .. }))
}

fn send(elm: &Elm327, command: &str) -> Lines {
    block_on(elm.send(command))
}

/// An adapter that takes 50 ms for each reply.
fn quick() -> (Elm327, crate::test_support::Log) {
    let (transport, log) = ScriptedTransport::new(|command| echo(command, ms(50)));
    (Elm327::new(transport), log)
}

#[test]
fn it_can_be_used_from_any_thread() {
    fn is_send_and_sync<T: Send + Sync>(_: &T) {}
    fn is_send<T: Send>(_: &T) {}
    let (elm, _) = quick();
    is_send_and_sync(&elm);
    is_send(&elm.send("ATI"));
}

#[test]
fn reply_lines_drop_echo_blank_lines_and_progress() {
    assert_eq!(
        reply_lines("0100\rSEARCHING...\r7E8 06 41 00 BE 3F A8 13\r\r", "0100"),
        ["7E8 06 41 00 BE 3F A8 13"]
    );
    assert_eq!(reply_lines("ATE0\rOK\r\r", "ATE0"), ["OK"]);
    assert_eq!(reply_lines("at e0\rOK\r\r", "ATE0"), ["OK"]);
    assert_eq!(
        reply_lines("BUS INIT: ...OK\r\n41 0D 39\r\n", "010D"),
        ["41 0D 39"]
    );
    assert_eq!(
        reply_lines("BUS INIT: ...ERROR\r", "010D"),
        ["BUS INIT: ...ERROR"]
    );
}

#[test]
fn a_reply_in_pieces_is_put_together() {
    let (transport, _) = ScriptedTransport::new(|_| {
        vec![
            (ms(10), "41 0".into()),
            (ms(400), "D 39\r".into()),
            (ms(900), "\r>".into()),
        ]
    });
    assert_eq!(send(&Elm327::new(transport), "010D").unwrap(), ["41 0D 39"]);
}

#[test]
fn a_command_written_in_pieces_arrives_whole() {
    let (transport, log) = ScriptedTransport::new(|command| echo(command, ms(50)));
    let elm = Elm327::new(transport.slow_writes());
    assert_eq!(send(&elm, "010D").unwrap(), ["010D-reply"]);
    assert_eq!(log.sent(), ["010D"]);
}

#[test]
fn nul_bytes_from_clones_are_ignored() {
    let (transport, _) = ScriptedTransport::new(|_| vec![(ms(0), "\0O\0K\r\r>".into())]);
    assert_eq!(send(&Elm327::new(transport), "ATE0").unwrap(), ["OK"]);
}

#[test]
fn several_commands_at_once_are_refused() {
    let (elm, log) = quick();
    for command in ["ATZ\rATE0", "010C\n", "\r"] {
        assert!(matches!(
            send(&elm, command),
            Err(ObdError::InvalidCommand { .. })
        ));
    }
    assert!(log.sent().is_empty());
}

#[test]
fn an_endless_timeout_does_not_overflow() {
    let (elm, _) = quick();
    let reply = block_on(elm.send_timeout("ATI", Duration::MAX));
    assert_eq!(reply.unwrap(), ["ATI-reply"]);
}

/// Shows everything on the bus, a line every 10 ms, and never stops.
struct Chatty {
    now: Instant,
    reads: usize,
}

impl ObdTransport for Chatty {
    fn poll_read(
        &mut self,
        _cx: &mut Context<'_>,
        buffer: &mut [u8],
    ) -> Poll<Result<usize, ObdError>> {
        self.now += ms(10);
        self.reads += 1;
        assert!(self.reads < 10_000, "the timeout passed unnoticed");
        buffer[..4].copy_from_slice(b"7E8\r");
        Poll::Ready(Ok(4))
    }

    fn poll_write(&mut self, _cx: &mut Context<'_>, bytes: &[u8]) -> Poll<Result<usize, ObdError>> {
        Poll::Ready(Ok(bytes.len()))
    }

    fn now(&self) -> Instant {
        self.now
    }
}

#[test]
fn an_adapter_that_never_stops_sending_times_out_too() {
    let elm = Elm327::new(Chatty {
        now: Instant::now(),
        reads: 0,
    });
    assert!(timed_out(&send(&elm, "ATMA")));
}

// ---- After a timeout ----

#[test]
fn a_late_reply_after_a_timeout_is_swallowed() {
    let (transport, log) = ScriptedTransport::new(|command| match command {
        "010C" => vec![(ms(5_500), "late\r\r>".into())],
        _ => echo(command, ms(50)),
    });
    let elm = Elm327::new(transport);

    assert!(timed_out(&send(&elm, "010C")));
    assert_eq!(send(&elm, "010D").unwrap(), ["010D-reply"]);
    assert_eq!(log.sent(), ["010C", "010D"], "nothing to interrupt");
}

#[test]
fn a_busy_adapter_is_interrupted_before_the_next_command() {
    let (adapter, log) = BusyAdapter::new("ATMA");
    let elm = Elm327::new(adapter);

    assert!(timed_out(&send(&elm, "ATMA")));
    // Without the interruption, the adapter would drop the 0 and carry out 104.
    assert_eq!(send(&elm, "0104").unwrap(), ["0104-reply"]);
    assert_eq!(send(&elm, "010D").unwrap(), ["010D-reply"]);

    assert_eq!(log.sent(), ["ATMA", "0104", "010D"]);
    assert_eq!(log.written(), "ATMA\r 0104\r010D\r");
}

#[test]
fn an_idle_adapter_ignores_the_interruption() {
    let (adapter, log) = BusyAdapter::new("ATMA");
    let elm = Elm327::new(adapter);

    // The reply got lost: the adapter isn't busy with it any more.
    assert!(timed_out(&send(&elm, BusyAdapter::LOST)));
    assert_eq!(send(&elm, "010D").unwrap(), ["010D-reply"]);
    assert_eq!(log.sent(), [BusyAdapter::LOST, "010D"]);
}

#[test]
fn a_reply_that_comes_after_the_interruption_is_swallowed() {
    // 010C is answered 6.2 s after it was sent: 5 s of timeout, 1 s of waiting, then the
    // interruption.
    let (transport, log) = ScriptedTransport::new(|command| match command {
        "010C" => vec![(ms(6_200), "late\r\r>".into())],
        " " => vec![],
        _ => echo(command, ms(50)),
    });
    let elm = Elm327::new(transport);

    assert!(timed_out(&send(&elm, "010C")));
    assert_eq!(send(&elm, "010D").unwrap(), ["010D-reply"]);
    assert_eq!(log.sent(), ["010C", " ", "010D"]);
}

// ---- Futures that are dropped before they are done ----

#[test]
fn a_dropped_future_does_not_shift_later_replies() {
    let (elm, log) = quick();
    assert!(cancel_after(1, elm.send("010C")).is_none());
    assert_eq!(log.sent(), ["010C"], "it was on the wire");
    // Without the memory of it, this would return "010C-reply".
    assert_eq!(send(&elm, "010D").unwrap(), ["010D-reply"]);
}

#[test]
fn a_dropped_future_that_was_waiting_for_its_turn_sends_nothing() {
    let (elm, log) = quick();
    block_on(async {
        let mut first = Box::pin(elm.send("010C"));
        poll_fn(|cx| {
            assert!(first.as_mut().poll(cx).is_pending());
            Poll::Ready(())
        })
        .await;
        assert!(cancel_after(3, elm.send("04")).is_none());
        assert_eq!(first.await.unwrap(), ["010C-reply"]);
    });
    assert_eq!(send(&elm, "010D").unwrap(), ["010D-reply"]);
    assert_eq!(log.sent(), ["010C", "010D"]);
}

#[test]
fn a_command_that_was_dropped_before_its_first_byte_is_not_sent() {
    let (transport, log) = ScriptedTransport::new(|command| echo(command, ms(50)));
    let elm = Elm327::new(transport.slow_writes());
    assert!(cancel_after(1, elm.send("04")).is_none());
    assert_eq!(log.written(), "");
    assert_eq!(send(&elm, "010D").unwrap(), ["010D-reply"]);
    assert_eq!(log.sent(), ["010D"]);
}

#[test]
fn a_command_that_was_dropped_half_written_does_not_run_into_the_next() {
    let (transport, log) = ScriptedTransport::new(|command| echo(command, ms(50)));
    let elm = Elm327::new(transport.slow_writes());
    assert!(cancel_after(3, elm.send("010C")).is_none());
    assert_eq!(log.written(), "01");
    assert_eq!(send(&elm, "0105").unwrap(), ["0105-reply"]);
    assert_eq!(log.sent(), ["010C", "0105"]);
}

#[test]
fn an_adapter_that_is_busy_with_a_dropped_command_is_interrupted() {
    let (adapter, log) = BusyAdapter::new("ATMA");
    let elm = Elm327::new(adapter);
    let start = log.now();
    assert!(cancel_after(2, elm.send("ATMA")).is_none());
    assert_eq!(send(&elm, "0104").unwrap(), ["0104-reply"]);
    assert_eq!(log.written(), "ATMA\r 0104\r");
    // It had 5 seconds, and 1 more before it was interrupted.
    assert_eq!(log.now() - start, ms(6_000));
}

/// Whatever is dropped, and whenever: a command that is waited for gets its own reply.
#[test]
fn futures_dropped_at_random_never_shift_a_reply() {
    let mut number: u64 = 0x0BD2;
    let mut below = move |end: u64| {
        number ^= number << 13;
        number ^= number >> 7;
        number ^= number << 17;
        number % end
    };
    let mut delay = below;
    let (transport, log) = ScriptedTransport::new(move |command| {
        if command == " " {
            return vec![];
        }
        // In one to three pieces. Now and then too late, by less than what the driver waits
        // for it (up to 1.5 s) before it gives up.
        let late = if delay(12) == 0 { 5_000 } else { 0 };
        let text = format!("{command}-reply\r\r>");
        let cut = usize::try_from(delay(text.len() as u64)).unwrap();
        vec![
            (ms(delay(300)), "\0".to_owned()),
            (ms(300 + delay(300)), text[..cut].to_owned() + "\0"),
            (
                ms(late + 700 + delay(300)),
                text[cut..].to_owned() + if cut == 0 { "" } else { "\0" },
            ),
        ]
    });
    let elm = Elm327::new(transport.slow_writes());

    let (mut answered, mut dropped, mut late) = (0, 0, 0);
    for i in 0..20_000 {
        let command = format!("{i:05}");
        let result = if below(3) == 0 {
            Some(send(&elm, &command))
        } else {
            cancel_after(usize::try_from(below(24)).unwrap(), elm.send(&command))
        };
        match result {
            None => dropped += 1,
            Some(result) if timed_out(&result) => late += 1,
            Some(result) => {
                assert_eq!(result.unwrap(), [format!("{command}-reply")]);
                answered += 1;
            }
        }
    }
    assert!(
        answered > 5_000 && dropped > 5_000 && late > 100,
        "{answered} {dropped} {late}"
    );
    // Nothing got mixed up on its way to the adapter either.
    let sent: Vec<String> = log
        .sent()
        .into_iter()
        .filter(|command| command != " ")
        .collect();
    assert!(sent.iter().all(|command| command.len() == 5), "{sent:?}");
    assert!(
        sent.windows(2).all(|pair| pair[0] < pair[1]),
        "in order, and none twice"
    );
}

// ---- Closing ----

#[test]
fn a_closed_driver_sends_nothing_and_lets_go_of_the_transport() {
    let (elm, log) = quick();
    elm.close();
    assert!(log.dropped());
    assert!(matches!(
        send(&elm, "ATI"),
        Err(ObdError::ConnectionLost { .. })
    ));
    assert!(log.sent().is_empty());
    elm.close();
}

#[test]
fn closing_ends_a_command_that_is_under_way() {
    let (elm, log) = quick();
    block_on(async {
        let mut waiting = Box::pin(elm.send("010C"));
        poll_fn(|cx| {
            assert!(waiting.as_mut().poll(cx).is_pending());
            Poll::Ready(())
        })
        .await;
        elm.close();
        assert!(matches!(
            waiting.await,
            Err(ObdError::ConnectionLost { .. })
        ));
    });
    assert!(log.dropped());
}

#[test]
fn after_a_panic_in_the_transport_the_driver_goes_on() {
    let (transport, _) = ScriptedTransport::new(|command| {
        assert_ne!(command, "BOOM", "expected by this test");
        echo(command, ms(20))
    });
    let elm = Arc::new(Elm327::new(transport));
    let panicking = Arc::clone(&elm);
    assert!(
        thread::spawn(move || send(&panicking, "BOOM"))
            .join()
            .is_err()
    );
    assert_eq!(send(&elm, "010D").unwrap(), ["010D-reply"]);
}

// ---- "Response pending" (7F xx 78): the ECU needs more time ----

const PENDING: &str = "83 F1 10 7F 03 78 1E\r";

/// How long the exchange took, and its result.
fn slow(reply: Vec<(u64, &'static str)>, bus: Bus) -> (Duration, Lines) {
    let (transport, log) = ScriptedTransport::new(move |_| {
        reply
            .iter()
            .map(|(at, text)| (ms(*at), (*text).to_owned()))
            .collect()
    });
    let elm = Elm327::new(transport);
    let start = log.now();
    let result =
        block_on(elm.exchange("03", ms(5_000), |lines| announces_answer(lines, bus, true)));
    (log.now() - start, result)
}

#[test]
fn a_slow_answer_is_waited_for() {
    // Just in time, but the adapter shows its prompt a little later.
    let answer = "87 F1 10 43 03 01 00 00 00 00 CF\r";
    let (_, result) = slow(
        vec![(100, PENDING), (4_900, answer), (5_100, "\r>")],
        Bus::Legacy,
    );
    assert_eq!(result.unwrap(), [PENDING.trim(), answer.trim()]);

    let (took, result) = slow(
        vec![
            (100, PENDING),
            (5_000, PENDING),
            (9_900, PENDING),
            (14_800, answer),
            (15_000, "\r>"),
        ],
        Bus::Legacy,
    );
    assert_eq!(result.unwrap().len(), 4);
    assert_eq!(took, ms(15_000));

    let (_, result) = slow(
        vec![(100, "7E8 03 7F 03 78\r"), (9_000, "7E8 02 43 00\r\r>")],
        Bus::Can11,
    );
    assert_eq!(result.unwrap().len(), 2);
}

#[test]
fn an_answer_that_never_comes_ends_the_wait() {
    let (took, result) = slow(vec![(100, PENDING)], Bus::Legacy);
    assert!(timed_out(&result));
    assert_eq!(took, ms(11_000));

    // The ECU never stops asking for more time.
    let forever = (0..100).map(|i| ((4 * i + 1) * 1_000, PENDING)).collect();
    let (took, result) = slow(forever, Bus::Legacy);
    assert!(timed_out(&result));
    assert_eq!(took, ms(35_000));
}

#[test]
fn others_are_not_waited_for_any_longer() {
    let (took, result) = slow(
        vec![(100, "84 F1 10 41 0C 1A F8 E4\r"), (7_000, "\r>")],
        Bus::Legacy,
    );
    assert!(timed_out(&result));
    assert_eq!(took, ms(5_000));
}
