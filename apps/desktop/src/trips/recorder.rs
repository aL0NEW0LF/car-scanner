//! Writes a trip while it is recorded.

use std::fs::{self, File};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::{DateTime, FixedOffset};

use super::csv;
use crate::live::LiveValue;

/// A trip that is being recorded. Each row goes to the system at once: whatever ends the app, at most
/// the last one is lost. A trip without a row isn't kept.
pub struct TripRecorder {
    /// `None` once it is closed.
    file: Option<File>,
    path: PathBuf,
    rows: usize,
}

impl TripRecorder {
    /// `file` is the empty one at `path`.
    pub fn start(file: File, path: PathBuf, columns: &[LiveValue]) -> io::Result<Self> {
        let mut recorder = Self {
            file: Some(file),
            path,
            rows: 0,
        };
        recorder.write(&csv::header_line(columns))?;
        Ok(recorder)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn rows(&self) -> usize {
        self.rows
    }

    /// Returns how many rows there are now. Writes nothing once it is closed.
    pub fn write_row(
        &mut self,
        at: DateTime<FixedOffset>,
        elapsed: Duration,
        values: Vec<Option<String>>,
    ) -> io::Result<usize> {
        if self.file.is_some() {
            self.write(&csv::row_line(at, elapsed, values))?;
            self.rows += 1;
        }
        Ok(self.rows)
    }

    fn write(&mut self, line: &str) -> io::Result<()> {
        match &mut self.file {
            Some(file) => file.write_all(line.as_bytes()),
            None => Ok(()),
        }
    }

    pub fn close(&mut self) {
        if self.file.take().is_some() && self.rows == 0 {
            // If that fails, it is listed as an empty trip, which can be deleted.
            let _ = fs::remove_file(&self.path);
        }
    }
}

impl Drop for TripRecorder {
    fn drop(&mut self) {
        self.close();
    }
}
