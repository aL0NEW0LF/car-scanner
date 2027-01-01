//! A port whose calls block, read and written without blocking: a thread reads it, another one
//! writes.

use std::io::{self, ErrorKind, Read, Write};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use crate::handover::{End, Handover, MAX_WAITING, Shared};

/// Some drivers return at once when there is nothing to read, instead of waiting. A pause keeps the
/// thread from spinning then.
const PAUSE: Duration = Duration::from_millis(5);

/// `port` has to return after a while when it has nothing to read or can't write, with
/// `TimedOut` or `WouldBlock`. If it can't write anything for `write_limit`, the link is lost.
///
/// Callers have to name `P`. With Bluetooth LE on macOS, the compiler can't find it out: a crate that
/// is there then implements `Read` for references too.
pub(super) fn start_threads<P>(port: P, write_limit: Duration) -> io::Result<Handover>
where
    P: Send + Sync + 'static,
    for<'a> &'a P: Read + Write,
{
    let port = Arc::new(port);
    // Dropped if a thread can't be started, which ends the other one.
    let link = Handover::default();
    let (reading, shared) = (Arc::clone(&port), link.shared());
    thread::Builder::new()
        .name("obdii-serial-read".into())
        .spawn(move || shared.end(read_all(&*reading, &shared)))?;
    let shared = link.shared();
    thread::Builder::new()
        .name("obdii-serial-write".into())
        .spawn(move || shared.end(write_all(&*port, &shared, write_limit)))?;
    Ok(link)
}

fn read_all(mut port: impl Read, shared: &Shared) -> End {
    let mut buffer = [0; 1024];
    loop {
        if shared
            .wait_until(|state| state.received.len() < MAX_WAITING)
            .is_none()
        {
            return End::Closed;
        }
        match port.read(&mut buffer) {
            Ok(0) => return End::Closed,
            Ok(count) => shared.update(|state| {
                state.received.extend(&buffer[..count]);
                [state.reader.take(), None]
            }),
            Err(e) if is_wait_over(&e) => thread::sleep(PAUSE),
            Err(e) => return e.into(),
        }
    }
}

fn write_all(mut port: impl Write, shared: &Shared, limit: Duration) -> End {
    let mut last_progress = None;
    loop {
        let Some(state) = shared.wait_until(|state| !state.outgoing.is_empty()) else {
            return End::Closed;
        };
        let bytes = state.outgoing.clone();
        drop(state);
        let since = *last_progress.get_or_insert_with(Instant::now);
        match port.write(&bytes) {
            Ok(0) => return End::Closed,
            Ok(count) => {
                last_progress = None;
                shared.update(|state| {
                    state.outgoing.drain(..count);
                    let done = state.outgoing.is_empty();
                    [None, state.writer.take_if(|_| done)]
                });
            }
            Err(e) if is_wait_over(&e) && since.elapsed() < limit => thread::sleep(PAUSE),
            Err(e) => return e.into(),
        }
    }
}

/// Nothing happened for as long as one call waits.
fn is_wait_over(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        ErrorKind::TimedOut | ErrorKind::WouldBlock | ErrorKind::Interrupted
    )
}
