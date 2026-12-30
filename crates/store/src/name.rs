//! What a rider reads on a screen for the name of a workout: what kind of
//! work it is and how it is built, such as `Threshold 3 × 9 min`.
//!
//! It is composed when it is shown. The stored name, `Threshold Delta 3 × 9`,
//! is what a session records, and the key is what a rider types.

use std::fmt;

use takeapull_core::workout::{Category, Origin, Shape, Workout};

use crate::library::{LibraryWorkout, open_library};

/// The name of a workout on a screen. The two parts stand apart, because a
/// list of one kind of work does not have to repeat the kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShownName {
    /// `Threshold`. `None` for a rider's own workout.
    pub kind: Option<&'static str>,
    /// `3 × 9 min`, or the whole name of a rider's own workout.
    pub rest: String,
    /// How it is ridden, such as `Rising`, where the name does not say it.
    /// Two workouts of one name differ in that, or in how much they ask.
    pub way: Option<&'static str>,
}

impl fmt::Display for ShownName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(kind) = self.kind {
            write!(f, "{kind} ")?;
        }
        f.write_str(&self.rest)
    }
}

impl LibraryWorkout {
    /// The name on a screen. One from the open library is called by its
    /// zone and its structure; the shape is left out, and `way` has a word
    /// for it. A structure counts minutes, and says so unless
    /// a part of it is in seconds. An easy ride in one piece is as long as
    /// it is from beginning to end. A rider's own workout keeps its name.
    pub fn shown_name(&self) -> ShownName {
        let category = self.workout.category;
        let kind = category.and_then(Category::word);
        let (Some(kind), Some(structure)) = (kind, &self.structure) else {
            return ShownName {
                kind: None,
                rest: self.name().to_owned(),
                way: None,
            };
        };
        let easy = matches!(category, Some(Category::Recovery | Category::Endurance));
        let one_piece = structure.bytes().all(|c| c.is_ascii_digit());
        let rest = if one_piece && easy {
            whole(self.workout.duration_s())
        } else if one_piece {
            format!("1 × {structure} min")
        } else if in_seconds(structure) {
            spaced(structure)
        } else {
            format!("{structure} min")
        };
        // the name of short efforts says that they are short, and so how they are ridden
        let way = self.shape.filter(|_| !in_seconds(structure)).and_then(way);
        ShownName {
            kind: Some(kind),
            rest,
            way,
        }
    }
}

/// How work of this shape is ridden, in a word. `None` where the structure
/// says it, and for easy riding.
fn way(shape: Shape) -> Option<&'static str> {
    match shape {
        Shape::Hold | Shape::Pull => Some("Steady"),
        Shape::Rise => Some("Rising"),
        Shape::Wave => Some("Waves"),
        Shape::Kick => Some("Surges"),
        Shape::Delta => Some("Over-under"),
        Shape::Launch => Some("Hard start"),
        Shape::Step => Some("Steps up"),
        Shape::Switch | Shape::Float | Shape::Mix | Shape::Idle => None,
    }
}

/// A length: `60 min`, from two hours on `2 h` or `2:30 h`.
fn whole(seconds: u32) -> String {
    let minutes = (seconds + 30) / 60;
    match (minutes / 60, minutes % 60) {
        (0..2, _) => format!("{minutes} min"),
        (hours, 0) => format!("{hours} h"),
        (hours, minutes) => format!("{hours}:{minutes:02} h"),
    }
}

/// `6 × 20s` with a space before the unit, as units have one on a screen.
fn spaced(structure: &str) -> String {
    let mut out = String::new();
    for c in structure.chars() {
        if c == 's' && out.ends_with(|c: char| c.is_ascii_digit()) {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

/// The same for a workout alone. One without a name is a `Workout`.
pub fn shown_name(workout: &Workout) -> ShownName {
    let known = (workout.origin == Origin::OpenLibrary)
        .then(|| open_library().iter().find(|own| own.workout == *workout))
        .flatten();
    known.map_or_else(
        || ShownName {
            kind: None,
            rest: workout.name.clone().unwrap_or_else(|| "Workout".to_owned()),
            way: None,
        },
        LibraryWorkout::shown_name,
    )
}

/// Whether a part of a structure is in seconds: `6 × 30s` or `8 × 30/30`.
fn in_seconds(structure: &str) -> bool {
    structure.contains('/') || structure.contains('s')
}

#[cfg(test)]
mod tests {
    use takeapull_core::workout::Scaling;

    use super::*;

    fn named(key: &str) -> String {
        let own = open_library().iter().find(|own| own.key == key).unwrap();
        assert_eq!(shown_name(&own.workout), own.shown_name());
        own.shown_name().to_string()
    }

    #[test]
    fn a_library_workout_is_called_by_its_kind_and_structure() {
        for (key, name) in [
            ("th-delta-60-3x9", "Threshold 3 × 9 min"),
            ("sw-delta-60-2x16", "Sweet spot 2 × 16 min"),
            ("vo-mix-75-4x3-2x8x30-30", "VO2 max 4 × 3 + 2 × 8 × 30/30"),
            ("en-kick-150-6x20s-6x30s", "Endurance 6 × 20 s + 6 × 30 s"),
            ("en-kick-60-6x20s", "Endurance 6 × 20 s"),
            // easy rides in one piece
            ("en-hold-60-50", "Endurance 60 min"),
            ("en-rise-120-100", "Endurance 2 h"),
            ("en-hold-150-135", "Endurance 2:30 h"),
            ("rc-idle-30-20", "Recovery 30 min"),
            // and work in one piece
            ("tp-rise-45-25", "Tempo 1 × 25 min"),
            ("th-step-60-20-15", "Threshold 20-15 min"),
            ("an-switch-60-4x6x30-30", "Anaerobic 4 × 6 × 30/30"),
        ] {
            assert_eq!(named(key), name);
        }
    }

    #[test]
    fn every_library_workout_has_such_a_name() {
        for own in open_library() {
            let name = own.shown_name();
            assert!(name.kind.is_some(), "{}", own.key);
            let shape = own.shape.unwrap().as_str();
            let words = name.to_string().to_lowercase();
            assert!(!words.split(' ').any(|word| word == shape), "{words}");
            let units = [" min", " h", " s"].map(|unit| name.rest.ends_with(unit));
            assert!(units.contains(&true) || name.rest.contains('/'), "{words}");
        }
    }

    #[test]
    fn a_word_says_how_it_is_ridden_where_the_name_does_not() {
        for (key, way) in [
            ("en-hold-60-50", Some("Steady")),
            ("th-pull-45-2x12", Some("Steady")),
            ("th-rise-45-2x12", Some("Rising")),
            ("th-kick-45-2x12", Some("Surges")),
            ("th-delta-45-2x12", Some("Over-under")),
            ("th-launch-60-2x15", Some("Hard start")),
            ("th-step-60-20-15", Some("Steps up")),
            ("en-wave-60-6x7", Some("Waves")),
            // short efforts, two kinds of work in one, and easy riding
            ("en-kick-60-6x20s", None),
            ("an-switch-60-4x6x30-30", None),
            ("vo-float-45-2x4x2", None),
            ("vo-mix-75-4x3-2x8x30-30", None),
            ("rc-idle-60-48", None),
        ] {
            let own = open_library().iter().find(|own| own.key == key).unwrap();
            assert_eq!(own.shown_name().way, way, "{key}");
        }
    }

    /// What a card shows of a workout is its name, the way and the load.
    #[test]
    fn no_two_workouts_look_the_same_in_a_list() {
        let mut seen = std::collections::BTreeMap::new();
        for own in open_library() {
            let (name, planned) = (own.shown_name(), own.workout.planned(Scaling::new(270)));
            let load = planned.load.unwrap().round() as u32;
            let other = seen.insert((name.to_string(), name.way, load), &own.key);
            assert_eq!(other, None, "{} looks like {name}, {load}", own.key);
        }
    }

    #[test]
    fn a_riders_own_workout_keeps_its_name() {
        let mut own = Workout::new(Origin::ImportedZwo);
        own.name = Some("Tuesday Delta 3 × 9".to_owned());
        assert_eq!(shown_name(&own).to_string(), "Tuesday Delta 3 × 9");
        own.name = None;
        assert_eq!(shown_name(&own).to_string(), "Workout");
        assert_eq!(shown_name(&own).way, None);
    }
}
