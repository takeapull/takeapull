//! How many sets each workout of the open library has, so that a change of the rule in `core` shows itself here.
use std::collections::BTreeMap;
use takeapull_core::{session::sets, workout::StepRole};
use takeapull_store::open_library_workouts;

#[test]
fn every_workout_has_the_sets_of_this_table() {
    let rows = TABLE.lines().filter(|row| !row.is_empty());
    let expected: BTreeMap<_, usize> = rows
        .map(|row| row.split_once(' ').unwrap())
        .map(|(key, count)| (key.to_owned(), count.trim().parse().unwrap()))
        .collect();
    let library = open_library_workouts();
    let counted: BTreeMap<_, usize> = library
        .iter()
        .map(|own| (own.key.clone(), sets(&own.workout, 270).len()))
        .collect();
    let differs: Vec<_> = counted
        .iter()
        .filter(|(key, count)| expected.get(*key) != Some(*count))
        .collect();
    assert!(differs.is_empty(), "other than in the table: {differs:?}");
    assert_eq!(counted.len(), expected.len());
}

/// What was missed before the work began is not missing in the first set.
#[test]
fn only_steps_of_the_work_are_in_a_set() {
    for own in open_library_workouts() {
        for index in sets(&own.workout, 270).concat() {
            let role = own.workout.steps[index].role;
            assert_eq!(role, StepRole::Work, "{} step {index}", own.key);
        }
    }
}

/// Counted at an FTP of 270 W.
const TABLE: &str = "
an-float-45-2x4x40s 2
an-float-45-3x3x30s 3
an-float-45-3x4x30s 3
an-float-60-3x4x40s 3
an-float-60-3x5x30s 3
an-float-60-4x3x30s 4
an-pull-45-5x45s 5
an-pull-45-6x1 6
an-pull-45-6x30s 6
an-pull-45-7x1 7
an-pull-60-10x1 10
an-pull-60-6x90s 6
an-pull-60-8x1 8
an-pull-60-8x30s 8
an-switch-45-2x5x20-40 2
an-switch-45-3x5x20-40 3
an-switch-45-3x6x20-40 3
an-switch-60-3x6x20-40 3
an-switch-60-4x6x20-40 4
an-switch-60-4x6x30-30 4
en-hold-120-105 0
en-hold-150-135 0
en-hold-180-165 0
en-hold-45-35 0
en-hold-60-45 0
en-hold-60-50 0
en-hold-75-60 0
en-hold-90-75 0
en-kick-120-5x20s-6x30s 0
en-kick-120-6x30s-6x40s 0
en-kick-150-6x20s-6x30s 0
en-kick-180-6x20s-6x30s 0
en-kick-45-5x30s 0
en-kick-60-5x30s 0
en-kick-60-6x20s 0
en-kick-60-8x30s 0
en-kick-75-6x30s 0
en-kick-90-4x20s-4x30s 0
en-rise-120-100 0
en-rise-150-130 0
en-rise-150-3x40 0
en-rise-180-3x50 0
en-rise-45-30 0
en-rise-45-3x10 0
en-rise-60-3x14 0
en-rise-60-45 0
en-rise-75-60 0
en-rise-90-3x22 0
en-rise-90-75 0
en-wave-120-5x10-4x12 0
en-wave-120-6x8-4x12 0
en-wave-150-5x10-5x15 0
en-wave-150-6x10-4x15 0
en-wave-180-6x10-6x15 0
en-wave-180-8x10-4x15 0
en-wave-45-4x8 0
en-wave-60-3x15 0
en-wave-60-5x8 0
en-wave-60-6x7 0
en-wave-75-5x11 0
en-wave-75-6x9 0
en-wave-90-5x6-3x12 0
en-wave-90-6x8-2x10 0
rc-idle-30-20 0
rc-idle-45-35 0
rc-idle-60-48 0
rc-idle-60-50 0
sp-kick-45-4x20s 4
sp-kick-45-5x20s 5
sp-kick-45-6x20s 6
sp-kick-45-6x30s 6
sp-kick-45-8x20s 8
sp-kick-60-12x20s 12
sp-kick-60-6x20s 6
sp-kick-60-8x20s 8
sp-kick-60-8x30s 8
sw-delta-45-2x10 2
sw-delta-45-2x12 2
sw-delta-60-2x16 2
sw-delta-60-3x9 3
sw-delta-75-3x15 3
sw-delta-90-3x20 3
sw-kick-45-2x10 2
sw-kick-60-3x10 3
sw-kick-75-3x15 3
sw-kick-90-3x20 3
sw-launch-45-2x9 2
sw-launch-60-2x18 2
sw-launch-60-4x7 4
sw-launch-75-3x15 3
sw-launch-90-4x15 4
sw-mix-45-10-3x4 4
sw-mix-60-15-2x8 3
sw-mix-75-20-4x6 5
sw-mix-90-2x18-20 3
sw-pull-45-2x12 2
sw-pull-45-3x6 3
sw-pull-60-2x18 2
sw-pull-75-2x25 2
sw-pull-75-4x10 4
sw-pull-90-3x20 3
sw-pull-90-5x10 5
sw-step-45-2x12 2
sw-step-60-15-12-9 3
sw-step-75-3x15 3
sw-step-90-25-20-15 3
th-delta-45-2x12 2
th-delta-45-3x6 3
th-delta-60-2x16 2
th-delta-60-3x9 3
th-delta-75-2x24 2
th-delta-75-3x15 3
th-delta-90-4x12 4
th-kick-45-2x10 2
th-kick-45-2x12 2
th-kick-60-3x12 3
th-kick-75-3x15 3
th-kick-90-3x18 3
th-launch-45-2x9 2
th-launch-45-3x8 3
th-launch-60-2x15 2
th-launch-60-4x7 4
th-launch-75-2x22 2
th-launch-75-4x10 4
th-launch-90-4x12 4
th-mix-45-10-3x3 4
th-mix-45-12-4x2 5
th-mix-60-20-3x5 4
th-mix-60-2x12-6 3
th-mix-75-20-4x5 5
th-mix-90-2x15-4x4 6
th-pull-45-2x12 2
th-pull-45-3x8 3
th-pull-45-4x5 4
th-pull-60-2x15 2
th-pull-60-3x10 3
th-pull-60-4x6 4
th-pull-60-5x7 5
th-pull-75-3x15 3
th-pull-75-5x8 5
th-pull-90-3x18 3
th-pull-90-5x10 5
th-rise-45-2x10 2
th-rise-45-2x12 2
th-rise-60-2x16 2
th-rise-75-2x24 2
th-rise-75-3x14 3
th-rise-90-4x12 4
th-step-45-12-9-6 3
th-step-45-3x6 3
th-step-60-15-10-6 3
th-step-60-20-15 2
th-step-60-3x12 3
th-step-75-20-15-10 3
th-step-75-3x15 3
th-step-90-25-20-15 3
th-step-90-3x18 3
tp-kick-120-3x30 3
tp-kick-45-25 1
tp-kick-45-2x12 2
tp-kick-60-2x15 2
tp-kick-60-40 1
tp-kick-75-3x15 3
tp-kick-90-2x30 2
tp-kick-90-3x20 3
tp-pull-120-3x30 3
tp-pull-30-3x4 3
tp-pull-45-2x10 2
tp-pull-60-2x20 2
tp-pull-60-3x10 3
tp-pull-75-2x25 2
tp-pull-75-3x15 3
tp-pull-90-3x12 3
tp-pull-90-3x20 3
tp-rise-120-100 1
tp-rise-120-4x20 4
tp-rise-45-25 1
tp-rise-45-2x13 2
tp-rise-60-2x20 2
tp-rise-60-40 1
tp-rise-75-2x25 2
tp-rise-75-55 1
tp-rise-90-70 1
tp-wave-120-4x12-2x20 2
tp-wave-120-6x8-4x12 2
tp-wave-45-3x9 1
tp-wave-45-4x6 1
tp-wave-60-5x8 1
tp-wave-75-5x10 1
tp-wave-90-3x10-2x15 2
vo-float-45-2x4x2 2
vo-float-45-2x5x1 2
vo-float-45-3x4x1 3
vo-float-60-3x3x2 3
vo-float-60-3x5x1 3
vo-float-60-3x6x1 3
vo-float-75-3x4x2 3
vo-launch-45-4x4 4
vo-launch-45-5x3 5
vo-launch-60-3x6 3
vo-launch-60-5x4 5
vo-launch-60-6x2 6
vo-launch-75-6x5 6
vo-launch-75-9x3 9
vo-mix-45-3x3-2x6x30-30 5
vo-mix-45-3x3-6x30-30 4
vo-mix-60-2x4-2x8x40-20 4
vo-mix-60-4x3-8x30-30 5
vo-mix-75-4x3-2x8x30-30 6
vo-mix-75-5x4-10x30-30 6
vo-pull-45-4x4 4
vo-pull-45-5x2 5
vo-pull-45-5x3 5
vo-pull-60-4x5 4
vo-pull-60-6x3 6
vo-pull-60-6x4 6
vo-pull-75-6x4 6
vo-pull-75-6x5 6
vo-step-45-2x3-2-1 2
vo-step-45-5-4-3-2 4
vo-step-60-3x3-2-2 3
vo-step-60-6-5-4-3-2 5
vo-step-75-2x5-4-3-2 2
vo-step-75-3x4-3-2-1 3
vo-switch-45-2x10x40-20 2
vo-switch-45-3x6x30-30 3
vo-switch-45-3x8x30-30 3
vo-switch-60-3x8x30-30 3
vo-switch-60-3x9x40-20 3
vo-switch-60-4x6x20-40 4
vo-switch-75-4x10x30-30 4
vo-switch-75-4x9x40-20 4
";
