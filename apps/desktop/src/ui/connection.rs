//! The page where the user picks an adapter, and sees what is at the other end of it.

use std::path::PathBuf;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::select::{Select, SelectState};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{ActiveTheme, Disableable as _, IndexPath, Sizable as _, h_flex};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, SharedString, Subscription, Window, div, px};
use obdii::simulator::DemoScenario;
use obdii::{AdapterFamily, SerialTransport};

use super::parts::{PAGE_WIDTH, Section, Tone, column, fact, icon, nothing_here, notice, row};
use crate::adapter::{Adapter, DEFAULT_WIFI_ADDRESS, serial_ports};
use crate::scanner::{Car, Connection, Identity, Scanner};
use crate::t;
use crate::words::{Text, capitalised};

/// The speeds that USB adapters come with, the usual one first.
const BAUD_RATES: [u32; 5] = [38_400, 115_200, 9_600, 230_400, 500_000];

fn pairing_hint() -> Text {
    if cfg!(target_os = "windows") {
        t!(
            "Plug in a USB adapter, or pair a Bluetooth one in the Windows settings first (PIN 1234 or 0000). \
     Windows then makes two ports for it: the one to use is called \"outgoing\" there."
        )
    } else if cfg!(target_os = "macos") {
        t!(
            "Plug in a USB adapter, or pair a Bluetooth one in the system settings first (PIN 1234 or 0000)."
        )
    } else {
        t!(
            "Plug in a USB adapter, or pair a Bluetooth one first (PIN 1234 or 0000) and give it a port with \
     \"rfcomm bind\"."
        )
    }
}

type Handler = Box<dyn Fn(&mut Window, &mut App)>;

pub struct ConnectionPage {
    scanner: Entity<Scanner>,
    open_live: Handler,
    ports: Vec<PathBuf>,
    ports_problem: Option<SharedString>,
    baud_rate: Entity<SelectState<Vec<SharedString>>>,
    wifi_address: Entity<InputState>,
    _subscriptions: [Subscription; 4],
}

impl ConnectionPage {
    pub fn new(
        scanner: Entity<Scanner>,
        open_live: impl Fn(&mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let baud_rates = BAUD_RATES.map(|rate| SharedString::from(rate.to_string()));
        let baud_rate =
            cx.new(|cx| SelectState::new(baud_rates.to_vec(), Some(IndexPath::new(0)), window, cx));
        let wifi_address =
            cx.new(|cx| InputState::new(window, cx).default_value(DEFAULT_WIFI_ADDRESS));
        let mut this = Self {
            open_live: Box::new(open_live),
            ports: Vec::new(),
            ports_problem: None,
            _subscriptions: [
                cx.observe(&scanner, |_, _, cx| cx.notify()),
                // The button depends on what is typed.
                cx.observe(&wifi_address, |_, _, cx| cx.notify()),
                cx.subscribe(&wifi_address, |this, _, event, cx| {
                    if let InputEvent::PressEnter { .. } = event {
                        this.connect_wifi(cx);
                    }
                }),
                // Back from the system's settings, maybe with another adapter.
                cx.observe_window_activation(window, |this, window, cx| {
                    if window.is_window_active() {
                        this.list_ports(cx);
                    }
                }),
            ],
            scanner,
            baud_rate,
            wifi_address,
        };
        this.list_ports(cx);
        this
    }

    fn list_ports(&mut self, cx: &mut Context<Self>) {
        let ports = cx.background_spawn(async { serial_ports() });
        cx.spawn(async move |this, cx| {
            let ports = ports.await;
            let _ = this.update(cx, |this, cx| {
                (this.ports, this.ports_problem) = match ports {
                    Ok(ports) => (ports, None),
                    Err(error) => (Vec::new(), Some(error.to_string().into())),
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn connect(&mut self, adapter: Adapter, cx: &mut Context<Self>) {
        self.scanner
            .update(cx, |scanner, cx| scanner.connect(adapter, cx));
    }

    fn connect_port(&mut self, port: PathBuf, cx: &mut Context<Self>) {
        let baud_rate = self.baud_rate.read(cx).selected_value();
        let baud_rate = baud_rate.and_then(|rate| rate.parse().ok());
        let adapter = Adapter::Serial {
            port,
            baud_rate: baud_rate.unwrap_or(SerialTransport::DEFAULT_BAUD_RATE),
        };
        self.connect(adapter, cx);
    }

    fn connect_wifi(&mut self, cx: &mut Context<Self>) {
        if let Some(adapter) = Adapter::at_address(&self.wifi_address.read(cx).value()) {
            self.connect(adapter, cx);
        }
    }

    fn disconnect(&mut self, cx: &mut Context<Self>) {
        self.scanner.update(cx, Scanner::disconnect);
    }

    fn adapters(&self, cx: &Context<Self>) -> Vec<AnyElement> {
        vec![
            self.serial_ports(cx).into_any_element(),
            self.wifi(cx).into_any_element(),
            demo_cars(cx).into_any_element(),
        ]
    }

    fn serial_ports(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let ports = self.ports.iter().enumerate().map(|(i, port)| {
            let to_open = port.clone();
            let connect = Button::new(("connect-port", i))
                .small()
                .label(t!("Connect"))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.connect_port(to_open.clone(), cx);
                }));
            row(port.display().to_string(), None, connect, cx)
        });
        let ports: Vec<_> = ports.collect();
        let empty = ports.is_empty().then(|| {
            let text = match &self.ports_problem {
                Some(problem) => t!(
                    "The ports can't be listed: {problem}",
                    problem = problem.to_string()
                ),
                None => t!("No adapter found. Plug it in or pair it, then refresh."),
            };
            div()
                .px_4()
                .py_4()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(text)
        });
        let speed = div().w(px(112.)).child(
            Select::new(&self.baud_rate)
                .small()
                .accessibility_label(t!("Speed of USB adapters")),
        );
        Section::new(t!("USB and Bluetooth"))
            .description(pairing_hint())
            .action(
                Button::new("refresh-ports")
                    .ghost()
                    .small()
                    .icon(icon(IconName::RefreshCw))
                    .label(t!("Refresh"))
                    .on_click(cx.listener(|this, _, _, cx| this.list_ports(cx))),
            )
            .rows(empty)
            .rows(ports)
            .row(row(
                t!("Speed"),
                Some(
                    t!("Most USB adapters use 38400 baud. It makes no difference with Bluetooth.")
                        .into(),
                ),
                speed,
                cx,
            ))
            .render(cx)
    }

    fn wifi(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let typed = self.wifi_address.read(cx).value();
        let controls = h_flex()
            .gap_2()
            .child(
                div().w(px(190.)).child(
                    Input::new(&self.wifi_address)
                        .small()
                        .aria_label(t!("Address of the Wi-Fi adapter")),
                ),
            )
            .child(
                Button::new("connect-wifi")
                    .small()
                    .label(t!("Connect"))
                    .disabled(Adapter::at_address(&typed).is_none())
                    .on_click(cx.listener(|this, _, _, cx| this.connect_wifi(cx))),
            );
        Section::new(t!("Wi-Fi"))
            .description(
                t!("Join the adapter's Wi-Fi network first, often called \"WiFi_OBDII\" or \"V-LINK\". It has no internet."),
            )
            .row(row(
                t!("Address"),
                Some(t!("The same for nearly all adapters").into()),
                controls,
                cx,
            ))
            .render(cx)
    }

    /// `again`: the connection was there before, and was lost.
    fn connecting(
        &self,
        adapter: &Adapter,
        step: &Text,
        again: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        let name = adapter.name();
        let (doing, id, stop) = if again {
            (
                t!("Reconnecting to {adapter}", adapter = name),
                "stop",
                t!("Stop"),
            )
        } else {
            (
                t!("Connecting to {adapter}", adapter = name),
                "cancel",
                t!("Cancel"),
            )
        };
        nothing_here(
            Spinner::new().small(),
            doing,
            step.clone(),
            Button::new(id)
                .small()
                .label(stop)
                .on_click(cx.listener(|this, _, _, cx| this.disconnect(cx))),
            cx,
        )
    }

    fn failure(&self, adapter: &Adapter, message: &Text, cx: &Context<Self>) -> AnyElement {
        let adapter = adapter.clone();
        let retry = Button::new("retry")
            .small()
            .label(t!("Retry"))
            .on_click(cx.listener(move |this, _, _, cx| this.connect(adapter.clone(), cx)));
        notice(
            Tone::Danger,
            t!("Not connected"),
            message.clone(),
            Some(retry.into_any_element()),
            cx,
        )
        .into_any_element()
    }

    fn car(&self, car: &Car, cx: &Context<Self>) -> Vec<AnyElement> {
        let unknown = || t!("couldn't be read");
        let read = |text: &Option<String>| text.as_ref().map_or_else(unknown, Text::raw);
        let info = &car.info;
        let buttons = h_flex()
            .flex_wrap()
            .gap_2()
            .child(
                Button::new("disconnect")
                    .small()
                    .label(t!("Disconnect"))
                    .on_click(cx.listener(|this, _, _, cx| this.disconnect(cx))),
            )
            .child(
                Button::new("show-live")
                    .primary()
                    .small()
                    .label(t!("Show live values"))
                    .on_click(cx.listener(|this, _, window, cx| (this.open_live)(window, cx))),
            );
        let battery = info
            .battery_voltage
            .map(|volts| Text::raw(format!("{volts:.1} V")));
        let ecus = if info.ecus.is_empty() {
            unknown()
        } else {
            Text::raw(info.ecus.join(", "))
        };
        vec![
            Section::new(t!("Car"))
                .action(buttons)
                .row(fact(t!("VIN"), read(&info.vin), cx))
                .row(fact(t!("Protocol"), read(&info.protocol), cx))
                .row(fact(t!("ECUs answering"), ecus, cx))
                .row(fact(t!("Live values"), car.values.len().to_string(), cx))
                .render(cx)
                .into_any_element(),
            Section::new(t!("Adapter"))
                .row(fact(t!("Connected to"), car.adapter.name(), cx))
                .row(fact(t!("It says it is"), read(&info.adapter_version), cx))
                .row(fact(t!("What it is"), family(&car.identity), cx))
                .row(fact(
                    t!("Voltage at the OBD port"),
                    battery.unwrap_or_else(unknown),
                    cx,
                ))
                .render(cx)
                .into_any_element(),
        ]
    }
}

fn family(identity: &Identity) -> Text {
    let identity = match identity {
        Identity::Known(identity) => identity,
        Identity::Asking => return t!("Finding out…"),
        Identity::Unknown => return t!("couldn't be found out"),
    };
    match identity.family {
        AdapterFamily::Stn => match &identity.firmware {
            Some(firmware) => t!("OBDLink or another with an STN chip ({firmware})", firmware),
            None => t!("OBDLink or another with an STN chip"),
        },
        AdapterFamily::Elm327 => t!("ELM327, or a faithful copy"),
        AdapterFamily::Clone => t!("A clone of the ELM327"),
        _ => t!("couldn't be found out"),
    }
}

fn demo_cars(cx: &Context<ConnectionPage>) -> impl IntoElement + use<> {
    let cars = DemoScenario::ALL
        .into_iter()
        .enumerate()
        .map(|(i, scenario)| {
            let connect = Button::new(("connect-demo", i))
                .small()
                .label(t!("Connect"))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.connect(Adapter::Demo(scenario), cx);
                }));
            // The heading says already that it is a demo.
            let name = Text::known(scenario.display_name()).to_string();
            let name = name
                .split_once(" · ")
                .map_or(name.as_str(), |(_, name)| name);
            let description = Text::known(scenario.description());
            row(capitalised(name), Some(description.into()), connect, cx)
        });
    let cars: Vec<_> = cars.collect();
    Section::new(t!("Without a car"))
        .description(t!("Simulated adapters and cars, to try the app."))
        .rows(cars)
        .render(cx)
}

impl Render for ConnectionPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let cx = &*cx;
        let sections = match self.scanner.read(cx).connection() {
            Connection::Connecting { adapter, step } => {
                return self.connecting(adapter, step, false, cx);
            }
            Connection::Reconnecting { car, step } => {
                return self.connecting(&car.adapter, step, true, cx);
            }
            Connection::Connected(car) => self.car(car, cx),
            Connection::Disconnected => self.adapters(cx),
            Connection::Failed { adapter, message } => {
                let mut sections = vec![self.failure(adapter, message, cx)];
                sections.extend(self.adapters(cx));
                sections
            }
        };
        div()
            .size_full()
            .overflow_y_scrollbar()
            .child(column(PAGE_WIDTH).children(sections))
            .into_any_element()
    }
}
