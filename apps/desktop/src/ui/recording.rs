//! Where a trip is started and stopped: on the page with the live values, and on that with the trips.

use gpui_kit::component::button::Button;
use gpui_kit::component::{ActiveTheme, Disableable as _, Sizable as _, h_flex};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Entity, TestSupportExt as _, div};

use super::parts::{card, row, status_dot};
use crate::scanner::{Connection, Scanner};
use crate::settings::Settings;
use crate::trips::{self, Recording};
use crate::words::Text;
use crate::{t, tn};

/// `None` if nothing is recorded and there is nothing to record either.
pub fn recording_bar(scanner: &Entity<Scanner>, cx: &App) -> Option<AnyElement> {
    let state = scanner.read(cx);
    let content = match &state.trips().recording {
        Some(recording) => {
            let now = cx.background_executor().now();
            let time = trips::clock(now.duration_since(recording.started_at));
            let stop = button(
                "stop-recording",
                t!("Stop"),
                scanner,
                Scanner::stop_recording,
            );
            let text = row(
                t!("Recording · {time}", time),
                Some(progress(recording, state.connection()).into()),
                stop,
                cx,
            );
            h_flex()
                .child(div().pl_4().child(status_dot(cx.theme().danger)))
                .child(text.flex_1().min_w_0())
        }
        None => {
            let car = state.shown_car()?;
            let about = match Settings::of(cx).shown(&car.values).len() {
                0 => return None,
                count if count == car.values.len() && count > 1 => {
                    t!(
                        "Keeps all {count} values in a file that you can open later.",
                        count
                    )
                }
                count => tn!(
                    count,
                    "Keeps the value shown in a file that you can open later.",
                    "Keeps the {count} values shown in a file that you can open later."
                ),
            };
            row(
                t!("Record a trip"),
                Some(about.into()),
                record_button(t!("Record"), scanner, cx),
                cx,
            )
        }
    };
    let bar = card(cx).id("recording").test_support().child(content);
    Some(bar.into_any_element())
}

pub fn record_button(label: Text, scanner: &Entity<Scanner>, cx: &App) -> Button {
    let state = scanner.read(cx);
    let car = state.car().filter(|_| state.trips().starting.is_none());
    let ready = car.is_some_and(|car| !Settings::of(cx).shown(&car.values).is_empty());
    button("record-trip", label, scanner, Scanner::start_recording).disabled(!ready)
}

fn button(
    id: &'static str,
    label: Text,
    scanner: &Entity<Scanner>,
    action: fn(&mut Scanner, &mut gpui_kit::Context<Scanner>),
) -> Button {
    let scanner = scanner.clone();
    Button::new(id)
        .small()
        .label(label)
        .on_click(move |_, _, cx| scanner.update(cx, action))
}

fn progress(recording: &Recording, connection: &Connection) -> Text {
    let rows = trips::count(recording.rows);
    match connection {
        Connection::Reconnecting { .. } => t!("{rows} · reconnecting to the adapter…", rows),
        _ if recording.silence.is_silent() => t!("{rows} · waiting for the car…", rows),
        _ => rows,
    }
}
