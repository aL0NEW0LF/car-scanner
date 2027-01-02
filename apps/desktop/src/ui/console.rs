//! The page for typing commands to the adapter and the car.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::clipboard::Clipboard;
use gpui_kit::component::dialog::DialogFooter;
use gpui_kit::component::input::{Input, InputEvent, InputState, MoveDown, MoveUp};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{
    ActiveTheme, Disableable as _, Sizable as _, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, ScrollHandle, Subscription, Window, div};

use super::parts::{PAGE_WIDTH, card, icon, nothing_here};
use crate::console::{Line, LineKind, Verdict};
use crate::scanner::Scanner;
use crate::t;
use crate::words::Text;

fn hint() -> Text {
    t!(
        "Send raw ELM327 / OBD commands. Replies show the CAN header (7E8 = engine computer). Commands that \
         would break the session (ATZ, ATSP, ATH0, ATCAF0…) are refused: reconnect instead. The up arrow \
         brings back what you sent before."
    )
}

/// Harmless, for the adapter or the car.
const EXAMPLES: [&str; 6] = ["ATRV", "ATDP", "ATI", "0100", "0101", "0902"];

type Handler = Box<dyn Fn(&mut Window, &mut App)>;

pub struct ConsolePage {
    scanner: Entity<Scanner>,
    open_connection: Handler,
    input: Entity<InputState>,
    /// How far back the command in the text field was sent; 0 if the user typed it.
    recalled: usize,
    /// The question about a command is on screen.
    asking: bool,
    pub(super) scroll: ScrollHandle,
    /// How many lines there had been when the page last scrolled down to the latest one.
    seen: usize,
    _subscriptions: [Subscription; 3],
}

impl ConsolePage {
    pub fn new(
        scanner: Entity<Scanner>,
        open_connection: impl Fn(&mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("010C"));
        Self {
            open_connection: Box::new(open_connection),
            recalled: 0,
            asking: false,
            scroll: ScrollHandle::new(),
            seen: 0,
            _subscriptions: [
                cx.observe_in(&scanner, window, |this, _, window, cx| {
                    this.ask_if_needed(window, cx);
                    let said = this.scanner.read(cx).console().said();
                    if said != this.seen {
                        this.seen = said;
                        this.scroll.scroll_to_bottom();
                    }
                    cx.notify();
                }),
                // The button depends on what is typed.
                cx.observe(&input, |_, _, cx| cx.notify()),
                cx.subscribe_in(&input, window, |this, _, event, window, cx| {
                    if let InputEvent::PressEnter { .. } = event {
                        this.send(window, cx);
                    }
                }),
            ],
            scanner,
            input,
        }
    }

    /// Unless it was sent, the command stays in the field: to correct it, or to try again.
    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let command = self.input.read(cx).value();
        let verdict = self
            .scanner
            .update(cx, |scanner, cx| scanner.send_command(&command, cx));
        if verdict == Some(Verdict::Send) {
            self.was_sent(window, cx);
        }
    }

    fn was_sent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.recalled = 0;
        self.input
            .update(cx, |input, cx| input.set_value("", window, cx));
    }

    /// Brings back a command sent before, or an earlier or later one.
    fn recall(&mut self, earlier: bool, window: &mut Window, cx: &mut Context<Self>) {
        let wanted = if earlier {
            self.recalled + 1
        } else {
            self.recalled.saturating_sub(1)
        };
        let command = match wanted {
            0 if self.recalled == 0 => return,
            0 => String::new(),
            wanted => {
                let console = self.scanner.read(cx).console();
                let Some(command) = console.history().rev().nth(wanted - 1) else {
                    return;
                };
                command.to_owned()
            }
        };
        self.recalled = wanted;
        self.input
            .update(cx, |input, cx| input.set_value(command, window, cx));
    }

    /// As for clearing the fault codes: the question belongs to the scanner, which ends it with the
    /// connection, and the dialog only follows.
    fn ask_if_needed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let question = self.scanner.read(cx).console().asking.as_ref();
        let text = question.map(|question| question.text());
        if text.is_some() == self.asking {
            return;
        }
        self.asking = text.is_some();
        let Some(text) = text else {
            window.close_dialog(cx);
            return;
        };
        let (page, scanner) = (cx.weak_entity(), self.scanner.clone());
        window.open_alert_dialog(cx, move |alert, _, _| {
            let (page, cancel, escape) = (page.clone(), scanner.clone(), scanner.clone());
            let buttons = DialogFooter::new()
                .child(
                    Button::new("cancel")
                        .label(t!("Cancel"))
                        .on_click(move |_, _, cx| cancel.update(cx, Scanner::cancel_command)),
                )
                .child(Button::new("confirm").danger().label(t!("Send")).on_click(
                    move |_, window, cx| {
                        let _ = page.update(cx, |this, cx| {
                            this.scanner.update(cx, Scanner::confirm_command);
                            this.was_sent(window, cx);
                        });
                    },
                ));
            alert
                .title(t!("Send this command?"))
                .description(text.clone())
                .footer(buttons)
                // The Enter key that sent the command may still be held down: it must not answer this.
                .on_ok(|_, _, _| false)
                .on_cancel(move |_, _, cx| {
                    escape.update(cx, Scanner::cancel_command);
                    false
                })
        });
    }

    fn choose_adapter(&self, cx: &Context<Self>) -> Button {
        Button::new("choose-adapter")
            .primary()
            .small()
            .label(t!("Choose an adapter"))
            .on_click(cx.listener(|this, _, window, cx| (this.open_connection)(window, cx)))
    }

    fn lines(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let line = |line: &Line| {
            let (color, text) = match line.kind {
                LineKind::Sent => (theme.primary, Text::raw(format!("> {}", line.text))),
                LineKind::Reply => (theme.foreground, line.text.clone()),
                LineKind::Problem => (theme.danger, line.text.clone()),
            };
            div().w_full().text_color(color).child(text)
        };
        let lines = &self.scanner.read(cx).console().lines;
        let hint = lines
            .is_empty()
            .then(|| div().text_color(theme.muted_foreground).child(hint()));
        let list = v_flex()
            .id("console-lines")
            .size_full()
            .p_4()
            .gap_1()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .text_sm()
            .children(hint)
            .child(
                v_flex()
                    .w_full()
                    .gap_1()
                    .font_family(theme.mono_font_family.clone())
                    .children(lines.iter().map(line)),
            );
        card(cx)
            .relative()
            .flex_1()
            .min_h_0()
            .child(list)
            .vertical_scrollbar(&self.scroll)
    }

    /// `ready`: a command can be sent now.
    fn examples(&self, ready: bool, cx: &Context<Self>) -> impl IntoElement + use<> {
        let examples = EXAMPLES.map(|command| {
            Button::new(command)
                .small()
                .label(command)
                .disabled(!ready)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.scanner.update(cx, |scanner, cx| {
                        scanner.send_command(command, cx);
                    });
                }))
        });
        let scanner = self.scanner.clone();
        let has_lines = !self.scanner.read(cx).console().lines.is_empty();
        h_flex()
            .items_start()
            .justify_between()
            .gap_2()
            .child(h_flex().flex_wrap().gap_2().children(examples))
            .children(has_lines.then(|| {
                Clipboard::new("copy-console")
                    .small()
                    .tooltip(t!("Copy everything"))
                    .accessibility_label(t!("Copy everything"))
                    .value_fn(move |_, cx| scanner.read(cx).console().text().into())
            }))
    }

    fn field(&self, ready: bool, cx: &Context<Self>) -> impl IntoElement + use<> {
        let is_empty = self.input.read(cx).value().trim().is_empty();
        h_flex()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .font_family(cx.theme().mono_font_family.clone())
                    .capture_action(cx.listener(|this, _: &MoveUp, window, cx| {
                        this.recall(true, window, cx);
                        cx.stop_propagation();
                    }))
                    .capture_action(cx.listener(|this, _: &MoveDown, window, cx| {
                        this.recall(false, window, cx);
                        cx.stop_propagation();
                    }))
                    .child(Input::new(&self.input).aria_label(t!("Command"))),
            )
            .child(
                Button::new("send-command")
                    .primary()
                    .label(t!("Send"))
                    .disabled(!ready || is_empty)
                    .on_click(cx.listener(|this, _, window, cx| this.send(window, cx))),
            )
    }
}

impl Render for ConsolePage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let cx = &*cx;
        let scanner = self.scanner.read(cx);
        let is_connected = scanner.shown_car().is_some();
        if !is_connected && scanner.console().lines.is_empty() {
            return nothing_here(
                icon(IconName::SquareTerminal),
                t!("No car to talk to"),
                t!(
                    "Connect to an adapter first, or to a simulated car. Here you can then send commands to the \
                     adapter and the car, and see exactly what they reply."
                ),
                self.choose_adapter(cx),
                cx,
            );
        }
        let ready = scanner.car().is_some() && !scanner.console().is_sending();
        let page = v_flex()
            .size_full()
            .max_w(PAGE_WIDTH)
            .mx_auto()
            .px_6()
            .pt_4()
            .pb_6()
            .gap_3()
            .child(self.lines(cx));
        let page = if is_connected {
            page.child(self.examples(ready, cx))
                .child(self.field(ready, cx))
        } else {
            page.child(
                h_flex()
                    .flex_wrap()
                    .justify_between()
                    .gap_3()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(t!("Not connected. This is what was sent before."))
                    .child(self.choose_adapter(cx)),
            )
        };
        page.into_any_element()
    }
}
