use super::{course::Course, *};
use takeapull_core::workout::{Origin, StepRole, TargetKind};

const FTP: TargetKind = TargetKind::PctFtp;

fn plan(steps: &[WorkoutStep], scale: u32) -> Plan {
    let mut workout = Workout::new(Origin::UserCreated);
    workout.steps = steps.to_vec();
    Plan::new(&workout, Scaling::new(250).with_intensity_scale(scale))
}

fn level(duration_s: u32, percent: f64) -> WorkoutStep {
    WorkoutStep::steady(StepRole::Work, duration_s, FTP, percent)
}

fn seconds(plan: &Plan) -> Vec<u32> {
    plan.steps.iter().map(|own| own.duration_s).collect()
}

#[test]
fn a_step_that_only_asks_for_another_cadence_is_part_of_the_one_before() {
    let drill = level(30, 70.).with_cadence(105, 105);
    let climb = WorkoutStep::ramp(StepRole::Warmup, 600, FTP, 50., 70.);
    let steps = [
        climb,
        drill.clone(),
        level(90, 70.),
        drill,
        level(90, 70.),
        level(120, 95.),
    ];
    assert_eq!(seconds(&plan(&steps, 100)), [600, 240, 120]);
    // another target is another step, whatever the legs do
    let own = [level(30, 70.), level(30, 80.).with_cadence(105, 105)];
    assert_eq!(seconds(&plan(&own, 100)), [30, 30]);
}

#[test]
fn the_last_rest_of_a_set_is_part_of_the_recovery_after_it() {
    let own = plan(&[level(20, 126.), level(40, 50.), level(300, 50.)], 100);
    assert_eq!(seconds(&own), [20, 340]);
    // but a slope that ends where the next step stands is a step of its own
    let climb = WorkoutStep::ramp(StepRole::Warmup, 600, FTP, 50., 80.);
    assert_eq!(seconds(&plan(&[climb, level(300, 80.)], 100)), [600, 300]);
}

#[test]
fn every_block_of_the_library_is_a_step_of_the_clock() {
    let library = takeapull_store::open_library_workouts();
    let mut joined = 0;
    for own in library {
        let (id, workout) = (own.name(), &own.workout);
        for scale in [100, 87] {
            let mut course = Course::new(workout.clone(), 250);
            course.scale_to(scale, 0);
            let mut begins = 0;
            let of_plan = course.plan().steps.iter().map(|own| {
                let own = [begins, begins + own.duration_s];
                begins = own[1];
                own
            });
            let of_plan: Vec<_> = of_plan.collect();
            let steps = course.steps();
            joined += usize::from(steps.len() < workout.steps.len());
            let of_clock = steps
                .iter()
                .map(|own| [own.begins_s, own.begins_s + own.duration_s]);
            assert_eq!(of_plan, of_clock.collect::<Vec<_>>(), "{id:?}");
            // and in each of its seconds the clock counts that one
            for [from, to] in of_plan {
                for second in [from, (from + to) / 2, to - 1] {
                    let own = course.place(second).unwrap().step;
                    assert_eq!(
                        [own.begins_s, own.remaining_s],
                        [from, to - second],
                        "{id:?}"
                    );
                }
            }
        }
    }
    // in some of them a step of the clock is more than one of the file
    assert!(joined > 40, "{joined}");
}

#[test]
fn a_step_is_cut_only_where_another_target_begins() {
    let climb = WorkoutStep::ramp(StepRole::Warmup, 600, FTP, 50., 70.);
    let steps = [climb, level(300, 80.), level(300, 90.)];
    let [whole, more] = [100, 105].map(|scale| plan(&steps, scale));
    // nothing has changed, in a ramp and in a level, or where a step begins
    for from in [0, 200, 600, 700, 900, 1000] {
        let own = whole.with(&whole, from);
        assert_eq!(seconds(&own), [600, 300, 300], "{from}");
        let near = |[a, b]: [f32; 2], [c, d]: [f32; 2]| (a - c).abs().max((b - d).abs()) < 1e-4;
        for (own, step) in own.steps.iter().zip(&whole.steps) {
            assert!(near(own.power.unwrap(), step.power.unwrap()), "{from}");
        }
    }
    // two slopes in one direction are two, wherever the plan is cut
    let slope = |from, to| WorkoutStep::ramp(StepRole::Warmup, 300, FTP, from, to);
    let own = plan(&[slope(50., 60.), slope(60., 70.)], 100);
    for from in [100, 300, 400] {
        assert_eq!(seconds(&own.with(&own, from)), [300, 300], "{from}");
    }
    // changed in a step, and changed back in the same pause
    let changed = whole.with(&more, 700);
    assert_eq!(seconds(&changed), [600, 100, 200, 300]);
    assert_eq!(seconds(&changed.with(&whole, 700)), [600, 300, 300]);
    // and a minute later
    let later = changed.with(&whole, 760);
    assert_eq!(seconds(&later), [600, 100, 60, 140, 300]);
}
