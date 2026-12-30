//! File formats for Take a Pull: `.zwo`, `.erg` and `.mrc` workout import,
//! and FIT export.
//!
//! - [`zwo`]: Zwift workout files (XML), targets as a share of FTP.
//! - [`erg`]: `.erg` (watts) and `.mrc` (percent of FTP) course files.
//! - [`read_workout`] and [`parse_workout`]: pick the parser by format.
//! - [`Aside`]: what a workout file holds beside its steps.
//! - [`fit`]: FIT activity export of a recorded ride.
//!
//! Every importer returns a [`Workout`] that passed
//! [`Workout::validate`], with repeats expanded. Text events, which are
//! free text shown during a ride, are skipped and never stored.
//!
//! A file may come from anybody. One that is larger than [`LARGEST_FILE`], or
//! that makes a workout longer than [`LONGEST_S`] or of more than
//! [`MOST_STEPS`], is refused before any memory is taken for it. Names,
//! descriptions and errors hold no control characters.
//!
//! Where a format does not say what a step is for, its role is inferred:
//! `recovery` when its target stays below 55 % of FTP, the top of power
//! zone 1, and `work` otherwise, including every target in watts.

pub mod erg;
pub mod fit;
pub mod zwo;

mod aside;
mod error;

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use takeapull_core::text;
use takeapull_core::workout::{Origin, Step, StepRole, TargetKind, Workout};
use takeapull_core::zones::POWER_ZONE_BOUNDS_PCT;

pub use aside::{Aside, aside, read_aside};
pub use error::{Location, ParseError};

/// The largest file that is read, in bytes. Those of the open library have
/// about 3,000.
pub const LARGEST_FILE: u64 = 1024 * 1024;

/// The longest workout that is read: a day.
pub const LONGEST_S: u32 = 24 * 60 * 60;

/// The most steps, with every repeat counted. A course with a point for every
/// second of five hours has 18,000.
pub const MOST_STEPS: u32 = 20_000;

/// A workout file format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WorkoutFormat {
    Zwo,
    Erg,
    Mrc,
}

impl WorkoutFormat {
    /// The format named by a file's extension, in any case.
    pub fn from_path(path: &Path) -> Option<Self> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        match ext.as_str() {
            "zwo" => Some(Self::Zwo),
            "erg" => Some(Self::Erg),
            "mrc" => Some(Self::Mrc),
            _ => None,
        }
    }

    /// The `origin` of a workout imported from this format.
    pub const fn origin(self) -> Origin {
        match self {
            Self::Zwo => Origin::ImportedZwo,
            Self::Erg => Origin::ImportedErg,
            Self::Mrc => Origin::ImportedMrc,
        }
    }
}

/// Parses a workout from the text of a file in `format`.
pub fn parse_workout(text: &str, format: WorkoutFormat) -> Result<Workout, ParseError> {
    match format {
        WorkoutFormat::Zwo => zwo::parse(text),
        WorkoutFormat::Erg => erg::parse_erg(text),
        WorkoutFormat::Mrc => erg::parse_mrc(text),
    }
}

/// A workout file that could not be imported.
#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("{path}: not a workout file; expected .zwo, .erg or .mrc", path = .0.display())]
    UnknownFormat(PathBuf),
    #[error("{path}: {source}", path = .path.display())]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{path}: larger than {} KiB, so it is no workout", LARGEST_FILE / 1024, path = .0.display())]
    TooLarge(PathBuf),
    #[error("{path}: {source}", path = .path.display())]
    Parse { path: PathBuf, source: ParseError },
}

/// Reads and parses a workout file, choosing the format by extension. A
/// workout without a name in the file is named after the file. Bytes that
/// are not UTF-8 are replaced, which can only touch names and descriptions.
pub fn read_workout(path: &Path) -> Result<Workout, ImportError> {
    let format =
        WorkoutFormat::from_path(path).ok_or_else(|| ImportError::UnknownFormat(path.into()))?;
    let bytes = read_file(path)?;
    let text = String::from_utf8_lossy(&bytes);
    let mut workout = parse_workout(&text, format).map_err(|source| ImportError::Parse {
        path: path.into(),
        source,
    })?;
    if workout.name.is_none() {
        workout.name = path
            .file_stem()
            .and_then(|s| non_empty(&s.to_string_lossy()));
    }
    Ok(workout)
}

/// The bytes of a workout file, if they are no more than [`LARGEST_FILE`].
pub fn read_file(path: &Path) -> Result<Vec<u8>, ImportError> {
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| file.take(LARGEST_FILE + 1).read_to_end(&mut bytes))
        .map_err(|source| ImportError::Io {
            path: path.into(),
            source,
        })?;
    if bytes.len() as u64 > LARGEST_FILE {
        return Err(ImportError::TooLarge(path.into()));
    }
    Ok(bytes)
}

/// How much of a workout there is already.
#[derive(Debug, Default)]
struct Size {
    steps: u64,
    length_s: u64,
}

impl Size {
    /// Counts `count` passes over `pattern`, or says why they are too much.
    fn add(&mut self, count: u32, pattern: &[Step]) -> Result<(), String> {
        let pass_s: u64 = pattern.iter().map(|s| u64::from(s.duration_s)).sum();
        self.steps += u64::from(count) * pattern.len() as u64;
        self.length_s = self
            .length_s
            .saturating_add(u64::from(count).saturating_mul(pass_s));
        if self.length_s > u64::from(LONGEST_S) {
            let hours = LONGEST_S / 3600;
            return Err(format!("the workout gets longer than {hours} hours"));
        }
        if self.steps > u64::from(MOST_STEPS) {
            return Err(format!("the workout gets more than {MOST_STEPS} steps"));
        }
        Ok(())
    }
}

/// The role of a step whose format does not say: `recovery` when a target
/// in percent of FTP stays below zone 2, `work` otherwise.
fn inferred_role(target_kind: TargetKind, start: f64, end: f64) -> StepRole {
    let zone_2 = f64::from(POWER_ZONE_BOUNDS_PCT[0]);
    if target_kind == TargetKind::PctFtp && start.max(end) < zone_2 {
        StepRole::Recovery
    } else {
        StepRole::Work
    }
}

/// Rounds to six decimals, so that 0.55 * 100 is stored as 55 and not as
/// 55.00000000000001.
fn tidy(value: f64) -> f64 {
    (value * 1e6).round() / 1e6
}

/// Trims a value, drops its control characters and turns an empty one into
/// `None`.
fn non_empty(value: &str) -> Option<String> {
    let value = text::plain(value);
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

/// The same for a text that may have more than one line.
fn paragraphs(value: &str) -> Option<String> {
    let value = text::printable(value);
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_from_extension() {
        assert_eq!(
            WorkoutFormat::from_path(Path::new("a/b.ZWO")),
            Some(WorkoutFormat::Zwo)
        );
        assert_eq!(
            WorkoutFormat::from_path(Path::new("x.erg")),
            Some(WorkoutFormat::Erg)
        );
        assert_eq!(
            WorkoutFormat::from_path(Path::new("x.Mrc")),
            Some(WorkoutFormat::Mrc)
        );
        assert_eq!(WorkoutFormat::from_path(Path::new("x.fit")), None);
        assert_eq!(WorkoutFormat::from_path(Path::new("erg")), None);
    }

    #[test]
    fn role_inference_uses_zone_one() {
        use TargetKind::*;
        assert_eq!(inferred_role(PctFtp, 50.0, 54.9), StepRole::Recovery);
        assert_eq!(inferred_role(PctFtp, 50.0, 55.0), StepRole::Work);
        assert_eq!(inferred_role(PctFtp, 75.0, 50.0), StepRole::Work);
        assert_eq!(inferred_role(Watts, 50.0, 50.0), StepRole::Work);
    }

    #[test]
    fn tidy_drops_float_noise() {
        assert_eq!(tidy(0.55 * 100.0), 55.0);
        assert_eq!(tidy(237.0 / 250.0 * 100.0), 94.8);
        assert_eq!(tidy(0.884_999_99 * 100.0), 88.499999);
    }
}
