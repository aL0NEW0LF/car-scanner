//! Android's `ConsoleActionsTest`, `ConsoleReconnectTest` and `ConsoleSettingsTest`, through the scanner.

use std::time::Duration;

use gpui_kit::{AppContext as _, Entity, TestAppContext};
use obdii::simulator::DemoScenario;

use super::settings::Settings;
use super::{Console, LineKind, MOST_LINES, Verdict};
use crate::adapter::Adapter;
use crate::fake_link::{Faults, vin_frames};
use crate::scanner::{Connection, Scanner};

const TO_ALL: &str =
    "It goes to every computer that takes standard requests: no header (ATSH) is set.";

fn connected(cx: &mut TestAppContext) -> (Entity<Scanner>, Faults) {
    let scanner = cx.new(|_| Scanner::new());
    let faults = Faults::connect(&scanner, DemoScenario::IbizaRunning, cx);
    (scanner, faults)
}

fn send(scanner: &Entity<Scanner>, command: &str, cx: &mut TestAppContext) -> Option<Verdict> {
    let verdict = scanner.update(cx, |scanner, cx| scanner.send_command(command, cx));
    cx.run_until_parked();
    verdict
}

/// As the user does it, who confirms at once.
fn send_confirmed(scanner: &Entity<Scanner>, command: &str, cx: &mut TestAppContext) {
    assert_eq!(send(scanner, command, cx), Some(Verdict::Ask), "{command}");
    confirm(scanner, cx);
}

fn confirm(scanner: &Entity<Scanner>, cx: &mut TestAppContext) {
    scanner.update(cx, Scanner::confirm_command);
    cx.run_until_parked();
}

fn with_console<T>(
    scanner: &Entity<Scanner>,
    cx: &TestAppContext,
    look: impl FnOnce(&Console) -> T,
) -> T {
    scanner.read_with(cx, |scanner, _| look(scanner.console()))
}

fn last(scanner: &Entity<Scanner>, cx: &TestAppContext) -> (LineKind, String) {
    with_console(scanner, cx, |console| {
        let line = console.lines.last().expect("a line");
        (line.kind, line.text.to_string())
    })
}

fn problem(scanner: &Entity<Scanner>, cx: &TestAppContext) -> String {
    let (kind, text) = last(scanner, cx);
    assert_eq!(kind, LineKind::Problem, "{text}");
    text
}

fn question(scanner: &Entity<Scanner>, cx: &TestAppContext) -> Option<String> {
    with_console(scanner, cx, |console| {
        Some(console.asking.as_ref()?.text().into())
    })
}

fn read_codes(scanner: &Entity<Scanner>, cx: &mut TestAppContext) {
    scanner.update(cx, Scanner::read_codes);
    cx.run_until_parked();
}

/// What the page with the fault codes says instead of the codes; `None` if it still shows them.
fn told_on_codes(scanner: &Entity<Scanner>, cx: &TestAppContext) -> Option<String> {
    scanner.read_with(cx, |scanner, _| {
        let codes = scanner.codes();
        if codes.report.is_some() {
            return None;
        }
        let notice = codes.notice.as_ref().expect("a notice");
        Some(format!("{}: {}", notice.title, notice.text))
    })
}

fn is_connected(scanner: &Entity<Scanner>, cx: &TestAppContext) -> bool {
    scanner.read_with(cx, |scanner, _| scanner.car().is_some())
}

/// As the page with the fault codes notices it.
fn lose_connection(scanner: &Entity<Scanner>, faults: &Faults, cx: &mut TestAppContext) {
    faults.unplug();
    read_codes(scanner, cx);
    assert!(!is_connected(scanner, cx));
    faults.plug_in();
}

fn reconnect(scanner: &Entity<Scanner>, cx: &mut TestAppContext) {
    for _ in 0..30 {
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
    }
    assert!(is_connected(scanner, cx));
}

#[gpui_kit::test]
fn shows_what_was_sent_and_what_came_back(cx: &mut TestAppContext) {
    let (scanner, faults) = connected(cx);
    assert_eq!(send(&scanner, " 01 0c ", cx), Some(Verdict::Send));
    let (kind, reply) = last(&scanner, cx);
    assert_eq!(kind, LineKind::Reply);
    assert!(reply.starts_with("7E804410C"), "{reply}");
    faults.reply("0902", &vin_frames("7E8", "VSSZZZ6JZCR000000"));
    send(&scanner, "0902", cx);
    assert_eq!(last(&scanner, cx).1.lines().count(), 3);
    faults.reply("ATI", "");
    send(&scanner, "ATI", cx);
    assert_eq!(last(&scanner, cx).1, "(empty reply)");
    with_console(&scanner, cx, |console| {
        assert_eq!(
            console.history().collect::<Vec<_>>(),
            ["01 0C", "0902", "ATI"]
        );
        let text = console.text();
        assert!(text.starts_with("> 01 0C\n7E804410C"), "{text}");
        assert!(text.ends_with("> ATI\n(empty reply)"), "{text}");
    });

    assert_eq!(send(&scanner, "  ", cx), None);
    faults.hang_at("ATDP");
    send(&scanner, "ATDP", cx);
    assert_eq!(send(&scanner, "ATRV", cx), None, "one after the other");
    faults.wake_up();
    cx.run_until_parked();
    assert_eq!(send(&scanner, "ATRV", cx), Some(Verdict::Send));

    for _ in 0..MOST_LINES {
        send(&scanner, "ATRV", cx);
    }
    with_console(&scanner, cx, |console| {
        assert_eq!(console.lines.len(), MOST_LINES);
        assert!(console.said() > 2 * MOST_LINES);
    });
}

#[gpui_kit::test]
fn what_may_change_the_car_is_only_sent_once_confirmed(cx: &mut TestAppContext) {
    let (scanner, faults) = connected(cx);
    for (command, known) in [
        ("04", true),
        ("2e f1 90 00", true),
        ("B00102", false),
        ("VTSET", false),
    ] {
        let sent = command.to_uppercase();
        assert_eq!(send(&scanner, command, cx), Some(Verdict::Ask));
        let text = question(&scanner, cx).unwrap();
        assert_eq!(
            text.contains("can change something in the car"),
            known,
            "{text}"
        );
        assert_eq!(text.contains("doesn't know what"), !known, "{text}");
        assert!(text.contains(&sent) && text.ends_with(TO_ALL), "{text}");
        let plain: String = sent.split_whitespace().collect();
        assert_eq!(faults.times_sent(&plain), 0);

        // Changing one's mind ends it.
        scanner.update(cx, Scanner::cancel_command);
        confirm(&scanner, cx);
        assert_eq!(faults.times_sent(&plain), 0, "{command}");

        send_confirmed(&scanner, command, cx);
        assert_eq!(faults.times_sent(&plain), 1, "{command}");
        // Once confirmed is not for ever.
        confirm(&scanner, cx);
        assert_eq!(faults.times_sent(&plain), 1, "{command}");
    }
    // Another command takes the question away.
    send(&scanner, "04", cx);
    assert_eq!(send(&scanner, "ATRV", cx), Some(Verdict::Send));
    confirm(&scanner, cx);
    assert_eq!(faults.times_sent("04"), 1);
}

#[gpui_kit::test]
fn says_why_a_command_was_not_sent(cx: &mut TestAppContext) {
    let (scanner, faults) = connected(cx);
    let resets = faults.times_sent("ATZ");
    send(&scanner, "atz", cx);
    assert_eq!(
        problem(&scanner, cx),
        "ATZ wasn't sent: it would change adapter settings that the app relies on. To reset the adapter, disconnect \
         and connect again."
    );
    assert_eq!(faults.times_sent("ATZ"), resets);
    send(&scanner, "ATCAF0", cx);
    assert!(problem(&scanner, cx).contains("a harmless request could change something in the car"));
    send_confirmed(&scanner, "é", cx);
    assert!(problem(&scanner, cx).contains("plain ASCII"));

    faults.never_finish("010C");
    send(&scanner, "010C", cx);
    assert_eq!(
        problem(&scanner, cx),
        "The command failed: the adapter didn't finish its reply."
    );
}

#[gpui_kit::test]
fn codes_cleared_here_leave_the_page_with_the_codes(cx: &mut TestAppContext) {
    let (scanner, faults) = connected(cx);
    read_codes(&scanner, cx);
    scanner.update(cx, Scanner::read_tests);
    cx.run_until_parked();

    // A refusal, a read and a command that wasn't sent change nothing.
    faults.reply("04", "7E8037F0422");
    send_confirmed(&scanner, "04", cx);
    for command in ["03", "ATRV", "ATZ"] {
        send(&scanner, command, cx);
    }
    assert_eq!(told_on_codes(&scanner, cx), None);
    faults.own_reply("04");

    send_confirmed(&scanner, " 0 4 ", cx);
    assert_eq!(
        told_on_codes(&scanner, cx).unwrap(),
        "Fault codes cleared: That was done from the Console, so those read before are no longer shown. Leave the \
         ignition ON and click Read to see what the car reports now."
    );
    scanner.read_with(cx, |scanner, _| {
        let tests = &scanner.codes().tests;
        assert!(tests.results.is_none());
        assert!(tests.message.as_ref().unwrap().contains("were cleared"));
    });
    read_codes(&scanner, cx);
    scanner.read_with(cx, |scanner, _| {
        let report = scanner.codes().report.as_ref().unwrap();
        assert!(report.codes.stored.is_empty());
    });
}

const MAYBE: &str = "The fault codes may have been cleared: A command sent from the Console may have done it, so those \
                     read before are no longer shown. Leave the ignition ON and click Read to see.";

#[gpui_kit::test]
fn a_clear_without_a_clear_answer_may_have_worked(cx: &mut TestAppContext) {
    let (scanner, faults) = connected(cx);
    faults.reply("ATWMC133F104", "OK");
    faults.reply("STPXH:7DF,D:04,R:0", "");
    faults.reply("14FFFFFF", "7E80154");
    for command in [
        "04",
        "ATWM C133F104",
        "STPX H:7DF, D:04, R:0",
        "14 FF FF FF",
    ] {
        faults.fall_asleep();
        faults.own_reply("04");
        faults.wake_up();
        read_codes(&scanner, cx);
        faults.reply("04", "NO DATA");
        send_confirmed(&scanner, command, cx);
        assert_eq!(last(&scanner, cx).0, LineKind::Reply);
        assert_eq!(
            told_on_codes(&scanner, cx).as_deref(),
            Some(MAYBE),
            "{command}"
        );
    }

    read_codes(&scanner, cx);
    faults.never_finish("04");
    send_confirmed(&scanner, "04", cx);
    assert_eq!(
        problem(&scanner, cx),
        "The car didn't confirm the command: the adapter didn't finish its reply. It isn't known whether the car \
         carried it out."
    );
    assert_eq!(told_on_codes(&scanner, cx).as_deref(), Some(MAYBE));
}

/// The setting that points the adapter where the request goes got no reply: the 04 itself was never sent.
#[gpui_kit::test]
fn a_clear_that_was_never_sent_keeps_the_codes(cx: &mut TestAppContext) {
    let (scanner, faults) = connected(cx);
    send(&scanner, "ATSH7E1", cx);
    read_codes(&scanner, cx);
    faults.never_finish("ATSH7E1");
    send_confirmed(&scanner, "04", cx);
    assert_eq!(
        problem(&scanner, cx),
        "The command failed: the adapter didn't finish its reply."
    );
    assert_eq!(faults.times_sent("04"), 0);
    assert_eq!(told_on_codes(&scanner, cx), None);
}

#[gpui_kit::test]
fn codes_read_while_they_are_cleared_are_not_shown(cx: &mut TestAppContext) {
    let (scanner, faults) = connected(cx);
    // The codes are read before the clear, the rest after it.
    faults.hang_at("0A");
    scanner.update(cx, Scanner::read_codes);
    cx.run_until_parked();
    assert_eq!(send(&scanner, "04", cx), Some(Verdict::Ask));
    scanner.update(cx, Scanner::confirm_command);
    faults.wake_up();
    cx.run_until_parked();
    assert_eq!(faults.times_sent("04"), 1);
    let told = told_on_codes(&scanner, cx).unwrap();
    assert!(
        told.starts_with("Fault codes cleared: That was done"),
        "{told}"
    );
}

#[gpui_kit::test]
fn a_clear_ends_the_reading_of_the_detailed_tests(cx: &mut TestAppContext) {
    let (scanner, faults) = connected(cx);
    faults.hang_at("0621");
    scanner.update(cx, Scanner::read_tests);
    cx.run_until_parked();
    send_confirmed(&scanner, "04", cx);
    assert_eq!(faults.times_sent("04"), 0, "the car is still busy");
    faults.wake_up();
    cx.run_until_parked();
    assert_eq!(faults.times_sent("04"), 1);
    scanner.read_with(cx, |scanner, _| {
        let tests = &scanner.codes().tests;
        assert!(tests.results.is_none() && tests.progress.is_none());
        assert!(tests.message.as_ref().unwrap().contains("were cleared"));
    });
}

#[gpui_kit::test]
fn a_connection_lost_during_a_command(cx: &mut TestAppContext) {
    let (scanner, faults) = connected(cx);
    read_codes(&scanner, cx);
    faults.drop_at("04");
    send_confirmed(&scanner, "04", cx);
    assert_eq!(
        problem(&scanner, cx),
        "Connection lost. It isn't known whether the car carried out the command."
    );
    assert_eq!(told_on_codes(&scanner, cx).as_deref(), Some(MAYBE));
    assert_eq!(send(&scanner, "ATRV", cx), None);
    reconnect(&scanner, cx);
    assert_eq!(faults.times_sent("04"), 1, "never again by itself");

    faults.drop_at("ATDP");
    send(&scanner, "ATDP", cx);
    assert_eq!(problem(&scanner, cx), "Connection lost.");
    reconnect(&scanner, cx);

    // The user's own doing.
    faults.hang_at("2EF19000");
    send_confirmed(&scanner, "2EF19000", cx);
    scanner.update(cx, |scanner, cx| scanner.disconnect(cx));
    assert!(problem(&scanner, cx).starts_with("You disconnected. It isn't known"));
}

#[gpui_kit::test]
fn a_clear_for_one_module_does_not_go_to_all_after_a_reconnection(cx: &mut TestAppContext) {
    let (scanner, faults) = connected(cx);
    send(&scanner, "ATSH7E1", cx);
    assert_eq!(send(&scanner, "14FFFFFF", cx), Some(Verdict::Ask));
    let text = question(&scanner, cx).unwrap();
    assert!(
        text.ends_with("It goes where the settings typed before send it: ATSH7E1."),
        "{text}"
    );

    lose_connection(&scanner, &faults, cx);
    assert_eq!(question(&scanner, cx), None);
    let text = with_console(&scanner, cx, Console::text);
    let expected = "14FFFFFF was not sent: the connection was lost before you confirmed it.\n\
                    The connection was lost. These settings typed before no longer apply: ATSH7E1. Type them again once \
                    the app has reconnected, if you still need them.";
    assert!(text.ends_with(expected), "{text}");
    reconnect(&scanner, cx);
    // A click on a dialog that hasn't gone yet.
    confirm(&scanner, cx);
    assert_eq!(faults.times_sent("14FFFFFF"), 0);

    // Commands for the adapter don't depend on the settings.
    assert_eq!(send(&scanner, "ATRV", cx), Some(Verdict::Send));
    assert_eq!(send(&scanner, "14FFFFFF", cx), Some(Verdict::HoldBack));
    assert_eq!(
        problem(&scanner, cx),
        format!(
            "14FFFFFF was not sent: these settings, typed before the connection was lost, no longer apply: ATSH7E1. \
             Type them again first, or send 14FFFFFF again to send it without them. {TO_ALL}"
        )
    );
    // Once told is enough.
    assert_eq!(send(&scanner, "14FFFFFF", cx), Some(Verdict::Ask));
    assert!(question(&scanner, cx).unwrap().ends_with(TO_ALL));
    assert_eq!(faults.times_sent("14FFFFFF"), 0);
}

#[gpui_kit::test]
fn a_setting_typed_again_applies_as_before(cx: &mut TestAppContext) {
    let (scanner, faults) = connected(cx);
    send(&scanner, "ATSH7E1", cx);
    // Twice in a row: it is still told.
    for _ in 0..2 {
        lose_connection(&scanner, &faults, cx);
        reconnect(&scanner, cx);
    }
    send(&scanner, "ATSH7E1", cx);
    assert_eq!(send(&scanner, "0100", cx), Some(Verdict::Send));

    // One whose answer got lost with the connection counts as lost too.
    faults.drop_at("ATCRA7E9");
    send(&scanner, "ATCRA7E9", cx);
    reconnect(&scanner, cx);
    assert_eq!(send(&scanner, "0100", cx), Some(Verdict::HoldBack));
    assert!(problem(&scanner, cx).contains("no longer apply: ATSH7E1, ATCRA7E9."));
}

#[gpui_kit::test]
fn nothing_typed_outlives_the_car(cx: &mut TestAppContext) {
    let (scanner, faults) = connected(cx);
    send(&scanner, "ATSH7E1", cx);
    send(&scanner, "04", cx);
    scanner.update(cx, |scanner, cx| scanner.disconnect(cx));
    assert_eq!(question(&scanner, cx), None);
    confirm(&scanner, cx);
    with_console(&scanner, cx, |console| {
        assert_eq!(console.history().collect::<Vec<_>>(), ["ATSH7E1"]);
    });
    scanner.update(cx, |scanner, cx| {
        scanner.connect(Adapter::Demo(DemoScenario::IbizaRunning), cx);
    });
    cx.run_until_parked();
    with_console(&scanner, cx, |console| assert!(console.lines.is_empty()));
    assert_eq!(send(&scanner, "0100", cx), Some(Verdict::Send));
    assert_eq!(faults.times_sent("04"), 0);

    // The adapter comes back in another car.
    send(&scanner, "ATSH7E1", cx);
    faults.unplug();
    read_codes(&scanner, cx);
    faults.plug_in();
    faults.reply("0902", &vin_frames("7E8", "VSSZZZ6JZCR000001"));
    reconnect(&scanner, cx);
    scanner.read_with(cx, |scanner, _| {
        assert!(matches!(scanner.connection(), Connection::Connected(_)));
        assert!(scanner.car_notice().is_some());
        assert!(scanner.console().lines.is_empty());
    });
    assert_eq!(send(&scanner, "0100", cx), Some(Verdict::Send));
}

/// What the app says about a setting is only true if the library also keeps it.
#[gpui_kit::test]
fn the_library_makes_the_same_settings_again_for_the_next_request(cx: &mut TestAppContext) {
    let settings = [
        "ATSH7E1",
        "ATCRA7E9",
        "ATAR",
        "ATSR7E9",
        "ATRA7E9",
        "ATCFC0",
        "ATCF7E8",
        "ATCM7F8",
        "ATCP18",
        "ATTAF1",
        "ATFCSH7E1",
        "ATFCSD300000",
        "ATFCSM1",
        "ATCEAF1",
        "STCAF1,F1",
    ];
    assert_eq!(settings.len(), super::settings::KINDS.len());
    for setting in settings {
        let (scanner, faults) = connected(cx);
        faults.reply(setting, "OK");
        assert_eq!(
            send(&scanner, setting, cx),
            Some(Verdict::Send),
            "{setting}"
        );
        with_console(&scanner, cx, |console| {
            assert_eq!(console.settings.applied().as_deref(), Some(setting));
        });
        read_codes(&scanner, cx);
        let before = faults.times_sent(setting);
        send(&scanner, "0100", cx);
        assert_eq!(faults.times_sent(setting), before + 1, "{setting}");
    }
}

fn typed(commands: &[&str]) -> Settings {
    let mut settings = Settings::default();
    for command in commands {
        settings.after(command, Some(&["OK".into()]));
    }
    settings
}

#[test]
fn a_request_goes_where_the_confirmed_settings_point() {
    let set = |settings: &str| {
        Some(format!(
            "It goes where the settings typed before send it: {settings}."
        ))
    };
    let all = Some(TO_ALL.to_owned());
    let cases: [(&[&str], &str, _); 13] = [
        (&[], "14FFFFFF", all.clone()),
        (&["AT SH 7E1"], "14 FF FF FF", set("ATSH7E1")),
        (&["ATSH7E1", "ATSH7E2"], "04", set("ATSH7E2")),
        (&["ATSHDA10F1", "ATCP17"], "04", set("ATSHDA10F1, ATCP17")),
        (&["ATCEAF1"], "04", set("ATCEAF1")),
        (&["ATSH7E1"], "STPX D:04", set("ATSH7E1")),
        // A filter or a default doesn't point it anywhere else.
        (&["ATCRA7E9"], "14FFFFFF", all.clone()),
        (&["ATCFC0", "ATFCSH7E1", "ATTAF9"], "04", all.clone()),
        (&["ATCEAF1", "ATCEA"], "04", all.clone()),
        (&["ATCRA7E9", "ATSH7E1"], "04", set("ATSH7E1")),
        // It has its own header, or is for the adapter.
        (&["ATSH7E1"], "STPX H:7E0, D:04", None),
        (&["ATSH7E1"], "STPPMA 250, 7DF, 04", None),
        (&["ATSH7E1"], "ATWM C133F104", None),
    ];
    for (settings, command, destination) in cases {
        assert_eq!(
            typed(settings).destination(command).map(String::from),
            destination,
            "{settings:?} {command}"
        );
    }

    let destination =
        |settings: &Settings, command: &str| settings.destination(command).map(String::from);
    // One that the adapter didn't confirm isn't one: the library goes on with the one before.
    for reply in [Some("?"), Some(""), Some("NO DATA"), None] {
        let mut settings = typed(&["ATSH7E1"]);
        let reply = reply.map(|reply| [reply.to_owned()]);
        settings.after("ATSH7E2", reply.as_ref().map(|lines| &lines[..]));
        assert_eq!(destination(&settings, "04"), set("ATSH7E1"));
    }

    // Data announced to an OBDLink goes where the announcement said, once.
    let mut settings = Settings::default();
    settings.after("STPX H:7E1, L:4", Some(&["DATA".into()]));
    assert_eq!(destination(&settings, "14FFFFFF"), set("STPXH:7E1,L:4"));
    settings.after("14FFFFFF", Some(&["7E90154".into()]));
    assert_eq!(destination(&settings, "14FFFFFF"), all);
}

#[test]
fn only_requests_are_held_back_after_a_lost_connection() {
    let mut lost = typed(&["ATSH7E1", "ATCRA7E9"]);
    lost.connection_lost(None);
    for request in [
        "14FFFFFF",
        "0100",
        "STPX H:7E0, D:04",
        "STPPMA 250, 7DF, 04",
        "GARBAGE",
    ] {
        assert!(lost.holds_back(request), "{request}");
    }
    for command in ["ATRV", "AT SH 7E1", "STI", "STDI"] {
        assert!(!lost.holds_back(command), "{command}");
    }
    // Only what isn't typed again stays lost.
    lost.after("ATSH7E1", Some(&["?".into()]));
    lost.after("ATSH7E1", Some(&["OK".into()]));
    assert!(lost.holds_back("04"));
    assert_eq!(lost.clone().take_lost(), "ATCRA7E9");
    lost.after("ATCRA7E9", Some(&["OK".into()]));
    assert!(!lost.holds_back("04"));

    for harmless in [&[][..], &["ATST32", "ATE0"]] {
        let mut settings = typed(harmless);
        settings.connection_lost(Some("14FFFFFF"));
        assert!(!settings.holds_back("04"));
    }
}
