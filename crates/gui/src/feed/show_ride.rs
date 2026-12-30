//! The show ride: what somebody without a trainer rides first on the simulator. In five minutes the rider stands up for a
//! sprint twice, and in the first 90 seconds something new happens in every quarter of a minute.
//!
//! It is ours and CC0 like the open library, but it is not in it. On the simulator it is in front until a ride is kept there,
//! and always the first card of the list. `docs/design.md` says why it is as it is.
use super::today::Offer;
use std::sync::OnceLock;
use takeapull_core::workout::{Origin, Scaling, Workout, WorkoutId};
use takeapull_formats::{WorkoutFormat, parse_workout};

const FILE: &str = include_str!("../../../../workouts/simulator/two-sprints.zwo");
/// What stands where a workout of the library says how it is ridden, so that nobody takes it for training.
const WAY: &str = "Demo";

pub fn workout() -> &'static Workout {
    static OWN: OnceLock<Workout> = OnceLock::new();
    OWN.get_or_init(|| {
        let own = parse_workout(FILE, WorkoutFormat::Zwo);
        let mut own = own.unwrap_or_else(|error| panic!("the show ride: {error}"));
        // no library has it, and nobody has made it or brought it here: the schema has no other word for that
        own.origin = Origin::Unknown;
        own
    })
}

/// The same as the first screen shows it.
pub fn offer(scaling: Scaling) -> Offer {
    let mut own = Offer::new(workout(), scaling, "");
    own.name.way = Some(WAY);
    own
}

/// Whether this is it, and not the same from a file of somebody's own.
pub fn is(other: &Workout) -> bool {
    other == workout()
}

/// Its name, if this is it. A session keeps only the names of the open library.
pub fn name_of(id: Option<WorkoutId>) -> Option<&'static str> {
    static ID: OnceLock<WorkoutId> = OnceLock::new();
    let own = *ID.get_or_init(|| workout().id());
    workout().name.as_deref().filter(|_| id == Some(own))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feed::{course::Course, posture};
    use std::ops::Range;
    use takeapull_core::session::sets;
    use takeapull_figure::change::Position;

    /// For everybody whom the app may meet: no rounding of watts takes a step to the other side of a rule.
    const FTPS: Range<u32> = 80..451;
    const SPRINTS: [Range<u32>; 2] = [30..45, 195..215];

    #[test]
    fn it_is_five_minutes_with_two_sets_and_not_in_the_library() {
        let own = workout();
        assert_eq!((own.duration_s(), own.validate()), (300, Ok(())));
        assert_eq!(name_of(Some(own.id())), Some("Two sprints"));
        let library = takeapull_store::open_library_workouts();
        assert!(library.iter().all(|other| other.workout.id() != own.id()));
        assert!(name_of(None).is_none() && name_of(Some(library[0].workout.id())).is_none());
        for ftp in FTPS {
            // so the summary counts sprints and not minutes
            assert_eq!(sets(own, ftp), [[1], [6]], "{ftp}");
        }
    }

    #[test]
    fn the_rider_stands_up_for_both_sprints_and_never_else_whatever_the_threshold() {
        for ftp in FTPS {
            let course = Course::new(workout().clone(), ftp);
            let poses: Vec<_> = (0..300).map(|second| course.pose_at(second)).collect();
            for (second, pose) in (0..).zip(&poses) {
                let sprints = SPRINTS.iter().any(|own| own.contains(&second));
                assert_eq!(*pose == Position::Standing, sprints, "{ftp} W, {second} s");
            }
            // what the hands do between them: up on the tops to rest, and low before the second one
            let mut changes: Vec<_> = (0..300).map(|i| (i, poses[i])).collect();
            changes.dedup_by_key(|own| own.1);
            let expected = [
                (0, Position::Hoods),
                (30, Position::Standing),
                (45, Position::Hoods),
                (53, Position::Recovery),
                (75, Position::Hoods),
                (128, Position::Recovery),
                (165, Position::Drops),
                (195, Position::Standing),
                (215, Position::Hoods),
                (223, Position::Recovery),
            ];
            assert_eq!(changes, expected, "{ftp} W");
            assert!(
                poses[300 - posture::LAST as usize..]
                    .iter()
                    .all(|own| *own == Position::Recovery)
            );
        }
    }

    #[test]
    fn its_steps_are_called_what_they_are() {
        let course = Course::new(workout().clone(), 200);
        let labels = [0, 30, 45, 75, 120, 165, 195, 215].map(|second| course.label(second));
        let expected = [
            "Warm-up",
            "Sprint 1 of 2",
            "Recovery",
            "Endurance",
            "Recovery",
            "Threshold",
            "Sprint 2 of 2",
            "Cool-down",
        ];
        assert_eq!(labels.each_ref().map(|own| &**own), expected);
        assert_eq!(&*course.name(), "Two sprints");
    }
}
