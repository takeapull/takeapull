//! The copies of rides that a rider can find: one FIT file a ride, in one
//! folder, under a name that says what it was.
//!
//! The session directory notes the name of its copy in `copy.json`. So it
//! is known whether there ever was one, and whether it is still there. A
//! recorder whose rider will want one says so there from the start, without
//! a name: an app that is gone before it could write the copy owes it, and
//! finds that at its next start. The ride itself is safe either way: a copy
//! is made from the session and never read back.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use takeapull_core::session::Session;

use crate::{Store, read_session_json, write_atomic};

/// The folder of the copies under the data directory.
pub const COPIES_DIR: &str = "Rides";
/// The note in a session directory.
pub const COPY_FILE: &str = "copy.json";
/// Among so many of the last sessions an owed copy is looked for: it is owed
/// by the last one before a start, and later only if it could not be written.
const LAST: usize = 10;

#[derive(Serialize, Deserialize)]
struct Note {
    /// The name of the file in [`COPIES_DIR`]; none as long as it is owed.
    file: Option<String>,
}

/// The copy of a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Copy {
    /// None was made, and nobody has said that there will be one.
    Never,
    /// None was made yet.
    Owed,
    There(PathBuf),
    /// Somebody moved it away or removed it.
    Gone(PathBuf),
}

impl Store {
    pub fn copies_dir(&self) -> PathBuf {
        self.root().join(COPIES_DIR)
    }

    /// Writes `bytes` as the copy of the session in `dir`. `name` is what
    /// the file is to be called, without `.fit`; when another ride has that
    /// name, ` 2`, ` 3` and so on comes after it. A second copy of the same
    /// session takes the place of the first.
    pub fn write_copy(&self, dir: &Path, name: &str, bytes: &[u8]) -> io::Result<PathBuf> {
        fs::create_dir_all(self.copies_dir())?;
        let own = match self.copy_of(dir) {
            Copy::There(own) | Copy::Gone(own) => Some(own),
            Copy::Never | Copy::Owed => None,
        };
        let name = file_name(name);
        let numbered = (2..).map(|n| format!("{name} {n}.fit"));
        let mut names = std::iter::once(format!("{name}.fit")).chain(numbered);
        let free = |file: &String| {
            let path = self.copies_dir().join(file);
            own.as_ref() == Some(&path) || !path.exists()
        };
        let file = names.find(free).ok_or(io::ErrorKind::AlreadyExists)?;
        let path = self.copies_dir().join(&file);
        write_atomic(&path, bytes)?;
        let note = serde_json::to_vec(&Note { file: Some(file) }).map_err(io::Error::other)?;
        write_atomic(&dir.join(COPY_FILE), &note)?;
        Ok(path)
    }

    /// Notes that the session in `dir` is to get a copy once it is over.
    pub fn owe_copy(&self, dir: &Path) -> io::Result<()> {
        let note = serde_json::to_vec(&Note { file: None }).map_err(io::Error::other)?;
        write_atomic(&dir.join(COPY_FILE), &note)
    }

    /// The last sessions that are over and still have no copy although they
    /// were to get one, the oldest first.
    pub fn owed_copies(&self) -> io::Result<Vec<(PathBuf, Session)>> {
        let mut last = self.session_dirs()?;
        last.drain(..last.len().saturating_sub(LAST));
        last.retain(|dir| self.copy_of(dir) == Copy::Owed);
        let read = |dir: PathBuf| Some((read_session_json(&dir).ok()?, dir));
        let all = last.into_iter().filter_map(read);
        let over = all.filter(|own| own.0.is_finished());
        Ok(over.map(|(session, dir)| (dir, session)).collect())
    }

    /// What has become of the copy of the session in `dir`.
    pub fn copy_of(&self, dir: &Path) -> Copy {
        let note = fs::read(dir.join(COPY_FILE)).ok();
        let note = note.and_then(|bytes| serde_json::from_slice::<Note>(&bytes).ok());
        let Some(note) = note else {
            return Copy::Never;
        };
        match note.file.map(|file| self.copies_dir().join(file)) {
            None => Copy::Owed,
            Some(path) if path.is_file() => Copy::There(path),
            Some(path) => Copy::Gone(path),
        }
    }
}

/// `name` without the signs that no file may have in its name on one of the
/// systems, and with `x` for ` × `: `2026-12-23 Threshold 3x9 min`.
pub fn file_name(name: &str) -> String {
    let sign = |own: char| r#"/\:*?"<>|"#.contains(own) || own.is_control();
    let name = name.replace(" \u{d7} ", "x");
    name.chars()
        .map(|own| if sign(own) { '-' } else { own })
        .collect()
}
