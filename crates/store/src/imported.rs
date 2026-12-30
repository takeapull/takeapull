//! The rider's own workouts: a file on its way into the library, and out of
//! it again.
//!
//! The file is copied as it is, so the workout stays when the original goes.
//! What it holds was written by somebody else: its name is only ever shown,
//! on one line and without letters that cannot be seen, and no session
//! records it.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use takeapull_core::workout::{Origin, Workout};
use takeapull_formats::{ImportError, read_aside, read_file, read_workout};

use crate::library::{Library, LibraryWorkout, Shelf, open_library, recognise};
use crate::{Store, sync_dir, write_atomic};

/// No name on a screen is longer, and a file may have one of any length.
const LONGEST_NAME: usize = 120;

/// A file that could not be added to the library.
#[derive(Debug, thiserror::Error)]
pub enum AddError {
    #[error(transparent)]
    Import(#[from] ImportError),
    #[error("{path}: already in the library as {key}", path = .path.display())]
    Duplicate { path: PathBuf, key: String },
    #[error("cannot copy {path} into the library: {source}", path = .path.display())]
    Io { path: PathBuf, source: io::Error },
}

/// Reads a workout file from anywhere, [`recognise`]d and with a name that
/// can be shown: the way to load a file that is not in the library.
pub fn load_workout(path: &Path) -> Result<Workout, ImportError> {
    let mut workout = read_workout(path)?;
    workout.name = workout.name.as_deref().and_then(plain);
    Ok(recognise(workout))
}

/// A file from anywhere as the library would list it, without a copy: it is
/// there as long as the app runs.
pub fn own_workout(path: &Path) -> Result<LibraryWorkout, ImportError> {
    Ok(imported(key_of(path), load_workout(path)?, path.to_owned()))
}

/// A name from a file on one line, without what cannot be seen or turns a
/// line around. `None` if nothing is left.
fn plain(name: &str) -> Option<String> {
    let hidden = |c: char| {
        matches!(
            c,
            '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}'
        ) || matches!(c, '\u{2060}'..='\u{206f}' | '\u{feff}')
    };
    let letters = name.chars().filter(|c| !hidden(*c));
    let letters = letters.map(|c| if c.is_control() { ' ' } else { c });
    let letters: String = letters.take(4 * LONGEST_NAME).collect();
    let words: Vec<_> = letters.split_whitespace().collect();
    let name: String = words.join(" ").chars().take(LONGEST_NAME).collect();
    (!name.is_empty()).then_some(name)
}

impl Library {
    /// Puts a workout where it stands after the next start, under a key that
    /// nothing else has, and returns it as it is there.
    pub fn add(&mut self, mut own: LibraryWorkout) -> &LibraryWorkout {
        own.key = self.free_key(&own.key);
        let is_built_in = |w: &&LibraryWorkout| w.shelf == Shelf::Generated;
        let built_in = self.workouts.iter().take_while(is_built_in).count();
        let place = self.workouts[built_in..].partition_point(|w| w.key < own.key);
        self.workouts.insert(built_in + place, own);
        &self.workouts[built_in + place]
    }

    /// Takes a workout out of the list. Its file stays.
    pub fn remove(&mut self, key: &str) -> Option<LibraryWorkout> {
        let place = self.workouts.iter().position(|w| w.key == key)?;
        Some(self.workouts.remove(place))
    }

    /// This key, or with `-2`, `-3` and so on when it is taken.
    fn free_key(&self, stem: &str) -> String {
        let stem = if stem.is_empty() { "workout" } else { stem };
        let numbered = (2u32..).map(|n| format!("{stem}-{n}"));
        let mut keys = std::iter::once(stem.to_owned()).chain(numbered);
        keys.find(|key| !self.has_key(key)).unwrap_or_default()
    }
}

impl Store {
    /// Copies a workout file into the library, unchanged, and returns it
    /// as the library now holds it. A workout already in the library, by
    /// its workout id, is refused. The copy is named after the file, with
    /// `-2`, `-3` and so on when the name is taken.
    pub fn import_workout(&self, path: &Path) -> Result<LibraryWorkout, AddError> {
        let library = self.library();
        let mut library = library.map_err(|source| AddError::Io {
            path: path.to_owned(),
            source,
        })?;
        self.import_into(&mut library, path)
    }

    /// The same for a library that has been read already. The workout is in
    /// it from then on.
    pub fn import_into(
        &self,
        library: &mut Library,
        path: &Path,
    ) -> Result<LibraryWorkout, AddError> {
        let workout = read_workout(path)?;
        let io_error = |source| AddError::Io {
            path: path.to_owned(),
            source,
        };
        if let Some(existing) = library.by_id(&workout.id()) {
            return Err(AddError::Duplicate {
                path: path.to_owned(),
                key: existing.key.clone(),
            });
        }
        let bytes = read_file(path)?;
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        let key = library.free_key(&key_of(path));
        let dir = self.workouts_dir();
        fs::create_dir_all(&dir).map_err(io_error)?;
        let copy = dir.join(format!("{key}.{ext}"));
        write_atomic(&copy, &bytes).map_err(io_error)?;
        Ok(library.add(own_workout(&copy)?).clone())
    }

    /// Takes the file of an imported workout away and returns what was in
    /// it, for [`Store::put_back_workout`]. `None` if it is gone already, or
    /// is not in the workouts folder: such a one is not ours, and stays.
    pub fn remove_workout(&self, own: &LibraryWorkout) -> io::Result<Option<Vec<u8>>> {
        let Shelf::Imported(file) = &own.shelf else {
            return Ok(None);
        };
        let dir = self.workouts_dir();
        if file.parent() != Some(&dir) {
            return Ok(None);
        }
        let bytes = match read_file(file) {
            Err(ImportError::Io { source, .. }) => match source.kind() {
                io::ErrorKind::NotFound => return Ok(None),
                _ => return Err(source),
            },
            bytes => bytes.map_err(io::Error::other)?,
        };
        fs::remove_file(file)?;
        sync_dir(&dir);
        Ok(Some(bytes))
    }

    /// Writes the file of a removed workout again, where it was.
    pub fn put_back_workout(&self, own: &LibraryWorkout, bytes: &[u8]) -> io::Result<()> {
        let Shelf::Imported(file) = &own.shelf else {
            return Err(io::Error::other("this workout has no file"));
        };
        fs::create_dir_all(self.workouts_dir())?;
        write_atomic(file, bytes)
    }
}

/// An imported file as the library lists it. One that holds an
/// open-library workout has that workout's shape and structure.
pub(crate) fn imported(key: String, workout: Workout, path: PathBuf) -> LibraryWorkout {
    let known = (workout.origin == Origin::OpenLibrary)
        .then(|| open_library().iter().find(|w| w.workout == workout))
        .flatten();
    LibraryWorkout {
        key,
        shape: known.and_then(|w| w.shape),
        structure: known.and_then(|w| w.structure.clone()),
        benchmark: known.is_some_and(|w| w.benchmark),
        workout,
        aside: read_aside(&path),
        shelf: Shelf::Imported(path),
    }
}

pub(crate) fn key_of(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().trim().to_owned())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_one_line_that_can_be_read() {
        for (name, shown) in [
            ("Tuesday Hills", Some("Tuesday Hills")),
            (" Tuesday\n\t Hills\r\n", Some("Tuesday Hills")),
            ("\u{1b}[31mRed\u{7}", Some("[31mRed")),
            ("Hills \u{202e}sllih\u{202c}", Some("Hills sllih")),
            ("\u{200b}\u{feff}\u{0}", None),
            (
                "Colline d\u{2019}\u{e9}t\u{e9} \u{5c71}",
                Some("Colline d\u{2019}\u{e9}t\u{e9} \u{5c71}"),
            ),
        ] {
            assert_eq!(plain(name).as_deref(), shown, "{name:?}");
        }
        assert_eq!(plain(&"a".repeat(1_000_000)).unwrap().len(), LONGEST_NAME);
    }

    #[test]
    fn a_key_is_free_or_gets_a_number() {
        let mut library = Library::default();
        for key in ["Hills", "Hills-2", "Hills-3"] {
            assert_eq!(library.add(own_workout_named("Hills")).key, key);
        }
        library.add(own_workout_named(""));
        library.add(own_workout_named("Dales"));
        let keys: Vec<_> = library.workouts.iter().map(|w| w.key.as_str()).collect();
        assert_eq!(keys, ["Dales", "Hills", "Hills-2", "Hills-3", "workout"]);
        assert_eq!(library.remove("Hills-2").unwrap().key, "Hills-2");
        assert!(library.remove("Hills-2").is_none() && library.workouts.len() == 4);
    }

    fn own_workout_named(key: &str) -> LibraryWorkout {
        let workout = Workout::new(Origin::ImportedZwo);
        imported(key.to_owned(), workout, PathBuf::from("somewhere.zwo"))
    }
}
