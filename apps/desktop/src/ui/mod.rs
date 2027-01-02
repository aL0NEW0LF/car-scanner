//! The window: a sidebar with the pages, and the page beside it.

mod chart;
mod codes;
mod connection;
mod live;
mod parts;
mod recording;
mod trips;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::Button;
use gpui_kit::component::sidebar::{
    Sidebar, SidebarCollapsible, SidebarMenu, SidebarMenuItem, SidebarToggleButton,
};
use gpui_kit::component::{
    ActiveTheme, Icon, InteractiveElementExt as _, Sizable as _, StyledExt as _, Theme, TitleBar,
    h_flex, v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Context, Div, Entity, MouseButton, MouseMoveEvent, Pixels, SharedString, Stateful,
    Subscription, TestSupportExt as _, Window, WindowControlArea, div, px, relative,
};

use crate::actions::ToggleSidebar;
use crate::scanner::{CarNotice, Connection, Scanner};
use codes::CodesPage;
use connection::ConnectionPage;
use live::LivePage;
use parts::{PAGE_WIDTH, Tone, notice, status_dot};
use trips::TripsPage;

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
    Trips,
}

impl Page {
    const ALL: [Self; 4] = [Self::Connection, Self::Live, Self::Codes, Self::Trips];

    fn title(self) -> &'static str {
        match self {
            Self::Connection => "Connection",
            Self::Live => "Live values",
            Self::Codes => "Fault codes",
            Self::Trips => "Trips",
        }
    }

    fn icon(self) -> IconName {
        match self {
            Self::Connection => IconName::Plug,
            Self::Live => IconName::Gauge,
            Self::Codes => IconName::Engine,
            Self::Trips => IconName::Route,
        }
    }

    /// The widest that it gets.
    fn width(self) -> Pixels {
        match self {
            Self::Live => live::MAX_WIDTH,
            Self::Connection | Self::Codes | Self::Trips => PAGE_WIDTH,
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
    trips: Entity<TripsPage>,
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
        let from_trips = open_connection();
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
            trips: cx.new(|cx| {
                TripsPage::new(
                    scanner.clone(),
                    move |window, cx| from_trips(&(), window, cx),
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
            if page == Page::Trips {
                scanner.list_trips(cx);
            }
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

        let recording = self.scanner.read(cx).trips().recording.is_some();
        let pages = Page::ALL.map(|page| {
            SidebarMenuItem::new(page.title())
                .when(recording && page == Page::Trips, |this| {
                    this.suffix(|_, cx| {
                        let dot = status_dot(cx.theme().danger).id("is-recording");
                        dot.test_support()
                    })
                })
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
            Connection::Reconnecting { .. } => (theme.warning, "Reconnecting…".into()),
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

    /// What the user should know on every page, above it: that the app reconnects, whether it is still
    /// the same car, and what became of a trip.
    fn notices(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let scanner = self.scanner.read(cx);
        let reconnecting = match scanner.connection() {
            // The page about the connection says it itself.
            Connection::Reconnecting { car, step } if self.page != Page::Connection => {
                let stop = Button::new("stop-reconnecting")
                    .small()
                    .label("Stop")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.scanner.update(cx, Scanner::disconnect);
                    }));
                let title = format!("Reconnecting to {}", car.adapter.name());
                let stop = Some(stop.into_any_element());
                Some(notice(Tone::Busy, title, step.clone(), stop, cx))
            }
            _ => None,
        };
        let car = scanner.car_notice().map(|car| {
            let (title, text) = match car {
                CarNotice::Another => (
                    "This is another car",
                    "The adapter was moved while the app reconnected. What was read from the first car isn't shown \
                     any more.",
                ),
                CarNotice::MaybeAnother => (
                    "This may be another car",
                    "After the reconnection, the app couldn't tell for sure whether the adapter is still in the same \
                     car. If it isn't, disconnect and connect again: until then, the results of both cars can be \
                     mixed.",
                ),
            };
            let ok = Button::new("dismiss-car-notice")
                .small()
                .label("OK")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.scanner.update(cx, Scanner::dismiss_car_notice);
                }));
            notice(Tone::Warning, title, text, Some(ok.into_any_element()), cx)
        });
        let trip = scanner.trips().notice.as_ref().map(|told| {
            let tone = if told.is_good {
                Tone::Success
            } else {
                Tone::Warning
            };
            let ok = Button::new("dismiss-trip-notice")
                .small()
                .label("OK")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.scanner.update(cx, Scanner::dismiss_trip_notice);
                }));
            let ok = Some(ok.into_any_element());
            notice(tone, told.title.clone(), told.text.clone(), ok, cx)
        });
        if reconnecting.is_none() && car.is_none() && trip.is_none() {
            return None;
        }
        let notices = v_flex()
            .id("notices")
            .test_support()
            .flex_shrink_0()
            .w_full()
            .max_w(self.page.width())
            // The page must stay usable in the smallest window.
            .max_h(relative(0.5))
            .overflow_y_scroll()
            .mx_auto()
            .px_6()
            .pt_2()
            .pb_1()
            .gap_2()
            .children(reconnecting)
            .children(car)
            .children(trip);
        Some(notices)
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
            Page::Trips => self.trips.clone().into_any_element(),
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
                    .children(self.notices(cx))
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
    use crate::fake_link::{Faults, vin_frames};
    use crate::scanner::Connection;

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

    #[gpui_kit::test]
    async fn a_lost_connection_leaves_the_user_on_the_page(cx: &mut TestAppContext) {
        let (window, workspace) = open(cx);
        let scanner = workspace.read_with(cx, |workspace, _| workspace.scanner.clone());
        let faults = Faults::connect(&scanner, DemoScenario::IbizaRunning, cx);
        workspace.update(cx, |workspace, cx| workspace.open(Page::Live, cx));
        wait_for(window, "Engine speed", cx).await;

        faults.unplug();
        wait_for(window, "stop-reconnecting", cx).await;
        let shows = |id: &'static str, cx: &mut TestAppContext| {
            cx.update_window(window, |_, window, cx| {
                window.render_frame(cx);
                window.try_find(id).is_some()
            })
            .unwrap()
        };
        assert!(shows("Engine speed", cx));
        // The page about the connection has one notice about it, not two.
        workspace.update(cx, |workspace, cx| workspace.open(Page::Connection, cx));
        assert!(shows("stop", cx) && !shows("stop-reconnecting", cx));

        // Nothing can be asked meanwhile.
        workspace.update(cx, |workspace, cx| workspace.open(Page::Codes, cx));
        wait_for(window, "read-codes", cx).await;
        click(window, "read-codes", cx);
        scanner.read_with(cx, |scanner, _| assert!(scanner.codes().work.is_none()));

        // Another car is at the other end now.
        faults.plug_in();
        faults.reply("0902", &vin_frames("7E8", "TESTVIN0123456780"));
        for _ in 0..40 {
            cx.executor().advance_clock(SECOND / 10);
            cx.run_until_parked();
        }
        wait_for(window, "dismiss-car-notice", cx).await;
        assert!(!shows("stop-reconnecting", cx));
        // Even in the smallest window, the page is below the notice.
        cx.simulate_window_resize(window, size(px(560.), px(420.)));
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            let notices = window.find("notices").bounds();
            let page = window.find("nothing-here").bounds();
            assert!(notices.size.height <= px(210.), "{notices:?}");
            assert!(page.top() >= notices.bottom(), "{page:?}");
        })
        .unwrap();
        click(window, "dismiss-car-notice", cx);
        cx.simulate_window_resize(window, size(px(1024.), px(1400.)));
        assert!(!shows("dismiss-car-notice", cx));

        faults.unplug();
        click(window, "read-codes", cx);
        wait_for(window, "stop-reconnecting", cx).await;
        click(window, "stop-reconnecting", cx);
        scanner.read_with(cx, |scanner, _| {
            assert!(matches!(scanner.connection(), Connection::Disconnected));
        });
    }

    #[gpui_kit::test]
    async fn the_detailed_tests_have_their_own_button(cx: &mut TestAppContext) {
        let (window, workspace) = open(cx);
        let scanner = workspace.read_with(cx, |workspace, _| workspace.scanner.clone());
        Faults::connect(&scanner, DemoScenario::IbizaRunning, cx);
        workspace.update(cx, |workspace, cx| workspace.open(Page::Codes, cx));
        for id in ["read-tests", "other-tests"] {
            wait_for(window, id, cx).await;
            click(window, id, cx);
            cx.run_until_parked();
        }
        workspace.read_with(cx, |workspace, cx| {
            assert!(workspace.codes.read(cx).shows_all_tests());
            let codes = scanner.read(cx).codes();
            assert!(codes.report.is_none() && codes.tests.results.is_some());
        });
        cx.simulate_window_resize(window, size(px(560.), px(1180.)));
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            let button = window.find("read-tests").bounds();
            assert!(button.right() <= px(560. - 24.), "{button:?}");
        })
        .unwrap();
    }

    #[gpui_kit::test]
    async fn a_trip_from_recording_to_deleting(cx: &mut TestAppContext) {
        let (window, workspace) = open(cx);
        let scanner = workspace.read_with(cx, |workspace, _| workspace.scanner.clone());
        let shows = |id: &'static str, cx: &mut TestAppContext| {
            cx.update_window(window, |_, window, cx| {
                window.render_frame(cx);
                window.try_find(id).is_some()
            })
            .unwrap()
        };
        let let_pass_a_second = |cx: &mut TestAppContext| {
            for _ in 0..10 {
                cx.executor().advance_clock(SECOND / 10);
                cx.run_until_parked();
            }
        };
        workspace.update(cx, |workspace, cx| workspace.open(Page::Trips, cx));
        wait_for(window, "choose-adapter", cx).await;
        let faults = Faults::connect(&scanner, DemoScenario::IbizaRunning, cx);
        wait_for(window, "record-trip", cx).await;
        assert!(!shows("is-recording", cx));
        click(window, "record-trip", cx);
        wait_for(window, "stop-recording", cx).await;

        // The same on the page with the values, and a sign of it on the others.
        workspace.update(cx, |workspace, cx| workspace.open(Page::Live, cx));
        let_pass_a_second(cx);
        assert!(shows("stop-recording", cx) && !shows("record-trip", cx));
        workspace.update(cx, |workspace, cx| workspace.open(Page::Trips, cx));
        cx.run_until_parked();
        scanner.read_with(cx, |scanner, _| {
            let trips = scanner.trips();
            assert_eq!(trips.list.as_ref().map(Vec::len), Some(1));
            assert_eq!(trips.finished().count(), 0, "it isn't finished");
        });
        workspace.update(cx, |workspace, cx| workspace.open(Page::Codes, cx));
        assert!(shows("is-recording", cx) && !shows("recording", cx));

        // It can be stopped while the adapter is away, but another one can't be started.
        faults.unplug();
        let_pass_a_second(cx);
        workspace.update(cx, |workspace, cx| workspace.open(Page::Live, cx));
        wait_for(window, "stop-reconnecting", cx).await;
        click(window, "stop-recording", cx);
        cx.run_until_parked();
        click(window, "record-trip", cx);
        cx.run_until_parked();
        assert!(!shows("is-recording", cx));
        faults.plug_in();
        let_pass_a_second(cx);

        workspace.update(cx, |workspace, cx| workspace.open(Page::Trips, cx));
        let count = |cx: &TestAppContext| {
            scanner.read_with(cx, |scanner, _| scanner.trips().finished().count())
        };
        cx.run_until_parked();
        assert_eq!(count(cx), 1);
        let click_row = |name: &'static str, cx: &mut TestAppContext| {
            cx.update_window(window, |_, window, cx| {
                window.render_frame(cx);
                window.click((name, 0_usize), cx);
            })
            .unwrap();
        };
        click_row("export-trip", cx);
        cx.simulate_new_path_selection(|folder| Some(folder.join("no such folder/trip.csv")));
        wait_for(window, "dismiss-trip-notice", cx).await;
        click(window, "dismiss-trip-notice", cx);
        assert!(!shows("dismiss-trip-notice", cx));

        for how in ["cancel", "escape", "enter", "delete"] {
            click_row("delete-trip", cx);
            wait_for(window, "dialog", cx).await;
            match how {
                "escape" => cx.simulate_keystrokes(window, "escape"),
                "enter" => {
                    cx.simulate_keystrokes(window, "enter");
                    cx.run_until_parked();
                    assert_eq!(count(cx), 1, "Enter must not answer the question");
                    click_in_dialog(window, "cancel", cx);
                }
                button => click_in_dialog(window, button, cx),
            }
            no_dialog(window, cx).await;
            cx.run_until_parked();
            assert_eq!(count(cx), usize::from(how != "delete"), "{how}");
        }
        assert!(shows("record-trip", cx) && shows("nothing-here", cx));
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
