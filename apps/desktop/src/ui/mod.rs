//! The window: a sidebar with the pages, and the page beside it.

mod chart;
mod codes;
mod connection;
mod live;
mod parts;

use gpui_kit::assets::IconName;
use gpui_kit::component::sidebar::{
    Sidebar, SidebarCollapsible, SidebarMenu, SidebarMenuItem, SidebarToggleButton,
};
use gpui_kit::component::{
    ActiveTheme, Icon, InteractiveElementExt as _, StyledExt as _, Theme, TitleBar, h_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Context, Div, Entity, MouseButton, MouseMoveEvent, Pixels, SharedString, Stateful,
    Subscription, TestSupportExt as _, Window, WindowControlArea, div, px,
};

use crate::actions::ToggleSidebar;
use crate::scanner::{Connection, Scanner};
use codes::CodesPage;
use connection::ConnectionPage;
use live::LivePage;
use parts::status_dot;

const SIDEBAR_WIDTH: Pixels = px(240.);
const HEADER_HEIGHT: Pixels = px(44.);
/// In a narrower one, the summary would push the window buttons out of the window.
const HEADER_WITH_SUMMARY: Pixels = px(420.);

/// The red, yellow and green buttons of macOS are on top of what is in this corner.
const WINDOW_BUTTONS: Pixels = if cfg!(target_os = "macos") {
    px(76.)
} else {
    px(0.)
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Connection,
    Live,
    Codes,
}

impl Page {
    const ALL: [Self; 3] = [Self::Connection, Self::Live, Self::Codes];

    fn title(self) -> &'static str {
        match self {
            Self::Connection => "Connection",
            Self::Live => "Live values",
            Self::Codes => "Fault codes",
        }
    }

    fn icon(self) -> IconName {
        match self {
            Self::Connection => IconName::Plug,
            Self::Live => IconName::Gauge,
            Self::Codes => IconName::Engine,
        }
    }
}

pub struct Workspace {
    scanner: Entity<Scanner>,
    page: Page,
    sidebar_hidden: bool,
    connection: Entity<ConnectionPage>,
    live: Entity<LivePage>,
    codes: Entity<CodesPage>,
    _subscriptions: [Subscription; 2],
}

impl Workspace {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let scanner = cx.new(|_| Scanner::new());
        let this = cx.weak_entity();
        // For the whole app and not for an element, which would need the focus.
        App::on_action(cx, move |_: &ToggleSidebar, cx| {
            let _ = this.update(cx, |this, cx| this.toggle_sidebar(cx));
        });

        let open_live = cx.listener(|this, _: &(), _, cx| this.open(Page::Live, cx));
        let open_connection = || cx.listener(|this, _: &(), _, cx| this.open(Page::Connection, cx));
        let (from_live, from_codes) = (open_connection(), open_connection());
        Self {
            page: Page::Connection,
            sidebar_hidden: false,
            connection: cx.new(|cx| {
                ConnectionPage::new(
                    scanner.clone(),
                    move |window, cx| open_live(&(), window, cx),
                    window,
                    cx,
                )
            }),
            live: cx.new(|cx| {
                LivePage::new(
                    scanner.clone(),
                    move |window, cx| from_live(&(), window, cx),
                    cx,
                )
            }),
            codes: cx.new(|cx| {
                CodesPage::new(
                    scanner.clone(),
                    move |window, cx| from_codes(&(), window, cx),
                    window,
                    cx,
                )
            }),
            _subscriptions: [
                cx.observe(&scanner, |_, _, cx| cx.notify()),
                cx.observe_window_appearance(window, |_, window, cx| {
                    Theme::sync_system_appearance(Some(window), cx);
                }),
            ],
            scanner,
        }
    }

    fn open(&mut self, page: Page, cx: &mut Context<Self>) {
        self.page = page;
        self.scanner.update(cx, |scanner, cx| {
            scanner.set_live_visible(page == Page::Live, cx);
        });
        cx.notify();
    }

    fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.sidebar_hidden = !self.sidebar_hidden;
        cx.notify();
    }

    fn sidebar(&self, cx: &Context<Self>) -> impl IntoElement {
        let brand = drags_window(div().id("brand"))
            .flex()
            .items_center()
            .w_full()
            .h(px(20.))
            .pl(WINDOW_BUTTONS.max(px(8.)))
            .pr_2()
            .text_sm()
            .font_semibold()
            .text_color(cx.theme().foreground)
            .child("Car Scanner");

        let pages = Page::ALL.map(|page| {
            SidebarMenuItem::new(page.title())
                .icon(Icon::new(page.icon()).size_4())
                .active(self.page == page)
                .on_click(cx.listener(move |this, _, _, cx| this.open(page, cx)))
        });

        Sidebar::new("sidebar")
            .w(SIDEBAR_WIDTH)
            .collapsible(SidebarCollapsible::Offcanvas)
            .collapsed(self.sidebar_hidden)
            .header(brand)
            .child(SidebarMenu::new().children(pages).gap_1())
            .footer(self.status(cx))
    }

    /// What the app is connected to. It leads to the page about it.
    fn status(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (color, text): (_, SharedString) = match self.scanner.read(cx).connection() {
            Connection::Disconnected => {
                (theme.muted_foreground.opacity(0.4), "Not connected".into())
            }
            Connection::Connecting { .. } => (theme.warning, "Connecting…".into()),
            Connection::Connected(car) if car.is_silent => {
                (theme.warning, "The car doesn't answer".into())
            }
            Connection::Connected(car) => (theme.success, car.adapter.name().into()),
            Connection::Failed { .. } => (theme.danger, "Not connected".into()),
        };
        let hover = theme.sidebar_accent.opacity(0.8);
        h_flex()
            .id("status")
            .test_support()
            .w_full()
            .h_8()
            .px_2()
            .gap_2()
            .rounded(theme.radius)
            .text_xs()
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
            .on_click(cx.listener(|this, _, _, cx| this.open(Page::Connection, cx)))
            .child(status_dot(color))
            .child(div().flex_1().min_w_0().truncate().child(text))
    }

    fn header(&self, width: Pixels, window: &Window, cx: &Context<Self>) -> impl IntoElement {
        let summary = self.summary(cx).filter(|_| width >= HEADER_WITH_SUMMARY);
        let left = if self.sidebar_hidden && !window.is_fullscreen() {
            WINDOW_BUTTONS.max(px(12.))
        } else {
            px(12.)
        };
        TitleBar::new()
            .h(HEADER_HEIGHT)
            .pl(left)
            .bg(cx.theme().background)
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        // Without `occlude`, Windows takes a press on the button for the start of
                        // dragging the window, and the button never gets its click.
                        div().occlude().child(
                            SidebarToggleButton::new()
                                .collapsed(self.sidebar_hidden)
                                .accessibility_label("Show or hide the sidebar")
                                .on_click(cx.listener(|this, _, _, cx| this.toggle_sidebar(cx))),
                        ),
                    )
                    .child(div().text_sm().font_medium().child(self.page.title())),
            )
            .when_some(summary, |this, summary| {
                this.child(
                    div()
                        .pr_3()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(summary),
                )
            })
    }

    /// At the right of the header: how fast the values are read.
    fn summary(&self, cx: &App) -> Option<String> {
        let car = self.scanner.read(cx).car()?;
        let round = car.round.filter(|_| self.page == Page::Live)?;
        let count = car.values.len();
        let values = if count == 1 { "value" } else { "values" };
        Some(format!(
            "{count} {values} every {:.1} s",
            round.as_secs_f32()
        ))
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sidebar = if self.sidebar_hidden {
            px(0.)
        } else {
            SIDEBAR_WIDTH
        };
        let width = window.viewport_size().width - sidebar;
        self.live.update(cx, |live, _| live.set_width(width));
        let page = match self.page {
            Page::Connection => self.connection.clone().into_any_element(),
            Page::Live => self.live.clone().into_any_element(),
            Page::Codes => self.codes.clone().into_any_element(),
        };
        h_flex()
            .size_full()
            .items_start()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .font_family(cx.theme().font_family.clone())
            .child(self.sidebar(cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(self.header(width, window, cx))
                    .child(div().flex_1().min_h_0().child(page)),
            )
    }
}

/// Makes an element beside the title bar move the window too.
fn drags_window(element: Stateful<Div>) -> Stateful<Div> {
    if cfg!(target_os = "windows") {
        return element.window_control_area(WindowControlArea::Drag);
    }
    element
        .on_double_click(|_, window, _| window.titlebar_double_click())
        .on_mouse_move(|event: &MouseMoveEvent, window, _| {
            if event.pressed_button == Some(MouseButton::Left) {
                window.start_window_move();
            }
        })
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use gpui_kit::test::{TestAppContextExt as _, TestWindowExt as _};
    use gpui_kit::{
        AnyWindowHandle, AppContext as _, Bounds, Entity, TestAppContext, WindowBounds,
        WindowOptions, point, px, size,
    };
    use obdii::simulator::DemoScenario;

    use super::{Page, Workspace};

    const SECOND: Duration = Duration::from_secs(1);

    fn open(cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<Workspace>) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            crate::theme::init(cx);
            crate::actions::init(cx);
            // High enough for all demo cars: nothing has to be scrolled to.
            let bounds = Bounds::new(point(px(0.), px(0.)), size(px(1024.), px(1400.)));
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, |window, cx| {
                cx.new(|cx| Workspace::new(window, cx))
            })
            .expect("a test window")
        })
    }

    fn click(window: AnyWindowHandle, id: &'static str, cx: &mut TestAppContext) {
        cx.update_window(window, |_, window, cx| window.click(id, cx))
            .unwrap();
    }

    fn connect_demo(window: AnyWindowHandle, demo: DemoScenario, cx: &mut TestAppContext) {
        let index = DemoScenario::ALL.iter().position(|one| *one == demo);
        let id = ("connect-demo", index.unwrap());
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click(id, cx);
        })
        .unwrap();
    }

    async fn wait_for(window: AnyWindowHandle, id: &'static str, cx: &mut TestAppContext) {
        cx.wait_for(window, SECOND, |window, _| window.try_find(id).is_some())
            .await;
    }

    #[gpui_kit::test]
    async fn from_the_demo_car_to_its_live_values_and_back(cx: &mut TestAppContext) {
        let (window, workspace) = open(cx);
        connect_demo(window, DemoScenario::IbizaRunning, cx);
        wait_for(window, "show-live", cx).await;
        click(window, "show-live", cx);
        cx.wait_for(window, SECOND, |window, _| {
            let speed = window.try_find("Engine speed");
            speed.is_some_and(|tile| tile.label().is_some_and(|label| !label.contains('—')))
        })
        .await;
        workspace.read_with(cx, |workspace, cx| {
            assert_eq!(workspace.page, Page::Live);
            let summary = workspace.summary(cx).unwrap();
            assert!(summary.starts_with("18 values every "), "{summary}");
        });
        click(window, "Coolant temp", cx);

        cx.simulate_window_resize(window, size(px(560.), px(420.)));
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            let buttons = window.find("window-controls").bounds();
            assert!(buttons.right() <= px(560.), "{buttons:?}");
        })
        .unwrap();

        click(window, "status", cx);
        click(window, "disconnect", cx);
        wait_for(window, "connect-wifi", cx).await;
        workspace.read_with(cx, |workspace, cx| {
            assert_eq!(workspace.page, Page::Connection);
            assert!(workspace.summary(cx).is_none());
        });
    }

    #[gpui_kit::test]
    async fn a_failure_can_be_retried_or_another_car_chosen(cx: &mut TestAppContext) {
        let (window, _) = open(cx);
        connect_demo(window, DemoScenario::IgnitionOff, cx);
        wait_for(window, "retry", cx).await;
        click(window, "retry", cx);
        wait_for(window, "retry", cx).await;
        connect_demo(window, DemoScenario::Can29Bit, cx);
        wait_for(window, "disconnect", cx).await;
    }

    #[gpui_kit::test]
    async fn without_a_car_the_live_page_leads_to_the_adapters(cx: &mut TestAppContext) {
        let (window, workspace) = open(cx);
        workspace.update(cx, |workspace, cx| workspace.open(Page::Live, cx));
        wait_for(window, "choose-adapter", cx).await;
        click(window, "choose-adapter", cx);
        wait_for(window, "connect-wifi", cx).await;
    }

    #[gpui_kit::test]
    async fn the_codes_are_cleared_only_after_the_question(cx: &mut TestAppContext) {
        let (window, workspace) = open(cx);
        workspace.update(cx, |workspace, cx| workspace.open(Page::Codes, cx));
        wait_for(window, "choose-adapter", cx).await;
        click(window, "choose-adapter", cx);
        connect_demo(window, DemoScenario::IbizaRunning, cx);
        wait_for(window, "disconnect", cx).await;

        workspace.update(cx, |workspace, cx| workspace.open(Page::Codes, cx));
        wait_for(window, "read-codes", cx).await;
        click(window, "read-codes", cx);
        wait_for(window, "clear-codes", cx).await;
        let stored = |cx: &TestAppContext| {
            workspace.read_with(cx, |workspace, cx| {
                let codes = workspace.scanner.read(cx).codes();
                let report = codes.report.as_ref().filter(|_| codes.work.is_none());
                report.map(|report| report.codes.stored.len())
            })
        };
        cx.run_until_parked();
        assert_eq!(stored(cx), Some(2));

        for how in ["cancel", "escape"] {
            click(window, "clear-codes", cx);
            wait_for(window, "dialog", cx).await;
            match how {
                "escape" => cx.simulate_keystrokes(window, "escape"),
                button => click_in_dialog(window, button, cx),
            }
            no_dialog(window, cx).await;
            assert_eq!(stored(cx), Some(2), "{how}");
        }

        click(window, "clear-codes", cx);
        wait_for(window, "dialog", cx).await;
        cx.simulate_keystrokes(window, "enter");
        cx.run_until_parked();
        assert_eq!(stored(cx), Some(2), "Enter must not answer the question");
        click_in_dialog(window, "clear", cx);
        no_dialog(window, cx).await;
        cx.run_until_parked();
        assert_eq!(stored(cx), Some(0));

        // The question goes away with the connection that it was asked on.
        click(window, "clear-codes", cx);
        wait_for(window, "dialog", cx).await;
        workspace.update(cx, |workspace, cx| {
            workspace
                .scanner
                .update(cx, |scanner, cx| scanner.disconnect(cx));
        });
        no_dialog(window, cx).await;
    }

    fn click_in_dialog(window: AnyWindowHandle, id: &'static str, cx: &mut TestAppContext) {
        cx.update_window(window, |_, window, cx| {
            window.within("dialog").click(id, cx);
        })
        .unwrap();
    }

    async fn no_dialog(window: AnyWindowHandle, cx: &mut TestAppContext) {
        cx.wait_for(window, SECOND, |window, _| {
            window.try_find("dialog").is_none()
        })
        .await;
    }

    #[gpui_kit::test]
    fn the_keyboard_hides_the_sidebar(cx: &mut TestAppContext) {
        let (window, workspace) = open(cx);
        let keys = if cfg!(target_os = "macos") {
            "cmd-b"
        } else {
            "ctrl-b"
        };
        for hidden in [true, false] {
            cx.simulate_keystrokes(window, keys);
            workspace.read_with(cx, |workspace, _| {
                assert_eq!(workspace.sidebar_hidden, hidden);
            });
        }
    }
}
