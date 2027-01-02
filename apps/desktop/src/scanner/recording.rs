//! Recording trips, and what can be done with the recorded ones.

use std::io;
use std::sync::{Arc, Mutex};

use chrono::Local;
use gpui_kit::{AppContext as _, Context};

use super::{Connection, Scanner};
use crate::codes::Notice;
use crate::settings::Settings;
use crate::silence::Silence;
use crate::t;
use crate::trips::{self, Ended, Recording, SILENCE_LIMIT, TripSummary};

impl Scanner {
    /// Records the live values that aren't hidden now, whatever page is open, until the user stops it, the
    /// car stays silent or the connection is gone for good.
    pub fn start_recording(&mut self, cx: &mut Context<Self>) {
        if self.trips.recording.is_some() || self.trips.starting.is_some() {
            return;
        }
        let Some(car) = self.car() else { return };
        let columns = Settings::of(cx).shown(&car.values);
        if columns.is_empty() {
            return;
        }
        let store = self.trips.store.clone();
        self.trips.notice = None;
        cx.notify();
        let created = cx.background_spawn(async move {
            let recorder = store.record(&columns, Local::now())?;
            io::Result::Ok((recorder, columns))
        });
        // It ends with the connection: the next one may be to another car.
        self.trips.starting = Some(cx.spawn(async move |this, cx| {
            let created = created.await;
            let _ = this.update(cx, |this, cx| {
                this.trips.starting = None;
                match created {
                    Ok((recorder, columns)) => {
                        this.trips.recording = Some(Recording {
                            path: recorder.path().to_owned(),
                            recorder: Arc::new(Mutex::new(recorder)),
                            columns,
                            started_at: cx.background_executor().now(),
                            rows: 0,
                            silence: Silence::default(),
                            _awake: cx.prevent_idle_sleep(&t!("Recording a trip").to_string()),
                        });
                        this.poll_if_needed(cx);
                    }
                    Err(error) => this.trips.notice = Some(trips::not_started(&error)),
                }
                cx.notify();
            });
        }));
    }

    pub fn stop_recording(&mut self, cx: &mut Context<Self>) {
        self.end_recording(None, cx);
    }

    /// `why`: only if the user didn't ask for it.
    pub(super) fn end_recording(&mut self, why: Option<Ended>, cx: &mut Context<Self>) {
        if let Some(rows) = self.close_recording(cx) {
            self.trips.notice = trips::ended(why, rows);
        }
    }

    /// Returns how many rows the trip has, `None` if there is no trip.
    fn close_recording(&mut self, cx: &mut Context<Self>) -> Option<usize> {
        let recording = self.trips.recording.take()?;
        let rows = {
            // This waits for a row that is on its way to the file.
            let mut recorder = recording.recorder.lock().unwrap();
            recorder.close();
            recorder.rows()
        };
        self.stop_polling_if_unneeded();
        self.list_trips(cx);
        cx.notify();
        Some(rows)
    }

    /// The connection is back, in the same car. That took an answer from it.
    pub(super) fn recording_goes_on(&mut self) {
        if let Some(recording) = &mut self.trips.recording {
            recording.silence = Silence::default();
        }
    }

    /// Every value was read once. Returns what writes them down, if they have to be: not without an
    /// answer from the car, and if that stays so, the trip ends.
    pub(super) fn next_row(
        &mut self,
        car_answered: bool,
        cx: &mut Context<Self>,
    ) -> Option<impl FnOnce() -> io::Result<usize> + Send + use<>> {
        let now = cx.background_executor().now();
        let recording = self.trips.recording.as_mut()?;
        if let Some(silent_for) = recording.silence.after_round(car_answered, now) {
            if silent_for >= SILENCE_LIMIT {
                self.end_recording(Some(Ended::CarSilent), cx);
            }
            return None;
        }
        let Connection::Connected(car) = &self.connection else {
            return None;
        };
        let values = recording.columns.iter().map(|value| {
            let reading = car.live.reading(*value)?;
            Some(value.recorded(reading))
        });
        let values: Vec<Option<String>> = values.collect();
        let (at, elapsed) = (Local::now(), now.duration_since(recording.started_at));
        let recorder = recording.recorder.clone();
        Some(move || {
            let mut recorder = recorder.lock().unwrap();
            recorder.write_row(at.fixed_offset(), elapsed, values)
        })
    }

    pub(super) fn row_written(&mut self, written: io::Result<usize>, cx: &mut Context<Self>) {
        match written {
            Ok(rows) => {
                if let Some(recording) = &mut self.trips.recording {
                    recording.rows = rows;
                }
                cx.notify();
            }
            Err(error) => {
                if let Some(rows) = self.close_recording(cx) {
                    self.trips.notice = Some(trips::write_failed(&error, rows));
                }
            }
        }
    }

    /// Looks again which trips there are.
    pub fn list_trips(&mut self, cx: &mut Context<Self>) {
        let store = self.trips.store.clone();
        let listed = cx.background_spawn(async move { store.list() });
        self.trips.listing = Some(cx.spawn(async move |this, cx| {
            let trips = listed.await;
            let _ = this.update(cx, |this, cx| {
                this.trips.list = Some(trips);
                cx.notify();
            });
        }));
    }

    /// Only after asking the user.
    pub fn delete_trip(&mut self, trip: TripSummary, cx: &mut Context<Self>) {
        let store = self.trips.store.clone();
        let deleted = cx.background_spawn(async move { store.delete(&trip) });
        cx.spawn(async move |this, cx| {
            let deleted = deleted.await;
            let _ = this.update(cx, |this, cx| {
                if let Err(error) = deleted {
                    this.tell_about_trip(trips::not_deleted(&error), cx);
                }
                this.list_trips(cx);
            });
        })
        .detach();
    }

    /// Asks the user where to, and copies the trip there.
    pub fn export_trip(&mut self, trip: &TripSummary, cx: &mut Context<Self>) {
        let from = trip.path.clone();
        let folder = dirs::document_dir().or_else(dirs::home_dir);
        let chosen = cx.prompt_for_new_path(&folder.unwrap_or_default(), Some(&trip.file_name()));
        cx.spawn(async move |this, cx| {
            let to = match chosen.await {
                Ok(Ok(Some(to))) => Ok(to),
                Ok(Err(error)) => Err(io::Error::other(error)),
                // The user changed their mind.
                Ok(Ok(None)) | Err(_) => return,
            };
            let copied = cx.background_spawn(async move {
                let to = to?;
                trips::save_copy(&from, &to)?;
                io::Result::Ok(to)
            });
            let notice = match copied.await {
                Ok(to) => trips::exported(&to),
                Err(error) => trips::not_exported(&error),
            };
            let _ = this.update(cx, |this, cx| this.tell_about_trip(notice, cx));
        })
        .detach();
    }

    fn tell_about_trip(&mut self, notice: Notice, cx: &mut Context<Self>) {
        self.trips.notice = Some(notice);
        cx.notify();
    }

    pub fn dismiss_trip_notice(&mut self, cx: &mut Context<Self>) {
        self.trips.notice = None;
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::time::Duration;

    use gpui_kit::{AppContext as _, Entity, TestAppContext};
    use obdii::simulator::DemoScenario;

    use super::super::VALUES_PER_REQUEST;
    use super::Scanner;
    use crate::fake_link::{Faults, vin_frames};
    use crate::live::LiveValue;
    use crate::settings::Settings;
    use crate::trips::SILENCE_LIMIT;

    const SECOND: Duration = Duration::from_secs(1);

    fn connected(cx: &mut TestAppContext) -> (Entity<Scanner>, Faults) {
        let scanner = cx.new(|_| Scanner::new());
        let faults = Faults::connect(&scanner, DemoScenario::IbizaRunning, cx);
        (scanner, faults)
    }

    fn start(scanner: &Entity<Scanner>, cx: &mut TestAppContext) {
        scanner.update(cx, Scanner::start_recording);
        cx.run_until_parked();
    }

    fn stop(scanner: &Entity<Scanner>, cx: &mut TestAppContext) {
        scanner.update(cx, Scanner::stop_recording);
        cx.run_until_parked();
    }

    fn let_pass(time: Duration, cx: &mut TestAppContext) {
        let step = Duration::from_millis(100);
        for _ in 0..time.as_millis().div_ceil(step.as_millis()) {
            cx.executor().advance_clock(step);
            cx.run_until_parked();
        }
    }

    fn is_recording(scanner: &Entity<Scanner>, cx: &TestAppContext) -> bool {
        scanner.read_with(cx, |scanner, _| scanner.trips().recording.is_some())
    }

    fn rows(scanner: &Entity<Scanner>, cx: &TestAppContext) -> usize {
        scanner.read_with(cx, |scanner, _| {
            scanner.trips().recording.as_ref().expect("a trip").rows
        })
    }

    /// What the app says about a trip.
    fn notice(scanner: &Entity<Scanner>, cx: &TestAppContext) -> String {
        scanner.read_with(cx, |scanner, _| {
            let notice = scanner.trips().notice.as_ref();
            notice.map_or(String::new(), |notice| {
                format!("{}: {}", notice.title, notice.text)
            })
        })
    }

    fn only_trip(scanner: &Entity<Scanner>, cx: &TestAppContext) -> (PathBuf, usize) {
        scanner.read_with(cx, |scanner, _| {
            let trips = scanner.trips().list.as_ref().expect("listed");
            assert_eq!(trips.len(), 1);
            (trips[0].path.clone(), trips[0].rows)
        })
    }

    /// The fields of each line.
    fn lines(path: &PathBuf) -> Vec<Vec<String>> {
        let text = fs::read_to_string(path).unwrap();
        let line = |line: &str| line.split(',').map(str::to_owned).collect();
        text.lines().map(line).collect()
    }

    #[gpui_kit::test]
    fn records_on_every_page_until_it_is_stopped(cx: &mut TestAppContext) {
        let (scanner, _) = connected(cx);
        scanner.update(cx, |scanner, cx| scanner.set_live_visible(true, cx));
        let_pass(SECOND, cx);
        start(&scanner, cx);
        let_pass(SECOND, cx);
        // Twice is once.
        let recorded = rows(&scanner, cx);
        start(&scanner, cx);
        assert!(rows(&scanner, cx) >= recorded);
        assert_eq!(cx.active_idle_sleep_preventions(), 1);
        scanner.update(cx, |scanner, cx| scanner.set_live_visible(false, cx));
        let before = rows(&scanner, cx);
        let_pass(2 * SECOND, cx);
        let recorded = rows(&scanner, cx);
        assert!(recorded >= before + 15, "{before} and {recorded}");

        stop(&scanner, cx);
        assert_eq!(cx.active_idle_sleep_preventions(), 0);
        assert_eq!(notice(&scanner, cx), "");
        let (path, listed) = only_trip(&scanner, cx);
        assert_eq!(listed, recorded);
        let lines = lines(&path);
        assert_eq!(lines.len(), 1 + recorded);
        assert_eq!(lines[0].len(), 2 + 18);
        assert_eq!(lines[0][2], "Engine speed (rpm)");
        for line in &lines[1..] {
            assert_eq!(line.len(), 2 + 18);
            assert!(line.iter().all(|field| !field.is_empty()), "{line:?}");
        }
        let seconds: f64 = lines[recorded][1].parse().unwrap();
        assert!((2.7..=3.1).contains(&seconds), "{seconds}");
        // A number, while the page has hours and minutes.
        assert_eq!(lines[0][19], "Time since start (s)");
        assert!(lines[1][19].parse::<u32>().is_ok(), "{}", lines[1][19]);

        // Nobody needs the values any more.
        let_pass(SECOND, cx);
        scanner.read_with(cx, |scanner, _| {
            assert!(scanner.polling.is_none() && scanner.car().unwrap().round.is_none());
        });
    }

    #[gpui_kit::test]
    fn goes_on_reading_for_the_page_after_the_trip(cx: &mut TestAppContext) {
        let (scanner, _) = connected(cx);
        start(&scanner, cx);
        scanner.update(cx, |scanner, cx| scanner.set_live_visible(true, cx));
        stop(&scanner, cx);
        scanner.read_with(cx, |scanner, _| assert!(scanner.polling.is_some()));
    }

    #[gpui_kit::test]
    fn records_what_is_shown_when_it_starts(cx: &mut TestAppContext) {
        let (scanner, _) = connected(cx);
        let show = |value, shown, cx: &mut TestAppContext| {
            cx.update(|cx| Settings::change(cx, |settings| settings.show(value, shown)));
        };
        show(LiveValue::VEHICLE_SPEED, false, cx);
        start(&scanner, cx);
        let_pass(SECOND, cx);
        // What the user wants to see now makes no difference, on the page with the values or not.
        show(LiveValue::VEHICLE_SPEED, true, cx);
        show(LiveValue::Battery, false, cx);
        let_pass(SECOND, cx);
        scanner.update(cx, |scanner, cx| scanner.set_live_visible(true, cx));
        let_pass(SECOND, cx);
        stop(&scanner, cx);

        let (path, rows) = only_trip(&scanner, cx);
        assert!(rows > 20, "{rows}");
        let lines = lines(&path);
        let names = lines[0].join(",");
        assert!(!names.contains("Vehicle speed"), "{names}");
        for line in &lines {
            assert_eq!(line.len(), 2 + 17);
            assert!(line.iter().all(|field| !field.is_empty()), "{line:?}");
        }
    }

    #[gpui_kit::test]
    fn no_trip_without_a_car_or_without_a_value(cx: &mut TestAppContext) {
        let scanner = cx.new(|_| Scanner::new());
        start(&scanner, cx);
        assert!(!is_recording(&scanner, cx));

        let hide = |hidden: bool, cx: &mut TestAppContext| {
            cx.update(|cx| {
                Settings::change(cx, |settings| {
                    for value in LiveValue::ALL {
                        settings.show(value, !hidden);
                    }
                });
            });
        };
        hide(true, cx);
        Faults::connect(&scanner, DemoScenario::IbizaRunning, cx);
        start(&scanner, cx);
        assert!(!is_recording(&scanner, cx), "all values are hidden");
        scanner.update(cx, Scanner::disconnect);
        hide(false, cx);

        let faults = Faults::connect(&scanner, DemoScenario::IbizaRunning, cx);
        faults.fall_asleep();
        start(&scanner, cx);
        let_pass(SECOND, cx);
        assert_eq!(rows(&scanner, cx), 0);
        stop(&scanner, cx);
        assert!(notice(&scanner, cx).starts_with("No trip was saved"));
        scanner.read_with(cx, |scanner, _| {
            assert_eq!(scanner.trips().list.as_deref(), Some(&[][..]));
        });
    }

    #[gpui_kit::test]
    fn a_silent_car_leaves_a_gap_and_then_ends_the_trip(cx: &mut TestAppContext) {
        let (scanner, faults) = connected(cx);
        start(&scanner, cx);
        let_pass(SECOND, cx);
        faults.fall_asleep();
        let_pass(SECOND, cx);
        let before = rows(&scanner, cx);
        let_pass(SILENCE_LIMIT - 10 * SECOND, cx);
        assert_eq!(rows(&scanner, cx), before, "the battery alone is no row");

        // It was only a long stop.
        faults.wake_up();
        let_pass(SECOND, cx);
        let after = rows(&scanner, cx);
        assert!(after > before);

        faults.fall_asleep();
        let_pass(SILENCE_LIMIT - 10 * SECOND, cx);
        assert!(is_recording(&scanner, cx));
        let_pass(20 * SECOND, cx);
        assert!(!is_recording(&scanner, cx));
        let (_, listed) = only_trip(&scanner, cx);
        let text = notice(&scanner, cx);
        assert!(text.contains("hasn't answered for 5 minutes"), "{text}");
        assert!(
            text.ends_with(&format!("{listed} rows were saved.")),
            "{text}"
        );
        scanner.read_with(cx, |scanner, _| {
            assert!(scanner.car().is_some(), "the connection stays");
            assert!(scanner.polling.is_none());
        });
    }

    #[gpui_kit::test]
    fn a_trip_goes_on_after_a_reconnection(cx: &mut TestAppContext) {
        let (scanner, faults) = connected(cx);
        // The car gives no value for nearly as long as it may. Then the adapter goes too, and comes
        // back, which takes an answer from the car, but not one of these values.
        let pids: Vec<String> = scanner.read_with(cx, |scanner, _| {
            let values = &scanner.car().unwrap().values;
            let pids = values.iter().filter_map(|value| value.pid());
            pids.map(|pid| format!("{pid:02X}")).collect()
        });
        // Together, and one by one if that fails.
        let groups = pids.chunks(VALUES_PER_REQUEST).chain(pids.chunks(1));
        let requests: Vec<String> = groups
            .map(|group| format!("01{}", group.concat()))
            .collect();
        for request in &requests {
            faults.reply(request, "NO DATA");
        }
        start(&scanner, cx);
        let_pass(SILENCE_LIMIT - 10 * SECOND, cx);
        assert_eq!(rows(&scanner, cx), 0);
        assert!(faults.times_sent(requests.last().unwrap()) > 100);
        faults.drop_at("ATRV");
        let_pass(SILENCE_LIMIT - 20 * SECOND, cx);
        assert_eq!(faults.times_opened(), 2);
        assert!(is_recording(&scanner, cx), "the silence started over");

        for request in &requests {
            faults.own_reply(request);
        }
        let_pass(SECOND, cx);
        let recorded = rows(&scanner, cx);
        stop(&scanner, cx);
        let (path, _) = only_trip(&scanner, cx);
        let lines = lines(&path);
        assert_eq!(lines.len(), 1 + recorded);
        let last: f64 = lines[recorded][1].parse().unwrap();
        assert!(last > 500., "the time goes on: {last}");
    }

    #[gpui_kit::test]
    fn nothing_of_another_car_gets_into_a_trip(cx: &mut TestAppContext) {
        let (scanner, faults) = connected(cx);
        start(&scanner, cx);
        let_pass(SECOND, cx);
        faults.reply("0902", &vin_frames("7E8", "TESTVIN0123456780"));
        faults.drop_at("ATRV");
        let_pass(Duration::from_millis(200), cx);
        let recorded = rows(&scanner, cx);
        let_pass(3 * SECOND, cx);
        assert!(!is_recording(&scanner, cx));
        let text = notice(&scanner, cx);
        assert!(text.contains("is now in another car"), "{text}");
        assert_eq!(only_trip(&scanner, cx).1, recorded);
    }

    #[gpui_kit::test]
    fn a_trip_ends_with_its_connection(cx: &mut TestAppContext) {
        let (scanner, faults) = connected(cx);
        start(&scanner, cx);
        let_pass(SECOND, cx);
        faults.unplug();
        let_pass(60 * SECOND, cx);
        assert!(is_recording(&scanner, cx), "it may come back");
        let_pass(65 * SECOND, cx);
        assert!(!is_recording(&scanner, cx));
        let text = notice(&scanner, cx);
        assert!(text.contains("couldn't be restored"), "{text}");

        // The user doesn't have to be told what they did themselves.
        faults.plug_in();
        let (scanner, _) = connected(cx);
        start(&scanner, cx);
        let_pass(SECOND, cx);
        scanner.update(cx, Scanner::disconnect);
        cx.run_until_parked();
        assert!(!is_recording(&scanner, cx));
        assert_eq!(notice(&scanner, cx), "");
        assert!(only_trip(&scanner, cx).1 > 0);
    }

    #[gpui_kit::test]
    fn a_connection_that_ends_at_once_leaves_no_file(cx: &mut TestAppContext) {
        let (scanner, _) = connected(cx);
        scanner.update(cx, |scanner, cx| {
            scanner.start_recording(cx);
            scanner.disconnect(cx);
            scanner.list_trips(cx);
        });
        cx.run_until_parked();
        assert!(!is_recording(&scanner, cx));
        let folder = scanner.read_with(cx, |scanner, _| scanner.trips().store.folder().to_owned());
        assert_eq!(fs::read_dir(folder).map_or(0, Iterator::count), 0);
    }

    #[gpui_kit::test]
    fn says_when_a_trip_cannot_be_written(cx: &mut TestAppContext) {
        let (scanner, _) = connected(cx);
        // A file is where the folder should be.
        let folder = scanner.read_with(cx, |scanner, _| scanner.trips().store.folder().to_owned());
        fs::create_dir_all(folder.parent().unwrap()).unwrap();
        fs::write(&folder, "").unwrap();
        start(&scanner, cx);
        assert!(!is_recording(&scanner, cx));
        assert!(notice(&scanner, cx).starts_with("The recording couldn't start: "));

        fs::remove_file(&folder).unwrap();
        start(&scanner, cx);
        let_pass(SECOND, cx);
        assert_eq!(notice(&scanner, cx), "", "that is over");
        scanner.update(cx, |scanner, cx| {
            let full = std::io::ErrorKind::StorageFull.into();
            scanner.row_written(Err(full), cx);
        });
        cx.run_until_parked();
        assert!(!is_recording(&scanner, cx));
        let text = notice(&scanner, cx);
        assert!(text.contains("no space left on the disk. "), "{text}");
        assert!(text.ends_with(" rows were saved."), "{text}");
    }

    #[gpui_kit::test]
    fn a_trip_is_saved_where_the_user_wants_it(cx: &mut TestAppContext) {
        let (scanner, _) = connected(cx);
        start(&scanner, cx);
        let_pass(SECOND, cx);
        stop(&scanner, cx);
        let trip = scanner.read_with(cx, |scanner, _| {
            scanner.trips().list.as_ref().unwrap()[0].clone()
        });
        let export = |cx: &mut TestAppContext| {
            scanner.update(cx, |scanner, cx| scanner.export_trip(&trip, cx));
        };

        export(cx);
        assert!(cx.did_prompt_for_new_path());
        cx.simulate_new_path_selection(|_| None);
        cx.run_until_parked();
        assert_eq!(notice(&scanner, cx), "", "they changed their mind");

        let to = trip.path.with_file_name("to work.csv");
        export(cx);
        cx.simulate_new_path_selection(|_| Some(to.clone()));
        cx.run_until_parked();
        assert_eq!(
            notice(&scanner, cx),
            format!("Trip saved: {}", to.display())
        );
        assert_eq!(fs::read(&to).unwrap(), fs::read(&trip.path).unwrap());

        export(cx);
        let nowhere = trip.path.with_file_name("no folder").join("trip.csv");
        cx.simulate_new_path_selection(|_| Some(nowhere));
        cx.run_until_parked();
        assert!(notice(&scanner, cx).starts_with("The trip couldn't be saved: "));
        scanner.update(cx, Scanner::dismiss_trip_notice);

        fs::remove_file(&to).unwrap();
        for failed in [false, true] {
            scanner.update(cx, |scanner, cx| scanner.delete_trip(trip.clone(), cx));
            cx.run_until_parked();
            assert!(!trip.path.exists());
            scanner.read_with(cx, |scanner, _| {
                assert_eq!(scanner.trips().list.as_deref(), Some(&[][..]));
            });
            assert_eq!(notice(&scanner, cx).contains("couldn't be deleted"), failed);
        }
    }
}
