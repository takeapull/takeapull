//! What the script promises.
use super::*;
use std::ops::Range;
use takeapull_core::session::Held;

const KEY: &str = "th-delta-60-3x9";

fn script(events: &[&str]) -> Script {
    let events = events.iter().map(|text| text.parse().unwrap());
    Script::new(workout(KEY).unwrap(), Vec::new(), None, events.collect())
}

#[test]
fn a_second_is_the_same_wherever_the_ride_begins() {
    let (mut a, mut b) = (script(&[]), script(&[]));
    a.at(100.);
    for seconds in [1943.4, 12.1, 3599.9] {
        let (a, b) = (a.at(seconds), b.at(seconds));
        assert_eq!((a.power, a.cadence, a.heart), (b.power, b.cadence, b.heart));
        assert_eq!(a.ridden, b.ridden);
    }
    let end = a.at(1e9);
    assert!(end.over && !end.paused && end.ridden.len() == 3600);
}

#[test]
fn the_ride_is_over_with_its_last_second() {
    let mut script = script(&[]);
    // so hard that nobody sits up in the last minutes for the sake of it
    script.command(Command::Scale(50), 0.);
    let (before, late) = (script.at(3590.), script.at(3599.99));
    assert!(before.pose != Position::Recovery && late.pose == Position::Recovery);
    assert!(!late.over && late.step.map(|step| step.remaining_s) == Some(1));
    let end = script.at(3600.);
    assert!(end.over && !end.paused && end.ridden.len() == 3600);
    assert_eq!(end.step.map(|step| step.remaining_s), Some(0));
    // time comes in thirtieths of a second, which do not add up
    let nearly = 3600. - 1e-7;
    assert!(script.at(nearly).over && script.past(nearly).ended_s.is_none());
    // nobody has stopped pedalling before that
    let [last, before] = [&end, &late].map(|tick| tick.power.value.unwrap());
    assert!((last - before).abs() < 20., "{last} after {before}");
}

#[test]
fn a_ride_that_is_over_is_told_from_its_rows() {
    let past = script(&[]).past(1e9);
    assert_eq!((past.ended_s, past.riding_s), (None, 3600));
    assert_eq!(past.held, Some(Held::Sets { held: 3, of: 3 }));
    assert_eq!((past.ridden.len(), past.heart.len()), (3600, 3600));
    assert!(past.ridden.iter().chain(&past.heart).all(Option::is_some));
    assert!((60. ..80.).contains(&past.load.unwrap()) && !past.barely);
    // ended in the second set, after a pause that is no part of it
    let past = script(&["pause:500-560", "heart:0-"]).past(2060.);
    assert_eq!((past.ended_s, past.riding_s), (Some(2000), 2000));
    assert_eq!(past.held, Some(Held::Sets { held: 1, of: 3 }));
    assert_eq!((past.ridden.len(), past.heart_mean), (2000, None));
    assert!(past.heart.iter().all(Option::is_none) && !past.barely);
}

#[test]
fn before_the_first_hard_step_is_over_there_is_nothing_to_count() {
    let script = script(&[]);
    // the first step of 95 per cent lasts from 960 to 1080
    assert!(script.past(40.).barely && script.past(1079.).barely);
    assert!(!script.past(1080.).barely);
    // where minutes count it is the first of them
    let endurance = workout("en-hold-60-45").unwrap();
    let script = Script::new(endurance, Vec::new(), None, Vec::new());
    assert!(script.past(59.).barely && !script.past(60.).barely);
    let whole = Held::Seconds {
        held: 3600,
        of: 3600,
    };
    assert_eq!(script.past(1e9).held, Some(whole));
}

#[test]
fn what_was_skipped_is_a_gap_in_the_ride_that_is_over() {
    let mut script = script(&[]);
    script.command(Command::SkipStep, 1010.);
    let past = script.past(1e9);
    assert_eq!((past.ended_s, past.ridden.len()), (None, 3600));
    assert_eq!(past.held, Some(Held::Sets { held: 2, of: 3 }));
    assert_eq!(past.riding_s, 3600 - 70);
    for values in [&past.ridden, &past.heart] {
        assert!(values[1009].is_some() && values[1080].is_some());
        assert!(values[1010..1080].iter().all(Option::is_none));
    }
    // what is left when the rest is skipped is a gap too
    script.command(Command::SkipStep, 3500.);
    let past = script.past(1e9);
    assert_eq!((past.ended_s, past.ridden.len()), (None, 3600));
    assert!(past.ridden[3599].is_none());
}

#[test]
fn a_step_knows_where_its_target_goes() {
    let mut script = script(&[]);
    let mut ways = |second| {
        let tick = script.at(second);
        [tick.step, tick.next].map(|own| own.map(|step| step.way()))
    };
    // the warm-up climbs and then stays, and the last step falls
    assert_eq!(ways(10.), [Some(1), Some(0)]);
    assert_eq!(ways(700.), [Some(0); 2]);
    assert_eq!(ways(3030.), [Some(0), Some(-1)]);
    assert_eq!(ways(3300.), [Some(-1), None]);
}

#[test]
fn the_rider_holds_the_target_and_works_for_it() {
    let mut script = script(&[]);
    // the second of two minutes at 95 per cent, late in the second block
    let tick = script.at(1943.5);
    assert_eq!(tick.target_w.map(f64::round), Some(257.));
    assert_eq!(
        tick.step.map(|step| (step.duration_s, step.remaining_s)),
        Some((120, 97))
    );
    let next = tick.next.unwrap();
    assert_eq!(
        (next.duration_s, next.start_w.map(f64::round)),
        (60, Some(284.))
    );
    for second in (960..3000).step_by(7) {
        let tick = script.at(f64::from(second));
        let (power, target) = (tick.power.value.unwrap(), tick.target_w.unwrap());
        let cadence = tick.cadence.value.unwrap();
        let settled = tick
            .step
            .is_some_and(|step| step.duration_s - step.remaining_s > 6);
        assert!(
            !settled || (power - target).abs() < 25.,
            "{power} for {target} at {second}"
        );
        assert!((60. ..110.).contains(&cadence), "{cadence} at {second}");
    }
    let heart = |script: &mut Script, at| script.at(at).heart.value.unwrap();
    assert!(heart(&mut script, 1900.) > heart(&mut script, 600.) + 15.);
    assert!((150. ..175.).contains(&heart(&mut script, 1943.)));
}

#[test]
fn a_measured_ride_is_shown_as_it_was() {
    let measured: Vec<_> = (0..100).map(|i| [100. + f64::from(i), 80., 120.]).collect();
    let mut script = Script::new(workout(KEY).unwrap(), measured, None, Vec::new());
    let tick = script.at(50.95);
    assert_eq!((tick.power.value, tick.ridden.len()), (Some(148.), 50));
    assert!((tick.average_w.unwrap() - 124.5).abs() < 1e-3);
    // and then the script goes on from there
    let after = script.at(103.95).heart.value.unwrap();
    assert!((after - 120.).abs() < 3., "{after}");
    assert_eq!(script.at(1943.95).label.as_ref(), "Threshold 2 of 3");
}

#[test]
fn power_wanders_around_the_target() {
    let script = script(&[]);
    // by how much it is missed in a second, later than so long after the last new target
    let miss = |second: usize| {
        (script.rows[second - 2..=second]
            .iter()
            .map(|row| row.power)
            .sum::<f64>()
            / 3.)
            - 270. * script.course.share_at(second as u32).unwrap()
    };
    let steady = |second: &usize| {
        let share = |second: usize| script.course.share_at(second as u32);
        (second - 15..*second).all(|own| share(own) == share(*second))
    };
    let typical = |shares: Range<f64>| {
        let own = (15..3600).filter(steady);
        let own =
            own.filter(|&second| shares.contains(&script.course.share_at(second as u32).unwrap()));
        let misses: Vec<_> = own.map(miss).collect();
        assert!(misses.len() > 300);
        (misses.iter().map(|miss| miss * miss).sum::<f64>() / misses.len() as f64).sqrt()
    };
    let (low, high) = (typical(0. ..0.75), typical(0.9..2.));
    assert!(
        (3. ..8.).contains(&low) && (3. ..8.).contains(&high),
        "{low} {high}"
    );
    assert!(high > 1.15 * low, "{low} {high}");
    // slowly: after ten seconds it is still on the same side more often than not
    let own = (25..3600).filter(steady);
    let same: Vec<_> = own
        .map(|second| miss(second) * miss(second - 10) > 0.)
        .collect();
    let share = same.iter().filter(|own| **own).count() as f64 / same.len() as f64;
    assert!(share > 0.6, "{share}");
}

#[test]
fn a_step_up_goes_a_little_too_far() {
    let script = script(&[]);
    let targets: Vec<_> = (0..3600).map(|own| script.course.share_at(own)).collect();
    let targets = targets.windows(2).enumerate();
    let ups = targets.filter(|(_, own)| own[1].unwrap() > own[0].unwrap() + 0.15);
    let mut count = 0;
    for (second, own) in ups {
        let jump = 270. * (own[1].unwrap() - own[0].unwrap());
        let brakes = script.rows[second + 1..second + 12]
            .iter()
            .map(|row| row.brake);
        let over = brakes.fold(0., f64::max) - 270. * own[1].unwrap();
        assert!(
            (0.04..0.15).contains(&(over / jump)),
            "{over} W after {jump} W"
        );
        assert!((script.rows[second + 12].brake - 270. * own[1].unwrap()).abs() < 1.);
        count += 1;
    }
    assert!(count > 2);
}

#[test]
fn a_step_that_only_changes_the_cadence_is_no_step() {
    // from 10:00 to 16:00 the target is 70 per cent, in six steps of the file
    let mut script = script(&[]);
    let step = script.at(700.).step.unwrap();
    assert_eq!((step.duration_s, step.remaining_s), (360, 260));
}

#[test]
fn a_pause_holds_the_workout_and_not_the_clock() {
    let mut script = script(&["pause:1000-1030"]);
    let (at, after) = (script.at(1010.), script.at(1040.));
    assert!(at.paused && at.ridden.len() == 1000 && at.cadence.value == Some(0.));
    assert!(!after.paused && after.ridden.len() == 1010);
    // the sensors go on
    assert!(at.cadence_before.iter().all(Option::is_some));
    assert_eq!(at.cadence_before.last(), Some(&Some(0.)));
    assert!(script.at(1025.).heart.value < at.heart.value);
    // what has been ridden so far
    let totals = at.totals;
    assert!(
        after.totals.work_kj > totals.work_kj && (0.5..0.75).contains(&totals.intensity.unwrap())
    );
    assert!((140. ..190.).contains(&totals.work_kj), "{totals:?}");
    // and by hand
    script.command(Command::TogglePause, 1040.);
    assert!(
        script.at(1041.).paused && script.at(2000.).ridden.len() == script.at(1041.).ridden.len()
    );
    script.command(Command::TogglePause, 1050.);
    assert!(!script.at(1051.).paused);
}

#[test]
fn sensors_get_lost_and_riders_tire() {
    let mut script = script(&["heart:1920-", "off:1900-1950:0.9"]);
    // for a moment it may only be late
    let (before, late) = (script.at(1919.9), script.at(1924.));
    assert_eq!(
        (late.heart.value, late.heart.lost),
        (before.heart.value, None)
    );
    // nothing has come since then, and the trainer goes on
    assert_eq!(late.came.of(Sensor::Heart).last(), Some(&1919.));
    assert_eq!(late.came.of(Sensor::Power).last(), Some(&1924.));
    let tick = script.at(1940.);
    assert_eq!((tick.heart.value, tick.heart.lost), (None, Some(20.)));
    assert!(tick.heart_before.last().unwrap().is_none());
    assert!((tick.power.value.unwrap() - 0.9 * 256.5).abs() < 15.);
}

#[test]
fn a_step_that_is_skipped_leaves_a_gap() {
    let mut script = script(&[]);
    let steps = script.at(1010.).step.unwrap().remaining_s as usize;
    script.command(Command::SkipStep, 1010.);
    let tick = script.at(1020.5);
    assert_eq!(tick.ridden.len(), 1010 + steps + 10);
    assert!(tick.ridden[1009].is_some() && tick.ridden[1010 + steps].is_some());
    assert!(tick.ridden[1010..1010 + steps].iter().all(Option::is_none));
    assert!(tick.average_w.is_some());
    // a pause right after it does not bring the step back
    script.command(Command::SkipStep, 1020.);
    script.command(Command::TogglePause, 1020.);
    let begins = script.at(1021.).ridden.len();
    assert!(begins > 1030 + steps);
    // beyond the last step the ride is over
    for _ in 0..40 {
        script.command(Command::SkipStep, 1025.);
    }
    assert!(script.at(1026.).over);
}

#[test]
fn a_harder_workout_is_harder_from_now_on() {
    let mut script = script(&[]);
    let before = script.at(1500.);
    script.command(Command::Scale(10), 1500.);
    let after = script.at(1500.);
    assert_eq!((after.scale, after.plan.duration_s()), (110, 3600));
    let watts = |tick: &Tick| tick.target_w.unwrap();
    assert!((watts(&after) / watts(&before) - 1.1).abs() < 1e-3);
    // what was asked before now stays
    assert_eq!(after.plan.steps[..8], before.plan.steps[..8]);
    assert_ne!(after.plan.steps[8], before.plan.steps[8]);
    assert_eq!(after.ridden, before.ridden);
    script.command(Command::Scale(90), 1500.);
    assert_eq!(script.at(1500.).scale, 150);
}
