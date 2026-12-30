//! Two directories of one session. A ride whose files break is written once
//! more, into a directory of its own, and the first one is removed after
//! that, unless it holds more. A crash in between leaves both.

use std::fs::{self, File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};

use takeapull_core::session::Session;

use crate::read::{read_rr, read_session_json, stream_lines};
use crate::sink::write_rr;
use crate::{EVENTS_FILE, LOCK_FILE, STREAM_FILE, Store};

impl Store {
    /// Removes `part`, a session that could not be recorded to its end, once
    /// it is in `whole`. The beat-to-beat intervals go over first if `part`
    /// has more of them: nobody but its recorder may have them. It stays if
    /// that may still write into it, or if there is more in it all the same.
    pub fn remove_part(&self, part: &Path, whole: &Path) -> io::Result<()> {
        let lock = File::open(part.join(LOCK_FILE));
        if lock.is_ok_and(|own| matches!(own.try_lock(), Err(TryLockError::WouldBlock))) {
            return Ok(());
        }
        let rr = read_rr(part)?;
        if rr.len() > read_rr(whole)?.len() {
            write_rr(whole, &rr)?;
        }
        for file in [STREAM_FILE, EVENTS_FILE] {
            if lines(&part.join(file))? > lines(&whole.join(file))? {
                return Ok(());
            }
        }
        self.remove_session(part)
    }
}

fn lines(path: &Path) -> io::Result<usize> {
    match fs::read(path) {
        Ok(bytes) => Ok(bytes.iter().filter(|own| **own == b'\n').count()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(0),
        Err(e) => Err(e),
    }
}

/// Leaves out of `dirs`, which are sorted, every directory whose session is
/// in another one with more rows. Files are opened only where two names say
/// that it can be so.
pub(crate) fn without_twins(dirs: Vec<PathBuf>) -> Vec<PathBuf> {
    let groups = dirs.chunk_by(|a, b| stem(a) == stem(b));
    groups.flat_map(longest).collect()
}

/// The name of a directory without the number that tells it from others with
/// the same name: see [`make_dir`](crate::sink::make_dir).
fn stem(dir: &Path) -> Option<&str> {
    let name = dir.file_name()?.to_str()?;
    let is_number = |own: &str| own.len() <= 2 && own.bytes().all(|b| b.is_ascii_digit());
    match name.rsplit_once('-') {
        Some((stem, number)) if is_number(number) => Some(stem),
        _ => Some(name),
    }
}

/// Rows, whether it was ended, and messages with beat-to-beat intervals.
type Length = (usize, bool, usize);

/// One directory for every session among those with the same name. One that
/// cannot be read is nobody's twin.
fn longest(dirs: &[PathBuf]) -> Vec<PathBuf> {
    if let [_] = dirs {
        return dirs.to_vec();
    }
    let mut kept: Vec<(Option<String>, Length, &PathBuf)> = Vec::new();
    for dir in dirs {
        let session = read_session_json(dir).ok();
        let rows = fs::read(dir.join(STREAM_FILE)).map(|own| stream_lines(&own).items.len());
        let is_finished = session.as_ref().is_some_and(Session::is_finished);
        let rr = read_rr(dir).map(|own| own.len());
        let length = (
            rows.unwrap_or_default(),
            is_finished,
            rr.unwrap_or_default(),
        );
        let id = session.map(|own| own.session_id);
        match kept.iter_mut().find(|own| id.is_some() && own.0 == id) {
            Some(twin) if length >= twin.1 => *twin = (id, length, dir),
            Some(_) => {}
            None => kept.push((id, length, dir)),
        }
    }
    kept.into_iter().map(|own| own.2.clone()).collect()
}
