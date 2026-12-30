//! What a ride on the engine tells the screen.
use super::*;
use crate::{
    feed::{
        event::Event,
        past::positions,
        script::{self, Script},
    },
    scratch,
    target::{Miss, Rule, off},
};
use std::time::{Duration, Instant};
use takeapull_core::{
    session::{Sensor as SensorKind, SessionSummary},
    workout::{Origin, Step, StepRole, TargetKind},
};
use takeapull_ride::in_memory::{InMemory, by_the_clock};
use takeapull_store::read_session;

pub const KEY: &str = "th-delta-60-3x9";
pub const FTP: u32 = 270;

pub fn live(key: &str, events: &[&str]) -> Live {
    let events: Vec<Event> = events.iter().map(|own| own.parse().unwrap()).collect();
    let workout = script::workout(key).unwrap();
    let mut live = simulated(workout, &events, false);
    live.begin(None, Beside::default()).unwrap();
    live
}

pub fn simulated(workout: Workout, events: &[Event], paced: bool) -> Live {
    let simulator = Simulator::new(FTP, events).unwrap();
    let known = simulator.known();
    Live::simulated(workout, FTP, simulator, known, paced, None).unwrap()
}

/// Goes on in frames, and looks at every one of them.
fn ride(live: &mut Live, seconds: f64, mut look: impl FnMut(&Tick)) {
    for _ in 0..(seconds * 30.).round() as u32 {
        live.go_on(1. / 30.);
        look(&live.at());
    }
}

#[test]
fn it_waits_for_the_first_pedal_stroke_and_then_tells_what_a_script_tells() {
    let mut live = live(KEY, &[]);
    let before = live.at();
    assert!(before.waits && !before.paused && before.ridden.is_empty() && !before.over);
    let mut waited = 0;
    ride(&mut live, 3., |tick| waited += u32::from(tick.waits));
    // he sits for two seconds before he pedals
    assert!((60..=80).contains(&waited), "{waited}");
    live.go_to(1943.5);
    let tick = live.at();
    let mut script = Script::new(script::workout(KEY).unwrap(), Vec::new(), None, Vec::new());
    let told = script.at(1943.5);
    assert_eq!(tick.seconds.floor(), 1943.);
    assert_eq!((tick.step, tick.next), (told.step, told.next));
    assert_eq!((&tick.label, &tick.name), (&told.label, &told.name));
    assert_eq!(tick.target_w, told.target_w);
    assert_eq!(tick.ridden.len(), told.ridden.len());
    assert_eq!((tick.pose, tick.scale), (told.pose, told.scale));
    assert_eq!(tick.cadence_before.len(), told.cadence_before.len());
    assert!(tick.brake == Brake::Holds && tick.ridden.iter().all(Option::is_some));
    let near = |a: Reading, b: Reading| (a.value.unwrap() - b.value.unwrap()).abs();
    assert!(near(tick.power, told.power) < 40. && near(tick.cadence, told.cadence) < 12.);
}

#[test]
fn every_reading_is_noticed_and_the_numbers_change_once_a_second() {
    let mut live = live(KEY, &[]);
    live.go_to(60.);
    let mut changes = [0; 3];
    let mut last = live.at();
    ride(&mut live, 10., |tick| {
        let values = |own: &Tick| [own.power, own.cadence, own.heart].map(|own| own.value);
        for (i, own) in values(tick).iter().enumerate() {
            assert!(own.is_some());
            if values(&last)[i] != *own {
                changes[i] += 1;
                // all of them with the second in which they were recorded
                assert_eq!(tick.ridden.len(), last.ridden.len() + 1);
            }
        }
        last = tick.clone();
    });
    assert!(
        changes[0] > 5 && changes.iter().all(|own| *own <= 10),
        "{changes:?}"
    );
    // the trainer sends twice a second and the strap once, in between
    let came = |sensor| {
        let at = last.came.of(sensor);
        assert!(*at.last().unwrap() <= last.came.now && at[0] > last.came.now - 8.);
        let apart: Vec<_> = at.windows(2).map(|own| own[1] - own[0]).collect();
        (at.len(), apart)
    };
    for (sensor, count, every) in [(Sensor::Power, 16, 0.5), (Sensor::Heart, 8, 1.)] {
        let (many, apart) = came(sensor);
        assert_eq!(many, count);
        assert!(
            apart.iter().all(|own| (own - every).abs() < 0.01),
            "{apart:?}"
        );
    }
    assert_eq!(came(Sensor::Power), came(Sensor::Cadence));
}

#[test]
fn a_link_that_drops_leaves_no_reading_behind() {
    let mut live = live(KEY, &["heart:20-24"]);
    live.go_to(19.9);
    assert!(live.at().came.of(Sensor::Heart).len() > 5);
    live.go_to(21.5);
    assert!(live.at().came.of(Sensor::Heart).is_empty());
    assert!(!live.at().came.of(Sensor::Power).is_empty());
    live.go_to(32.);
    let tick = live.at();
    // what came before it is not back
    let first = tick.came.of(Sensor::Heart)[0];
    assert!(tick.came.now - first < 8. && first > tick.came.now - tick.seconds + 24.);
}

#[test]
fn the_pedals_pause_it_and_go_on_with_it() {
    let mut live = live(KEY, &["pause:100-130"]);
    live.go_to(110.);
    let tick = live.at();
    assert!(tick.paused && tick.goes_on == GoesOn::ByPedals && tick.power.value == Some(0.));
    let totals = tick.totals;
    assert!(totals.work_kj > 5. && totals.weighted_w.is_some());
    let stood = tick.ridden.len();
    assert!((101..=106).contains(&stood), "{stood}");
    live.go_to(127.);
    let later = live.at();
    // time stands still, the sensors go on
    assert_eq!((later.ridden.len(), later.step), (stood, tick.step));
    assert!(later.came.now > tick.came.now + 16. && later.cadence_before.len() == 127);
    assert!(later.came.of(Sensor::Heart).len() >= 7);
    live.go_to(140.);
    let after = live.at();
    assert!(!after.paused && after.totals.work_kj > totals.work_kj);
    // the legs let go a few seconds before it
    let pause = after.pauses[0];
    assert_eq!((after.pauses.len(), pause.to), (1, stood as u32));
    assert!((99..=102).contains(&pause.from), "{pause:?}");
    assert_eq!(
        after.since_pause(),
        Some((after.ridden.len() - stood) as u32)
    );
}

#[test]
fn a_key_pauses_skips_and_scales() {
    let mut live = live(KEY, &[]);
    live.go_to(1010.);
    let step = live.at().step.unwrap();
    live.command(Command::TogglePause);
    ride(&mut live, 2., |_| {});
    let tick = live.at();
    assert!(tick.paused && tick.goes_on == GoesOn::ByKey);
    live.command(Command::Scale(3));
    live.command(Command::SkipStep);
    ride(&mut live, 1., |_| {});
    let skipped = live.at();
    assert_eq!(skipped.scale, 103);
    assert_eq!(skipped.ridden.len() as u32, step.begins_s + step.duration_s);
    assert_ne!(skipped.step, Some(step));
    live.command(Command::TogglePause);
    ride(&mut live, 10., |_| {});
    let after = live.at();
    assert!(!after.paused && after.ridden.len() > skipped.ridden.len() + 7);
    // what was skipped is a gap
    assert!(after.ridden[1015..1070].iter().all(Option::is_none));
    // and what was asked before is as it was
    assert_eq!(after.plan.steps[0].power, tick.plan.steps[0].power);
}

#[test]
fn steps_that_ask_for_the_same_are_skipped_as_one() {
    // from 10:00 to 16:00 the target is 70 per cent, in six steps of the file
    let mut live = live(KEY, &[]);
    live.go_to(700.);
    live.command(Command::SkipStep);
    ride(&mut live, 0.2, |_| {});
    let tick = live.at();
    assert_eq!((tick.ridden.len(), tick.step.unwrap().begins_s), (960, 960));
}

#[test]
fn a_lost_sensor_is_lost_and_comes_back() {
    let mut live = live(KEY, &["heart:200-230", "power:300-320"]);
    live.go_to(199.);
    assert!(live.at().heart.lost.is_none());
    live.go_to(215.);
    let tick = live.at();
    let silent = tick.heart.lost.unwrap();
    assert!(
        tick.heart.value.is_none() && (14. ..17.).contains(&silent),
        "{silent}"
    );
    assert!(!tick.paused && tick.power.value.is_some());
    assert!(tick.heart_before.last().unwrap().is_none());
    live.go_to(240.);
    assert!(live.at().heart.lost.is_none() && live.at().heart.value.is_some());
    // without the trainer nobody rides on
    live.go_to(310.);
    let tick = live.at();
    assert!(tick.paused && tick.goes_on == GoesOn::WithTrainer && tick.may_brake);
    assert!(tick.power.lost.is_some() && tick.cadence.lost.is_some());
    live.go_to(330.);
    let tick = live.at();
    assert!(!tick.paused && tick.power.lost.is_none() && tick.cadence.value.is_some());
}

/// What a pause says at some seconds of the task's clock, on a ride with these events: what ends it, and that the
/// trainer may still brake.
fn pauses(live: &mut Live, at: &[f64]) -> Vec<Option<(GoesOn, bool)>> {
    let says = |tick: &Tick| {
        assert!(tick.paused || !tick.may_brake);
        tick.paused.then_some((tick.goes_on, tick.may_brake))
    };
    at.iter()
        .map(|own| {
            live.go_to(*own);
            says(&live.at())
        })
        .collect()
}

#[test]
fn without_the_trainer_nothing_ends_a_pause_and_it_may_brake() {
    use GoesOn::*;
    let gone = Some((WithTrainer, true));
    // he pedals all the while, and goes on with it
    let mut live = self::live(KEY, &["power:300-320"]);
    assert_eq!(
        pauses(&mut live, &[299., 302., 318., 326.]),
        [None, gone, gone, None]
    );
    // his legs stand still when it is back
    let mut live = self::live(KEY, &["power:300-320", "pause:305-340"]);
    let by_pedals = Some((ByPedals, false));
    assert_eq!(
        pauses(&mut live, &[318., 330., 350.]),
        [gone, by_pedals, None]
    );
    // a pause of his own, and the key does nothing meanwhile
    let mut live = self::live(KEY, &["power:300-320"]);
    live.go_to(295.);
    live.command(Command::TogglePause);
    let by_key = Some((ByKey, false));
    assert_eq!(pauses(&mut live, &[298., 305.]), [by_key, gone]);
    live.command(Command::TogglePause);
    assert_eq!(pauses(&mut live, &[310., 318., 330.]), [gone, gone, by_key]);
    // the strap has no part in it
    let mut live = self::live(KEY, &["heart:300-320"]);
    assert_eq!(pauses(&mut live, &[299., 302., 318., 326.]), [None; 4]);
}

#[test]
fn a_trainer_that_had_no_target_brakes_for_nobody() {
    use GoesOn::WithTrainer;
    let events: Vec<Event> = vec!["power:20-60".parse().unwrap()];
    for (step, may_brake) in [
        (Step::free(StepRole::Recovery, 600), false),
        (
            Step::steady(StepRole::Work, 600, TargetKind::Watts, 200.),
            true,
        ),
    ] {
        let mut workout = Workout::new(Origin::UserCreated);
        workout.push(step);
        let mut live = simulated(workout, &events, false);
        live.begin(None, Beside::default()).unwrap();
        assert_eq!(
            pauses(&mut live, &[15., 40.]),
            [None, Some((WithTrainer, may_brake))]
        );
    }
}

/// What is said until the ride has begun, each thing once.
fn before_the_first_stroke(live: &mut Live) -> Vec<(GoesOn, bool)> {
    let mut said = Vec::new();
    while live.at().waits {
        let tick = live.at();
        let own = (tick.goes_on, tick.may_brake);
        if said.last() != Some(&own) {
            said.push(own);
        }
        live.go_on(1. / 30.);
    }
    said
}

#[test]
fn a_trainer_that_goes_before_the_first_stroke_is_looked_for_too() {
    use GoesOn::*;
    // he sits until 30, and it is gone before it is asked for anything
    let mut live = self::live(KEY, &["pause:0-30", "power:0-20"]);
    let said = before_the_first_stroke(&mut live);
    assert_eq!(
        said[said.len() - 2..],
        [(WithTrainer, false), (ByPedals, false)]
    );
    assert!(said.iter().all(|own| !own.1), "{said:?}");
    // it has taken what it is asked for until the first stroke, if that is next to nothing
    let mut live = self::live(KEY, &["pause:0-30"]);
    ride(&mut live, 10., |tick| {
        assert!(tick.waits && !tick.may_brake)
    });
    live.unlink(10.);
    let said = before_the_first_stroke(&mut live);
    assert_eq!(said[..2], [(ByPedals, false), (WithTrainer, true)]);
    assert_eq!(said.last(), Some(&(ByPedals, false)));
}

#[test]
fn a_ride_can_be_ended_while_the_trainer_is_gone() {
    let mut live = live(KEY, &["power:300-900"]);
    assert_eq!(
        pauses(&mut live, &[310.]),
        [Some((GoesOn::WithTrainer, true))]
    );
    live.end();
    ride(&mut live, 0.5, |_| {});
    assert!(live.at().over);
    let own = live.recorded().unwrap();
    assert_eq!(own.over.session.unwrap().0.completed, Some(false));
}

#[test]
fn it_is_over_with_its_last_second_and_everything_is_told() {
    let mut live = live("tp-pull-30-3x4", &["pause:400-420"]);
    let mut last = 0;
    let mut frames = 0;
    live.go_to(1800.);
    while !live.at().over {
        live.go_on(1. / 30.);
        let tick = live.at();
        if !tick.over {
            assert!(tick.ridden.len() >= last && tick.step.unwrap().remaining_s > 0);
            last = tick.ridden.len();
        }
        frames += 1;
        assert!(frames < 30 * 60);
    }
    assert_eq!(last, 1799);
    let own = live.recorded().unwrap();
    let (session, summary) = own.over.session.unwrap();
    assert_eq!(session.completed, Some(true));
    assert_eq!(session.elapsed_s, Some(own.rows.len() as u32));
    assert_eq!(summary, SessionSummary::from_rows(Some(FTP), &own.rows));
    assert_eq!(positions(live.workout(), &own.rows).last(), Some(&1800));
    // a pause and the way out of it
    assert!(own.over.events.len() >= 3);
    assert!(live.recorded().is_none() && !live.at().over);
}

#[test]
fn whoever_goes_back_before_the_first_stroke_has_ridden_nothing() {
    let mut live = live(KEY, &[]);
    ride(&mut live, 0.5, |_| {});
    live.end();
    ride(&mut live, 0.5, |_| {});
    assert!(live.at().over);
    assert!(live.recorded().unwrap().over.session.is_none());
    // and the next ride begins
    live.begin(None, Beside::default()).unwrap();
    live.go_to(20.);
    assert_eq!(live.at().ridden.len(), 20);
    live.end();
    ride(&mut live, 0.2, |_| {});
    let own = live.recorded().unwrap();
    assert_eq!(own.over.session.unwrap().1.riding_s, own.rows.len() as u64);
}

#[test]
fn every_workout_of_the_library_can_be_ridden_by_everybody() {
    for own in takeapull_store::open_library_workouts() {
        for ftp in (50..=600).step_by(10) {
            let plan = RidePlan::new(own.workout.clone(), ftp, 100, most_w(ftp));
            assert!(plan.is_ok(), "{} at {ftp} W: {plan:?}", own.key);
        }
    }
}

#[test]
fn a_trainer_that_refuses_the_target_is_ridden_all_the_same() {
    let mut live = live(KEY, &["erg-off:0-400"]);
    let mut held = Vec::new();
    for at in [30., 300., 500.] {
        live.go_to(at);
        let tick = live.at();
        assert!(!tick.paused && tick.power.lost.is_none() && tick.target_w.is_some());
        held.push(tick.brake);
    }
    // it does so again as soon as it can
    assert_eq!(held, [Brake::Refuses, Brake::Refuses, Brake::Holds]);
}

#[test]
fn a_trainer_that_is_deaf_does_not_answer_and_has_refused_nothing() {
    let mut live = live(KEY, &["deaf:30-"]);
    let mut said = Vec::new();
    live.go_to(30.);
    ride(&mut live, 400., |tick| {
        if said.last() != Some(&tick.brake) {
            said.push(tick.brake);
        }
    });
    assert_eq!(said, [Brake::Holds, Brake::Silent]);
}

#[test]
fn a_trainer_that_comes_back_or_goes_on_after_a_pause_does_not_refuse() {
    let mut live = live(KEY, &["power:100-120", "pause:200-230"]);
    let mut refuses = 0;
    live.begin(None, Beside::default()).unwrap();
    ride(&mut live, 300., |tick| {
        refuses += i32::from(tick.brake != Brake::Holds)
    });
    assert_eq!(refuses, 0);
}

#[test]
fn a_workout_above_the_cap_is_refused_and_nobody_waits_for_it() {
    let mut workout = Workout::new(Origin::UserCreated);
    workout.push(Step::steady(StepRole::Work, 60, TargetKind::PctFtp, 300.));
    let mut own = simulated(workout.clone(), &[], false);
    let refused = own.refusal();
    assert_eq!(
        refused,
        Some(PlanError::AboveCap {
            peak_w: 810,
            cap_w: 675
        })
    );
    assert_eq!(own.begin(None, Beside::default()).err(), refused);
    own.go_on(5.);
    assert!(!own.at().waits && own.recorded().is_none());
    // 400 W are nobody's limit
    own.take(workout, 130);
    assert!(own.refusal().is_none() && own.begin(None, Beside::default()).is_ok());
}

#[test]
fn closing_tells_whether_the_trainer_has_let_go() {
    for (events, has_let_go) in [(&[][..], true), (&["deaf:20-"], false)] {
        let mut live = live(KEY, events);
        live.go_to(40.);
        assert_eq!(live.close(), has_let_go);
        // with the second that was under way
        assert_eq!(live.recorded().unwrap().rows.len(), 41);
        // there is nothing more to let go of
        assert!(live.close());
    }
}

/// In both the target comes in over five seconds, and the screen names all of it from the first one on.
#[test]
fn the_first_seconds_are_told_like_those_after_a_pause() {
    let rule = Rule {
        off: 5.,
        off_after: 3.,
        on: 3.,
        on_after: 1.,
        settles: 5.,
    };
    let workout = script::workout(KEY).unwrap();
    let mut script = Script::new(workout, Vec::new(), None, Vec::new());
    let mut live = live(KEY, &["pause:100-120"]);
    let before = live.at();
    assert!(before.waits && before.brake == Brake::Holds);
    for to in [0., 100.] {
        live.go_to(to);
        while to > 0. && !live.at().paused {
            live.go_on(1. / 30.);
        }
        let from = live.at().ridden.len() as u32;
        let (mut miss, mut seconds) = (Miss::default(), 0);
        let mut most = 0.;
        while seconds < 10 {
            live.go_on(1. / 30.);
            let tick = live.at();
            let target = tick.target_w.unwrap();
            // all of it, and not the part that the trainer is asked for
            let asked = script.at(tick.ridden.len() as f64).target_w;
            assert_eq!(Some(target), asked);
            assert!(tick.brake == Brake::Holds, "from {from} after {seconds} s");
            if tick.waits || tick.paused {
                assert!(off(tick.power.value, &tick, rule).is_none());
                continue;
            }
            let own = off(tick.power.value, &tick, rule);
            assert_eq!(
                miss.go_on(own, tick.seconds, rule),
                None,
                "from {from} after {seconds} s"
            );
            most = f64::max(most, tick.power.value.unwrap_or_default() / target);
            seconds = tick.ridden.len() as u32 - from;
        }
        assert!((0.9..1.2).contains(&most), "{most}");
    }
}

#[test]
fn an_engine_on_a_thread_ends_the_ride_when_nobody_wants_it_any_more() {
    let mut live = simulated(script::workout(KEY).unwrap(), &[], true);
    live.begin(None, Beside::default()).unwrap();
    let begins = Instant::now();
    while live.at().waits && begins.elapsed().as_secs() < 20 {
        std::thread::sleep(Duration::from_millis(10));
        live.go_on(0.);
    }
    assert!(!live.at().waits);
    drop(live);
    assert!(begins.elapsed().as_secs() < 20);
}

/// A ride on the thread of the window's engine, and the trainer holds its target.
fn ride_on(devices: &InMemory, store: Option<Store>) -> Live {
    let workout = script::workout(KEY).unwrap();
    let mut live = Live::real(workout, FTP, |_| devices.connections(), None).unwrap();
    devices.wait_for_both();
    live.begin(store, Beside::default()).unwrap();
    let begins = Instant::now();
    while live.at().waits || !devices.holds() {
        assert!(begins.elapsed().as_secs() < 10);
        std::thread::sleep(Duration::from_millis(10));
        live.go_on(0.);
    }
    // the trainer has answered
    std::thread::sleep(Duration::from_millis(200));
    live
}

/// How long the end of a link blocks its thread on Windows.
const BLOCKS: Duration = Duration::from_secs(30);

/// The link to `lost` drops, and then blocks its thread.
fn ride_beside_a_link_that_blocks(lost: SensorKind, other: SensorKind) {
    let devices = InMemory::start(BLOCKS);
    let mut live = ride_on(&devices, None);
    let state = live.crew.state.clone();
    devices.lose(lost, &state);
    assert_eq!(state.borrow().trainer.unsure, lost == SensorKind::Trainer);
    devices.loses_nothing(other, Duration::from_secs(3));
    live.go_on(0.);
    // without a strap the ride goes on
    assert_eq!(live.at().paused, lost == SensorKind::Trainer);

    // the end waits for the trainer, and for no link
    let begins = Instant::now();
    assert_eq!(live.close(), lost == SensorKind::HeartRate);
    assert_eq!(devices.holds(), lost == SensorKind::Trainer);
    assert!(begins.elapsed().as_secs() < 5);
}

#[test]
fn a_trainer_that_answers_no_more_is_ridden_on_and_the_end_says_so() {
    by_the_clock(ride_on_without_an_answer);
}

fn ride_on_without_an_answer() {
    let devices = InMemory::start(BLOCKS);
    let mut live = ride_on(&devices, None);
    devices.fall_silent();
    live.command(Command::Scale(1));
    // longer than it may take to answer, and than the screen takes to say so
    for sensor in [SensorKind::Trainer, SensorKind::HeartRate] {
        devices.loses_nothing(sensor, Duration::from_secs(5));
    }
    live.go_on(0.);
    let tick = live.at();
    assert!(!tick.paused && tick.power.lost.is_none());
    // what it holds nobody knows, and not that it is nothing
    assert_eq!(tick.brake, Brake::Silent);

    // the ride is over, and the summary knows that the trainer may still brake
    let begins = Instant::now();
    live.end();
    while !live.holds() {
        assert!(begins.elapsed().as_secs() < 5);
        std::thread::sleep(Duration::from_millis(10));
        live.go_on(0.);
    }
    assert!(!live.close());
    assert!(begins.elapsed().as_secs() < 5);
}

#[test]
fn the_make_of_the_devices_is_asked_for_after_the_ride_and_not_on_the_way_out() {
    for closes in [false, true] {
        let store = scratch::store("make");
        let devices = InMemory::start(BLOCKS);
        let mut live = ride_on(&devices, Some(store.clone()));
        live.end();
        if closes {
            live.close();
        }
        let over = loop {
            live.go_on(0.);
            match live.recorded() {
                Some(own) => break own.over,
                None => std::thread::sleep(Duration::from_millis(10)),
            }
        };
        let dir = over.dir.unwrap();
        let model = || read_session(&dir).unwrap().session.setup.trainer_model;
        let begins = Instant::now();
        while !closes && model().is_none() {
            assert!(begins.elapsed().as_secs() < 5);
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(model().is_none(), closes);
    }
}

#[test]
fn a_strap_whose_link_blocks_takes_nothing_from_the_trainer() {
    by_the_clock(|| ride_beside_a_link_that_blocks(SensorKind::HeartRate, SensorKind::Trainer));
}

#[test]
fn a_trainer_whose_link_blocks_takes_nothing_from_the_strap() {
    by_the_clock(|| ride_beside_a_link_that_blocks(SensorKind::Trainer, SensorKind::HeartRate));
}

#[test]
fn whoever_takes_the_way_out_does_not_have_to_close_anything() {
    let mut live = live(KEY, &[]);
    live.go_to(40.);
    let way_out = live.way_out();
    // from the thread that hears the system ask for the end
    std::thread::spawn(move || way_out.take()).join().unwrap();
    live.go_on(0.5);
    assert_eq!(live.recorded().unwrap().rows.len(), 41);
    assert!(live.close());
    // nobody rides any more, and there is nothing to end
    live.way_out().take();
    super::WayOut::default().take();
}
