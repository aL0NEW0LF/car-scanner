//! The page with the fault codes: what the car reports, whether it is ready for an inspection, and
//! clearing the codes, after a question.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dialog::DialogFooter;
use gpui_kit::component::progress::Progress;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{
    ActiveTheme, Disableable as _, Icon, Sizable as _, StyledExt as _, WindowExt as _, h_flex,
    v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Div, Entity, Hsla, SharedString, Subscription, Window, div, px,
    relative,
};
use obdii::{Dtc, FreezeFrame, MonitorStatus, MonitorTest, MonitorTests, Readiness, TroubleCodes};

use super::parts::{PAGE_WIDTH, Section, Tone, column, icon, nothing_here, notice};
use crate::codes::texts::{self, CodeList, Verdict};
use crate::codes::{FaultCodes, Report, Work};
use crate::monitor_tests::{self, DetailedTests, Groups};
use crate::scanner::Scanner;
use crate::settings::Settings;
use crate::words::Text;
use crate::{t, tn};

fn intro() -> Text {
    t!(
        "The standard fault codes and self-tests of the car's emissions-related computers: the engine and, \
         on some cars, the gearbox."
    )
}

fn question() -> Text {
    t!(
        "Engine OFF, ignition ON. This also erases freeze-frame data and resets the readiness \
         monitors. You'll have to drive the car before an emissions inspection. If the fault is still \
         there, the code will come back."
    )
}

fn tests_intro() -> Text {
    t!(
        "What the car last measured in its self-tests, with the limits it uses. A weak part can show \
         here before there is a fault code. For a while after the codes are cleared, some cars give \
         0 for tests that haven't run again."
    )
}

type Handler = Box<dyn Fn(&mut Window, &mut App)>;

pub struct CodesPage {
    scanner: Entity<Scanner>,
    open_connection: Handler,
    /// The question whether to clear the codes is on screen.
    asking: bool,
    /// The detailed test results that need no attention are shown too.
    all_tests: bool,
    _subscription: Subscription,
}

impl CodesPage {
    pub fn new(
        scanner: Entity<Scanner>,
        open_connection: impl Fn(&mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            open_connection: Box::new(open_connection),
            asking: false,
            all_tests: false,
            _subscription: cx.observe_in(&scanner, window, |this, _, window, cx| {
                this.ask_if_needed(window, cx);
                cx.notify();
            }),
            scanner,
        }
    }

    /// The question belongs to the scanner, which ends it with the connection: the dialog only
    /// follows, whatever closes it.
    fn ask_if_needed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let asking = self.scanner.read(cx).codes().asking;
        if asking == self.asking {
            return;
        }
        self.asking = asking;
        if !asking {
            window.close_dialog(cx);
            return;
        }
        let scanner = self.scanner.clone();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let (clear, keep, escape) = (scanner.clone(), scanner.clone(), scanner.clone());
            let buttons = DialogFooter::new()
                .child(
                    Button::new("cancel")
                        .label(t!("Cancel"))
                        .on_click(move |_, _, cx| keep.update(cx, Scanner::keep_codes)),
                )
                .child(
                    Button::new("clear")
                        .danger()
                        .label(t!("Clear"))
                        .on_click(move |_, _, cx| clear.update(cx, Scanner::clear_codes)),
                );
            alert
                .title(t!("Clear fault codes?"))
                .description(question())
                .footer(buttons)
                // The Enter key, wherever the focus is: one that is still held down from opening the
                // question must not answer it.
                .on_ok(|_, _, _| false)
                .on_cancel(move |_, _, cx| {
                    escape.update(cx, Scanner::keep_codes);
                    false
                })
        });
    }

    fn read_button(&self, label: Text, cx: &Context<Self>) -> Button {
        Button::new("read-codes")
            .primary()
            .small()
            .label(label)
            .on_click(cx.listener(|this, _, _, cx| {
                this.scanner.update(cx, Scanner::read_codes);
            }))
    }

    #[cfg(test)]
    pub fn shows_all_tests(&self) -> bool {
        self.all_tests
    }

    fn read_tests_button(&self, cx: &Context<Self>) -> Button {
        Button::new("read-tests")
            .small()
            .label(t!("Read test results"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.scanner.update(cx, Scanner::read_tests);
            }))
    }

    fn connect_button(&self, cx: &Context<Self>) -> Button {
        Button::new("choose-adapter")
            .primary()
            .small()
            .label(t!("Choose an adapter"))
            .on_click(cx.listener(|this, _, window, cx| (this.open_connection)(window, cx)))
    }

    /// Before anything was read.
    fn nothing_yet(&self, connected: bool, ready: bool, cx: &Context<Self>) -> AnyElement {
        if connected {
            let read = h_flex()
                .flex_wrap()
                .justify_center()
                .gap_2()
                .child(
                    self.read_button(t!("Read fault codes"), cx)
                        .disabled(!ready),
                )
                .child(self.read_tests_button(cx).disabled(!ready));
            nothing_here(
                icon(IconName::Engine),
                t!("Nothing read yet"),
                intro(),
                read,
                cx,
            )
        } else {
            nothing_here(
                icon(IconName::Engine),
                t!("No car to read from"),
                t!(
                    "Connect to an adapter first, or to a simulated car to see what this page looks like."
                ),
                self.connect_button(cx),
                cx,
            )
        }
    }

    /// `ready`: the car can be asked for something, as opposed to while reconnecting.
    fn toolbar(&self, connected: bool, ready: bool, codes: &FaultCodes, cx: &Context<Self>) -> Div {
        let (work, has_report) = (codes.work.as_ref(), codes.report.is_some());
        let has_report = has_report || codes.tests.results.is_some();
        let ready = ready && work.is_none();
        let doing = work.map(|work| match work {
            Work::Reading => t!("Reading…"),
            Work::Clearing(None) => t!("Clearing…"),
            Work::Clearing(Some(_)) => t!("Reading again…"),
        });
        let buttons = h_flex()
            .flex_shrink_0()
            .gap_2()
            .when(connected, |this| {
                this.child(
                    Button::new("clear-codes")
                        .small()
                        .label(t!("Clear codes"))
                        .disabled(!ready)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.scanner.update(cx, Scanner::ask_to_clear_codes);
                        })),
                )
                .child(self.read_button(t!("Read"), cx).disabled(!ready))
            })
            .when(!connected, |this| this.child(self.connect_button(cx)));
        h_flex()
            // As high as the longest text at its left, so that nothing below moves.
            .min_h_10()
            .flex_wrap()
            .justify_between()
            .gap_x_6()
            .gap_y_3()
            .px_4()
            .child(
                div()
                    .flex_1()
                    .min_w(px(240.))
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(match doing {
                        Some(doing) => h_flex()
                            .gap_2()
                            .child(Spinner::new().small())
                            .child(doing)
                            .into_any_element(),
                        None if connected => intro().into_any_element(),
                        None if has_report => {
                            t!("Not connected. This is what was read before.").into_any_element()
                        }
                        None => t!("Not connected.").into_any_element(),
                    }),
            )
            .child(buttons)
    }
}

impl CodesPage {
    /// The results of the self-tests in detail, with their own button: it can take dozens of
    /// requests, which Read shouldn't wait for.
    fn tests(
        &self,
        connected: bool,
        ready: bool,
        tests: &DetailedTests,
        cx: &Context<Self>,
    ) -> AnyElement {
        let button = match tests.progress {
            Some(_) => Button::new("stop-tests")
                .small()
                .label(t!("Stop"))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.scanner.update(cx, Scanner::stop_tests);
                })),
            None => self.read_tests_button(cx).disabled(!ready),
        };
        let progress = tests.progress.map(|progress| {
            let share = 100.0 * progress.done as f32 / progress.total.max(1) as f32;
            v_flex()
                .px_4()
                .py_3()
                .gap_2()
                .text_sm()
                .child(progress.text())
                .child(
                    Progress::new("tests-progress")
                        .value(share)
                        .accessibility_label(t!("Detailed test results read")),
                )
        });
        let is_idle = tests.progress.is_none() && tests.results.is_none();
        let text = match &tests.message {
            Some(message) => message.clone(),
            None => t!(
                "Not read yet. It can take a while, as the car is asked about each of its systems."
            ),
        };
        let results = tests.results.as_ref().map(|tests| self.results(tests, cx));
        Section::new(t!("Detailed test results"))
            .description(tests_intro())
            .action(h_flex().children(connected.then_some(button)))
            .rows(progress)
            .rows(is_idle.then(|| text_row(text, cx)))
            .rows(results.into_iter().flatten())
            .render(cx)
            .into_any_element()
    }

    fn results(&self, tests: &MonitorTests, cx: &Context<Self>) -> Vec<AnyElement> {
        let theme = cx.theme();
        let groups = Groups::of(&tests.results);
        let mut rows: Vec<AnyElement> = Vec::new();
        let mut add = |heading: Div, group: &[&MonitorTest]| {
            rows.push(heading.into_any_element());
            rows.extend(
                group
                    .iter()
                    .map(|test| test_row(&groups, test, cx).into_any_element()),
            );
        };
        if !groups.failed.is_empty() {
            let heading = verdict_row(
                IconName::CircleX,
                theme.danger,
                t!("Outside the limits ({count})", count = groups.failed.len()),
                t!(
                    "Not a fault code by itself: the car usually wants to see a problem more than once before it sets one."
                ),
                cx,
            );
            add(heading, &groups.failed);
        }
        if !groups.close.is_empty() {
            let heading = verdict_row(
                IconName::TriangleAlert,
                theme.warning,
                t!("Close to a limit ({count})", count = groups.close.len()),
                t!(
                    "Within the limits, so not a fault. It can be normal for this car. Read again in a few weeks to \
                     see whether it changes."
                ),
                cx,
            );
            add(heading, &groups.close);
        }
        if groups.failed.is_empty() && groups.close.is_empty() {
            let (symbol, color, text) = if groups.within_limits > 0 {
                let text = t!("No result is outside its limits or close to one.");
                (IconName::CircleCheck, theme.success, text)
            } else {
                let text = t!("There is no result to compare with limits yet.");
                (IconName::Info, theme.muted_foreground, text)
            };
            add(verdict_row(symbol, color, text, Text::default(), cx), &[]);
        }
        if !tests.unread.is_empty() {
            let text = t!(
                "Couldn't be read: {systems}",
                systems = monitor_tests::unread(&tests.unread)
            );
            rows.push(text_row(text, cx).into_any_element());
        }
        if !groups.others.is_empty() {
            let arrow = if self.all_tests {
                IconName::ChevronUp
            } else {
                IconName::ChevronDown
            };
            let label = match groups.others.len() {
                _ if self.all_tests => t!("Hide the other results"),
                count => tn!(
                    count,
                    "Show {count} other result",
                    "Show {count} other results"
                ),
            };
            let toggle = Button::new("other-tests")
                .ghost()
                .small()
                .icon(icon(arrow))
                .label(label)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.all_tests = !this.all_tests;
                    cx.notify();
                }));
            rows.push(div().flex().px_2().py_2().child(toggle).into_any_element());
            if self.all_tests {
                let others = groups.others.iter();
                rows.extend(others.map(|test| test_row(&groups, test, cx).into_any_element()));
            }
        }
        rows
    }
}

impl Render for CodesPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let cx = &*cx;
        let scanner = self.scanner.read(cx);
        let codes = scanner.codes();
        let (connected, ready) = (scanner.shown_car().is_some(), scanner.car().is_some());
        let tests = &codes.tests;
        let no_tests =
            tests.results.is_none() && tests.progress.is_none() && tests.message.is_none();
        if codes.report.is_none() && codes.notice.is_none() && codes.work.is_none() && no_tests {
            return self.nothing_yet(connected, ready, cx);
        }
        let told = codes.notice.as_ref().map(|told| {
            let tone = if told.is_good {
                Tone::Success
            } else {
                Tone::Warning
            };
            notice(tone, told.title.clone(), told.text.clone(), None, cx)
        });
        let toolbar = self.toolbar(connected, ready, codes, cx);
        let sections = codes.report.as_ref().map(|report| sections(report, cx));
        // Without a connection, there is no button to read them.
        let tests = (connected || !no_tests)
            .then(|| self.tests(connected, ready && codes.work.is_none(), tests, cx));
        div()
            .size_full()
            .overflow_y_scrollbar()
            .child(
                column(PAGE_WIDTH)
                    .child(toolbar)
                    .children(told)
                    .children(sections.into_iter().flatten())
                    .children(tests),
            )
            .into_any_element()
    }
}

fn sections(report: &Report, cx: &App) -> Vec<AnyElement> {
    let mut sections: Vec<AnyElement> = CodeList::ALL
        .map(|list| code_list(list, &report.codes, cx))
        .into();
    sections.push(freeze_frame(report.freeze_frame.as_ref(), cx));
    sections.push(readiness(report.readiness.as_ref(), report, cx));
    sections
}

/// A line of text in a card.
fn text_row(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .px_4()
        .py_3()
        .text_sm()
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}

/// What to make of something, and a line about it.
fn verdict_row(
    symbol: IconName,
    color: Hsla,
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    cx: &App,
) -> Div {
    let detail = detail.into();
    h_flex()
        .items_start()
        .px_4()
        .py_3()
        .gap_3()
        .text_sm()
        .child(Icon::new(symbol).size_4().mt_0p5().text_color(color))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap_0p5()
                .child(div().font_medium().child(title.into()))
                .when(!detail.is_empty(), |this| {
                    this.child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(detail),
                    )
                }),
        )
}

/// The system and what was measured, and at the right the value with its limits.
fn test_row(groups: &Groups, test: &MonitorTest, cx: &App) -> Div {
    let (muted, units) = (cx.theme().muted_foreground, Settings::of(cx).units);
    let small = |text: Text| div().text_xs().text_color(muted).child(text);
    let raw = (!test.is_scaling_known()).then(|| small(t!("Raw number, unit unknown")));
    h_flex()
        .items_start()
        .px_4()
        .py_2p5()
        .gap_4()
        .text_sm()
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap_0p5()
                .child(groups.system(test))
                .child(small(monitor_tests::measured(test))),
        )
        .child(
            v_flex()
                .max_w(relative(0.5))
                .items_end()
                .text_right()
                .gap_0p5()
                .child(monitor_tests::value(test, units))
                .children(monitor_tests::limits(test, units).map(small))
                .children(raw),
        )
}

fn code_list(list: CodeList, all: &TroubleCodes, cx: &App) -> AnyElement {
    let text = list.of(all);
    let title = match text.codes {
        Some(codes) => t!("{list} ({count})", list = list.title(), count = codes.len()),
        None => list.title(),
    };
    let none = text.codes.is_some_and(<[Dtc]>::is_empty);
    Section::new(title)
        .description(list.description())
        .rows(none.then(|| text_row(t!("No codes"), cx)))
        .rows(
            text.codes
                .unwrap_or_default()
                .iter()
                .map(|code| code_row(*code, cx)),
        )
        .rows(text.note.map(|note| text_row(note, cx)))
        .render(cx)
        .into_any_element()
}

fn code_row(code: Dtc, cx: &App) -> Div {
    let theme = cx.theme();
    h_flex()
        .items_start()
        .px_4()
        .py_3()
        .gap_4()
        .text_sm()
        .child(
            div()
                .flex_shrink_0()
                .w(px(56.))
                .font_family(theme.mono_font_family.clone())
                .font_semibold()
                .child(code.to_string()),
        )
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap_0p5()
                .child(texts::meaning(code))
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(Text::known(code.system())),
                ),
        )
}

/// Names and what they are, in two columns where there is room.
fn grid(rows: impl IntoIterator<Item = (SharedString, AnyElement)>, cx: &App) -> Div {
    let muted = cx.theme().muted_foreground;
    let cell = || div().flex_1().min_w(px(280.));
    let mut cells: Vec<Div> = rows
        .into_iter()
        .map(|(name, value)| {
            cell()
                .flex()
                .justify_between()
                .gap_4()
                .py_1()
                .child(
                    div()
                        .flex_shrink_0()
                        .max_w(relative(0.7))
                        .text_color(muted)
                        .child(name),
                )
                .child(div().min_w_0().text_right().child(value))
        })
        .collect();
    if cells.len() % 2 == 1 {
        // Keeps the last one as wide as those above it.
        cells.push(cell());
    }
    div()
        .flex()
        .flex_wrap()
        .gap_x_8()
        .px_4()
        .py_2()
        .text_sm()
        .children(cells)
}

fn freeze_frame(frame: Option<&FreezeFrame>, cx: &App) -> AnyElement {
    let text = texts::freeze_frame(frame);
    let units = Settings::of(cx).units;
    let values = text.values.iter().map(|value| {
        let (number, unit) = units.show(&value.text, value.unit);
        let shown = match unit {
            // Such as the state of the fuel system.
            "" => Text::known(number),
            unit => Text::raw(format!("{number} {unit}")),
        };
        (Text::known(value.name).into(), shown.into_any_element())
    });
    let heading = if frame.is_some_and(|frame| frame.dtc.is_some()) {
        v_flex()
            .px_4()
            .py_3()
            .gap_1()
            .text_sm()
            .child(text.title)
            .children(text.details.into_iter().map(|detail| {
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(detail)
            }))
    } else {
        text_row(text.title, cx)
    };
    Section::new(t!("Freeze frame"))
        .description(t!("The engine's state at the moment of a fault."))
        .row(heading)
        .rows((!text.values.is_empty()).then(|| grid(values, cx)))
        .render(cx)
        .into_any_element()
}

fn readiness(readiness: Option<&Readiness>, report: &Report, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let text = texts::verdict(readiness, report.status_reported);
    let (symbol, color): (_, Hsla) = match text.verdict {
        Verdict::Fails => (IconName::CircleX, theme.danger),
        Verdict::Unsure => (IconName::TriangleAlert, theme.warning),
        Verdict::Nothing => (IconName::Info, theme.muted_foreground),
        Verdict::Ready => (IconName::CircleCheck, theme.success),
    };
    let verdict = verdict_row(symbol, color, text.headline, text.detail, cx);
    let monitors: Vec<_> = readiness
        .into_iter()
        .flat_map(Readiness::supported)
        .map(|monitor| {
            let status = if monitor.status == MonitorStatus::Complete {
                div().child(t!("Complete"))
            } else {
                div().text_color(theme.warning).child(t!("Incomplete"))
            };
            let name = texts::monitor_name(monitor.name).into();
            (name, status.into_any_element())
        })
        .collect();
    let distance = Settings::of(cx).units.distance;
    let notes = readiness.map(|readiness| texts::readiness_notes(readiness, distance));
    let notes = notes.unwrap_or_default();
    let notes = (!notes.is_empty()).then(|| {
        v_flex()
            .px_4()
            .py_3()
            .gap_2()
            .text_xs()
            .text_color(theme.muted_foreground)
            .children(notes)
    });
    Section::new(t!("Readiness monitors"))
        .description(t!(
            "The car's emissions self-tests. Inspection stations read them over OBD."
        ))
        .row(verdict)
        .rows((!monitors.is_empty()).then(|| grid(monitors, cx)))
        .rows(notes)
        .render(cx)
        .into_any_element()
}
