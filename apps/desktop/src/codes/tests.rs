//! Android's `DtcActionsTest`, `UnansweredClearTest`, `MissingAnswersTest`, `ReadinessVerdictTest`
//! and `FreezeFrameValuesTest`, as the user meets them: through the scanner.

use std::time::Duration;

use gpui_kit::{AppContext as _, Entity, TestAppContext};
use obdii::PidSpec;
use obdii::simulator::DemoScenario;

use super::texts::{self, CodeList, Verdict};
use super::{FaultCodes, Report};
use crate::adapter::Adapter;
use crate::fake_link::Faults;
use crate::scanner::{Connection, Scanner};

const DEMO: Adapter = Adapter::Demo(DemoScenario::IbizaRunning);

fn connected(cx: &mut TestAppContext) -> (Entity<Scanner>, Faults) {
    let scanner = cx.new(|_| Scanner::new());
    let faults = Faults::connect(&scanner, DemoScenario::IbizaRunning, cx);
    (scanner, faults)
}

fn let_pass(time: Duration, cx: &mut TestAppContext) {
    cx.executor().advance_clock(time);
    cx.run_until_parked();
}

fn read(scanner: &Entity<Scanner>, cx: &mut TestAppContext) {
    scanner.update(cx, Scanner::read_codes);
    cx.run_until_parked();
}

/// As the user does it, who confirms at once.
fn clear(scanner: &Entity<Scanner>, cx: &mut TestAppContext) {
    scanner.update(cx, |scanner, cx| {
        scanner.ask_to_clear_codes(cx);
        scanner.clear_codes(cx);
    });
    cx.run_until_parked();
}

fn with_codes<T>(
    scanner: &Entity<Scanner>,
    cx: &TestAppContext,
    look: impl FnOnce(&FaultCodes) -> T,
) -> T {
    scanner.read_with(cx, |scanner, _| look(scanner.codes()))
}

fn with_report<T>(
    scanner: &Entity<Scanner>,
    cx: &TestAppContext,
    look: impl FnOnce(&Report) -> T,
) -> T {
    with_codes(scanner, cx, |codes| {
        look(codes.report.as_ref().expect("a report"))
    })
}

/// The stored codes on the page; `None` if it shows no report.
fn stored(scanner: &Entity<Scanner>, cx: &TestAppContext) -> Option<Vec<String>> {
    with_codes(scanner, cx, |codes| {
        let report = codes.report.as_ref()?;
        Some(
            report
                .codes
                .stored
                .iter()
                .map(ToString::to_string)
                .collect(),
        )
    })
}

fn told(scanner: &Entity<Scanner>, cx: &TestAppContext) -> String {
    with_codes(scanner, cx, |codes| {
        assert!(codes.work.is_none(), "still at it");
        let notice = codes.notice.as_ref().expect("a notice");
        format!("{}: {}", notice.title, notice.text)
    })
}

#[gpui_kit::test]
fn reads_all_that_the_car_reports(cx: &mut TestAppContext) {
    let (scanner, _) = connected(cx);
    read(&scanner, cx);
    assert_eq!(stored(&scanner, cx).unwrap().len(), 2);
    with_report(&scanner, cx, |report| {
        for list in [CodeList::Stored, CodeList::Pending] {
            let text = list.of(&report.codes);
            assert!(text.codes.is_some() && text.note.is_none(), "{list:?}");
        }
        let permanent = CodeList::Permanent.of(&report.codes);
        assert_eq!(permanent.codes, None, "this car doesn't report them");
        assert!(permanent.note.unwrap().contains("Older cars"));
        let frame = texts::freeze_frame(report.freeze_frame.as_ref());
        assert!(frame.title.starts_with("Engine conditions saved when P"));
        assert!(!frame.values.is_empty());
        let verdict = texts::verdict(report.readiness.as_ref(), report.status_reported);
        assert_eq!(verdict.verdict, Verdict::Fails);
        assert_eq!(verdict.headline, "Check-engine light ON (2 stored codes)");
    });
    with_codes(&scanner, cx, |codes| assert!(codes.notice.is_none()));
}

#[gpui_kit::test]
fn a_car_that_does_not_answer_is_not_a_car_without_codes(cx: &mut TestAppContext) {
    let (scanner, faults) = connected(cx);
    read(&scanner, cx);
    faults.fall_asleep();
    read(&scanner, cx);
    assert_eq!(stored(&scanner, cx), None, "they could pass for its answer");
    assert!(told(&scanner, cx).contains("Turn the ignition ON"));

    // It is awake: the ignition has nothing to do with it.
    faults.wake_up();
    faults.reply("03", "NO DATA");
    read(&scanner, cx);
    assert_eq!(stored(&scanner, cx), None);
    let text = told(&scanner, cx);
    assert!(text.contains("The car answers other requests"), "{text}");
}

#[gpui_kit::test]
fn codes_read_before_are_marked_as_such(cx: &mut TestAppContext) {
    let (scanner, faults) = connected(cx);
    read(&scanner, cx);
    faults.never_finish("03");
    read(&scanner, cx);
    assert_eq!(stored(&scanner, cx).unwrap().len(), 2);
    let text = told(&scanner, cx);
    assert!(
        text.contains("The adapter didn't finish its reply."),
        "{text}"
    );
    assert!(text.ends_with("Below is what was read before."), "{text}");
}

#[gpui_kit::test]
fn a_light_that_the_gearbox_asks_for_is_on(cx: &mut TestAppContext) {
    let (scanner, faults) = connected(cx);
    faults.reply("0101", "7E806410100076500\r7E906410181000000");
    faults.reply("03", "7E8024300\r7E90443010715");
    read(&scanner, cx);
    assert_eq!(stored(&scanner, cx).unwrap(), ["P0715"]);
    with_report(&scanner, cx, |report| {
        let verdict = texts::verdict(report.readiness.as_ref(), true);
        assert_eq!(verdict.headline, "Check-engine light ON (1 stored code)");
    });
}

#[gpui_kit::test]
fn a_list_with_an_answer_missing_is_not_called_empty(cx: &mut TestAppContext) {
    let scanner = cx.new(|_| Scanner::new());
    let faults = Faults::connect(&scanner, DemoScenario::GearboxFault, cx);
    faults.reply("03", "7E8024300");
    read(&scanner, cx);
    with_report(&scanner, cx, |report| {
        let text = CodeList::Stored.of(&report.codes);
        assert_eq!(text.codes, None);
        let note = text.note.unwrap();
        assert!(note.contains("there may be some: computer 7E9"), "{note}");
    });
    faults.reply("03", "7E80443010301\r7E9037F0322");
    read(&scanner, cx);
    with_report(&scanner, cx, |report| {
        let text = CodeList::Stored.of(&report.codes);
        assert_eq!(text.codes.map(<[_]>::len), Some(1));
        let note = text.note.unwrap();
        assert!(note.starts_with("There may be more codes: "), "{note}");
        assert!(
            note.contains("computer 7E9 refused: conditions not correct (22)"),
            "{note}"
        );
    });
}

#[gpui_kit::test]
fn only_an_answer_to_the_question_clears_the_codes(cx: &mut TestAppContext) {
    let (scanner, faults) = connected(cx);
    let act = |action: fn(&mut Scanner, &mut gpui_kit::Context<Scanner>),
               cx: &mut TestAppContext| {
        scanner.update(cx, action);
        cx.run_until_parked();
    };
    act(Scanner::clear_codes, cx);
    act(Scanner::ask_to_clear_codes, cx);
    act(Scanner::keep_codes, cx);
    act(Scanner::clear_codes, cx);
    assert_eq!(faults.times_sent("04"), 0);

    act(Scanner::ask_to_clear_codes, cx);
    act(Scanner::clear_codes, cx);
    act(Scanner::clear_codes, cx);
    assert_eq!(faults.times_sent("04"), 1);
    assert_eq!(stored(&scanner, cx).unwrap(), [""; 0]);
    with_codes(&scanner, cx, |codes| {
        assert!(codes.notice.as_ref().unwrap().is_good)
    });
    let text = told(&scanner, cx);
    assert!(
        text.starts_with("Fault codes cleared: The readiness monitors are reset too."),
        "{text}"
    );
}

#[gpui_kit::test]
fn the_question_ends_with_its_connection(cx: &mut TestAppContext) {
    let (scanner, faults) = connected(cx);
    scanner.update(cx, Scanner::ask_to_clear_codes);
    faults.unplug();
    scanner.update(cx, |scanner, cx| scanner.set_live_visible(true, cx));
    cx.run_until_parked();
    with_codes(&scanner, cx, |codes| assert!(!codes.asking));
    assert!(
        told(&scanner, cx)
            .contains("The fault codes were not cleared: The connection was lost before you")
    );

    // A late click is for a question that isn't there any more.
    faults.plug_in();
    let_pass(Duration::from_secs(1), cx);
    scanner.read_with(cx, |scanner, _| assert!(scanner.car().is_some()));
    scanner.update(cx, Scanner::clear_codes);
    cx.run_until_parked();
    assert_eq!(faults.times_sent("04"), 0);
}

#[gpui_kit::test]
fn a_refusal_changes_nothing(cx: &mut TestAppContext) {
    let (scanner, faults) = connected(cx);
    read(&scanner, cx);
    faults.reply("04", "7E8037F0422");
    clear(&scanner, cx);
    assert_eq!(stored(&scanner, cx).unwrap().len(), 2);
    let text = told(&scanner, cx);
    assert!(
        text.starts_with("The fault codes were not cleared: "),
        "{text}"
    );
    assert!(text.contains("conditions not correct (22)"), "{text}");
}

#[gpui_kit::test]
fn without_a_confirmation_the_car_tells_what_is_left(cx: &mut TestAppContext) {
    for reply in [None, Some("NO DATA")] {
        for is_carried_out in [true, false] {
            let (scanner, faults) = connected(cx);
            match reply {
                Some(reply) => faults.reply("04", reply),
                None => faults.never_finish("04"),
            }
            if is_carried_out {
                faults.carry_out("04");
            }
            clear(&scanner, cx);
            let left = if is_carried_out { 0 } else { 2 };
            assert_eq!(stored(&scanner, cx).unwrap().len(), left);
            let text = told(&scanner, cx);
            assert!(
                text.starts_with("The car didn't confirm that the codes were cleared: "),
                "{text}"
            );
            assert_eq!(faults.times_sent("04"), 1);
        }
    }
}

#[gpui_kit::test]
fn says_which_computer_did_not_confirm_it(cx: &mut TestAppContext) {
    let scanner = cx.new(|_| Scanner::new());
    let faults = Faults::connect(&scanner, DemoScenario::GearboxFault, cx);
    faults.reply("04", "7E80144\r7E9037F0422");
    clear(&scanner, cx);
    let text = told(&scanner, cx);
    assert!(
        text.starts_with("Fault codes cleared: Not all of the car's computers confirmed it: "),
        "{text}"
    );
    assert!(text.contains("computer 7E9 refused"), "{text}");
    with_codes(&scanner, cx, |codes| {
        assert!(!codes.notice.as_ref().unwrap().is_good)
    });
}

#[gpui_kit::test]
fn a_car_busy_clearing_gets_time_to_answer(cx: &mut TestAppContext) {
    let (scanner, faults) = connected(cx);
    faults.fall_asleep();
    faults.carry_out("04");
    clear(&scanner, cx);
    with_codes(&scanner, cx, |codes| assert!(codes.work.is_some()));
    faults.wake_up();
    let_pass(super::CLEARING_TIME, cx);
    assert_eq!(stored(&scanner, cx).unwrap(), [""; 0]);
    assert!(told(&scanner, cx).contains("didn't confirm"));
    assert_eq!(faults.times_sent("04"), 1);
}

#[gpui_kit::test]
fn only_a_car_that_stays_silent_may_be_asleep(cx: &mut TestAppContext) {
    for reply in ["NO DATA", "UNABLE TO CONNECT", "CAN ERROR"] {
        let (scanner, faults) = connected(cx);
        faults.stay_silent(reply);
        clear(&scanner, cx);
        let_pass(super::CLEARING_TIME, cx);
        assert_eq!(stored(&scanner, cx), None);
        let text = told(&scanner, cx);
        assert!(text.contains("The ignition may be off"), "{reply}: {text}");
        assert_eq!(faults.times_sent("04"), 1);
    }
    let (scanner, faults) = connected(cx);
    faults.reply("04", "NO DATA");
    faults.reply("03", "NO DATA");
    clear(&scanner, cx);
    let_pass(super::CLEARING_TIME, cx);
    assert_eq!(stored(&scanner, cx), None);
    let text = told(&scanner, cx);
    assert!(
        text.starts_with("It isn't known whether the codes were cleared: No answer."),
        "{text}"
    );
}

#[gpui_kit::test]
fn cleared_codes_that_cannot_be_read_again_are_still_cleared(cx: &mut TestAppContext) {
    let (scanner, faults) = connected(cx);
    read(&scanner, cx);
    faults.reply("03", "CAN ERROR");
    clear(&scanner, cx);
    assert_eq!(stored(&scanner, cx), None);
    let text = told(&scanner, cx);
    assert!(text.starts_with("Fault codes cleared: "), "{text}");
    assert!(text.contains("couldn't be read again"), "{text}");
}

#[gpui_kit::test]
fn a_lost_connection_does_not_take_the_outcome_with_it(cx: &mut TestAppContext) {
    let outcome = |drops_at: &str, confirms: bool, cx: &mut TestAppContext| {
        let (scanner, faults) = connected(cx);
        read(&scanner, cx);
        if !confirms {
            faults.never_finish("04");
        }
        faults.drop_at(drops_at);
        clear(&scanner, cx);
        scanner.read_with(cx, |scanner, _| {
            assert!(matches!(
                scanner.connection(),
                Connection::Reconnecting { .. }
            ));
        });
        assert_eq!(stored(&scanner, cx), None);
        let text = told(&scanner, cx);
        // It is still to be told once the app is connected again, and nothing is sent by itself.
        let_pass(Duration::from_secs(1), cx);
        scanner.read_with(cx, |scanner, _| assert!(scanner.car().is_some()));
        assert_eq!(told(&scanner, cx), text);
        assert_eq!(faults.times_sent("04"), 1);
        text
    };
    let cleared = "Fault codes cleared: The connection was lost before they could be read again.";
    let unknown = "It isn't known whether the codes were cleared: The connection was lost before the car confirmed it.";
    assert!(outcome("03", true, cx).starts_with(cleared));
    assert!(outcome("04", true, cx).starts_with(unknown));
    assert!(outcome("03", false, cx).starts_with(unknown));
}

#[gpui_kit::test]
fn disconnecting_while_it_clears_claims_nothing(cx: &mut TestAppContext) {
    let (scanner, _) = connected(cx);
    scanner.update(cx, |scanner, cx| {
        scanner.ask_to_clear_codes(cx);
        scanner.clear_codes(cx);
        scanner.disconnect(cx);
    });
    cx.run_until_parked();
    let text = told(&scanner, cx);
    assert!(
        text.starts_with("It isn't known whether the codes were cleared: You disconnected"),
        "{text}"
    );
}

#[gpui_kit::test]
fn the_codes_stay_for_the_same_car_only(cx: &mut TestAppContext) {
    let (scanner, _) = connected(cx);
    read(&scanner, cx);
    scanner.update(cx, Scanner::disconnect);
    assert_eq!(stored(&scanner, cx).unwrap().len(), 2);
    Faults::connect(&scanner, DemoScenario::IbizaRunning, cx);
    assert_eq!(stored(&scanner, cx).unwrap().len(), 2);

    scanner.update(cx, Scanner::disconnect);
    let faults = Faults::default();
    faults.reply("0902", "NO DATA");
    faults.take_over(&scanner, DemoScenario::IbizaRunning, cx);
    scanner.update(cx, |scanner, cx| scanner.connect(DEMO, cx));
    cx.run_until_parked();
    assert_eq!(stored(&scanner, cx), None, "it may be another car");
}

/// The verdict for the four data bytes of PID 01.
fn verdict_of(status: &str, cx: &mut TestAppContext) -> (Verdict, String) {
    let (scanner, faults) = connected(cx);
    faults.reply("0101", &format!("7E8064101{status}"));
    read(&scanner, cx);
    with_report(&scanner, cx, |report| {
        let text = texts::verdict(report.readiness.as_ref(), true);
        (text.verdict, text.headline)
    })
}

#[gpui_kit::test]
fn says_whether_the_car_is_ready_for_an_inspection(cx: &mut TestAppContext) {
    let expected = [
        (
            "00076500",
            Verdict::Ready,
            "Ready: all 7 supported monitors complete",
        ),
        (
            "00076505",
            Verdict::Unsure,
            "Not ready: 2 of 7 monitors incomplete",
        ),
        (
            "00000000",
            Verdict::Nothing,
            "The car reports no self-tests",
        ),
        (
            "82076505",
            Verdict::Fails,
            "Check-engine light ON (2 stored codes)",
        ),
    ];
    for (status, verdict, headline) in expected {
        assert_eq!(verdict_of(status, cx), (verdict, headline.to_owned()));
    }
}

#[test]
fn without_a_status_the_light_is_unknown() {
    let not_read = texts::verdict(None, true);
    assert_eq!(not_read.verdict, Verdict::Unsure);
    assert!(not_read.detail.starts_with("The light may be on."));
    let not_there = texts::verdict(None, false);
    assert!(not_there.headline.contains("doesn't report"));
    assert!(not_there.detail.contains("Look at the dashboard"));
}

#[test]
fn a_car_that_saves_only_the_code_has_no_conditions_to_show() {
    let decode = |pid: u8, bytes: &[u8]| PidSpec::find(pid).unwrap().decode(bytes).unwrap();
    // What a 2012 SEAT Ibiza 1.2 answers for its stored P0420.
    let pids = [
        0x03, 0x04, 0x05, 0x06, 0x07, 0x0B, 0x0C, 0x0D, 0x0E, 0x0F, 0x11, 0x1F, 0x33, 0x42, 0x43,
        0x44, 0x45, 0x46, 0x47, 0x49, 0x4A, 0x4C,
    ];
    let zeros = pids.map(|pid| decode(pid, &[0, 0]));
    assert!(texts::has_only_zeros(&zeros));
    for (i, pid) in pids.into_iter().enumerate() {
        let mut values = zeros.to_vec();
        values[i] = decode(pid, &[1, 1]);
        assert!(!texts::has_only_zeros(&values), "PID {pid:02X}");
    }
    // Ignition on, engine off: zero is what these are.
    let standstill = [0x04, 0x0C, 0x0D].map(|pid| decode(pid, &[0, 0]));
    assert!(!texts::has_only_zeros(&standstill));
    assert!(!texts::has_only_zeros(&[]));
}
