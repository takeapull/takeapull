//! What there is to ride today: a workout, three others for a day on which that is too much, and the whole library.
use super::{Plan, show_ride};
use crate::words::day_near;
use chrono::NaiveDate;
use std::rc::Rc;
use takeapull_core::session::FrontReason;
use takeapull_core::workout::{Category, Scaling, Workout};
use takeapull_formats::Aside;
use takeapull_store::{LibraryWorkout, Shelf, ShownName, shown_name};

/// The kinds of work from the easiest to the hardest. "Easier" is the one before.
pub const KINDS: [Category; 8] = [
    Category::Recovery,
    Category::Endurance,
    Category::Tempo,
    Category::SweetSpot,
    Category::Threshold,
    Category::Vo2max,
    Category::Anaerobic,
    Category::Sprint,
];
/// By which rules a workout comes to the front and others beside it: these here and those of [`crate::diary::Diary::next`].
/// The number goes up with every change of them.
pub const RULES: &str = "takeapull/offers-1";
/// The workout before the first ride, by its key in the library.
const FIRST: &str = "tp-pull-30-3x4";
/// The length of a shorter workout as a share of this one, and of an easy day in seconds.
const SHORTER: f64 = 0.75;
const EASY_S: u32 = 30 * 60;

/// A workout as the first screen shows it.
#[derive(Clone, Debug)]
pub struct Offer {
    pub name: ShownName,
    /// Why this one.
    pub reason: &'static str,
    pub plan: Rc<Plan>,
    pub kind: Option<Category>,
    pub duration_s: u32,
    pub intensity: Option<f64>,
    pub load: Option<f64>,
    /// The workout itself, to ride it.
    pub workout: Rc<Workout>,
    /// It comes from a file of the rider's own, and what that holds beside it.
    pub yours: bool,
    pub aside: Aside,
}

impl Offer {
    pub fn new(workout: &Workout, scaling: Scaling, reason: &'static str) -> Self {
        let planned = workout.planned(scaling);
        Self {
            name: shown_name(workout),
            reason,
            plan: Rc::new(Plan::new(workout, scaling)),
            kind: workout.category,
            duration_s: planned.duration_s,
            intensity: planned.intensity,
            load: planned.load,
            workout: Rc::new(workout.clone()),
            yours: false,
            aside: Aside::default(),
        }
    }

    /// The same for one of the library, which knows where it comes from.
    pub fn of(own: &LibraryWorkout, scaling: Scaling) -> Self {
        Self {
            yours: is_yours(own),
            aside: own.aside,
            ..Self::new(&own.workout, scaling, "")
        }
    }

    /// Its length in whole minutes.
    pub fn minutes(&self) -> u32 {
        (self.duration_s + 30) / 60
    }
}

/// Whether it comes from a file of the rider's own.
pub fn is_yours(own: &LibraryWorkout) -> bool {
    own.shelf != Shelf::Generated
}

/// Why a workout is in front, and what comes after that.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Why {
    /// None for one that was asked for.
    pub front: Option<FrontReason>,
    pub reason: String,
    pub then: String,
}

impl Why {
    /// `planned`: the day for which the workout is planned. `done`: whether anything has been ridden today. `last`: when it
    /// was ridden, for a workout that is there because nothing is planned.
    pub fn new(
        today: NaiveDate,
        planned: Option<NaiveDate>,
        done: bool,
        last: Option<NaiveDate>,
    ) -> Self {
        let near = |day| day_near(day, today);
        let (reason, then) = match (planned, last) {
            (Some(day), _) if day == today => ("Planned for today".into(), String::new()),
            (Some(day), _) if done => ("Done for today".into(), format!("next on {}", near(day))),
            (Some(day), _) => (format!("Next on {}", near(day)), String::new()),
            (None, Some(day)) if day == today => ("Done for today".into(), String::new()),
            (None, Some(day)) => (format!("Last ridden on {}", near(day)), String::new()),
            // nobody has ridden yet
            (None, None) => Default::default(),
        };
        let front = match (planned, last) {
            (Some(day), _) if day == today => FrontReason::PlannedToday,
            (Some(_), _) => FrontReason::PlannedLater,
            (None, Some(_)) => FrontReason::LastRidden,
            (None, None) => FrontReason::FirstRide,
        };
        Self {
            front: Some(front),
            reason,
            then,
        }
    }
}

/// What there is to ride today.
pub struct Offers {
    /// The workout in front, and why.
    pub today: Offer,
    pub why: Why,
    /// Some to ride instead, and how many others there are to look through.
    pub others: Vec<Offer>,
    pub count: usize,
    /// The threshold power for which all of it is worked out.
    pub ftp: u32,
}

impl Offers {
    /// `shows`: the show ride is there too, beside the library.
    pub fn new(
        workout: &Workout,
        why: Why,
        library: &[LibraryWorkout],
        shows: bool,
        scaling: Scaling,
    ) -> Self {
        let known = library.iter().find(|own| own.workout == *workout);
        let is_show = show_ride::is(workout);
        let new = || match is_show {
            true => show_ride::offer(scaling),
            false => Offer::new(workout, scaling, ""),
        };
        let is_there = known.is_some() || shows && is_show;
        Self {
            count: library.len() + usize::from(shows) - usize::from(is_there),
            today: known.map_or_else(new, |own| Offer::of(own, scaling)),
            why,
            others: others(library, workout, scaling),
            ftp: scaling.ftp_w,
        }
    }
}

/// What to ride before there is anything to go by. If it is not in the library, of the tempo workouts, which hurt nobody and
/// are work all the same, the one that asks for the least.
pub fn first_ride(library: &[LibraryWorkout], scaling: Scaling) -> Option<&Workout> {
    let own = library.iter().find(|own| own.key == FIRST);
    let tempo = library.iter().map(|own| &own.workout);
    let tempo = tempo.filter(|own| own.category == Some(Category::Tempo));
    let load = |own: &Workout| own.planned(scaling).load.unwrap_or(f64::MAX);
    own.map(|own| &own.workout)
        .or_else(|| tempo.min_by(|a, b| load(a).total_cmp(&load(b))))
}

/// Every workout there is. First those of the rider's own, by their names. Then kind by kind from the easiest on, in a kind
/// by load as it is shown, and then by name. `shows`: the show ride comes before all of them.
pub fn all(library: &[LibraryWorkout], shows: bool, scaling: Scaling) -> Rc<[Offer]> {
    let offers = library.iter().map(|own| Offer::of(own, scaling));
    let mut offers: Vec<_> = offers.collect();
    offers.sort_by(|a, b| {
        let first = |own: &Offer| {
            if own.yours {
                return (0, 0);
            }
            let kind = KINDS.iter().position(|kind| Some(*kind) == own.kind);
            let load = own.load.unwrap_or(0.).round() as u32;
            (1 + kind.unwrap_or(KINDS.len()), load)
        };
        let name = |own: &Offer| own.name.rest.to_lowercase();
        let names = || name(a).cmp(&name(b));
        first(a).cmp(&first(b)).then_with(names)
    });
    let show = shows.then(|| show_ride::offer(scaling));
    show.into_iter().chain(offers).collect()
}

/// Up to three others from the open library, none of them twice, and each only if it is what its reason says.
fn others(library: &[LibraryWorkout], today: &Workout, scaling: Scaling) -> Vec<Offer> {
    let own = today.planned(scaling);
    let length = |other: &LibraryWorkout| other.workout.duration_s();
    let is_lighter = |other: &LibraryWorkout| {
        let load = other.workout.planned(scaling).load;
        load.zip(own.load).is_some_and(|(load, own)| load < own)
    };
    let of = |kind: Option<Category>| {
        // whoever has files of his own knows when he wants to ride them
        library.iter().filter(move |other| {
            let is_other = !is_yours(other) && other.workout.id() != today.id();
            kind.is_some() && other.workout.category == kind && is_other
        })
    };
    let shape = library
        .iter()
        .find(|other| other.workout.id() == today.id());
    let shape = shape.and_then(|own| own.shape);
    // of equally near ones that which looks like this one
    let far = |other: &LibraryWorkout, wanted: f64| {
        let off = (f64::from(length(other)) - wanted).abs() as u32;
        (off, other.shape != shape, other.key.clone())
    };
    let shorter = of(today.category)
        .filter(|other| length(other) < own.duration_s)
        .min_by_key(|other| far(other, SHORTER * f64::from(own.duration_s)));
    let place = KINDS.iter().position(|kind| Some(*kind) == today.category);
    let kind = place.and_then(|place| Some(KINDS[place.checked_sub(1)?]));
    let easier = of(kind)
        .filter(|other| is_lighter(other))
        .min_by_key(|other| far(other, f64::from(own.duration_s)));
    let easy = of(Some(Category::Recovery))
        .filter(|other| is_lighter(other) && length(other) <= own.duration_s)
        .min_by_key(|other| far(other, f64::from(EASY_S)));
    let mut keys = Vec::new();
    [("Shorter", shorter), ("Easier", easier), ("Easy day", easy)]
        .into_iter()
        .filter_map(|(reason, other)| {
            let other = other.filter(|other| !keys.contains(&other.key))?;
            keys.push(other.key.clone());
            Some(Offer::new(&other.workout, scaling, reason))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use takeapull_core::workout::{Origin, Step, StepRole, TargetKind};

    #[test]
    fn there_is_something_for_every_day() {
        let library = takeapull_store::open_library_workouts();
        let scaling = Scaling::new(270);
        for own in &library {
            let planned = own.workout.planned(scaling);
            let others = others(&library, &own.workout, scaling);
            assert!(
                others
                    .iter()
                    .all(|other| other.workout.id() != own.workout.id()),
                "{}",
                own.key
            );
            for other in &others {
                match other.reason {
                    "Shorter" => assert!(other.duration_s < planned.duration_s),
                    "Easier" => assert!(other.load < planned.load),
                    _ => {
                        assert!(other.intensity < Some(0.7) && other.load < planned.load);
                        assert!(other.duration_s <= planned.duration_s, "{}", own.key);
                    }
                }
            }
            assert!(own.workout.category == Some(Category::Recovery) || !others.is_empty());
        }
        let today = library
            .iter()
            .find(|own| own.key == "th-delta-60-3x9")
            .unwrap();
        let own = others(&library, &today.workout, scaling);
        let own: Vec<_> = own
            .iter()
            .map(|own| (own.reason, own.duration_s / 60))
            .collect();
        assert_eq!(own, [("Shorter", 45), ("Easier", 60), ("Easy day", 30)]);
        // nothing is easier than the easiest one, and then nothing says so
        let all = library.iter().map(|own| &own.workout);
        let load = |own: &Workout| own.planned(scaling).load.unwrap();
        let easiest = all.min_by(|a, b| load(a).total_cmp(&load(b))).unwrap();
        assert!(others(&library, easiest, scaling).is_empty());
    }

    #[test]
    fn a_line_says_why_this_workout_is_in_front() {
        let day = |text: &str| text.parse::<NaiveDate>().ok();
        let today = day("2026-12-23").unwrap();
        let (thursday, saturday) = ("2026-12-17", "2026-12-26");
        for (planned, done, last, said) in [
            ("2026-12-23", false, thursday, "Planned for today|"),
            // there is one more on the same day
            ("2026-12-23", true, thursday, "Planned for today|"),
            (saturday, true, thursday, "Done for today|next on Saturday"),
            (saturday, false, thursday, "Next on Saturday|"),
            ("2027-01-01", false, "", "Next on 1 Jan|"),
            ("", false, thursday, "Last ridden on Thursday|"),
            ("", false, "2026-12-16", "Last ridden on 16 Dec|"),
            ("", true, "2026-12-23", "Done for today|"),
            ("", false, "", "|"),
        ] {
            let own = Why::new(today, day(planned), done, day(last));
            assert_eq!(format!("{}|{}", own.reason, own.then), said);
        }
    }

    #[test]
    fn the_library_goes_from_easy_to_hard() {
        let library = takeapull_store::open_library_workouts();
        let all = all(&library, false, Scaling::new(270));
        assert_eq!(all.len(), library.len());
        assert_eq!(all[0].kind, Some(Category::Recovery));
        assert_eq!(all[all.len() - 1].kind, Some(Category::Sprint));
        for pair in all.windows(2).filter(|own| own[0].kind == own[1].kind) {
            let own = [&pair[0], &pair[1]].map(|own| own.load.map(f64::round));
            assert!(own[0] <= own[1], "{own:?}");
        }
    }

    #[test]
    fn your_own_come_first_by_name_and_are_never_offered_beside_another() {
        let scaling = Scaling::new(270);
        let mut library = takeapull_store::open_library_workouts();
        let today = library.iter().find(|own| own.key == "th-delta-60-3x9");
        let today = today.unwrap().workout.clone();
        let before = others(&library, &today, scaling);
        // one that is shorter than any other of its kind, and one without a kind
        for (name, minutes, category) in
            [("hills", 44, Some(Category::Threshold)), ("Dales", 9, None)]
        {
            let mut own = library[0].clone();
            let step = Step::steady(StepRole::Work, 60 * minutes, TargetKind::PctFtp, 95.);
            own.workout = Workout::new(Origin::ImportedZwo);
            (own.workout.name, own.workout.category) = (Some(name.into()), category);
            own.workout.push(step);
            own.shelf = Shelf::Imported("somewhere.zwo".into());
            library.push(own);
        }
        let all = all(&library, false, scaling);
        let first: Vec<_> = all[..3]
            .iter()
            .map(|own| (own.yours, own.name.rest.as_str()))
            .collect();
        assert_eq!(first[..2], [(true, "Dales"), (true, "hills")]);
        assert!(!first[2].0 && all[2].kind == Some(Category::Recovery));
        let names = |own: Vec<Offer>| own.into_iter().map(|own| own.name).collect::<Vec<_>>();
        assert_eq!(names(others(&library, &today, scaling)), names(before));
        // in front it is known for what it is
        let own = library.last().unwrap().workout.clone();
        assert!(
            Offers::new(&own, Why::default(), &library, false, scaling)
                .today
                .yours
        );
        assert!(
            !Offers::new(&today, Why::default(), &library, false, scaling)
                .today
                .yours
        );
    }

    #[test]
    fn the_first_ride_is_a_short_and_light_one() {
        let mut library = takeapull_store::open_library_workouts();
        let first = |library: &[LibraryWorkout]| {
            let own = first_ride(library, Scaling::new(200)).unwrap();
            (shown_name(own).to_string(), own.duration_s() / 60)
        };
        assert_eq!(first(&library), ("Tempo 3 \u{d7} 4 min".into(), 30));
        // without it the lightest of its kind
        library.retain(|own| own.key != FIRST);
        assert_eq!(first(&library), ("Tempo 2 \u{d7} 10 min".into(), 45));
    }
}
