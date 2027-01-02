//! Pieces that the pages share, in the style of T3 Code's settings pages.

use gpui_kit::assets::IconName;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{ActiveTheme, Icon, Sizable as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Div, Hsla, Pixels, SharedString, TestSupportExt as _, div, px};

/// How wide a page with rows gets.
pub const PAGE_WIDTH: Pixels = px(768.);

/// A page's content: one column in the middle, no wider than `width`.
pub fn column(width: Pixels) -> Div {
    v_flex()
        .w_full()
        .max_w(width)
        .mx_auto()
        .px_6()
        .pt_4()
        .pb_12()
        .gap_8()
}

/// A titled group of rows.
pub struct Section {
    title: SharedString,
    description: Option<SharedString>,
    action: Option<AnyElement>,
    rows: Vec<AnyElement>,
}

impl Section {
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self {
            title: title.into(),
            description: None,
            action: None,
            rows: Vec::new(),
        }
    }

    /// A line under the title, for what the rows don't say.
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// At the right of the title.
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.action = Some(action.into_any_element());
        self
    }

    pub fn row(mut self, row: impl IntoElement) -> Self {
        self.rows.push(row.into_any_element());
        self
    }

    pub fn rows(mut self, rows: impl IntoIterator<Item = impl IntoElement>) -> Self {
        self.rows
            .extend(rows.into_iter().map(IntoElement::into_any_element));
        self
    }

    pub fn render(self, cx: &App) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let divider = theme.border.opacity(0.7);
        let rows = self.rows.into_iter().enumerate().map(move |(i, row)| {
            div()
                .when(i > 0, |this| this.border_t_1().border_color(divider))
                .child(row)
        });
        v_flex()
            .w_full()
            .gap_2p5()
            .child(
                v_flex()
                    .px_4()
                    .gap_1()
                    .child(
                        h_flex()
                            .min_h_7()
                            .flex_wrap()
                            .justify_between()
                            .gap_x_4()
                            .gap_y_1()
                            .child(div().text_base().font_semibold().child(self.title))
                            .children(self.action),
                    )
                    .children(self.description.map(|text| {
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(text)
                    })),
            )
            .child(card(cx).children(rows))
    }
}

/// The surface that rows, charts and values are on.
pub fn card(cx: &App) -> Div {
    let theme = cx.theme();
    v_flex()
        .w_full()
        .rounded(theme.radius_lg)
        .border_1()
        .border_color(theme.border)
        .bg(theme.group_box)
}

/// What something is, with a line about it and, at the right, what to do with it.
pub fn row(
    title: impl Into<SharedString>,
    description: Option<SharedString>,
    control: impl IntoElement,
    cx: &App,
) -> Div {
    h_flex()
        .min_h(px(52.))
        .px_4()
        .py_2p5()
        // In a small window, the control goes below.
        .flex_wrap()
        .gap_x_4()
        .gap_y_2()
        .child(
            v_flex()
                .flex_1()
                .min_w(px(140.))
                .gap_0p5()
                .text_sm()
                .child(title.into())
                .children(description.map(|text| {
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(text)
                })),
        )
        .child(div().flex_shrink_0().child(control))
}

/// A fact: its name, and at the right what it is.
pub fn fact(name: impl Into<SharedString>, value: impl Into<SharedString>, cx: &App) -> Div {
    h_flex()
        .min_h(px(44.))
        .px_4()
        .py_2()
        .gap_4()
        .justify_between()
        .text_sm()
        .child(
            div()
                .flex_shrink_0()
                .text_color(cx.theme().muted_foreground)
                .child(name.into()),
        )
        .child(div().min_w_0().text_right().child(value.into()))
}

pub fn status_dot(color: Hsla) -> Div {
    div().flex_shrink_0().size_2().rounded_full().bg(color)
}

/// A page that has nothing to show yet: why, and what to do about it.
pub fn nothing_here(
    icon: impl IntoElement,
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    action: impl IntoElement,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let content = v_flex()
        .id("nothing-here")
        .test_support()
        .w_full()
        // In the middle, but below each other and not on top of what is above if there is no room.
        .min_h_full()
        .p_6()
        .pb_16()
        .gap_6()
        .items_center()
        .justify_center()
        .text_center()
        .text_sm()
        .child(
            h_flex()
                .size_9()
                .justify_center()
                .rounded(theme.radius)
                .border_1()
                .border_color(theme.border)
                .bg(theme.popover)
                .child(icon),
        )
        .child(
            v_flex()
                .max_w(px(440.))
                .gap_1p5()
                .items_center()
                .child(div().font_semibold().child(title.into()))
                .child(
                    div()
                        .text_color(theme.muted_foreground)
                        .child(description.into()),
                ),
        )
        .child(action);
    div()
        .size_full()
        .overflow_y_scrollbar()
        .child(content)
        .into_any_element()
}

pub fn icon(name: IconName) -> Icon {
    Icon::new(name).size_4()
}

/// What kind of news a [`notice`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Success,
    Warning,
    Danger,
    /// The app is at it.
    Busy,
}

/// Something that the user should know, above the rest of a page.
pub fn notice(
    tone: Tone,
    title: impl Into<SharedString>,
    message: impl Into<SharedString>,
    action: Option<AnyElement>,
    cx: &App,
) -> Div {
    let (symbol, color) = match tone {
        Tone::Success => (Some(IconName::CircleCheck), cx.theme().success),
        Tone::Warning => (Some(IconName::CircleAlert), cx.theme().warning),
        Tone::Danger => (Some(IconName::CircleAlert), cx.theme().danger),
        Tone::Busy => (None, cx.theme().warning),
    };
    let symbol = match symbol {
        Some(symbol) => Icon::new(symbol)
            .size_4()
            .text_color(color)
            .into_any_element(),
        None => Spinner::new().small().color(color).into_any_element(),
    };
    h_flex()
        .w_full()
        .items_start()
        .gap_3()
        .px_4()
        .py_3()
        .rounded(cx.theme().radius_lg)
        .border_1()
        .border_color(color.opacity(0.32))
        .bg(color.opacity(0.06))
        .text_sm()
        .child(div().flex_shrink_0().mt_0p5().child(symbol))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(div().font_medium().child(title.into()))
                .child(
                    div()
                        .text_color(cx.theme().muted_foreground)
                        .child(message.into()),
                ),
        )
        .children(action)
}
