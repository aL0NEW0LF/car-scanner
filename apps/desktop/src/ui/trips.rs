//! The page with the recorded trips.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dialog::DialogFooter;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{Disableable as _, Sizable as _, WindowExt as _, h_flex};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, Pixels, Subscription, Window, div};

use super::parts::{PAGE_WIDTH, Section, column, icon, nothing_here, row};
use super::recording::{record_button, recording_bar};
use super::trip_view::TripView;
use crate::scanner::Scanner;
use crate::trips::{self, TripSummary};

const INTRO: &str = "CSV files with one row per refresh and one column per value, in metric units. They open in \
                     Excel, Google Sheets or Python.";

type Handler = Box<dyn Fn(&mut Window, &mut App)>;

pub struct TripsPage {
    scanner: Entity<Scanner>,
    open_connection: Handler,
    /// The trip that is shown in the place of the list.
    shown: Option<Entity<TripView>>,
    _subscription: Subscription,
}

impl TripsPage {
    pub fn new(
        scanner: Entity<Scanner>,
        open_connection: impl Fn(&mut Window, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            open_connection: Box::new(open_connection),
            shown: None,
            _subscription: cx.observe(&scanner, |_, _, cx| cx.notify()),
            scanner,
        }
    }

    pub fn shows_trip(&self) -> bool {
        self.shown.is_some()
    }

    /// Before the page is drawn.
    pub fn set_width(&self, width: Pixels, cx: &mut Context<Self>) {
        if let Some(trip) = &self.shown {
            trip.update(cx, |trip, _| trip.set_width(width));
        }
    }

    fn show_trip(&mut self, trip: &TripSummary, cx: &mut Context<Self>) {
        let close = cx.listener(|this, _: &(), _, cx| this.close_trip(cx));
        self.shown =
            Some(cx.new(|cx| TripView::new(trip, move |window, cx| close(&(), window, cx), cx)));
        cx.notify();
    }

    /// Back to the list, which may be another one by now.
    pub fn close_trip(&mut self, cx: &mut Context<Self>) {
        if self.shown.take().is_some() {
            self.scanner.update(cx, Scanner::list_trips);
            cx.notify();
        }
    }

    fn no_trips(&self, cx: &Context<Self>) -> AnyElement {
        let symbol = icon(IconName::Route);
        let title = "No trips yet";
        if self.scanner.read(cx).shown_car().is_some() {
            return nothing_here(
                symbol,
                title,
                "Record one while you drive: the app keeps what the car says, on any page, until you stop it.",
                record_button("Record trip", &self.scanner, cx).primary(),
                cx,
            );
        }
        nothing_here(
            symbol,
            title,
            "Connect to an adapter first, then record what the car says while you drive.",
            Button::new("choose-adapter")
                .primary()
                .small()
                .label("Choose an adapter")
                .on_click(cx.listener(|this, _, window, cx| (this.open_connection)(window, cx))),
            cx,
        )
    }

    fn trip(
        &self,
        index: usize,
        trip: &TripSummary,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let details = [
            trip.duration.map(trips::clock),
            Some(trips::count(trip.rows)),
            Some(trips::file_size(trip.size)),
        ];
        let details: Vec<String> = details.into_iter().flatten().collect();
        let (view, export, delete) = (trip.clone(), trip.clone(), trip.clone());
        let buttons = h_flex()
            .gap_2()
            .child(
                Button::new(("view-trip", index))
                    .small()
                    .label("View")
                    .disabled(trip.rows == 0)
                    .on_click(cx.listener(move |this, _, _, cx| this.show_trip(&view, cx))),
            )
            .child(
                Button::new(("export-trip", index))
                    .small()
                    .label("Save as…")
                    .disabled(trip.rows == 0)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.scanner
                            .update(cx, |scanner, cx| scanner.export_trip(&export, cx));
                    })),
            )
            .child(
                Button::new(("delete-trip", index))
                    .small()
                    .ghost()
                    .icon(IconName::Trash)
                    .accessibility_label("Delete")
                    .tooltip("Delete")
                    .on_click(cx.listener(move |this, _, window, cx| {
                        ask_to_delete(&this.scanner, &delete, window, cx);
                    })),
            );
        row(trip.title(), Some(details.join(" · ").into()), buttons, cx)
    }
}

fn ask_to_delete(scanner: &Entity<Scanner>, trip: &TripSummary, window: &mut Window, cx: &mut App) {
    let (scanner, trip) = (scanner.clone(), trip.clone());
    window.open_alert_dialog(cx, move |alert, _, _| {
        let question = format!(
            "The trip of {} will be deleted from this computer for good.",
            trip.title()
        );
        let (scanner, trip) = (scanner.clone(), trip.clone());
        let buttons = DialogFooter::new()
            .child(
                Button::new("cancel")
                    .label("Cancel")
                    .on_click(|_, window, cx| window.close_dialog(cx)),
            )
            .child(Button::new("delete").danger().label("Delete").on_click(
                move |_, window, cx| {
                    let trip = trip.clone();
                    scanner.update(cx, |scanner, cx| scanner.delete_trip(trip, cx));
                    window.close_dialog(cx);
                },
            ));
        alert
            .title("Delete this trip?")
            .description(question)
            .footer(buttons)
            // As for the fault codes: a key that is still held down must not answer it.
            .on_ok(|_, _, _| false)
    });
}

impl Render for TripsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let cx = &*cx;
        if let Some(trip) = &self.shown {
            return trip.clone().into_any_element();
        }
        let trips = self.scanner.read(cx).trips();
        let bar = recording_bar(&self.scanner, cx);
        let rows = trips.finished().enumerate();
        let rows: Vec<_> = rows.map(|(i, trip)| self.trip(i, trip, cx)).collect();
        if rows.is_empty() && trips.recording.is_none() {
            return match trips.list {
                Some(_) => self.no_trips(cx),
                // It takes a moment: a word about it would only flash.
                None => div().into_any_element(),
            };
        }
        let folder = trips.store.folder().to_owned();
        let list = (!rows.is_empty()).then(|| {
            Section::new("Recorded trips")
                .description(INTRO)
                .action(
                    Button::new("open-folder")
                        .small()
                        .label("Open folder")
                        .on_click(move |_, _, cx| cx.open_with_system(&folder)),
                )
                .rows(rows)
                .render(cx)
        });
        div()
            .size_full()
            .overflow_y_scrollbar()
            .child(column(PAGE_WIDTH).children(bar).children(list))
            .into_any_element()
    }
}
