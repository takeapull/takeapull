//! What the steps of a workout are called: "Threshold 2 of 3", "VO2 max 6 of 10 · set 3 of 4".
use std::ops::Range;
use takeapull_core::{
    session::sets,
    workout::{Category, Scaling, StepRole, Workout},
    zones::PowerZone,
};

/// From this share of the hardest target on a step is one of the efforts of the workout.
const HARD: f64 = 0.75;

/// Steps that follow each other and are one effort for the rider.
type Effort = Range<usize>;

/// A name for every step.
pub fn names(workout: &Workout, scaling: Scaling) -> Vec<String> {
    let means = workout.steps.iter().map(|step| {
        let [a, b] = [0, step.duration_s].map(|at| step.target_w_at(at, scaling));
        Some((a? + b?) / 2.)
    });
    let means: Vec<_> = means.collect();
    let steps = workout.steps.iter().zip(&means);
    let names = steps.map(|(step, watts)| match (step.role, watts) {
        (StepRole::Test, _) => "Test",
        (StepRole::Warmup, _) => "Warm-up",
        (StepRole::Cooldown, _) => "Cool-down",
        (_, None) => "Free ride",
        (_, Some(watts)) => zone(*watts, scaling.ftp_w),
    });
    let mut names: Vec<_> = names.map(str::to_owned).collect();
    let sets = efforts(workout, scaling.ftp_w, &means);
    // all are one kind of work, whatever each of them asks
    let own = sets.iter().flatten().flat_map(Range::clone);
    let own = own.filter_map(|i| Some((means[i]?, f64::from(workout.steps[i].duration_s))));
    let (sum, time) = own.fold((0., 0.), |(sum, time), (watts, s)| {
        (sum + watts * s, time + s)
    });
    let name = workout.category.and_then(Category::word);
    let name = name.unwrap_or_else(|| zone(sum / time, scaling.ftp_w));
    let single = sets.iter().all(|set| set.len() == 1);
    for (i, set) in sets.iter().enumerate() {
        for (k, effort) in set.iter().enumerate() {
            let (place, count) = (k + 1, set.len());
            let own = match (sets.len(), count) {
                (1, 1) => name.to_owned(),
                (1, _) => format!("{name} {place} of {count}"),
                (all, 1) if single => format!("{name} {} of {all}", i + 1),
                (all, 1) => format!("{name} \u{b7} set {} of {all}", i + 1),
                (all, _) => format!("{name} {place} of {count} \u{b7} set {} of {all}", i + 1),
            };
            names[effort.clone()].fill(own);
        }
    }
    names
}

/// The efforts of every set. What a set is the core says, for the summary as well; what is in none of its sets has no number.
/// Where it knows no set, such as on an easy ride with surges, all efforts are one. `means`: what every step asks for.
fn efforts(workout: &Workout, ftp_w: u32, means: &[Option<f64>]) -> Vec<Vec<Effort>> {
    let sets = sets(workout, ftp_w);
    let set_of = |i: usize| sets.iter().position(|set| set.contains(&i));
    let works = |i: &usize| workout.steps[*i].role == StepRole::Work;
    let steps = || (0..means.len()).filter(works);
    let hardest = steps().filter_map(|i| means[i]).fold(0., f64::max);
    // what lies a little lower between two hard steps does not divide them, but what lies far lower does
    let hard =
        |i: &usize| set_of(*i).is_some() || means[*i].is_some_and(|watts| watts >= HARD * hardest);
    let hard: Vec<_> = steps().filter(hard).collect();
    let runs = hard.chunk_by(|a, b| a + 1 == *b);
    let efforts = runs.map(|own| own[0]..own[own.len() - 1] + 1);
    if sets.is_empty() {
        return [efforts.collect()]
            .into_iter()
            .filter(|own: &Vec<_>| !own.is_empty())
            .collect();
    }
    let mut own = vec![Vec::new(); sets.len()];
    for effort in efforts {
        if let Some(set) = effort.clone().find_map(set_of) {
            own[set].push(effort);
        }
    }
    own
}

/// The zone of so many watts.
fn zone(watts: f64, ftp_w: u32) -> &'static str {
    match PowerZone::of(watts, ftp_w).map_or(1, PowerZone::number) {
        1 => "Recovery",
        2 => "Endurance",
        3 => "Tempo",
        4 => "Threshold",
        5 => "VO2 max",
        6 => "Anaerobic",
        _ => "Sprint",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(key: &str) -> Vec<String> {
        let library = takeapull_store::open_library_workouts();
        let own = library.into_iter().find(|own| own.key == key).unwrap();
        names(&own.workout, Scaling::new(270))
    }

    #[test]
    fn efforts_are_counted_and_the_rest_is_named() {
        let own = named("th-delta-60-3x9");
        assert_eq!(
            (own[0].as_str(), own[27].as_str()),
            ("Warm-up", "Cool-down")
        );
        // two powers in turn are one effort
        assert!(own[14..20].iter().all(|name| name == "Threshold 2 of 3"));
        assert_eq!(own[13], "Recovery");
    }

    #[test]
    fn efforts_in_sets_say_both() {
        let own = named("vo-switch-75-4x10x30-30");
        let efforts: Vec<_> = own.iter().filter(|name| name.starts_with("VO2")).collect();
        assert_eq!(efforts.len(), 40);
        assert_eq!(efforts[25], "VO2 max 6 of 10 · set 3 of 4");
    }

    #[test]
    fn the_ride_counts_the_sets_that_the_summary_counts() {
        for own in takeapull_store::open_library_workouts() {
            let count = sets(&own.workout, 270).len();
            let names = names(&own.workout, Scaling::new(270));
            let last = |name: &String| {
                let (_, of) = name.rsplit_once(" of ")?;
                of.parse::<usize>().ok().filter(|_| count > 1)
            };
            assert!(
                names.iter().filter_map(last).all(|of| of == count),
                "{}",
                own.key
            );
            // each of them has its number, and only what is work has one
            for (i, set) in sets(&own.workout, 270)
                .iter()
                .enumerate()
                .filter(|_| count > 1)
            {
                let set: Vec<_> = set.iter().map(|step| &names[*step]).collect();
                let numbers = [
                    format!("{} of {count}", i + 1),
                    format!("set {} of {count}", i + 1),
                ];
                assert!(!set.is_empty());
                assert!(
                    set.iter()
                        .all(|name| numbers.iter().any(|own| name.ends_with(own)))
                );
            }
        }
        let first = |key: &str| {
            let own = named(key).into_iter().find(|own| own.contains(" of "));
            own.unwrap()
        };
        // surges belong to the effort they are in, and so does the easier part of an over-under
        assert_eq!(first("tp-kick-90-2x30"), "Tempo 1 of 2");
        assert_eq!(first("sw-delta-45-2x10"), "Sweet spot 1 of 2");
        assert_eq!(first("vo-mix-60-4x3-8x30-30"), "VO2 max \u{b7} set 1 of 5");
        assert_eq!(
            first("vo-float-45-2x4x2"),
            "VO2 max 1 of 4 \u{b7} set 1 of 2"
        );
        // a ladder that is ridden twice is two sets
        for (key, name) in [
            ("vo-step-45-2x3-2-1", "VO2 max 1 of 3 \u{b7} set 1 of 2"),
            ("vo-step-60-3x3-2-2", "VO2 max 1 of 3 \u{b7} set 1 of 3"),
            ("vo-step-75-2x5-4-3-2", "VO2 max 1 of 4 \u{b7} set 1 of 2"),
            ("vo-step-75-3x4-3-2-1", "VO2 max 1 of 4 \u{b7} set 1 of 3"),
        ] {
            assert_eq!(first(key), name);
        }
        // an easy ride has surges and no sets
        assert_eq!(first("en-kick-180-6x20s-6x30s"), "Endurance 1 of 12");
    }

    #[test]
    fn every_step_of_the_library_has_a_name_that_fits() {
        for own in takeapull_store::open_library_workouts() {
            let names = names(&own.workout, Scaling::new(270));
            assert_eq!(names.len(), own.workout.steps.len());
            assert!(
                names
                    .iter()
                    .all(|name| !name.is_empty() && name.chars().count() < 40)
            );
        }
    }
}
