//! The workout library: the open library, built into the app, and the
//! rider's own imported files.
//!
//! The open library is the generated `.zwo` files of `workouts/library`,
//! compiled in. Their origin is `open_library`, so a session records their
//! name. An imported file is copied as it is into `workouts/` in the
//! data directory and keeps the origin of its format, `imported_zwo`,
//! `imported_erg` or `imported_mrc`; a session never records its name.
//!
//! What a workout is, is its `workout_id`, not the file it came from. A
//! file that asks of the trainer exactly what an open-library workout asks
//! is that workout: every way a workout is loaded here goes through
//! [`recognise`], so it is ridden and recorded as the open-library one
//! whether the rider typed its name or the path of a copy.
//!
//! Each workout has a key, the name of its file without the extension,
//! which is unique in the library and is what the rider types to pick it.
//! The key of an open-library workout is
//! `<zone>-<shape>-<minutes>-<structure>`, such as `th-delta-60-4x6`, and
//! is where its [`Shape`] is read from.

use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::OnceLock;

use chrono::NaiveDate;
use takeapull_core::workout::{Category, Level, Origin, Shape, Workout, WorkoutId};
use takeapull_formats::{Aside, ImportError, WorkoutFormat, parse_workout, zwo};

use crate::history::is_ride;
use crate::imported::{imported, key_of, load_workout};
use crate::{Store, read_session_json};

/// The folder of imported workouts under the data directory.
pub const WORKOUTS_DIR: &str = "workouts";

// The open library, `LIBRARY`: key and `.zwo` text of every file in
// `workouts/library`, listed by the build script.
include!(concat!(env!("OUT_DIR"), "/library_files.rs"));

/// Where a library workout is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shelf {
    /// Built into the app: a generated workout of the open library.
    Generated,
    /// Imported by the rider, in this file of the data directory.
    Imported(PathBuf),
}

/// A workout in the library.
#[derive(Debug, Clone, PartialEq)]
pub struct LibraryWorkout {
    /// What the rider types to pick it: its file name without extension.
    pub key: String,
    pub workout: Workout,
    pub shelf: Shelf,
    /// What the work looks like. Known for the open library only.
    pub shape: Option<Shape>,
    /// The main set in short, such as `4 × 6`. Known for the open library
    /// only.
    pub structure: Option<String>,
    /// A benchmark of the open library: plain, steady to pace, meant to be
    /// repeated at the same power. One per zone from endurance to
    /// anaerobic.
    pub benchmark: bool,
    /// What the file of an imported workout holds beside its steps.
    pub aside: Aside,
}

impl LibraryWorkout {
    /// The name to show: the workout's own, else the key.
    pub fn name(&self) -> &str {
        self.workout.name.as_deref().unwrap_or(&self.key)
    }

    /// The level at the rider's FTP; see [`Workout::level`].
    pub fn level(&self, ftp_w: Option<u32>) -> Option<Level> {
        self.workout.level(ftp_w)
    }

    /// The title on the command line: zone code, level with one decimal and
    /// shape, such as `TH 5.0 DELTA`, from what is known of the three. The
    /// name when the workout has no zone code. A screen shows
    /// [`LibraryWorkout::shown_name`].
    pub fn title(&self, ftp_w: Option<u32>) -> String {
        let Some(code) = self.workout.category.and_then(Category::code) else {
            return self.name().to_owned();
        };
        let mut title = code.to_owned();
        if let Some(level) = self.level(ftp_w) {
            title.push_str(&format!(" {:.1}", level.value));
        }
        if let Some(shape) = self.shape {
            title.push(' ');
            title.push_str(shape.label());
        }
        title
    }
}

/// The parts of a generated workout's key: zone, shape, minutes and the
/// structure in the key's spelling, such as `4x6`. `None` for a key that
/// does not have the form `<zone>-<shape>-<minutes>-<structure>`.
pub fn parse_key(key: &str) -> Option<(Category, Shape, u32, &str)> {
    let mut parts = key.splitn(4, '-');
    let category = Category::from_code(parts.next()?)?;
    let shape = parts.next()?.parse().ok()?;
    let minutes = parts.next()?.parse().ok()?;
    let structure = parts.next().filter(|s| !s.is_empty())?;
    Some((category, shape, minutes, structure))
}

/// The structure of a generated workout as a key spells it: lower case,
/// `x` for ` × `, and one `-` for every run of other characters but
/// letters and digits. `4 × 6` is `4x6`, `20 + 3 × 5` is `20-3x5`.
pub fn structure_slug(structure: &str) -> String {
    normalise(&structure.replace(" × ", "x"))
}

/// The structure in a generated workout's name: what follows the shape,
/// as in `Threshold Delta 4 × 6`.
fn structure_in_name(name: &str, shape: Shape) -> Option<String> {
    let word = shape.as_str();
    let word = format!(" {}{} ", word[..1].to_ascii_uppercase(), &word[1..]);
    name.split_once(&word)
        .map(|(_, rest)| rest.trim().to_owned())
}

/// The open library, parsed once, in order of key.
pub(crate) fn open_library() -> &'static [LibraryWorkout] {
    static OPEN: OnceLock<Vec<LibraryWorkout>> = OnceLock::new();
    OPEN.get_or_init(|| {
        let parse = |key: &str, text: &str| {
            // The tests check that every file parses.
            let mut workout = parse_workout(text, WorkoutFormat::Zwo)
                .unwrap_or_else(|e| panic!("open-library workout {key}: {e}"));
            workout.origin = Origin::OpenLibrary;
            workout
        };
        LIBRARY
            .iter()
            .map(|&(key, text)| {
                let workout = parse(key, text);
                let shape = parse_key(key).map(|(_, shape, _, _)| shape);
                let structure = shape
                    .zip(workout.name.as_deref())
                    .and_then(|(shape, name)| structure_in_name(name, shape));
                let benchmark =
                    zwo::tags(text).is_ok_and(|tags| tags.iter().any(|t| t == zwo::BENCHMARK_TAG));
                LibraryWorkout {
                    key: key.to_owned(),
                    workout,
                    shelf: Shelf::Generated,
                    shape,
                    structure,
                    benchmark,
                    aside: Aside::default(),
                }
            })
            .collect()
    })
}

/// The whole open library, with origin `open_library`.
pub fn open_library_workouts() -> Vec<LibraryWorkout> {
    open_library().to_vec()
}

/// `workout` as it is ridden and recorded. A workout with the
/// `workout_id` of an open-library workout is that workout, whatever file
/// it was read from: the library's is returned in its place, with origin
/// `open_library` and the library's name, description and category. What
/// the file called it is dropped, because a session records the name of an
/// open-library workout and a file's own name is free text. Any other
/// workout comes back unchanged.
pub fn recognise(workout: Workout) -> Workout {
    let id = workout.id();
    match open_library().iter().find(|w| w.workout.id() == id) {
        Some(known) => known.workout.clone(),
        None => workout,
    }
}

/// The open library and the imported workouts.
#[derive(Debug, Default)]
pub struct Library {
    /// The open library, then the imported workouts, each in order of
    /// key.
    pub workouts: Vec<LibraryWorkout>,
    /// Files in the workouts folder that could not be read.
    pub failed: Vec<ImportError>,
}

/// A name that picks no workout, or more than one.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LookupError {
    #[error("no workout called {0:?} in the library; `takeapull workout list` shows them")]
    NotFound(String),
    #[error("{query:?} could be any of: {}", candidates.join(", "))]
    Ambiguous {
        query: String,
        candidates: Vec<String>,
    },
}

impl Library {
    /// The workout a rider means by `query`: its key or its name, in any
    /// case, with any punctuation, and `x` for `×`; else the one workout
    /// whose key or name contains it.
    pub fn find(&self, query: &str) -> Result<&LibraryWorkout, LookupError> {
        let needle = normalise(query);
        if needle.is_empty() {
            return Err(LookupError::NotFound(query.to_owned()));
        }
        let names = |w: &LibraryWorkout| [normalise(&w.key), normalise(w.name())];
        let exact: Vec<&LibraryWorkout> = self
            .workouts
            .iter()
            .filter(|w| names(w).contains(&needle))
            .collect();
        let found = if exact.is_empty() {
            self.workouts
                .iter()
                .filter(|w| names(w).iter().any(|n| n.contains(&needle)))
                .collect()
        } else {
            exact
        };
        match found.as_slice() {
            [] => Err(LookupError::NotFound(query.to_owned())),
            [one] => Ok(one),
            // Copies of one workout are one answer: the first, which is
            // the open-library one when there is one.
            [first, rest @ ..] if rest.iter().all(|w| w.workout.id() == first.workout.id()) => {
                Ok(first)
            }
            many => Err(LookupError::Ambiguous {
                query: query.to_owned(),
                candidates: many.iter().map(|w| w.key.clone()).collect(),
            }),
        }
    }

    /// The first workout with this id.
    pub fn by_id(&self, id: &WorkoutId) -> Option<&LibraryWorkout> {
        self.workouts.iter().find(|w| w.workout.id() == *id)
    }

    pub(crate) fn has_key(&self, key: &str) -> bool {
        self.workouts
            .iter()
            .any(|w| w.key.eq_ignore_ascii_case(key))
    }
}

/// Lower case, `x` for `×`, and one `-` for every run of other characters.
fn normalise(text: &str) -> String {
    let mut out = String::new();
    let mut gap = false;
    for c in text.chars().flat_map(char::to_lowercase) {
        let c = if c == '×' { 'x' } else { c };
        if c.is_alphanumeric() {
            if gap && !out.is_empty() {
                out.push('-');
            }
            gap = false;
            out.push(c);
        } else {
            gap = true;
        }
    }
    out
}

impl Store {
    pub fn workouts_dir(&self) -> PathBuf {
        self.root().join(WORKOUTS_DIR)
    }

    /// The open library and every workout file in the workouts folder.
    /// A file that cannot be read is listed in [`Library::failed`] and does
    /// not stop the others. A file that holds an open-library workout,
    /// which [`Store::import_workout`] refuses but a rider can copy in by
    /// hand, is listed under its own key as that workout, with its shape.
    pub fn library(&self) -> io::Result<Library> {
        let mut library = Library {
            workouts: open_library_workouts(),
            failed: Vec::new(),
        };
        let mut files = Vec::new();
        match fs::read_dir(self.workouts_dir()) {
            Ok(entries) => {
                for entry in entries {
                    let path = entry?.path();
                    if path.is_file() && WorkoutFormat::from_path(&path).is_some() {
                        files.push(path);
                    }
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        files.sort_by_cached_key(|path| (key_of(path), path.clone()));
        for path in files {
            match load_workout(&path) {
                Ok(workout) => library
                    .workouts
                    .push(imported(key_of(&path), workout, path)),
                Err(e) => library.failed.push(e),
            }
        }
        Ok(library)
    }

    /// The workout of the last ride that had one the library knows, and the
    /// day of that ride if it says one.
    /// Free rides, workouts that are gone and sessions that cannot be read,
    /// are not over or have less than [`KEPT_FROM_S`] seconds of riding are
    /// passed over.
    ///
    /// [`KEPT_FROM_S`]: crate::KEPT_FROM_S
    pub fn last_workout(&self) -> io::Result<Option<(Workout, Option<NaiveDate>)>> {
        let library = self.library()?;
        let dirs = self.session_dirs()?;
        let known = dirs.iter().rev().find_map(|dir| {
            let session = read_session_json(dir).ok().filter(is_ride)?;
            let day = session.date.and_then(|day| day.parse().ok());
            let own = library.by_id(&session.workout_id?)?;
            Some((own.workout.clone(), day))
        });
        Ok(known)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_and_structures() {
        assert_eq!(
            parse_key("th-delta-60-4x6"),
            Some((Category::Threshold, Shape::Delta, 60, "4x6"))
        );
        assert_eq!(
            parse_key("EN-hold-60-45"),
            Some((Category::Endurance, Shape::Hold, 60, "45"))
        );
        assert_eq!(parse_key("threshold-2x20"), None);
        assert_eq!(parse_key("th-delta-60"), None);
        assert_eq!(parse_key("th-ladder-60-4x6"), None);
        assert_eq!(structure_slug("4 × 6"), "4x6");
        assert_eq!(structure_slug("20 + 3 × 5"), "20-3x5");
        assert_eq!(structure_slug("15-10-6"), "15-10-6");
        assert_eq!(
            structure_in_name("Threshold Delta 4 × 6", Shape::Delta).as_deref(),
            Some("4 × 6")
        );
        assert_eq!(structure_in_name("Sweet Spot 2 × 20", Shape::Pull), None);
    }

    #[test]
    fn normalised_names() {
        assert_eq!(normalise("Threshold 2 × 20"), "threshold-2-x-20");
        assert_eq!(normalise("threshold-2x20"), "threshold-2x20");
        assert_eq!(normalise("  VO2 Max 30/30 Sets "), "vo2-max-30-30-sets");
        assert_eq!(normalise("--"), "");
    }
}
