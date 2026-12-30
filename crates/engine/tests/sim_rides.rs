//! Whole rides on the simulator, on tokio's paused clock: the engine and
//! the simulated devices run as tasks, as they do in the app, and an hour
//! takes a fraction of a second.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use takeapull_core::device::PowerRange;
use takeapull_core::session::{
    Background, EndReason, EventType, Held, MemorySink, PauseCause, PowerSource, Recorded, Sensor,
    SessionSummary, Setup, Source, StartTime, held, sets, step_held, step_results,
};
use takeapull_core::workout::{Category, Origin, Scaling, Step, StepRole, TargetKind, Workout};
use takeapull_engine::{
    CLOCK_GAP, DeviceLink, EngineEvent, EventKind, RideConfig, RideEnd, RideState, Sleepless,
    UserCommand, WallClock,
};
use takeapull_sim::{CadenceSensor, Fault, SimConfig, SimDevice, SimLink};

const PCT: TargetKind = TargetKind::PctFtp;
const FTP: u32 = 250;

fn secs(s: u64) -> Duration {
    Duration::from_secs(s)
}

fn fixed_clock() -> WallClock {
    Box::new(|| StartTime {
        started_at: "2026-12-10T17:00:00Z".into(),
        date: "2026-12-10".into(),
        weekday: 4,
        local_hour: 18,
    })
}

/// Warm-up ramp, three times 12 minutes at 95 % with 5 minutes between,
/// cool-down ramp: 71 minutes.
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

fn steps(steps: &[(u32, f64)]) -> Workout {
    let mut w = Workout::new(Origin::UserCreated);
    for &(seconds, pct) in steps {
        w.push(Step::steady(StepRole::Work, seconds, PCT, pct));
    }
    w
}

fn link(sim: SimLink) -> DeviceLink {
    DeviceLink {
        commands: sim.commands,
        events: sim.events,
    }
}

struct Ride {
    events: Vec<EngineEvent>,
    recorded: Recorded,
    summary: Option<takeapull_engine::RideSummary>,
}

impl Ride {
    fn event_types(&self) -> Vec<EventType> {
        self.recorded.events.iter().map(|e| e.kind).collect()
    }

    fn events_of(&self, kind: EventType) -> Vec<&takeapull_core::session::Event> {
        self.recorded
            .events
            .iter()
            .filter(|e| e.kind == kind)
            .collect()
    }
}

/// Rides `workout` on the simulator. Each `(t_s, command)` is sent as soon
/// as session second `t_s` is recorded, so it lands in second `t_s + 1`
/// and shows from row `t_s + 2`: a row holds the state its second began
/// with.
async fn ride(sim: SimConfig, workout: Workout, script: &[(u32, UserCommand)]) -> Ride {
    ride_by(sim, workout, script, None, |_| {}).await
}

/// The same with a clock that tells of sleep. `does`: what else happens as soon
/// as a session second is recorded.
async fn ride_by(
    sim: SimConfig,
    workout: Workout,
    script: &[(u32, UserCommand)],
    sleepless: Option<Sleepless>,
    does: impl Fn(u32),
) -> Ride {
    let devices = takeapull_sim::spawn(sim);
    let sink = MemorySink::new();
    let engine = takeapull_engine::Engine::new(
        RideConfig {
            workout,
            scaling: Scaling::new(FTP),
            max_target_w: Some(600),
            session_id: "sim".into(),
            source: Source::Simulator,
            setup: Setup::default(),
            background: Background::default(),
            heart_rate: devices.heart_rate.is_some(),
        },
        sink.clone(),
        fixed_clock(),
    )
    .unwrap();
    let mut handle = takeapull_engine::spawn(
        engine,
        link(devices.trainer),
        devices.heart_rate.map(link),
        sleepless,
    );
    handle.commands.send(UserCommand::Start).unwrap();
    let mut pending = script.to_vec();
    let mut events = Vec::new();
    while let Some(event) = handle.events.recv().await {
        if let EventKind::Second { sample, .. } = &event.kind {
            does(sample.t_s);
            pending.retain(|&(t_s, command)| {
                if t_s == sample.t_s {
                    handle.commands.send(command).unwrap();
                    false
                } else {
                    true
                }
            });
        }
        let done = matches!(event.kind, EventKind::Finished { .. });
        events.push(event);
        if done {
            break;
        }
    }
    let RideEnd {
        summary,
        trainer,
        heart_rate,
        ..
    } = handle.task.await.unwrap();
    // Shut the devices down, as a client does.
    drop(trainer.commands);
    drop(heart_rate.map(|h| h.commands));
    devices.task.await.unwrap();
    let recorded = sink.recorded().clone();
    // Whatever happened in the ride, the summary the engine built a row at
    // a time is the one its recorded rows give, the one the recorder was
    // handed and the one the clients get.
    if let Some(summary) = &summary {
        let from_rows = SessionSummary::from_rows(Some(FTP), &recorded.samples);
        assert_eq!(recorded.summary.as_ref(), Some(&from_rows));
        assert_eq!(summary.session_summary, from_rows);
        assert_eq!(summary.metrics, takeapull_engine::Metrics::of(&from_rows));
        assert_eq!(
            Some(from_rows.elapsed_s),
            summary.session.elapsed_s.map(u64::from)
        );
        assert_eq!(
            Some(from_rows.paused_s()),
            summary.session.pause_total_s.map(u64::from)
        );
    }
    Ride {
        events,
        recorded,
        summary,
    }
}

fn rows_numbered_without_gaps(recorded: &Recorded) -> bool {
    recorded
        .samples
        .iter()
        .enumerate()
        .all(|(i, s)| s.t_s == i as u32)
}

/// A ride of three minutes in which the computer sleeps for `sleeps` after
/// second 60, on a system whose timers stand still meanwhile. The clock that
/// tells of it is the one of the ride and all the sleep there was.
async fn ride_with_sleep(sleeps: Duration) -> Ride {
    let slept = Arc::new(Mutex::new(Duration::ZERO));
    let (from, own) = (tokio::time::Instant::now(), slept.clone());
    let clock = Box::new(move || from.elapsed() + *own.lock().unwrap());
    let does = |t_s| {
        if t_s == 60 {
            *slept.lock().unwrap() += sleeps;
        }
    };
    let workout = steps(&[(180, 80.0)]);
    ride_by(SimConfig::default(), workout, &[], Some(clock), does).await
}

#[tokio::test(start_paused = true)]
async fn a_ride_notices_that_the_computer_slept() {
    let ride = ride_with_sleep(secs(1800)).await;
    let [gap] = ride.events_of(EventType::ClockGap)[..] else {
        panic!("{:?}", ride.recorded.events);
    };
    assert!([60, 61].contains(&gap.t_s), "{gap:?}");
    assert_eq!((gap.value_from, gap.value_to), (Some(1800.0), Some(0.0)));
    let session = ride.recorded.session.as_ref().unwrap();
    let flags = session.quality_flags.as_deref();
    assert_eq!(flags, Some(&["clock_gaps".to_owned()][..]));
    // The rows know nothing of it.
    assert_eq!(session.elapsed_s, Some(180));
    assert!(rows_numbered_without_gaps(&ride.recorded));
}

#[tokio::test(start_paused = true)]
async fn a_computer_that_is_only_busy_has_not_slept() {
    // The engine is not run for a moment, however long that is short of
    // what counts as sleep. It may have looked a quarter of a second before.
    let ride = ride_with_sleep(CLOCK_GAP - Duration::from_millis(260)).await;
    assert_eq!(ride.event_types(), [EventType::Stop]);
    let session = ride.recorded.session.as_ref().unwrap();
    assert_eq!(session.quality_flags, None);
}

#[tokio::test(start_paused = true)]
async fn a_sleep_through_which_the_timers_go_on_is_told_the_same_way() {
    let from = tokio::time::Instant::now();
    // The clock of the ride goes on as well: half an hour at once.
    let jumps = |t_s| {
        if t_s == 60 {
            tokio::spawn(tokio::time::advance(secs(1800)));
        }
    };
    let clock = Box::new(move || from.elapsed());
    let workout = steps(&[(3600, 60.0)]);
    let ride = ride_by(SimConfig::default(), workout, &[], Some(clock), jumps).await;
    let [gap] = ride.events_of(EventType::ClockGap)[..] else {
        panic!("{:?}", ride.recorded.events);
    };
    assert!([60, 61].contains(&gap.t_s), "{gap:?}");
    // As long as before, and the rows are there.
    let [length, rows] = [gap.value_from, gap.value_to].map(Option::unwrap);
    assert!(
        (1800.0..=1801.0).contains(&length) && rows == length,
        "{gap:?}"
    );
    let events = &ride.recorded.events;
    assert!(events.is_sorted_by_key(|e| e.t_s), "{events:?}");
}

#[tokio::test(start_paused = true)]
async fn three_by_twelve_rides_to_the_end_and_is_recorded() {
    let workout = three_by_twelve();
    let started = std::time::Instant::now();
    let ride = ride(SimConfig::default(), workout.clone(), &[]).await;
    let took = started.elapsed();
    eprintln!("71-minute ride took {took:?}");
    assert!(took < Duration::from_secs(20), "{took:?}");

    let rec = &ride.recorded;
    assert!(rec.finished);
    assert_eq!(rec.samples.len(), 4260);
    assert!(rows_numbered_without_gaps(rec));
    let session = rec.session.as_ref().unwrap();
    assert_eq!(session.end_reason, Some(EndReason::Completed));
    assert_eq!(session.completed, Some(true));
    assert_eq!(session.completion_fraction, Some(1.0));
    assert_eq!(session.elapsed_s, Some(4260));
    assert_eq!(session.pedaling_s, Some(4260));
    assert_eq!(session.pause_count, Some(0));
    assert_eq!(session.sensor_drop_count, Some(0));
    assert_eq!(session.erg_stall_count, Some(0));
    assert_eq!(session.workout_id, Some(workout.id()));
    assert_eq!(ride.event_types(), [EventType::Stop]);

    // Every second plays the workout's target, ramps one second at a time,
    // and the first five ease in.
    let scaling = Scaling::new(FTP);
    for s in &rec.samples {
        let share = (0.6 + 0.1 * f64::from(s.t_s)).min(1.0);
        let planned = workout.target_w_at(s.t_s, scaling).unwrap() * share;
        let planned = planned.round() as u16;
        assert_eq!(s.target_power_w, Some(planned), "second {}", s.t_s);
        assert_eq!(
            s.step_index,
            workout.locate(s.t_s).map(|p| p.step_index as u32)
        );
        // The rider was pedalling before the trainer had granted control.
        assert_eq!(s.erg_on, s.t_s > 0, "second {}", s.t_s);
        assert!(!s.paused);
    }
    let starts: Vec<usize> = ride
        .events
        .iter()
        .filter_map(|e| match &e.kind {
            EventKind::StepStarted { index } => Some(*index),
            _ => None,
        })
        .collect();
    assert_eq!(starts, (0..8).collect::<Vec<_>>());

    // The rider held the targets: averages close to the plan.
    let summary = ride.summary.unwrap();
    let planned = workout.planned(scaling);
    let average = summary.metrics.average_power_w.unwrap();
    assert!(
        (average / planned.average_w.unwrap() - 1.0).abs() < 0.02,
        "{average} against {}",
        planned.average_w.unwrap()
    );
    let intensity = summary.metrics.intensity.unwrap();
    assert!(
        (intensity - planned.intensity.unwrap()).abs() < 0.03,
        "{intensity}"
    );
    // Heart rate in nearly every second, rising with the work.
    let with_hr = rec.samples.iter().filter(|s| s.hr_bpm.is_some()).count();
    assert!(with_hr >= 4250, "{with_hr}");
    let hr = |t: usize| f64::from(rec.samples[t].hr_bpm.unwrap());
    assert!(hr(600 + 700) > hr(590) + 15.0);
    assert_eq!(summary.session, *session);
}

/// The simulated trainer is late at every change of target, by about as much
/// as two seconds without power. Whoever follows it holds short efforts and
/// ramps all the same, and whoever gives a tenth less holds none.
///
/// Ten seconds of power that scatters, all that is judged of an effort of
/// 15, are now and then too low by chance. Over 60 seeds that cost 3 sets of
/// 120 at 15 seconds, one in the rising ramps and none in the others, so
/// only the 15 seconds may miss a step here.
#[tokio::test(start_paused = true)]
async fn short_efforts_are_held_on_a_trainer_that_is_late() {
    for (on_s, from, to, off_s, missed) in [
        (40, 120.0, 120.0, 20, 0),
        (30, 120.0, 120.0, 30, 0),
        (20, 150.0, 150.0, 40, 0),
        (15, 150.0, 150.0, 45, 1),
        (30, 90.0, 150.0, 30, 0),
        (30, 150.0, 90.0, 30, 0),
    ] {
        let mut workout = Workout::new(Origin::UserCreated);
        workout.category = Some(Category::Vo2max);
        let rest = |seconds| Step::steady(StepRole::Recovery, seconds, PCT, 50.0);
        workout.push(Step::steady(StepRole::Warmup, 180, PCT, 60.0));
        for _ in 0..2 {
            let effort = Step::ramp(StepRole::Work, on_s, PCT, from, to);
            workout.push_repeat(8, &[effort, rest(off_s)]);
            workout.push(rest(180));
        }
        let hard = sets(&workout, FTP).concat();
        assert_eq!(hard.len(), 16);
        let name = format!("{on_s}/{off_s} from {from} to {to} %");
        for seed in 1..=3 {
            let sim = SimConfig {
                seed,
                ..SimConfig::default()
            };
            let mut rows = ride(sim, workout.clone(), &[]).await.recorded.samples;
            let results = step_results(&rows);
            let own = |i: &&usize| !step_held(&workout.steps[**i], &results[**i]);
            let low = hard.iter().filter(own).count();
            assert!(low <= missed, "{name}, seed {seed}: {low} steps missed");
            if low == 0 {
                let own = held(&workout, FTP, &results, &rows);
                assert_eq!(own, Some(Held::Sets { held: 2, of: 2 }), "{name}");
            }
            for row in &mut rows {
                row.power_w = row.power_w.map(|own| own * 9 / 10);
            }
            let own = held(&workout, FTP, &step_results(&rows), &rows);
            assert_eq!(own, Some(Held::Sets { held: 0, of: 2 }), "{name}, less");
        }
    }
}

#[tokio::test(start_paused = true)]
async fn pause_resume_and_auto_pause() {
    // The rider stops for 20 s at about session second 300.
    let sim = SimConfig::default().with(secs(301), Fault::StopPedalling { duration: secs(20) });
    let ride = ride(
        sim,
        steps(&[(600, 80.0)]),
        &[(99, UserCommand::Pause), (129, UserCommand::Resume)],
    )
    .await;
    let rec = &ride.recorded;
    let session = rec.session.as_ref().unwrap();
    assert_eq!(session.end_reason, Some(EndReason::Completed));
    assert_eq!(session.pause_count, Some(2));
    let pauses = ride.events_of(EventType::Pause);
    assert_eq!(pauses[0].pause_cause(), Some(PauseCause::Manual));
    assert_eq!(pauses[0].t_s, 100);
    assert_eq!(pauses[1].pause_cause(), Some(PauseCause::NoPedaling));
    let resumes = ride.events_of(EventType::Resume);
    assert_eq!(resumes[0].value_from, Some(30.0));
    assert_eq!(resumes[1].pause_cause(), Some(PauseCause::NoPedaling));
    // The cranks spin down for a few seconds, the pause starts 3 s after
    // the last stroke and lasts until pedalling again, 20 s after the stop.
    let auto = resumes[1].value_from.unwrap();
    assert!((12.0..=18.0).contains(&auto), "{auto}");

    // The workout clock stopped: every riding row is one workout second.
    let paused = rec.samples.iter().filter(|s| s.paused).count() as u32;
    assert_eq!(session.pause_total_s, Some(paused));
    assert_eq!(rec.samples.len() as u32, 600 + paused);
    assert!(rows_numbered_without_gaps(rec));
    // Paused seconds stay out of the metrics.
    let summary = ride.summary.as_ref().unwrap();
    assert_eq!(summary.metrics.riding_s, 600);
    let average = summary.metrics.average_power_w.unwrap();
    assert!((average - 200.0).abs() < 6.0, "{average}");
    // Eased back after each pause: below target in the first seconds.
    let after = (resumes[0].t_s + 1) as usize;
    assert_eq!(rec.samples[after].target_power_w, Some(120));
    assert_eq!(rec.samples[after + 4].target_power_w, Some(200));
}

#[tokio::test(start_paused = true)]
async fn skip_goes_to_the_next_step() {
    let ride = ride(
        SimConfig::default(),
        steps(&[(120, 60.0), (120, 90.0), (120, 70.0)]),
        &[(28, UserCommand::SkipStep)],
    )
    .await;
    let rec = &ride.recorded;
    assert_eq!(rec.samples[29].step_index, Some(0));
    assert_eq!(rec.samples[30].step_index, Some(1));
    assert_eq!(rec.samples[30].target_power_w, Some(225));
    assert_eq!(rec.samples.len(), 30 + 240);
    let session = rec.session.as_ref().unwrap();
    assert_eq!(session.skipped_step_count, Some(1));
    // Ridden to the end, but not all of it.
    assert_eq!(session.end_reason, Some(EndReason::Completed));
    assert_eq!(session.completed, Some(false));
    let skip = &ride.events_of(EventType::StepSkip)[0];
    assert_eq!((skip.value_from, skip.value_to), (Some(0.0), Some(1.0)));
    let fraction = session.completion_fraction.unwrap();
    let expected = (30.0 * 60.0 + 120.0 * 90.0 + 120.0 * 70.0) / (120.0 * 220.0);
    assert!((fraction - expected).abs() < 1e-9, "{fraction}");
}

#[tokio::test(start_paused = true)]
async fn intensity_changes_move_the_targets() {
    let ride = ride(
        SimConfig::default(),
        steps(&[(300, 80.0)]),
        &[
            (58, UserCommand::IntensityUp),
            (58, UserCommand::IntensityUp),
            (118, UserCommand::IntensityDown),
        ],
    )
    .await;
    let rec = &ride.recorded;
    assert_eq!(rec.samples[59].target_power_w, Some(200));
    assert_eq!(rec.samples[60].target_power_w, Some(204));
    assert_eq!(rec.samples[120].target_power_w, Some(202));
    assert_eq!(ride.events_of(EventType::IntensityChange).len(), 3);
    let session = rec.session.as_ref().unwrap();
    assert_eq!(session.intensity_change_count, Some(3));
    assert_eq!(session.intensity_scale_pct, Some(100));
    // The trainer followed.
    let late: Vec<f64> = rec.samples[80..120]
        .iter()
        .filter_map(|s| s.power_w)
        .map(f64::from)
        .collect();
    let mean = late.iter().sum::<f64>() / late.len() as f64;
    assert!((mean - 204.0).abs() < 5.0, "{mean}");
}

#[tokio::test(start_paused = true)]
async fn heart_rate_dropout_is_recorded_and_skipped() {
    let sim = SimConfig::default().with(
        secs(101),
        Fault::Dropout {
            device: SimDevice::HeartRate,
            duration: secs(20),
        },
    );
    let ride = ride(sim, steps(&[(300, 80.0)]), &[]).await;
    let rec = &ride.recorded;
    assert_eq!(
        ride.event_types(),
        [
            EventType::SensorDrop,
            EventType::SensorReconnect,
            EventType::Stop
        ]
    );
    let drop = &rec.events[0];
    assert_eq!(drop.sensor(), Some(Sensor::HeartRate));
    let back = &rec.events[1];
    let dropped = back.value_from.unwrap();
    assert!((14.0..=16.0).contains(&dropped), "{dropped}");
    let missing = rec.samples.iter().filter(|s| s.hr_bpm.is_none()).count();
    assert!((17..=19).contains(&missing), "{missing}");
    // The ride went on, and the gap does not pull the average down.
    assert!(rec.samples.iter().all(|s| !s.paused));
    let session = rec.session.as_ref().unwrap();
    assert_eq!(session.sensor_drop_count, Some(1));
    assert_eq!(session.sensor_drop_total_s, Some(dropped as u32));
    let summary = ride.summary.as_ref().unwrap();
    let present: Vec<f64> = rec
        .samples
        .iter()
        .filter_map(|s| s.hr_bpm)
        .map(f64::from)
        .collect();
    let mean = present.iter().sum::<f64>() / present.len() as f64;
    assert!((summary.metrics.average_hr_bpm.unwrap() - mean).abs() < 1e-9);
}

fn disconnect_mid_ride() -> SimConfig {
    SimConfig::default().with(
        secs(201),
        Fault::Disconnect {
            device: SimDevice::Trainer,
            duration: secs(10),
        },
    )
}

#[tokio::test(start_paused = true)]
async fn trainer_disconnect_recovers_without_losing_the_recording() {
    let ride = ride(
        disconnect_mid_ride(),
        steps(&[(300, 60.0), (300, 90.0)]),
        &[],
    )
    .await;
    let rec = &ride.recorded;
    assert!(rows_numbered_without_gaps(rec));
    let session = rec.session.as_ref().unwrap();
    assert_eq!(session.end_reason, Some(EndReason::Completed));
    assert_eq!(session.completed, Some(true));
    assert_eq!(
        ride.event_types(),
        [
            EventType::SensorDrop,
            EventType::Pause,
            EventType::SensorReconnect,
            EventType::Resume,
            EventType::Stop
        ]
    );
    let pause = &ride.events_of(EventType::Pause)[0];
    assert_eq!(pause.t_s, 200);
    assert_eq!(pause.pause_cause(), Some(PauseCause::TrainerLost));
    let paused = rec.samples.iter().filter(|s| s.paused).count() as u32;
    // Lost for 10 s, then 1 s to connect: about 11 s paused.
    assert!((10..=13).contains(&paused), "{paused}");
    assert_eq!(rec.samples.len() as u32, 600 + paused);
    // The trainer took the targets again: the second step is ridden.
    let late: Vec<f64> = rec.samples[rec.samples.len() - 200..]
        .iter()
        .filter_map(|s| s.power_w)
        .map(f64::from)
        .collect();
    let mean = late.iter().sum::<f64>() / late.len() as f64;
    assert!((mean - 225.0).abs() < 5.0, "{mean}");
    assert!(
        ride.events
            .iter()
            .any(|e| matches!(&e.kind, EventKind::DeviceStatus { sensor: Sensor::Trainer, status } if *status == takeapull_core::device::Status::Reconnecting))
    );
}

#[tokio::test(start_paused = true)]
async fn the_same_ride_twice_is_the_same() {
    let workout = steps(&[(200, 60.0), (200, 100.0)]);
    let script = [(50, UserCommand::Pause), (60, UserCommand::Resume)];
    let a = ride(disconnect_mid_ride(), workout.clone(), &script).await;
    let b = ride(disconnect_mid_ride(), workout.clone(), &script).await;
    assert_eq!(a.recorded, b.recorded);
    assert_eq!(a.events, b.events);
    let c = ride(
        SimConfig {
            seed: 2,
            ..disconnect_mid_ride()
        },
        workout,
        &script,
    )
    .await;
    assert_ne!(a.recorded.samples, c.recorded.samples);
}

/// Whatever a trainer takes, it does not hold the last target on a step
/// without one.
#[tokio::test(start_paused = true)]
async fn a_free_step_takes_the_load_away() {
    let usual = SimConfig::default;
    let takes_none = SimConfig {
        resistance_range: None,
        ..usual()
    };
    let refuses = usual().with(Duration::ZERO, Fault::RefuseResistance);
    let ignores = usual().with(secs(61), Fault::IgnoreCommands { count: 1 });
    for (what, sim, after, holds) in [
        ("takes it", usual(), 64, false),
        ("takes none", takes_none, 64, true),
        ("refuses", refuses, 66, true),
        // Asked for 9 s, as over Bluetooth.
        ("ignores", ignores, 76, true),
    ] {
        let mut workout = steps(&[(60, 100.0)]);
        workout.push(Step::free(StepRole::Recovery, 60));
        workout.push(Step::steady(StepRole::Work, 60, PCT, 100.0));
        let ride = ride(sim, workout, &[]).await;
        let rows = &ride.recorded.samples;
        assert!(rows[59].power_w.unwrap() > 200, "{what}");
        for row in &rows[after..120] {
            assert!(row.power_w.unwrap() < 80, "{what}: {row:?}");
            assert_eq!(row.target_power_w, None);
            // Held at the least it can, and the row says that it is held.
            assert_eq!(row.erg_on, holds, "{what}: {row:?}");
        }
        assert!(rows[130].power_w.unwrap() > 200 && rows[130].erg_on);
        assert_eq!(
            ride.event_types(),
            [EventType::ErgOff, EventType::ErgOn, EventType::Stop]
        );
    }
}

#[tokio::test(start_paused = true)]
async fn an_ignored_target_is_sent_again() {
    // The trainer ignores the command at the step change, near second 60.
    let sim = SimConfig::default().with(secs(60), Fault::IgnoreCommands { count: 1 });
    let ride = ride(sim, steps(&[(60, 60.0), (120, 100.0)]), &[]).await;
    assert!(ride.events.iter().any(|e| matches!(
        &e.kind,
        EventKind::DeviceRefused {
            sensor: Sensor::Trainer,
            ..
        }
    )));
    let rec = &ride.recorded;
    // Held at the old target until the refusal, 9 s later, then followed.
    let early: f64 = rec.samples[62..66]
        .iter()
        .map(|s| f64::from(s.power_w.unwrap()))
        .sum::<f64>()
        / 4.0;
    assert!(early < 175.0, "{early}");
    let late: Vec<f64> = rec.samples[100..170]
        .iter()
        .map(|s| f64::from(s.power_w.unwrap()))
        .collect();
    let mean = late.iter().sum::<f64>() / late.len() as f64;
    assert!((mean - 250.0).abs() < 6.0, "{mean}");
}

/// The same, on a trainer that may keep the ride from beginning or ending.
async fn ride_that_ends(sim: SimConfig, workout: Workout) -> Ride {
    tokio::time::timeout(secs(3600), ride(sim, workout, &[]))
        .await
        .expect("the ride ends")
}

/// Some trainers send no cadence, others a 0 whatever the pedals do. And the
/// power of one may never go down to 0.
#[tokio::test(start_paused = true)]
async fn power_is_enough_where_the_trainer_measures_no_cadence() {
    for sensor in [CadenceSensor::Dead, CadenceSensor::Missing] {
        // The first stroke comes when the trainer holds 0 W already.
        let mut sim = SimConfig::default()
            .with(Duration::ZERO, Fault::CadenceSensor(sensor))
            .with(Duration::ZERO, Fault::Cadence { rpm: 0.0 })
            .with(secs(20), Fault::Cadence { rpm: 85.0 })
            .with(secs(80), Fault::StopPedalling { duration: secs(30) });
        sim.idle_w = 5;
        sim.resistance_range = None;
        let mut workout = steps(&[(120, 60.0)]);
        // Here it holds 0 W too.
        workout.push(Step::free(StepRole::Cooldown, 30));
        let ride = ride_that_ends(sim, workout).await;
        assert_eq!(
            ride.event_types(),
            [
                EventType::Pause,
                EventType::Resume,
                EventType::ErgOff,
                EventType::Stop
            ],
            "{sensor:?}"
        );
        let pause = ride.events_of(EventType::Pause)[0];
        assert_eq!(pause.pause_cause(), Some(PauseCause::NoPedaling));
        assert!((60..66).contains(&pause.t_s), "{}", pause.t_s);
        let session = ride.recorded.session.as_ref().unwrap();
        assert_eq!(session.completed, Some(true));
        assert!((24..31).contains(&session.pause_total_s.unwrap()));
        // The seconds before the pause are not pedalled.
        let pedalled = session.pedaling_s.unwrap();
        assert!((145..150).contains(&pedalled), "{pedalled}");
        // Not a cadence of 0 under power.
        let row = &ride.recorded.samples[30];
        assert!(row.power_w.unwrap() > 100);
        assert_eq!(row.cadence_rpm, None);
        assert_eq!(session.setup.power_source, Some(PowerSource::Trainer));
        assert_eq!(session.setup.cadence_source, None);
    }
}

/// The wheel keeps its speed, so somebody pushes it.
#[tokio::test(start_paused = true)]
async fn a_cadence_sensor_that_dies_does_not_hold_up_the_ride() {
    let dies = Fault::CadenceSensor(CadenceSensor::Dead);
    let sim = SimConfig::default().with(secs(60), dies);
    let ride = ride_that_ends(sim, steps(&[(300, 60.0)])).await;
    assert_eq!(ride.event_types(), [EventType::Stop]);
}

#[tokio::test(start_paused = true)]
async fn a_cadence_collapse_is_recorded_as_a_stall() {
    let sim = SimConfig::default()
        .with(secs(61), Fault::Cadence { rpm: 30.0 })
        .with(secs(80), Fault::Cadence { rpm: 85.0 });
    let ride = ride(sim, steps(&[(120, 120.0)]), &[]).await;
    let stalls = ride.events_of(EventType::ErgStall);
    assert_eq!(stalls.len(), 1);
    assert_eq!(stalls[0].value_from, Some(300.0));
    assert!(stalls[0].value_to.unwrap() < 40.0);
    let session = ride.recorded.session.as_ref().unwrap();
    assert_eq!(session.erg_stall_count, Some(1));
}

#[tokio::test(start_paused = true)]
async fn targets_beyond_the_trainer_are_clamped() {
    let sim = SimConfig {
        power_range: Some(PowerRange {
            min_w: 0,
            max_w: 280,
            step_w: 1,
        }),
        ..SimConfig::default()
    };
    let ride = ride(sim, steps(&[(60, 80.0), (60, 130.0), (60, 80.0)]), &[]).await;
    let clamps = ride.events_of(EventType::TargetClamp);
    assert_eq!(clamps.len(), 1);
    assert_eq!(clamps[0].t_s, 60);
    assert_eq!(
        (clamps[0].value_from, clamps[0].value_to),
        (Some(325.0), Some(280.0))
    );
    let rec = &ride.recorded;
    assert!(
        rec.samples[60..120]
            .iter()
            .all(|s| s.target_power_w == Some(280))
    );
}

#[tokio::test(start_paused = true)]
async fn ending_early() {
    let started = tokio::time::Instant::now();
    let ride = ride(
        SimConfig::default(),
        steps(&[(600, 80.0)]),
        &[(119, UserCommand::End)],
    )
    .await;
    // Two minutes of ride, and the seconds before the first pedal stroke,
    // on the clock the engine and the simulator share.
    let took = started.elapsed();
    assert!(
        (Duration::from_secs(120)..Duration::from_secs(125)).contains(&took),
        "{took:?}"
    );
    let rec = &ride.recorded;
    let session = rec.session.as_ref().unwrap();
    assert_eq!(session.end_reason, Some(EndReason::StoppedEarly));
    assert_eq!(session.completed, Some(false));
    let fraction = session.completion_fraction.unwrap();
    assert!((0.19..0.21).contains(&fraction), "{fraction}");
    assert!(matches!(
        ride.events.last().map(|e| &e.kind),
        Some(EventKind::Finished { summary: Some(_) })
    ));
    assert!(!ride.events.iter().any(|e| matches!(
        &e.kind,
        EventKind::Second {
            state: RideState::Paused(_),
            ..
        }
    )));
}

/// Forty efforts of 15 s at 150 % with 15 s at 50 % between them. The share of the
/// rise that is there on average: in the last seconds of the rest, the newest
/// last, and in the first ones of the effort.
async fn short_efforts(slow_brake: bool) -> ([f64; 3], [f64; 4]) {
    let sim = SimConfig {
        slow_brake,
        ..SimConfig::default()
    };
    let mut workout = steps(&[(60, 50.0)]);
    let step = |pct| Step::steady(StepRole::Work, 15, PCT, pct);
    workout.push_repeat(40, &[step(150.0), step(50.0)]);
    let rows = ride(sim, workout, &[]).await.recorded.samples;
    let ftp = f64::from(FTP);
    let share = |second: i64| {
        let of = |effort: i64| rows[(60 + 30 * effort + second) as usize].power_w.unwrap();
        let sum: i32 = (1..40).map(of).sum();
        f64::from(sum) / 39.0 / ftp - 0.5
    };
    ([-3, -2, -1].map(share), [0, 1, 2, 3].map(share))
}

/// Asked a little early, a brake is there when the effort begins, whether it is a
/// quick one or a slow one, and the rest is hardly shorter for it.
#[tokio::test(start_paused = true)]
async fn a_short_effort_begins_with_its_power() {
    for slow in [false, true] {
        let (rest, effort) = short_efforts(slow).await;
        let seen = format!("slow: {slow}, rest {rest:.2?}, effort {effort:.2?}");
        assert!(rest[1] < 0.05 && rest[2] < 0.35, "{seen}");
        let there = if slow { effort[2] } else { effort[0] };
        assert!(there > 0.75, "{seen}");
    }
}
