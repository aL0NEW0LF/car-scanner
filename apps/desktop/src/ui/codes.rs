//! The page with the fault codes: what the car reports, whether it is ready for an inspection, and
//! clearing the codes, after a question.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dialog::DialogFooter;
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
use obdii::{Dtc, FreezeFrame, MonitorStatus, Readiness, TroubleCodes};

use super::parts::{PAGE_WIDTH, Section, Tone, column, icon, nothing_here, notice};
use crate::codes::texts::{self, CodeList, Verdict};
use crate::codes::{FaultCodes, Report, Work};
use crate::scanner::Scanner;

const INTRO: &str = "The standard fault codes and self-tests of the car's emissions-related computers: the engine and, \
                     on some cars, the gearbox.";

const QUESTION: &str = "Engine OFF, ignition ON. This also erases freeze-frame data and resets the readiness \
                        monitors. You'll have to drive the car before an emissions inspection. If the fault is still \
                        there, the code will come back.";

type Handler = Box<dyn Fn(&mut Window, &mut App)>;

pub struct CodesPage {
    scanner: Entity<Scanner>,
    open_connection: Handler,
    /// The question whether to clear the codes is on screen.
    asking: bool,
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
                        .label("Cancel")
                        .on_click(move |_, _, cx| keep.update(cx, Scanner::keep_codes)),
                )
                .child(
                    Button::new("clear")
                        .danger()
                        .label("Clear")
                        .on_click(move |_, _, cx| clear.update(cx, Scanner::clear_codes)),
                );
            alert
                .title("Clear fault codes?")
                .description(QUESTION)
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

    fn read_button(&self, label: &'static str, cx: &Context<Self>) -> Button {
        Button::new("read-codes")
            .primary()
            .small()
            .label(label)
            .on_click(cx.listener(|this, _, _, cx| {
                this.scanner.update(cx, Scanner::read_codes);
            }))
    }

    fn connect_button(&self, cx: &Context<Self>) -> Button {
        Button::new("choose-adapter")
            .primary()
            .small()
            .label("Choose an adapter")
            .on_click(cx.listener(|this, _, window, cx| (this.open_connection)(window, cx)))
    }

    /// Before anything was read.
    fn nothing_yet(&self, connected: bool, ready: bool, cx: &Context<Self>) -> AnyElement {
        if connected {
            let read = self.read_button("Read fault codes", cx).disabled(!ready);
            nothing_here(icon(IconName::Engine), "Nothing read yet", INTRO, read, cx)
        } else {
            nothing_here(
                icon(IconName::Engine),
                "No car to read from",
                "Connect to an adapter first, or to a simulated car to see what this page looks like.",
                self.connect_button(cx),
                cx,
            )
        }
    }

    /// `ready`: the car can be asked for something, as opposed to while reconnecting.
    fn toolbar(&self, connected: bool, ready: bool, codes: &FaultCodes, cx: &Context<Self>) -> Div {
        let (work, has_report) = (codes.work.as_ref(), codes.report.is_some());
        let ready = ready && work.is_none();
        let doing = work.map(|work| match work {
            Work::Reading => "Reading…",
            Work::Clearing(None) => "Clearing…",
            Work::Clearing(Some(_)) => "Reading again…",
        });
        let buttons = h_flex()
            .flex_shrink_0()
            .gap_2()
            .when(connected, |this| {
                this.child(
                    Button::new("clear-codes")
                        .small()
                        .label("Clear codes")
                        .disabled(!ready)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.scanner.update(cx, Scanner::ask_to_clear_codes);
                        })),
                )
                .child(self.read_button("Read", cx).disabled(!ready))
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
                        None if connected => INTRO.into_any_element(),
                        None if has_report => {
                            "Not connected. This is what was read before.".into_any_element()
                        }
                        None => "Not connected.".into_any_element(),
                    }),
            )
            .child(buttons)
    }
}

impl Render for CodesPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let cx = &*cx;
        let scanner = self.scanner.read(cx);
        let codes = scanner.codes();
        let (connected, ready) = (scanner.shown_car().is_some(), scanner.car().is_some());
        if codes.report.is_none() && codes.notice.is_none() && codes.work.is_none() {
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
        div()
            .size_full()
            .overflow_y_scrollbar()
            .child(
                column(PAGE_WIDTH)
                    .child(toolbar)
                    .children(told)
                    .children(sections.into_iter().flatten()),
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

fn code_list(list: CodeList, all: &TroubleCodes, cx: &App) -> AnyElement {
    let text = list.of(all);
    let title = match text.codes {
        Some(codes) => format!("{} ({})", list.title(), codes.len()),
        None => list.title().into(),
    };
    let none = text.codes.is_some_and(<[Dtc]>::is_empty);
    Section::new(title)
        .description(list.description())
        .rows(none.then(|| text_row("No codes", cx)))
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
                        .child(code.system()),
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
    let values = text.values.iter().map(|value| {
        let shown = format!("{} {}", value.text, value.unit);
        (
            value.name.into(),
            shown.trim_end().to_owned().into_any_element(),
        )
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
    Section::new("Freeze frame")
        .description("The engine's state at the moment of a fault.")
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
    let verdict = h_flex()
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
                .child(div().font_medium().child(text.headline))
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(text.detail),
                ),
        );
    let monitors: Vec<_> = readiness
        .into_iter()
        .flat_map(Readiness::supported)
        .map(|monitor| {
            let status = if monitor.status == MonitorStatus::Complete {
                div().child("Complete")
            } else {
                div().text_color(theme.warning).child("Incomplete")
            };
            let name = texts::monitor_name(monitor.name).into();
            (name, status.into_any_element())
        })
        .collect();
    let notes = readiness.map(texts::readiness_notes).unwrap_or_default();
    let notes = (!notes.is_empty()).then(|| {
        v_flex()
            .px_4()
            .py_3()
            .gap_2()
            .text_xs()
            .text_color(theme.muted_foreground)
            .children(notes)
    });
    Section::new("Readiness monitors")
        .description("The car's emissions self-tests. Inspection stations read them over OBD.")
        .row(verdict)
        .rows((!monitors.is_empty()).then(|| grid(monitors, cx)))
        .rows(notes)
        .render(cx)
        .into_any_element()
}
