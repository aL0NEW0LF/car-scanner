//! The folder with the recorded trips.

use std::fs::{self, File};
use std::io::{self, BufReader};
use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::{DateTime, Local, NaiveDateTime};

use super::csv::{Reader, Row, RowClock};
use super::recorder::TripRecorder;
use crate::live::LiveValue;

const PREFIX: &str = "trip_";
const STARTED_AT: &str = "%Y-%m-%d_%H-%M-%S";
/// How long a time in that format is.
const STARTED_AT_LENGTH: usize = 19;

/// A recorded trip, as it is listed.
#[derive(Debug, Clone, PartialEq)]
pub struct TripSummary {
    pub path: PathBuf,
    /// `None` if somebody gave the file another name.
    pub started_at: Option<NaiveDateTime>,
    /// `None` if it has no rows, or can't be read.
    pub duration: Option<Duration>,
    pub rows: usize,
    pub size: u64,
}

impl TripSummary {
    pub fn title(&self) -> String {
        match self.started_at {
            Some(at) => at.format("%-d %b %Y, %H:%M").to_string(),
            None => self
                .path
                .file_stem()
                .unwrap_or_default()
                .display()
                .to_string(),
        }
    }

    pub fn file_name(&self) -> String {
        self.path
            .file_name()
            .unwrap_or_default()
            .display()
            .to_string()
    }
}

/// Files like `trip_2026-12-17_14-03-22.csv` in one folder.
pub struct TripStore {
    folder: PathBuf,
    /// Deleted with the store.
    #[cfg(test)]
    _temporary: Option<tempfile::TempDir>,
}

impl TripStore {
    /// Where the system wants an app to keep its data.
    #[cfg(not(test))]
    pub fn of_user() -> Self {
        let name = if cfg!(any(windows, target_os = "macos")) {
            "Car Scanner"
        } else {
            "car-scanner"
        };
        // Without such a folder, which is hardly possible, recording says that it can't write.
        let data = dirs::data_local_dir().unwrap_or_default();
        Self {
            folder: data.join(name).join("trips"),
        }
    }

    /// In tests, a new folder for each store: they must not see or touch the user's trips.
    #[cfg(test)]
    pub fn of_user() -> Self {
        let temporary = tempfile::tempdir().expect("a temporary folder");
        Self {
            folder: temporary.path().join("Car Scanner").join("trips"),
            _temporary: Some(temporary),
        }
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    pub fn record(&self, columns: &[LiveValue], now: DateTime<Local>) -> io::Result<TripRecorder> {
        let (file, path) = self.new_file(now.naive_local())?;
        TripRecorder::start(file, path, columns)
    }

    fn new_file(&self, now: NaiveDateTime) -> io::Result<(File, PathBuf)> {
        if !self.folder.is_absolute() {
            return Err(io::ErrorKind::NotFound.into());
        }
        fs::create_dir_all(&self.folder)?;
        let name = format!("{PREFIX}{}", now.format(STARTED_AT));
        let mut path = self.folder.join(format!("{name}.csv"));
        let mut number = 2;
        loop {
            match File::create_new(&path) {
                Ok(file) => return Ok((file, path)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    path = self.folder.join(format!("{name}_{number}.csv"));
                    number += 1;
                }
                Err(error) => return Err(error),
            }
        }
    }

    /// The latest trip first. It reads every file, so run it in the background. Trips may be deleted
    /// meanwhile: those are left out.
    pub fn list(&self) -> Vec<TripSummary> {
        let Ok(files) = fs::read_dir(&self.folder) else {
            // There is no folder before the first trip.
            return Vec::new();
        };
        let paths = files.filter_map(|file| Some(file.ok()?.path()));
        let mut trips: Vec<TripSummary> = paths
            .filter(|path| path.extension().is_some_and(|extension| extension == "csv"))
            .filter_map(summary)
            .collect();
        trips.sort_by(|a, b| b.path.cmp(&a.path));
        trips
    }

    pub fn delete(&self, trip: &TripSummary) -> io::Result<()> {
        fs::remove_file(&trip.path)
    }
}

fn summary(path: PathBuf) -> Option<TripSummary> {
    let file = fs::metadata(&path).ok().filter(fs::Metadata::is_file)?;
    // One that can't be read is listed without its contents, so that it can be deleted.
    let (rows, duration) = count(&path).unwrap_or_default();
    Some(TripSummary {
        started_at: started_at(&path),
        duration,
        rows,
        size: file.len(),
        path,
    })
}

fn started_at(path: &Path) -> Option<NaiveDateTime> {
    let name = path.file_stem()?.to_str()?.strip_prefix(PREFIX)?;
    NaiveDateTime::parse_from_str(name.get(..STARTED_AT_LENGTH)?, STARTED_AT).ok()
}

/// How many rows a trip has, and how long it is. Half a row, or zeros, can be at the end if the
/// computer went off while recording.
fn count(path: &Path) -> io::Result<(usize, Option<Duration>)> {
    let mut reader = Reader(BufReader::new(File::open(path)?));
    let (mut row, mut rows, mut duration) = (Row::default(), 0, None);
    if reader.read(&mut row)?
        && let Some(mut clock) = RowClock::of(&row)
    {
        while reader.read(&mut row)? {
            if let Some(time) = clock.read(&row) {
                rows += 1;
                duration = Some(time);
            }
        }
    }
    Ok((rows, duration))
}

/// Copies a trip to where the user wants it.
pub fn save_copy(from: &Path, to: &Path) -> io::Result<()> {
    let is_itself = match (from.canonicalize(), to.canonicalize()) {
        (Ok(from), Ok(to)) => from == to,
        _ => false,
    };
    if is_itself {
        // Copying would empty it first.
        return Ok(());
    }
    fs::copy(from, to).map(|_| ())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::time::Duration;

    use chrono::{Local, NaiveDate, TimeZone as _};

    use super::{TripStore, TripSummary, save_copy};
    use crate::live::LiveValue;

    const COLUMNS: [LiveValue; 2] = [LiveValue::Pid(0x0C), LiveValue::Battery];
    const TRIP: &str = "timestamp,elapsed_s,rpm\r\n2026-12-17T14:03:22Z,0.0,800\r\n2026-12-17T14:04:27Z,65.4,900\r\n";

    fn write(store: &TripStore, name: &str, text: &str) -> PathBuf {
        fs::create_dir_all(store.folder()).unwrap();
        let path = store.folder().join(name);
        fs::write(&path, text).unwrap();
        path
    }

    fn names(trips: &[TripSummary]) -> Vec<String> {
        trips.iter().map(TripSummary::file_name).collect()
    }

    #[test]
    fn records_and_lists_the_latest_trip_first() {
        let store = TripStore::of_user();
        assert_eq!(store.list(), []);
        let start = Local.with_ymd_and_hms(2026, 12, 17, 14, 3, 22).unwrap();
        let mut first = store.record(&COLUMNS, start).unwrap();
        // In the same second.
        let mut second = store.record(&COLUMNS, start).unwrap();
        let values = || vec![Some("780".to_owned()), None];
        let at = start.fixed_offset();
        assert_eq!(first.write_row(at, Duration::ZERO, values()).unwrap(), 1);
        let later = Duration::from_millis(754_400);
        assert_eq!(first.write_row(at, later, values()).unwrap(), 2);
        // Complete at any time: nothing waits to be written.
        assert_eq!(store.list()[1].rows, 2);
        first.close();
        assert_eq!(first.write_row(at, later, values()).unwrap(), 2);
        second.write_row(at, Duration::ZERO, values()).unwrap();
        drop(second);

        let trips = store.list();
        assert_eq!(
            names(&trips),
            [
                "trip_2026-12-17_14-03-22_2.csv",
                "trip_2026-12-17_14-03-22.csv"
            ]
        );
        assert_eq!(trips[0].title(), "17 Dec 2026, 14:03");
        assert_eq!(trips[1].title(), trips[0].title());
        assert_eq!(trips[1].rows, 2);
        assert_eq!(trips[1].duration, Some(Duration::from_millis(754_400)));
        let text = fs::read_to_string(&trips[1].path).unwrap();
        assert_eq!(trips[1].size, text.len() as u64);
        let lines: Vec<&str> = text.split("\r\n").collect();
        assert_eq!(
            lines[0],
            "timestamp,elapsed_s,Engine speed (rpm),Battery voltage (V)"
        );
        assert!(lines[2].ends_with(",754.4,780,"), "{}", lines[2]);

        store.delete(&trips[0]).unwrap();
        assert_eq!(names(&store.list()), ["trip_2026-12-17_14-03-22.csv"]);
    }

    #[test]
    fn a_trip_without_rows_is_not_kept() {
        let store = TripStore::of_user();
        let recorder = store.record(&COLUMNS, Local::now()).unwrap();
        assert!(recorder.path().is_file());
        drop(recorder);
        assert_eq!(store.list(), []);
    }

    #[test]
    fn a_damaged_end_is_no_row() {
        let store = TripStore::of_user();
        for end in ["2026-12-17T14:04:28Z,6", &("\0".repeat(50) + "\r\n")] {
            write(
                &store,
                "trip_2026-12-17_14-03-22.csv",
                &format!("{TRIP}{end}"),
            );
            let trip = &store.list()[0];
            assert_eq!((trip.rows, trip.duration.unwrap().as_secs()), (2, 65));
        }
    }

    #[test]
    fn other_files_do_no_harm() {
        let store = TripStore::of_user();
        write(&store, "trip_2026-12-17_14-03-22.csv", "a,b\r\n1,2\r\n");
        write(&store, "trip_2026-99-17_14-03-22.csv", "");
        write(&store, "To work.csv", TRIP);
        write(&store, "notes.txt", "");
        fs::create_dir(store.folder().join("folder.csv")).unwrap();

        let trips = store.list();
        assert_eq!(
            names(&trips),
            [
                "trip_2026-99-17_14-03-22.csv",
                "trip_2026-12-17_14-03-22.csv",
                "To work.csv"
            ]
        );
        assert_eq!(trips[0].started_at, None);
        let day = NaiveDate::from_ymd_opt(2026, 12, 17).unwrap();
        assert_eq!(trips[1].started_at, day.and_hms_opt(14, 3, 22));
        assert_eq!((trips[1].rows, trips[1].duration), (0, None));
        assert_eq!((trips[2].title().as_str(), trips[2].rows), ("To work", 2));
    }

    #[test]
    fn a_trip_saved_on_itself_survives() {
        let store = TripStore::of_user();
        let trip = write(&store, "trip_2026-12-17_14-03-22.csv", TRIP);
        save_copy(&trip, &trip).unwrap();
        assert_eq!(fs::read_to_string(&trip).unwrap(), TRIP);
        let copy = store.folder().join("copy.csv");
        fs::write(&copy, "x".repeat(1000)).unwrap();
        save_copy(&trip, &copy).unwrap();
        assert_eq!(fs::read_to_string(&copy).unwrap(), TRIP);
        assert!(save_copy(&store.folder().join("gone.csv"), &copy).is_err());
    }
}
