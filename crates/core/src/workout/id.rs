//! `workout_id`: a content hash of the normalised step list, so the same
//! workout from different files joins on one ID.
//!
//! The normalisation is specified in `docs/dataset.md`, section "Workout
//! ID". This module is the reference implementation; a change here that
//! changes any ID needs a new [`ID_VERSION`].

use std::fmt::{self, Write as _};
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{Step, StepKind, TargetKind, Workout};

/// The first line of the hashed text; names the normalisation.
pub const ID_VERSION: &str = "watt-commons/workout-id/v1";

/// SHA-256 of the canonical step text. Displayed, parsed and serialised as
/// 64 lower-case hex digits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WorkoutId([u8; 32]);

impl WorkoutId {
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl fmt::Display for WorkoutId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for byte in self.0 {
            write!(f, "{byte:02x}")?;
        }
        Ok(())
    }
}

/// A string that is not 64 lower-case hex digits.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("workout ID must be 64 lower-case hex digits")]
pub struct InvalidWorkoutId;

impl FromStr for WorkoutId {
    type Err = InvalidWorkoutId;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let digits = s.as_bytes();
        if digits.len() != 64 {
            return Err(InvalidWorkoutId);
        }
        let nibble = |c: u8| match c {
            b'0'..=b'9' => Ok(c - b'0'),
            b'a'..=b'f' => Ok(c - b'a' + 10),
            _ => Err(InvalidWorkoutId),
        };
        let mut bytes = [0u8; 32];
        let (pairs, _) = digits.as_chunks::<2>();
        for (byte, [high, low]) in bytes.iter_mut().zip(pairs) {
            *byte = nibble(*high)? << 4 | nibble(*low)?;
        }
        Ok(Self(bytes))
    }
}

impl Serialize for WorkoutId {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for WorkoutId {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

impl Workout {
    /// The content-addressed `workout_id`. Name, description, category,
    /// origin, roles and repeat structure do not change it.
    pub fn id(&self) -> WorkoutId {
        WorkoutId(Sha256::digest(self.canonical_steps().as_bytes()).into())
    }

    /// The exact text that [`Self::id`] hashes: [`ID_VERSION`] and one line
    /// per normalised step, each ending in a line feed.
    pub fn canonical_steps(&self) -> String {
        let mut text = String::with_capacity(32 * (self.steps.len() + 1));
        text.push_str(ID_VERSION);
        text.push('\n');
        for line in normalise(&self.steps) {
            line.write(&mut text);
        }
        text
    }
}

/// One step after normalisation.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Line {
    kind: StepKind,
    duration_s: u64,
    target_kind: TargetKind,
    start: Option<i64>,
    end: Option<i64>,
    cadence_low: Option<u32>,
    cadence_high: Option<u32>,
}

impl Line {
    fn from_step(step: &Step) -> Self {
        let (kind, target_kind, start, end) = match step.kind {
            StepKind::Free | StepKind::Rest => (step.kind, TargetKind::None, None, None),
            StepKind::Steady | StepKind::Ramp => {
                let start = step.target_start.map(|v| quantise(step.target_kind, v));
                let end = match step.kind {
                    StepKind::Steady => start,
                    _ => step.target_end.map(|v| quantise(step.target_kind, v)),
                };
                // A ramp that does not move after rounding is steady.
                let kind = if start == end {
                    StepKind::Steady
                } else {
                    StepKind::Ramp
                };
                (kind, step.target_kind, start, end)
            }
            StepKind::Later(_) => {
                let own = |v: Option<f64>| v.map(|v| quantise(step.target_kind, v));
                let (start, end) = (own(step.target_start), own(step.target_end));
                (step.kind, step.target_kind, start, end)
            }
        };
        Self {
            kind,
            duration_s: u64::from(step.duration_s),
            target_kind,
            start,
            end,
            cadence_low: step.cadence_low,
            cadence_high: step.cadence_high,
        }
    }

    /// Whether `next` continues this line: same everything but duration,
    /// and not a ramp.
    fn absorbs(&self, next: &Self) -> bool {
        self.kind != StepKind::Ramp
            && Self {
                duration_s: next.duration_s,
                ..self.clone()
            } == *next
    }

    fn write(&self, out: &mut String) {
        let opt = |v: Option<i64>| v.map(|v| v.to_string()).unwrap_or_default();
        let _ = writeln!(
            out,
            "{},{},{},{},{},{},{}",
            self.kind,
            self.duration_s,
            self.target_kind,
            opt(self.start),
            opt(self.end),
            opt(self.cadence_low.map(i64::from)),
            opt(self.cadence_high.map(i64::from)),
        );
    }
}

/// Integer steps per unit of each target kind in the hash.
fn scale(kind: TargetKind) -> f64 {
    match kind {
        TargetKind::Slope => 10.0,
        _ => 1.0,
    }
}

/// `floor(v * scale + 0.501)`: nearest integer, halves up. The extra 0.001
/// makes a value written by single-precision tools, such as `0.88499999`
/// for 88.5 %, round like the decimal it stands for.
fn quantise(kind: TargetKind, value: f64) -> i64 {
    (value * scale(kind) + 0.501).floor() as i64
}

fn normalise(steps: &[Step]) -> Vec<Line> {
    let mut lines: Vec<Line> = Vec::with_capacity(steps.len());
    for step in steps.iter().filter(|s| s.duration_s > 0) {
        let line = Line::from_step(step);
        match lines.last_mut() {
            Some(last) if last.absorbs(&line) => last.duration_s += line.duration_s,
            _ => lines.push(line),
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workout::{Category, Origin, StepRole};

    const PCT: TargetKind = TargetKind::PctFtp;

    fn three_by_twelve() -> Workout {
        let mut w = Workout::new(Origin::UserCreated);
        w.push(Step::ramp(StepRole::Warmup, 600, PCT, 50.0, 75.0))
            .push_repeat(
                3,
                &[
                    Step::steady(StepRole::Work, 720, PCT, 95.0),
                    Step::steady(StepRole::Recovery, 300, PCT, 50.0),
                ],
            )
            .push(Step::ramp(StepRole::Cooldown, 600, PCT, 75.0, 50.0));
        w
    }

    #[test]
    fn canonical_text_is_specified() {
        let text = three_by_twelve().canonical_steps();
        assert_eq!(
            text,
            "watt-commons/workout-id/v1\n\
             ramp,600,pct_ftp,50,75,,\n\
             steady,720,pct_ftp,95,95,,\n\
             steady,300,pct_ftp,50,50,,\n\
             steady,720,pct_ftp,95,95,,\n\
             steady,300,pct_ftp,50,50,,\n\
             steady,720,pct_ftp,95,95,,\n\
             steady,300,pct_ftp,50,50,,\n\
             ramp,600,pct_ftp,75,50,,\n"
        );
    }

    #[test]
    fn id_is_sha256_of_canonical_text_in_hex() {
        let w = three_by_twelve();
        let id = w.id();
        let hex = id.to_string();
        assert_eq!(hex.len(), 64);
        assert!(
            hex.bytes()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        );
        assert_eq!(hex.parse::<WorkoutId>(), Ok(id));
        assert_eq!(serde_json::to_string(&id).unwrap(), format!("\"{hex}\""));
        // Known answers, from `shasum -a 256` over the canonical text.
        assert_eq!(
            hex,
            "426d5eb7803b949707a8f9e1ab613ed2193fc9096d709d5e558e3b91105ce839"
        );
        let empty = Workout::new(Origin::Unknown);
        assert_eq!(empty.canonical_steps(), "watt-commons/workout-id/v1\n");
        assert_eq!(
            empty.id().to_string(),
            "2236c2d31adc2dfb989040c82a50d1e08e4e77c74bc35a6444dc9c92c0ae71aa"
        );
        assert!("ABC".parse::<WorkoutId>().is_err());
        assert!(hex.to_uppercase().parse::<WorkoutId>().is_err());
    }

    #[test]
    fn labels_and_structure_do_not_change_the_id() {
        let a = three_by_twelve();
        let mut b = a.clone();
        b.name = Some("Three by twelve".into());
        b.description = Some("Threshold".into());
        b.category = Some(Category::Threshold);
        b.origin = Origin::ImportedMrc;
        for step in &mut b.steps {
            step.role = StepRole::Work;
            step.block_id = None;
            step.repeat_index = None;
        }
        assert_eq!(a.id(), b.id());
    }

    #[test]
    fn prescription_changes_the_id() {
        let a = three_by_twelve();
        let mut b = a.clone();
        b.steps[1].duration_s = 721;
        assert_ne!(a.id(), b.id());
        let mut c = a.clone();
        c.steps[1].target_start = Some(97.0);
        c.steps[1].target_end = Some(97.0);
        assert_ne!(a.id(), c.id());
        let mut d = a.clone();
        d.steps[1] = d.steps[1].clone().with_cadence(90, 90);
        assert_ne!(a.id(), d.id());
        let mut e = a.clone();
        e.steps[1].target_kind = TargetKind::Watts;
        assert_ne!(a.id(), e.id());
    }

    #[test]
    fn rounding_joins_float_noise() {
        let at = |pct: f64| {
            let mut w = Workout::new(Origin::Unknown);
            w.push(Step::steady(StepRole::Work, 600, PCT, pct));
            w.id()
        };
        // Whole percent, halves up; single-precision noise ignored.
        assert_eq!(at(95.0), at(95.2));
        assert_eq!(at(95.0), at(94.8));
        assert_eq!(at(88.5), at(0.884_999_99 * 100.0));
        assert_eq!(at(88.5), at(89.0));
        assert_ne!(at(88.4), at(88.5));
        assert_eq!(quantise(TargetKind::Slope, -2.5), -25);
        assert_eq!(quantise(TargetKind::Slope, 1.04), 10);
        assert_eq!(quantise(TargetKind::Watts, 237.5), 238);
    }

    #[test]
    fn split_steady_steps_and_flat_ramps_normalise_alike() {
        let mut one = Workout::new(Origin::Unknown);
        one.push(Step::steady(StepRole::Work, 1200, PCT, 90.0))
            .push(Step::free(StepRole::Work, 60))
            .push(Step::ramp(StepRole::Work, 60, PCT, 50.0, 60.0));
        let mut split = Workout::new(Origin::Unknown);
        split
            .push(Step::steady(StepRole::Work, 400, PCT, 90.0))
            .push(Step::ramp(StepRole::Work, 500, PCT, 90.2, 89.9))
            .push(Step::steady(StepRole::Recovery, 300, PCT, 90.0))
            .push(Step::free(StepRole::Work, 30))
            .push(Step::free(StepRole::Recovery, 30))
            .push(Step::ramp(StepRole::Work, 60, PCT, 50.0, 60.0));
        assert_eq!(one.canonical_steps(), split.canonical_steps());
        assert_eq!(one.id(), split.id());

        // Ramps are never merged, even when they continue each other.
        let mut ramps = Workout::new(Origin::Unknown);
        ramps
            .push(Step::ramp(StepRole::Work, 30, PCT, 50.0, 55.0))
            .push(Step::ramp(StepRole::Work, 30, PCT, 55.0, 60.0));
        assert_eq!(ramps.canonical_steps().lines().count(), 3);

        // Free and rest stay distinct.
        let mut rest = Workout::new(Origin::Unknown);
        rest.push(Step::rest(60));
        let mut free = Workout::new(Origin::Unknown);
        free.push(Step::free(StepRole::Recovery, 60));
        assert_ne!(rest.id(), free.id());
    }
}
