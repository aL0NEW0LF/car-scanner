//! Recorded trips: what is recorded now, what was recorded before, and what to say about it. The
//! scanner does the recording, see `scanner/recording.rs`.

mod csv;
mod reader;
mod recorder;
mod series;
mod store;

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui_kit::{ActivityGuard, Result, Task};

use crate::codes::Notice;
use crate::live::LiveValue;
use crate::silence::Silence;
use crate::words::Text;
use crate::{t, tn};
pub use reader::{TripDetails, TripValue, read};
pub use recorder::TripRecorder;
pub use series::TripSample;
pub use store::{TripStore, TripSummary, save_copy};

/// How long the car may be silent before a trip ends by itself. Most cars keep the OBD port powered
/// after parking, so a forgotten trip would go on until a battery is empty. Long enough for what
/// isn't the end of a trip: a start-stop system, a stall at traffic lights, cranking.
pub const SILENCE_LIMIT: Duration = Duration::from_mins(5);

pub struct Trips {
    pub store: Arc<TripStore>,
    /// The latest first. `None` until they have been listed.
    pub list: Option<Vec<TripSummary>>,
    pub recording: Option<Recording>,
    pub notice: Option<Notice>,
    /// Creating the file of a new trip.
    pub starting: Option<Task<()>>,
    /// Only the latest request counts: an older one may still list a trip deleted since.
    pub listing: Option<Task<()>>,
}

impl Trips {
    pub fn new() -> Self {
        Self {
            store: Arc::new(TripStore::of_user()),
            list: None,
            recording: None,
            notice: None,
            starting: None,
            listing: None,
        }
    }

    /// Those that are finished.
    pub fn finished(&self) -> impl Iterator<Item = &TripSummary> {
        let current = self.recording.as_ref().map(|recording| &recording.path);
        let trips = self.list.iter().flatten();
        trips.filter(move |trip| Some(&trip.path) != current)
    }
}

/// The trip that is being recorded.
pub struct Recording {
    pub recorder: Arc<Mutex<TripRecorder>>,
    pub path: PathBuf,
    /// The values that were shown when it started.
    pub columns: Vec<LiveValue>,
    pub started_at: Instant,
    pub rows: usize,
    pub silence: Silence,
    /// Keeps the computer from falling asleep. The screen may turn off.
    pub _awake: Task<Result<ActivityGuard>>,
}

/// Why a trip ended by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ended {
    CarSilent,
    ConnectionNotRestored,
    OtherCar,
}

impl Ended {
    fn text(self) -> Text {
        match self {
            Self::CarSilent => t!(
                "The car hasn't answered for {minutes} minutes (engine off?), so the recording ended.",
                minutes = SILENCE_LIMIT.as_secs() / 60
            ),
            Self::ConnectionNotRestored => {
                t!("The connection to the adapter was lost and couldn't be restored.")
            }
            Self::OtherCar => t!("The adapter is now in another car, so the recording ended."),
        }
    }
}

/// What to say once a trip has ended: nothing if the user ended it (`why` is `None`) and it has rows.
pub fn ended(why: Option<Ended>, rows: usize) -> Option<Notice> {
    match (why, rows) {
        (None, 0) => Some(Notice::bad(
            t!("No trip was saved"),
            t!("The car didn't give any value while the app was recording."),
        )),
        (None, _) => None,
        (Some(why), _) => Some(Notice::bad(
            t!("The recording ended"),
            why.text().then(saved(rows)),
        )),
    }
}

pub fn not_started(error: &io::Error) -> Notice {
    Notice::bad(t!("The recording couldn't start"), sentence(error))
}

pub fn write_failed(error: &io::Error, rows: usize) -> Notice {
    let text = sentence(error).then(saved(rows));
    Notice::bad(t!("The recording stopped"), text)
}

pub fn not_readable(error: &io::Error) -> Notice {
    let text = match error.kind() {
        io::ErrorKind::InvalidData => t!("This file isn't a trip."),
        _ => sentence(error),
    };
    Notice::bad(t!("The trip can't be shown"), text)
}

pub fn exported(to: &Path) -> Notice {
    Notice::good(t!("Trip saved"), Text::raw(to.display().to_string()))
}

pub fn not_exported(error: &io::Error) -> Notice {
    Notice::bad(t!("The trip couldn't be saved"), sentence(error))
}

pub fn not_deleted(error: &io::Error) -> Notice {
    Notice::bad(t!("The trip couldn't be deleted"), sentence(error))
}

fn saved(rows: usize) -> Text {
    match rows {
        0 => t!("Nothing was saved: there was no value from the car."),
        rows => tn!(rows, "{count} row was saved.", "{count} rows were saved."),
    }
}

/// "1 row", "83 rows".
pub fn count(rows: usize) -> Text {
    tn!(rows, "{count} row", "{count} rows")
}

fn sentence(error: &io::Error) -> Text {
    // A program such as Excel keeps others from a file that it has open.
    let in_use = cfg!(windows) && matches!(error.raw_os_error(), Some(32 | 33));
    match error.kind() {
        _ if in_use => t!("Another program has the file open. Close it there and try again."),
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => {
            t!("There is no space left on the disk.")
        }
        io::ErrorKind::PermissionDenied => {
            t!("The system doesn't allow it in that folder, or the file is read-only.")
        }
        io::ErrorKind::NotFound => t!("The file or its folder isn't there any more."),
        _ => t!("The system says: {error}", error = error.to_string()),
    }
}

/// "0:42", "1:02:03".
pub fn clock(time: Duration) -> String {
    let seconds = time.as_secs();
    let (hours, minutes, seconds) = (seconds / 3600, seconds % 3600 / 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// In units of 1000 bytes. Never "0 kB" for a file that isn't empty.
pub fn file_size(bytes: u64) -> Text {
    if bytes < 1_000_000 {
        t!("{size} kB", size = bytes.div_ceil(1000))
    } else {
        t!("{size} MB", size = format!("{:.1}", bytes as f64 / 1e6))
    }
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::time::Duration;

    use super::{Ended, clock, count, ended, file_size, not_readable, sentence};

    #[test]
    fn sizes_and_times() {
        assert_eq!(clock(Duration::from_millis(42_900)), "0:42");
        assert_eq!(clock(Duration::from_secs(754)), "12:34");
        assert_eq!(clock(Duration::from_secs(3723)), "1:02:03");
        let sizes = [0, 1, 1000, 1001, 999_999, 1_234_567].map(file_size);
        assert_eq!(sizes, ["0 kB", "1 kB", "1 kB", "2 kB", "1000 kB", "1.2 MB"]);
        assert_eq!([count(1), count(2)], ["1 row", "2 rows"]);
    }

    #[test]
    fn says_what_became_of_a_trip() {
        let text = |why, rows| ended(why, rows).map(|notice| notice.text);
        assert_eq!(text(None, 3), None);
        assert!(text(None, 0).unwrap().contains("didn't give any value"));
        assert_eq!(
            text(Some(Ended::CarSilent), 1).unwrap(),
            "The car hasn't answered for 5 minutes (engine off?), so the recording ended. 1 row was saved."
        );
        let text = text(Some(Ended::OtherCar), 0).unwrap();
        assert!(text.ends_with("Nothing was saved: there was no value from the car."));
    }

    #[test]
    fn says_what_is_wrong_with_a_file() {
        let full = io::Error::from(io::ErrorKind::StorageFull);
        assert_eq!(sentence(&full), "There is no space left on the disk.");
        let other = io::Error::from(io::ErrorKind::InvalidData);
        assert_eq!(not_readable(&other).text, "This file isn't a trip.");
        #[cfg(windows)]
        assert!(sentence(&io::Error::from_raw_os_error(32)).contains("Close it there"));
    }
}
