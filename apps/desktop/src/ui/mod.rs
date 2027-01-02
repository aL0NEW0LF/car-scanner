//! The window: a sidebar with the pages, and the page beside it.

mod chart;
mod choose_values;
mod codes;
mod connection;
mod console;
mod live;
mod parts;
mod recording;
mod settings;
mod trip_view;
mod trips;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::Button;
use gpui_kit::component::sidebar::{
    Sidebar, SidebarCollapsible, SidebarMenu, SidebarMenuItem, SidebarToggleButton,
};
use gpui_kit::component::{
    ActiveTheme, Icon, InteractiveElementExt as _, Sizable as _, StyledExt as _, TitleBar, h_flex,
    v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Context, Div, Entity, MouseButton, MouseMoveEvent, Pixels, SharedString, Stateful,
    Subscription, TestSupportExt as _, Window, WindowControlArea, div, px, relative,
};

use crate::actions::{OpenSettings, ToggleSidebar};
use crate::scanner::{CarNotice, Connection, Scanner};
use crate::words::Text;
use crate::{t, theme, tn};
use codes::CodesPage;
use connection::ConnectionPage;
use console::ConsolePage;
use live::LivePage;
use parts::{PAGE_WIDTH, Tone, notice, status_dot};
use trips::TripsPage;

const SIDEBAR_WIDTH: Pixels = px(240.);
const HEADER_HEIGHT: Pixels = px(44.);
/// In a narrower one, the summary would push the window buttons out of the window.
const HEADER_WITH_SUMMARY: Pixels = px(500.);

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
    Console,
    Settings,
}

impl Page {
    const ALL: [Self; 6] = [
        Self::Connection,
        Self::Live,
        Self::Codes,
        Self::Trips,
        Self::Console,
        Self::Settings,
    ];

    fn title(self) -> Text {
        match self {
            Self::Connection => t!("Connection"),
            Self::Live => t!("Live values"),
            Self::Codes => t!("Fault codes"),
            Self::Trips => t!("Trips"),
            Self::Console => t!("Console"),
            Self::Settings => t!("Settings"),
        }
    }

    fn icon(self) -> IconName {
        match self {
            Self::Connection => IconName::Plug,
            Self::Live => IconName::Gauge,
            Self::Codes => IconName::Engine,
            Self::Trips => IconName::Route,
            Self::Console => IconName::SquareTerminal,
            Self::Settings => IconName::Settings,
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
    console: Entity<ConsolePage>,
    _subscriptions: [Subscription; 2],
}

impl Workspace {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let scanner = cx.new(|_| Scanner::new());
        let this = cx.weak_entity();
        // For the whole app and not for an element, which would need the focus.
        let toggle = this.clone();
        App::on_action(cx, move |_: &ToggleSidebar, cx| {
            let _ = toggle.update(cx, |this, cx| this.toggle_sidebar(cx));
        });
        App::on_action(cx, move |_: &OpenSettings, cx| {
            let _ = this.update(cx, |this, cx| this.open(Page::Settings, cx));
        });

        let open_live = cx.listener(|this, _: &(), _, cx| this.open(Page::Live, cx));
        let open_connection = || cx.listener(|this, _: &(), _, cx| this.open(Page::Connection, cx));
        let (from_live, from_codes) = (open_connection(), open_connection());
        let (from_trips, from_console) = (open_connection(), open_connection());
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
            console: cx.new(|cx| {
                ConsolePage::new(
                    scanner.clone(),
                    move |window, cx| from_console(&(), window, cx),
                    window,
                    cx,
                )
            }),
            _subscriptions: [
                cx.observe(&scanner, |_, _, cx| cx.notify()),
                cx.observe_window_appearance(window, |_, window, cx| {
                    theme::system_changed(window, cx);
                }),
            ],
            scanner,
        }
    }

    fn open(&mut self, page: Page, cx: &mut Context<Self>) {
        if (self.page, page) == (Page::Trips, Page::Trips) {
            self.trips.update(cx, TripsPage::close_trip);
        }
        self.page = page;
        self.scanner.update(cx, |scanner, cx| {
            scanner.set_live_visible(page == Page::Live, cx);
            if page == Page::Trips {
                scanner.list_trips(cx);
            }
        });
        cx.notify();
    }

    /// The widest that the page gets.
    fn page_width(&self, cx: &App) -> Pixels {
        match self.page {
            Page::Live => live::MAX_WIDTH,
            Page::Trips if self.trips.read(cx).shows_trip() => live::MAX_WIDTH,
            Page::Connection | Page::Codes | Page::Trips | Page::Console | Page::Settings => {
                PAGE_WIDTH
            }
        }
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
            Connection::Disconnected => (
                theme.muted_foreground.opacity(0.4),
                t!("Not connected").into(),
            ),
            Connection::Connecting { .. } => (theme.warning, t!("Connecting…").into()),
            Connection::Connected(car) if car.is_silent => {
                (theme.warning, t!("The car doesn't answer").into())
            }
            Connection::Connected(car) => (theme.success, car.adapter.name().into()),
            Connection::Reconnecting { .. } => (theme.warning, t!("Reconnecting…").into()),
            Connection::Failed { .. } => (theme.danger, t!("Not connected").into()),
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
                                .accessibility_label(t!("Show or hide the sidebar"))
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
                    .label(t!("Stop"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.scanner.update(cx, Scanner::disconnect);
                    }));
                let title = t!("Reconnecting to {adapter}", adapter = car.adapter.name());
                let stop = Some(stop.into_any_element());
                Some(notice(Tone::Busy, title, step.clone(), stop, cx))
            }
            _ => None,
        };
        let car = scanner.car_notice().map(|car| {
            let (title, text) = match car {
                CarNotice::Another => (
                    t!("This is another car"),
                    t!(
                        "The adapter was moved while the app reconnected. What was read from the first car isn't \
                         shown any more."
                    ),
                ),
                CarNotice::MaybeAnother => (
                    t!("This may be another car"),
                    t!(
                        "After the reconnection, the app couldn't tell for sure whether the adapter is still in the \
                         same car. If it isn't, disconnect and connect again: until then, the results of both cars can \
                         be mixed."
                    ),
                ),
            };
            let ok = Button::new("dismiss-car-notice")
                .small()
                .label(t!("OK"))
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
                .label(t!("OK"))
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
            .max_w(self.page_width(cx))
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
    fn summary(&self, cx: &App) -> Option<Text> {
        let car = self.scanner.read(cx).car()?;
        let round = car.round.filter(|_| self.page == Page::Live)?;
        let count = self.scanner.read(cx).values_to_read(cx).len();
        Some(tn!(
            count,
            "{count} value every {seconds} s",
            "{count} values every {seconds} s",
            seconds = format!("{:.1}", round.as_secs_f32()),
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
        self.trips
            .update(cx, |trips, cx| trips.set_width(width, cx));
        let page = match self.page {
            Page::Connection => self.connection.clone().into_any_element(),
            Page::Live => self.live.clone().into_any_element(),
            Page::Codes => self.codes.clone().into_any_element(),
            Page::Trips => self.trips.clone().into_any_element(),
            Page::Console => self.console.clone().into_any_element(),
            Page::Settings => settings::settings_page(cx),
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
    use std::fmt::Write as _;
    use std::fs;
    use std::time::Duration;

    use gpui_kit::component::ActiveTheme as _;
    use gpui_kit::test::{TestAppContextExt as _, TestWindowExt as _};
    use gpui_kit::{
        AnyWindowHandle, AppContext as _, Bounds, Entity, InputEvent as _, MouseMoveEvent, Pixels,
        Point, TestAppContext, WindowBounds, WindowOptions, point, px, size,
    };
    use obdii::simulator::DemoScenario;

    use super::{HEADER_WITH_SUMMARY, Page, SIDEBAR_WIDTH, Workspace};
    use crate::codes::texts;
    use crate::fake_link::{Faults, vin_frames};
    use crate::live::LiveValue;
    use crate::scanner::Connection;
    use crate::settings::{Settings, ThemeChoice};
    use crate::units::{DistanceUnit, PressureUnit, TemperatureUnit, Units};

    const SECOND: Duration = Duration::from_secs(1);

    fn open(cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<Workspace>) {
        let opened = cx.update(|cx| {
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
        });
        let window = cx.foreground_executor().block_test(opened);
        window.expect("a test window")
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

    fn label(window: AnyWindowHandle, id: &'static str, cx: &mut TestAppContext) -> String {
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.find(id).label().unwrap_or_default().to_string()
        })
        .unwrap()
    }

    #[gpui_kit::test]
    async fn the_settings_apply_at_once(cx: &mut TestAppContext) {
        let (window, workspace) = open(cx);
        let scanner = workspace.read_with(cx, |workspace, _| workspace.scanner.clone());
        cx.simulate_keystrokes(
            window,
            if cfg!(target_os = "macos") {
                "cmd-,"
            } else {
                "ctrl-,"
            },
        );
        workspace.read_with(cx, |workspace, _| {
            assert_eq!(workspace.page, Page::Settings)
        });
        wait_for(window, "psi", cx).await;
        for (choice, is_dark) in [("dark", true), ("light", false), ("light", false)] {
            click(window, choice, cx);
            cx.run_until_parked();
            cx.update(|cx| assert_eq!(cx.theme().is_dark(), is_dark, "{choice}"));
        }
        for unit in ["mi", "°F", "psi"] {
            click(window, unit, cx);
            cx.run_until_parked();
        }
        cx.update(|cx| {
            let settings = Settings::of(cx);
            assert_eq!(settings.theme, ThemeChoice::Light);
            assert_eq!(settings.units.distance, DistanceUnit::Miles);
            assert_eq!(settings.units.temperature, TemperatureUnit::Fahrenheit);
            assert_eq!(settings.units.pressure, PressureUnit::Psi);
        });

        Faults::connect(&scanner, DemoScenario::IbizaRunning, cx);
        workspace.update(cx, |workspace, cx| workspace.open(Page::Live, cx));
        cx.run_until_parked();
        for (tile, unit) in [
            ("Vehicle speed", " mph"),
            ("Coolant temp", " °F"),
            ("Intake pressure", " psi"),
            ("Engine speed", " rpm"),
        ] {
            let label = label(window, tile, cx);
            assert!(label.ends_with(unit), "{label}");
        }
        // Inside, everything stays metric.
        let coolant = scanner.read_with(cx, |scanner, _| {
            let live = &scanner.car().unwrap().live;
            live.reading(LiveValue::Pid(0x05)).unwrap().number.unwrap()
        });
        let shown = format!("Coolant temp: {:.0} °F", coolant * 1.8 + 32.);
        assert_eq!(label(window, "Coolant temp", cx), shown);
        // The large chart too.
        cx.update_window(window, |_, window, cx| window.click("Coolant temp", cx))
            .unwrap();
        cx.run_until_parked();
        let celsius = scanner.read_with(cx, |scanner, _| {
            let history = scanner.car().unwrap().live.history(LiveValue::Pid(0x05));
            history
                .iter()
                .map(|sample| sample.value)
                .fold(f64::NAN, f64::max)
        });
        let numbers = label(window, "numbers of Coolant temp", cx);
        let max = format!("max {:.0}", celsius * 1.8 + 32.);
        assert!(
            numbers.starts_with("°F: min ") && numbers.ends_with(&max),
            "{numbers}"
        );

        // All of it fits into the smallest window.
        workspace.update(cx, |workspace, cx| workspace.open(Page::Settings, cx));
        cx.simulate_window_resize(window, size(px(560.), px(420.)));
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            for choice in ["dark", "mi", "°F", "psi"] {
                let bounds = window.find(choice).bounds();
                assert!(bounds.right() < px(560.), "{choice}: {bounds:?}");
            }
        })
        .unwrap();
    }

    #[gpui_kit::test]
    async fn another_language_shows_at_once(cx: &mut TestAppContext) {
        let (window, workspace) = open(cx);
        let scanner = workspace.read_with(cx, |workspace, _| workspace.scanner.clone());
        Faults::connect(&scanner, DemoScenario::IbizaRunning, cx);
        workspace.update(cx, |workspace, cx| workspace.open(Page::Codes, cx));
        wait_for(window, "read-codes", cx).await;
        click(window, "read-codes", cx);
        cx.run_until_parked();
        workspace.update(cx, |workspace, cx| workspace.open(Page::Live, cx));
        cx.run_until_parked();
        let coolant = |cx: &mut TestAppContext| label(window, "Coolant temp", cx);
        assert!(coolant(cx).starts_with("Coolant temp: "));

        workspace.update(cx, |workspace, cx| workspace.open(Page::Settings, cx));
        wait_for(window, "fr", cx).await;
        click(window, "fr", cx);
        cx.run_until_parked();
        workspace.update(cx, |workspace, cx| workspace.open(Page::Live, cx));
        cx.executor().advance_clock(SECOND);
        cx.run_until_parked();
        let french = coolant(cx);
        assert!(
            french.starts_with("Temp. liquide de refroidissement\u{a0}: "),
            "{french}"
        );
        // Also what was read before.
        scanner.read_with(cx, |scanner, _| {
            let report = scanner.codes().report.as_ref().unwrap();
            let system = texts::verdict(report.readiness.as_ref(), true).headline;
            assert!(system.starts_with("Voyant moteur allumé"), "{system}");
        });

        // French is longer, and still fits: where the header gets its summary, and into the smallest window.
        cx.simulate_window_resize(window, size(SIDEBAR_WIDTH + HEADER_WITH_SUMMARY, px(420.)));
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            let buttons = window.find("window-controls").bounds();
            assert!(
                buttons.right() <= window.viewport_size().width,
                "{buttons:?}"
            );
        })
        .unwrap();
        workspace.read_with(cx, |workspace, cx| {
            let summary = workspace.summary(cx).unwrap();
            assert!(summary.starts_with("18 valeurs toutes les "), "{summary}");
        });
        cx.simulate_window_resize(window, size(px(560.), px(420.)));
        for (page, controls) in [
            (Page::Connection, &["disconnect", "show-live"][..]),
            (Page::Live, &["window-controls", "choose-values"]),
            (Page::Codes, &["read-codes", "clear-codes", "read-tests"]),
            (Page::Trips, &["window-controls"]),
            (Page::Settings, &["fr", "dark", "mi", "°F", "psi"]),
        ] {
            workspace.update(cx, |workspace, cx| workspace.open(page, cx));
            cx.run_until_parked();
            cx.update_window(window, |_, window, cx| {
                window.render_frame(cx);
                for control in controls {
                    let bounds = window.find(*control).bounds();
                    assert!(bounds.right() <= px(560.), "{control}: {bounds:?}");
                }
            })
            .unwrap();
        }
    }

    #[gpui_kit::test]
    async fn live_values_are_hidden_and_shown(cx: &mut TestAppContext) {
        let (window, workspace) = open(cx);
        let scanner = workspace.read_with(cx, |workspace, _| workspace.scanner.clone());
        Faults::connect(&scanner, DemoScenario::IbizaRunning, cx);
        workspace.update(cx, |workspace, cx| workspace.open(Page::Live, cx));
        wait_for(window, "choose-values", cx).await;
        let shows = |id: &'static str, cx: &mut TestAppContext| {
            cx.update_window(window, |_, window, cx| {
                window.render_frame(cx);
                window.try_find(id).is_some()
            })
            .unwrap()
        };
        let choose = async |ids: &[&'static str], cx: &mut TestAppContext| {
            click(window, "choose-values", cx);
            wait_for(window, "dialog", cx).await;
            for id in ids.iter().chain(&["done"]) {
                click_in_dialog(window, id, cx);
                cx.run_until_parked();
            }
            no_dialog(window, cx).await;
        };
        // The large chart is about the one that was clicked, then about the first that is left.
        click(window, "Coolant temp", cx);
        choose(&["Engine speed", "Coolant temp"], cx).await;
        assert!(!shows("Engine speed", cx) && !shows("Coolant temp", cx));
        assert!(shows("Vehicle speed", cx));
        cx.executor().advance_clock(SECOND);
        cx.run_until_parked();
        workspace.read_with(cx, |workspace, cx| {
            let summary = workspace.summary(cx).unwrap();
            assert!(summary.starts_with("16 values every "), "{summary}");
        });

        choose(&["Coolant temp"], cx).await;
        assert!(!shows("Engine speed", cx) && shows("Coolant temp", cx));

        // Without any, there is still a way back.
        cx.update(|cx| {
            Settings::change(cx, |settings| {
                for value in LiveValue::ALL {
                    settings.show(value, false);
                }
            });
        });
        assert!(!shows("Vehicle speed", cx) && !shows("record-trip", cx));
        choose(&["show-all"], cx).await;
        assert!(shows("Engine speed", cx) && shows("record-trip", cx));
    }

    #[gpui_kit::test]
    fn a_trip_is_shown_in_the_chosen_units(cx: &mut TestAppContext) {
        let (window, workspace) = open(cx);
        let scanner = workspace.read_with(cx, |workspace, _| workspace.scanner.clone());
        let folder = scanner.read_with(cx, |scanner, _| scanner.trips().store.folder().to_owned());
        fs::create_dir_all(&folder).unwrap();
        let text = "timestamp,elapsed_s,Vehicle speed (km/h),Coolant temp (degC),Boost (bar)\r\n\
                    now,0.0,50,80,1.0\r\nnow,1.0,100,90,1.2\r\nnow,2.0,120,90,1.2\r\n";
        fs::write(folder.join("trip_2026-12-17_14-03-22.csv"), text).unwrap();
        workspace.update(cx, |workspace, cx| workspace.open(Page::Trips, cx));
        cx.run_until_parked();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click(("view-trip", 0_usize), cx);
        })
        .unwrap();
        cx.run_until_parked();
        point_at(window, 0, 0.5, cx);
        let metric = ["100 km/h at 0:01", "90 °C at 0:01", "120 kPa at 0:01"];
        assert_eq!(readings(window, cx), metric);
        cx.update(|cx| {
            Settings::change(cx, |settings| {
                settings.units = Units {
                    distance: DistanceUnit::Miles,
                    temperature: TemperatureUnit::Fahrenheit,
                    pressure: PressureUnit::Psi,
                };
            });
        });
        let us = ["62 mph at 0:01", "194 °F at 0:01", "17 psi at 0:01"];
        assert_eq!(readings(window, cx), us);
        let numbers = label(window, "numbers of Vehicle speed", cx);
        assert_eq!(numbers, "mph: min 31, average 56, max 75");
    }

    #[gpui_kit::test]
    async fn commands_are_typed_and_sent(cx: &mut TestAppContext) {
        let (window, workspace) = open(cx);
        let scanner = workspace.read_with(cx, |workspace, _| workspace.scanner.clone());
        workspace.update(cx, |workspace, cx| workspace.open(Page::Console, cx));
        wait_for(window, "choose-adapter", cx).await;
        let faults = Faults::connect(&scanner, DemoScenario::IbizaRunning, cx);
        wait_for(window, "send-command", cx).await;
        let history = |cx: &TestAppContext| {
            scanner.read_with(cx, |scanner, _| {
                let sent = scanner.console().history();
                sent.map(str::to_owned).collect::<Vec<_>>()
            })
        };
        let press = |keys: &str, cx: &mut TestAppContext| {
            cx.simulate_keystrokes(window, keys);
            cx.run_until_parked();
        };
        // An empty field sends nothing.
        click(window, "send-command", cx);
        click(window, "ATRV", cx);
        cx.run_until_parked();
        assert_eq!(history(cx), ["ATRV"]);

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            let button = window.find("send-command").bounds();
            let field = point(button.left() - px(100.), button.center().y);
            window.drag(field, field, cx);
        })
        .unwrap();
        press("0 1 0 c enter", cx);
        assert_eq!(history(cx), ["ATRV", "010C"]);
        // The field is empty again. Back by two, and one too far.
        press("enter up up up enter", cx);
        assert_eq!(history(cx), ["ATRV", "010C", "ATRV"]);
        // What comes back can be changed; down leads back to an empty field.
        press("up up backspace d enter", cx);
        press("up down 0 3 enter", cx);
        assert_eq!(history(cx)[3..], ["010D", "03"]);

        for how in ["cancel", "escape", "confirm"] {
            if how == "cancel" {
                press("0 4", cx);
            }
            click(window, "send-command", cx);
            wait_for(window, "dialog", cx).await;
            press("enter", cx);
            assert_eq!(
                faults.times_sent("04"),
                0,
                "Enter must not answer the question"
            );
            match how {
                "escape" => press("escape", cx),
                button => click_in_dialog(window, button, cx),
            }
            no_dialog(window, cx).await;
            cx.run_until_parked();
            assert_eq!(
                faults.times_sent("04"),
                usize::from(how == "confirm"),
                "{how}"
            );
        }
        // It was sent, so it isn't in the field any more.
        click(window, "send-command", cx);
        cx.run_until_parked();
        assert_eq!(history(cx).len(), 6);

        // The question goes away with the connection, and what was sent stays to be read.
        scanner.update(cx, |scanner, cx| {
            scanner.send_command("04", cx);
        });
        wait_for(window, "dialog", cx).await;
        scanner.update(cx, |scanner, cx| scanner.disconnect(cx));
        no_dialog(window, cx).await;
        wait_for(window, "choose-adapter", cx).await;
        assert_eq!(history(cx).len(), 6);
        assert_eq!(faults.times_sent("04"), 1);
    }

    #[gpui_kit::test]
    async fn the_console_follows_the_latest_reply(cx: &mut TestAppContext) {
        let (window, workspace) = open(cx);
        let (scanner, console) = workspace.read_with(cx, |workspace, _| {
            (workspace.scanner.clone(), workspace.console.clone())
        });
        workspace.update(cx, |workspace, cx| workspace.open(Page::Console, cx));
        Faults::connect(&scanner, DemoScenario::IbizaRunning, cx);
        wait_for(window, "ATRV", cx).await;
        for _ in 0..30 {
            click(window, "ATRV", cx);
            cx.run_until_parked();
        }
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            let scroll = &console.read(cx).scroll;
            assert!(scroll.max_offset().y > px(0.), "the list doesn't fit");
            assert_eq!(scroll.offset().y, -scroll.max_offset().y);
        })
        .unwrap();
    }

    /// What every chart says about the moment under the mouse.
    fn readings(window: AnyWindowHandle, cx: &mut TestAppContext) -> Vec<String> {
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            let readings = (0..20_usize).filter_map(|i| window.try_find(("reading", i)));
            let text = readings.map(|reading| reading.label().unwrap().to_owned());
            text.collect()
        })
        .unwrap()
    }

    fn move_mouse(window: AnyWindowHandle, to: Point<Pixels>, cx: &mut TestAppContext) {
        let event = MouseMoveEvent {
            position: to,
            ..Default::default()
        };
        cx.update_window(window, |_, window, cx| {
            window.dispatch_event(event.to_platform_input(), cx);
        })
        .unwrap();
    }

    /// Moves the mouse to a part of the width of a chart.
    fn point_at(window: AnyWindowHandle, chart: usize, part: f32, cx: &mut TestAppContext) {
        let at = cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            let bounds = window.find(("trip-chart", chart)).bounds();
            point(bounds.left() + bounds.size.width * part, bounds.center().y)
        });
        move_mouse(window, at.unwrap(), cx);
    }

    #[gpui_kit::test]
    async fn a_trip_is_shown_with_what_was_read_at_each_moment(cx: &mut TestAppContext) {
        let (window, workspace) = open(cx);
        let scanner = workspace.read_with(cx, |workspace, _| workspace.scanner.clone());
        let folder = scanner.read_with(cx, |scanner, _| scanner.trips().store.folder().to_owned());
        fs::create_dir_all(&folder).unwrap();
        // The adapter is away from 0:10 to 0:50, and the fuel system is no number.
        let mut text =
            "timestamp,elapsed_s,Engine speed (rpm),Lambda (V),Fuel system\r\n".to_owned();
        for i in (0..=10).chain(50..=60) {
            let lambda = if i == 5 { "" } else { "0.45" };
            write!(text, "now,{i}.0,{},{lambda},Closed loop\r\n", 1000 + i).unwrap();
        }
        let path = folder.join("trip_2026-12-17_14-03-22.csv");
        fs::write(&path, &text).unwrap();
        // Without rows there is nothing to view.
        fs::write(folder.join("trip_2026-12-16_10-00-00.csv"), &text[..70]).unwrap();

        let show = |index: usize, cx: &mut TestAppContext| {
            workspace.update(cx, |workspace, cx| workspace.open(Page::Trips, cx));
            cx.run_until_parked();
            cx.update_window(window, |_, window, cx| {
                window.render_frame(cx);
                window.click(("view-trip", index), cx);
            })
            .unwrap();
            cx.run_until_parked();
        };
        let is_shown = |cx: &TestAppContext| {
            workspace.read_with(cx, |workspace, cx| workspace.trips.read(cx).shows_trip())
        };
        show(1, cx);
        assert!(!is_shown(cx));
        show(0, cx);
        assert!(is_shown(cx));
        wait_for(window, "close-trip", cx).await;

        assert!(readings(window, cx).is_empty());
        point_at(window, 1, 0.1, cx);
        assert_eq!(readings(window, cx), ["1006 rpm at 0:06", "0.45 V at 0:06"]);
        point_at(window, 0, 0.5, cx);
        assert_eq!(readings(window, cx), ["No reading at 0:30"; 2]);
        point_at(window, 0, 0.999, cx);
        assert_eq!(readings(window, cx), ["1060 rpm at 1:00", "0.45 V at 1:00"]);
        let beside = point(px(1000.), px(20.));
        move_mouse(window, beside, cx);
        assert!(readings(window, cx).is_empty());

        // It also fits into the smallest window.
        cx.simulate_window_resize(window, size(px(560.), px(420.)));
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            let chart = window.find(("trip-chart", 0_usize)).bounds();
            assert!(
                chart.size.width > px(150.) && chart.right() < px(560.),
                "{chart:?}"
            );
        })
        .unwrap();
        cx.simulate_window_resize(window, size(px(1024.), px(1400.)));

        // It stays while the user looks at another page, until they want the list.
        for (page, stays) in [
            (Page::Live, true),
            (Page::Trips, true),
            (Page::Trips, false),
        ] {
            workspace.update(cx, |workspace, cx| workspace.open(page, cx));
            assert_eq!(is_shown(cx), stays);
        }
        show(0, cx);
        cx.update_window(window, |_, window, cx| window.render_frame(cx))
            .unwrap();
        click(window, "close-trip", cx);
        assert!(!is_shown(cx));

        // The list is older than what became of the file.
        for what in ["is no trip", "is gone"] {
            cx.run_until_parked();
            cx.update_window(window, |_, window, cx| window.render_frame(cx))
                .unwrap();
            if what == "is gone" {
                fs::remove_file(&path).unwrap();
            } else {
                fs::write(&path, "name,price\r\nbolt,2\r\n").unwrap();
            }
            cx.update_window(window, |_, window, cx| {
                window.click(("view-trip", 0_usize), cx);
            })
            .unwrap();
            wait_for(window, "nothing-here", cx).await;
            assert!(is_shown(cx), "{what}");
            if what == "is no trip" {
                fs::write(&path, &text).unwrap();
            }
            click(window, "close-trip", cx);
        }
        cx.run_until_parked();
        scanner.read_with(cx, |scanner, _| {
            assert_eq!(
                scanner.trips().finished().count(),
                1,
                "the list is a new one"
            );
        });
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
