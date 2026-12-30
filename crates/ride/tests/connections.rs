//! Connections on the simulator, as a window uses them: the whole life of an
//! app on a paused clock.

use std::time::Duration;

use takeapull_ble::readings::trainer_capabilities;
use takeapull_core::device::{Absence, AdapterState, Details, Identity, Status};
use takeapull_core::session::{CadenceSource, EventType, MemorySink, PowerSource, Sensor, Source};
use takeapull_core::workout::{Origin, Step, StepRole, TargetKind, Workout};
use takeapull_engine::{RideState, Snapshot, UserCommand};
use takeapull_ride::{
    Connections, DEFAULT_MAX_TARGET_W, Ended, Known, LinkState, Ride, RidePlan, SEARCH_FOR,
    ShutdownError, State,
};
use takeapull_sim::{CadenceSensor, Fault, Faults, SimConfig, SimDevice};
use tokio::sync::watch;
use tokio::time::{Instant, sleep, timeout};

const TRAINER: SimDevice = SimDevice::Trainer;

fn secs(s: f64) -> Duration {
    Duration::from_secs_f64(s)
}

/// A rider whose devices are called after `name`.
fn rider(name: &str) -> SimConfig {
    let identity = |kind: &str| Identity {
        id: format!("{name}-{kind}"),
        name: Some(format!("{name}'s {kind}")),
    };
    SimConfig {
        trainer_identity: identity("trainer"),
        heart_rate_identity: identity("strap"),
        ..SimConfig::default()
    }
}

/// The devices of a rider, as the settings know them.
fn known(rider: &SimConfig) -> Known {
    Known {
        trainer: Some(rider.trainer_identity.clone()),
        heart_rate: Some(rider.heart_rate_identity.clone()),
    }
}

async fn until<T: Clone>(watch: &mut watch::Receiver<T>, what: impl FnMut(&T) -> bool) -> T {
    let found = timeout(secs(180.0), watch.wait_for(what)).await;
    found.expect("within three minutes").unwrap().clone()
}

fn connected(state: &State) -> bool {
    state.trainer.link == LinkState::Connected
}

fn plan(seconds: u32, watts: f64) -> RidePlan {
    let mut workout = Workout::new(Origin::UserCreated);
    let step = Step::steady(StepRole::Work, seconds, TargetKind::Watts, watts);
    workout.push(step);
    RidePlan::new(workout, 250, 100, DEFAULT_MAX_TARGET_W).unwrap()
}

fn start(connections: &Connections, seconds: u32, watts: f64) -> Ride<MemorySink> {
    let ride = connections.ride(plan(seconds, watts), MemorySink::new());
    let ride = ride.unwrap();
    ride.commands.send(UserCommand::Start).unwrap();
    ride
}

/// Ends the ride by hand and waits until the devices are given back.
async fn end(ride: Ride<MemorySink>) -> MemorySink {
    let _ = ride.commands.send(UserCommand::End);
    let Ended {
        devices, recording, ..
    } = ride.end().await.unwrap();
    devices.wait().await.unwrap();
    recording.wait().await.sink.unwrap()
}

/// Ends the ride by hand, and says whether the trainer has let go.
async fn let_go(ride: Ride<MemorySink>) -> Result<(), ShutdownError> {
    let _ = ride.commands.send(UserCommand::End);
    ride.end().await.unwrap().devices.wait().await
}

/// The connections of `me`, with a neighbour in the room, in a ride that has
/// just lost its trainer under load. It is `away` for so many seconds.
async fn lost_under_load(
    me: &SimConfig,
    away: f64,
) -> (
    Connections,
    Faults,
    watch::Receiver<State>,
    Ride<MemorySink>,
) {
    let riders = vec![me.clone(), rider("other")];
    let (connections, faults) = Connections::simulator(riders, known(me));
    let mut state = connections.state();
    until(&mut state, connected).await;
    let mut ride = start(&connections, 600, 200.0);
    until(&mut ride.snapshots, riding).await;
    let (device, duration) = (TRAINER, secs(away));
    faults.put(0, Fault::Disconnect { device, duration });
    until(&mut state, |s| s.trainer.unsure).await;
    (connections, faults, state, ride)
}

const NOT_RELEASED: Result<(), ShutdownError> = Err(ShutdownError::NotReleased);

/// The devices are asked for their make after the first ride on them: what they
/// say belongs to that ride, and later ones know it from the start. That of a
/// trainer goes with it.
#[tokio::test(start_paused = true)]
async fn a_session_knows_the_make_of_its_devices() {
    let details = |make: &str, model: &str| Details {
        make: Some(make.into()),
        model: Some(model.into()),
        firmware: Some("1.2.5".into()),
        hardware: None,
    };
    let mut me = rider("me");
    me.trainer_details = details("Cycplus", "T2");
    me.heart_rate_details = details("CDZN Tech Co.,Ltd", "H1");
    let other = rider("other");
    let (connections, _) = Connections::simulator(vec![me.clone(), other.clone()], known(&me));
    until(&mut connections.state(), connected).await;
    sleep(secs(60.0)).await;
    for swaps in [false, true] {
        let mut ride = start(&connections, 600, 150.0);
        until(&mut ride.snapshots, riding).await;
        if swaps {
            connections.choose(Sensor::Trainer, other.trainer_identity.clone());
            sleep(secs(30.0)).await;
        }
        ride.commands.send(UserCommand::End).unwrap();
        let ended = ride.end().await.unwrap();
        let (said, released) = ended.devices.told().await;
        released.unwrap();
        let sink = ended.recording.wait().await.sink.unwrap();
        let mut setup = sink.recorded().session.clone().unwrap().setup;
        if swaps {
            assert!(
                said.is_empty(),
                "nobody is asked twice, and {said:?} is new"
            );
        } else {
            assert_eq!((&setup.trainer_make, &setup.hr_make), (&None, &None));
            assert_eq!(said.len(), 2);
        }
        for (sensor, own) in said {
            setup.set_details(sensor, own);
        }
        let trainer = (
            setup.trainer_make.as_deref(),
            setup.trainer_model.as_deref(),
        );
        // The other one says nothing of itself.
        let cycplus = (Some("Cycplus"), Some("T2"));
        assert_eq!(trainer, if swaps { (None, None) } else { cycplus });
        assert_eq!(setup.trainer_firmware.is_some(), !swaps);
        assert_eq!(setup.hr_make.as_deref(), Some("CDZN Tech Co.,Ltd"));
        assert_eq!(setup.hr_model.as_deref(), Some("H1"));
        assert_eq!(setup.hr_firmware.as_deref(), Some("1.2.5"));
        assert_eq!(setup.hr_hardware, None);
        assert_eq!(setup.power_source, Some(PowerSource::Trainer));
        assert_eq!(setup.cadence_source, Some(CadenceSource::TrainerEstimate));
        assert_eq!(setup.control_protocol, None, "no trainer was spoken to");
    }
}

/// Nobody is asked for a make who has not let go or who is gone, nor when the
/// app closes.
#[tokio::test(start_paused = true)]
async fn nobody_asks_for_the_make_at_the_wrong_moment() {
    let make = Details {
        model: Some("T2".into()),
        ..Details::default()
    };
    for closes in [false, true] {
        let mut me = rider("me");
        me.trainer_details = make.clone();
        me.heart_rate_details = make.clone();
        let (connections, faults) = Connections::simulator(vec![me.clone()], known(&me));
        let mut state = connections.state();
        until(&mut state, connected).await;
        let mut ride = start(&connections, 600, 150.0);
        until(&mut ride.snapshots, riding).await;
        if !closes {
            for device in [SimDevice::Trainer, SimDevice::HeartRate] {
                let duration = secs(60.0);
                faults.put(0, Fault::Disconnect { device, duration });
            }
            until(&mut state, |own| own.trainer.link == LinkState::Lost).await;
        }
        ride.commands.send(UserCommand::End).unwrap();
        let ended = ride.end().await.unwrap();
        if closes {
            connections.close().await.unwrap();
            let (said, _) = ended.devices.told().await;
            assert!(said.is_empty());
            continue;
        }
        let (said, _) = ended.devices.told().await;
        assert!(said.is_empty());
        // The next ride asks, since this one could not.
        until(&mut state, connected).await;
        let mut ride = start(&connections, 600, 150.0);
        until(&mut ride.snapshots, riding).await;
        ride.commands.send(UserCommand::End).unwrap();
        let (said, _) = ride.end().await.unwrap().devices.told().await;
        assert_eq!(said.len(), 2);
        connections.close().await.unwrap();
    }
}

/// The next ride does not wait for the answer.
#[tokio::test(start_paused = true)]
async fn nobody_asks_for_the_make_while_a_ride_waits() {
    let mut me = rider("me");
    let model = Some("T2".into());
    me.trainer_details.model.clone_from(&model);
    me.heart_rate_details.model = model;
    let (connections, _) = Connections::simulator(vec![me.clone()], known(&me));
    until(&mut connections.state(), connected).await;
    let mut ride = start(&connections, 600, 150.0);
    until(&mut ride.snapshots, riding).await;
    let mut next = start(&connections, 600, 150.0);
    ride.commands.send(UserCommand::End).unwrap();
    let (said, _) = ride.end().await.unwrap().devices.told().await;
    assert_eq!(said, []);
    until(&mut next.snapshots, riding).await;
    next.commands.send(UserCommand::End).unwrap();
    let (said, _) = next.end().await.unwrap().devices.told().await;
    assert_eq!(said.len(), 2);
    connections.close().await.unwrap();
}

/// The times between the beats are recorded if the strap sends them: from the
/// first second of the ride on, in a pause too, and none twice.
#[tokio::test(start_paused = true)]
async fn beat_to_beat_intervals_are_recorded_if_there_are_any() {
    for sends in [false, true] {
        let me = SimConfig {
            rr_intervals: sends,
            ..rider("me").with(
                secs(60.0),
                Fault::StopPedalling {
                    duration: secs(20.0),
                },
            )
        };
        let (connections, _) = Connections::simulator(vec![me.clone()], known(&me));
        let mut ride = start(&connections, 200, 150.0);
        until(&mut ride.snapshots, |own| own.elapsed_s >= 120).await;
        let sink = end(ride).await;
        let recorded = sink.recorded();
        assert_eq!(recorded.rr.is_empty(), !sends);
        if !sends {
            continue;
        }
        assert!(recorded.session.as_ref().unwrap().pause_total_s > Some(10));
        assert!(recorded.rr.is_sorted_by_key(|own| own.t_s));
        let last = recorded.samples.last().unwrap().t_s;
        assert!(recorded.rr[0].t_s <= 1 && recorded.rr.last().unwrap().t_s >= last - 1);
        let all = recorded.rr.iter().flat_map(|own| &own.rr_1024);
        let sum: u32 = all.map(|own| u32::from(*own)).sum();
        assert!((sum / 1024).abs_diff(last) <= 2, "{sum}, {last}");
    }
}

/// Under way, with the first seconds in which the target comes behind it.
fn riding(snapshot: &Snapshot) -> bool {
    snapshot.state == RideState::Riding && snapshot.erg.on && !snapshot.erg.easing
}

#[tokio::test(start_paused = true)]
async fn one_ride_after_another_on_the_same_links() {
    let me = rider("me");
    let (connections, _) = Connections::simulator(vec![me.clone()], known(&me));
    let mut state = connections.state();
    assert_eq!(state.borrow().trainer.link, LinkState::Searching);
    until(&mut state, |s| {
        connected(s) && s.heart_rate.link == LinkState::Connected
    })
    .await;
    // Read outside a ride, each value with the time it came.
    let first = until(&mut state, |s| s.trainer.live.power_w.is_some()).await;
    let (at, _) = first.trainer.live.power_w.unwrap();
    let next = until(&mut state, |s| s.trainer.live.power_w.unwrap().0 > at).await;
    assert_eq!(next.trainer.live.power_w.unwrap().0 - at, secs(0.5));
    until(&mut state, |s| s.heart_rate.live.heart_rate_bpm.is_some()).await;

    let since = state.borrow().trainer.since;
    for watts in [150.0, 220.0] {
        // Without a pause between one and the next.
        let mut ride = start(&connections, 30, watts);
        let snapshot = until(&mut ride.snapshots, riding).await;
        assert_eq!(snapshot.target_w, Some(watts as u16));
        until(&mut ride.snapshots, |s| {
            matches!(s.state, RideState::Finished(_))
        })
        .await;
        let recorded = end(ride).await.recorded().clone();
        let session = recorded.session.unwrap();
        assert_eq!(session.source, Source::Simulator);
        assert_eq!(session.completed, Some(true));
        let last = recorded.samples.last().unwrap();
        assert!(last.hr_bpm.is_some() && last.erg_on, "{last:?}");
        assert!((f64::from(last.power_w.unwrap()) - watts).abs() < 60.0);
    }
    // Let go, linked all along, and still read.
    sleep(secs(10.0)).await;
    let after = state.borrow().clone();
    assert_eq!(after.trainer.since, since);
    let (at, power) = after.trainer.live.power_w.unwrap();
    assert!(at.elapsed() < secs(1.0) && power < 80, "{power} W");
    connections.close().await.unwrap();
}

/// The bytes as a trainer sends them: the least and the most, in watts, and
/// the step.
#[tokio::test(start_paused = true)]
async fn a_power_range_without_sense_cuts_no_target() {
    for (stated, bytes) in [
        ("0 to 0 W", [0, 0, 0, 0, 1, 0]),
        ("0 to -1 W", [0, 0, 0xFF, 0xFF, 1, 0]),
        ("500 to 100 W", [0xF4, 0x01, 0x64, 0, 1, 0]),
        ("100 to 100 W", [0x64, 0, 0x64, 0, 1, 0]),
    ] {
        let read = trainer_capabilities(None, Some(&bytes), None);
        let me = SimConfig {
            power_range: read.power_range,
            ..rider("me")
        };
        let (connections, _) = Connections::simulator(vec![me.clone()], known(&me));
        let mut ride = start(&connections, 60, 200.0);
        let snapshot = until(&mut ride.snapshots, riding).await;
        assert_eq!(snapshot.target_w, Some(200), "{stated}");
        end(ride).await;
        connections.close().await.unwrap();
    }
}

#[tokio::test(start_paused = true)]
async fn the_next_ride_waits_until_the_one_before_has_let_go() {
    let me = rider("me");
    let (connections, faults) = Connections::simulator(vec![me.clone()], known(&me));
    let mut state = connections.state();
    until(&mut state, connected).await;
    let mut ride = start(&connections, 600, 200.0);
    until(&mut ride.snapshots, riding).await;
    // The trainer does not confirm the release: only the end of the link
    // makes it let go.
    faults.put(0, Fault::IgnoreCommands { count: 1 });
    sleep(secs(0.1)).await;
    ride.commands.send(UserCommand::End).unwrap();
    let ended = ride.end().await.unwrap();
    let mut next = start(&connections, 600, 100.0);
    let begin = Instant::now();
    let let_go = ended.devices.wait().await;
    assert_eq!(let_go, Err(ShutdownError::NotReleased));
    assert!(begin.elapsed() >= secs(8.0));
    assert_eq!(state.borrow().trainer.link, LinkState::Lost);
    let snapshot = until(&mut next.snapshots, riding).await;
    assert_eq!(snapshot.target_w, Some(100));
    end(next).await;
    // This time it did.
    connections.close().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn closing_says_whether_the_trainer_confirmed_that_it_let_go() {
    for (ignores, in_a_ride) in [(0, true), (1, true), (0, false), (1, false)] {
        let me = rider("me");
        let (connections, faults) = Connections::simulator(vec![me.clone()], known(&me));
        let mut state = connections.state();
        until(&mut state, connected).await;
        let mut ride = start(&connections, 600, 200.0);
        until(&mut ride.snapshots, riding).await;
        faults.put(0, Fault::IgnoreCommands { count: ignores });
        sleep(secs(0.1)).await;
        let begin = Instant::now();
        if !in_a_ride {
            ride.commands.send(UserCommand::End).unwrap();
            let let_go = ride.end().await.unwrap().devices.wait().await;
            assert_eq!(let_go.is_ok(), ignores == 0);
            assert_eq!(state.borrow().trainer.unsure, ignores > 0);
            // It is linked again by now, and was asked once more.
            sleep(secs(60.0)).await;
            assert_eq!(state.borrow().trainer.link, LinkState::Connected);
            assert!(!state.borrow().trainer.unsure);
        }
        let closed = connections.close().await;
        let told = (ignores == 0 || !in_a_ride)
            .then_some(())
            .ok_or(ShutdownError::NotReleased);
        assert_eq!(closed, told, "{ignores} in a ride: {in_a_ride}");
        assert!(begin.elapsed() < secs(75.0));
    }
}

#[tokio::test(start_paused = true)]
async fn a_trainer_lost_under_load_has_not_let_go_until_it_is_reached_again() {
    // How long it is away, and whether the app closes in the ride.
    for (away, in_a_ride) in [(600.0, true), (600.0, false), (5.0, true), (5.0, false)] {
        let me = rider("me");
        let (connections, faults) = Connections::simulator(vec![me.clone()], known(&me));
        let mut state = connections.state();
        until(&mut state, connected).await;
        let mut ride = start(&connections, 600, 200.0);
        until(&mut ride.snapshots, riding).await;
        assert!(!state.borrow().trainer.unsure);
        let duration = secs(away);
        let device = TRAINER;
        faults.put(0, Fault::Disconnect { device, duration });
        until(&mut state, |s| s.trainer.unsure).await;
        assert_eq!(state.borrow().trainer.link, LinkState::Lost);
        sleep(secs(20.0)).await;
        let is_back = away < 20.0;
        assert_eq!(state.borrow().trainer.unsure, !is_back);
        if !in_a_ride {
            assert_eq!(let_go(ride).await.is_ok(), is_back);
            sleep(secs(1.0)).await;
            assert_eq!(state.borrow().trainer.unsure, !is_back);
        }
        let closed = connections.close().await;
        let told = is_back.then_some(()).ok_or(ShutdownError::NotReleased);
        assert_eq!(closed, told, "away {away} s, in a ride: {in_a_ride}");
    }
}

/// A target may be on the brake before the trainer has answered it.
#[tokio::test(start_paused = true)]
async fn a_link_lost_before_the_answer_to_a_target_leaves_a_doubt() {
    for in_a_ride in [true, false] {
        let me = rider("me");
        let (connections, faults) = Connections::simulator(vec![me.clone()], known(&me));
        let mut state = connections.state();
        until(&mut state, connected).await;
        faults.put(0, Fault::IgnoreCommands { count: 100 });
        let mut ride = start(&connections, 600, 200.0);
        until(&mut ride.snapshots, |s| s.state == RideState::Riding).await;
        sleep(secs(0.5)).await;
        assert!(!state.borrow().trainer.unsure);
        let (device, duration) = (TRAINER, secs(600.0));
        faults.put(0, Fault::Disconnect { device, duration });
        until(&mut state, |s| s.trainer.link == LinkState::Lost).await;
        assert!(state.borrow().trainer.unsure, "in a ride: {in_a_ride}");
        if !in_a_ride {
            assert_eq!(let_go(ride).await, NOT_RELEASED);
        }
        let closed = connections.close().await;
        assert_eq!(closed, NOT_RELEASED);
    }
}

/// The doubt is about the trainer, whether the rider still wants it or not.
#[tokio::test(start_paused = true)]
async fn a_trainer_that_is_put_away_in_doubt_stays_in_doubt() {
    let me = rider("me");
    for other in [None, Some(rider("other").trainer_identity)] {
        for in_a_ride in [true, false] {
            let what = format!("{other:?}, in a ride: {in_a_ride}");
            let (connections, _, state, ride) = lost_under_load(&me, 60.0).await;
            let put_away = || match &other {
                Some(other) => connections.choose(Sensor::Trainer, other.clone()),
                None => connections.forget(Sensor::Trainer),
            };
            if in_a_ride {
                put_away();
                sleep(secs(30.0)).await;
                assert!(state.borrow().trainer.unsure, "{what}");
            }
            let _ = let_go(ride).await;
            if !in_a_ride {
                put_away();
            }
            // On the air again, and nobody has a link to it.
            sleep(secs(60.0)).await;
            assert!(state.borrow().trainer.unsure, "{what}");
            assert_eq!(connections.close().await, NOT_RELEASED, "{what}");
        }
    }
}

/// Chosen once more, it ends the doubt itself: by itself if that is soon, and
/// else with the next ride.
#[tokio::test(start_paused = true)]
async fn the_doubt_ends_with_the_word_of_that_trainer() {
    let me = rider("me");
    for after in [5.0, 200.0] {
        let (connections, _, state, ride) = lost_under_load(&me, 1.0).await;
        connections.forget(Sensor::Trainer);
        assert!(let_go(ride).await.is_ok(), "there is none in use");
        sleep(secs(after)).await;
        connections.choose(Sensor::Trainer, me.trainer_identity.clone());
        sleep(secs(10.0)).await;
        assert!(connected(&state.borrow()));
        assert_eq!(state.borrow().trainer.unsure, after > 120.0);
        if after > 120.0 {
            let mut ride = start(&connections, 600, 150.0);
            until(&mut ride.snapshots, riding).await;
            end(ride).await;
            assert!(!state.borrow().trainer.unsure);
        }
        connections.close().await.unwrap();
    }
}

/// The next ride has begun, and the rider wants another trainer for it while
/// the one of the last ride does not answer.
#[tokio::test(start_paused = true)]
async fn a_trainer_put_away_while_it_lets_go_holds_up_no_ride() {
    let (me, other) = (rider("me"), rider("other"));
    let riders = vec![me.clone(), other.clone()];
    let (connections, faults) = Connections::simulator(riders, known(&me));
    let mut ride = start(&connections, 600, 150.0);
    until(&mut ride.snapshots, riding).await;
    faults.put(0, Fault::IgnoreCommands { count: 1000 });
    ride.commands.send(UserCommand::End).unwrap();
    let ended = ride.end().await.unwrap();
    let mut next = start(&connections, 600, 150.0);
    sleep(secs(1.0)).await;
    connections.choose(Sensor::Trainer, other.trainer_identity.clone());
    until(&mut next.snapshots, riding).await;
    assert_eq!(ended.devices.wait().await, NOT_RELEASED);
    end(next).await;
    assert_eq!(connections.close().await, NOT_RELEASED);
}

/// Later than two minutes another app may be using it.
#[tokio::test(start_paused = true)]
async fn a_trainer_that_is_soon_back_is_released_without_a_ride() {
    for (away, is_soon) in [(5.0, true), (90.0, true), (150.0, false)] {
        let (connections, _, mut state, ride) = lost_under_load(&rider("me"), away).await;
        assert_eq!(let_go(ride).await, NOT_RELEASED);
        assert!(state.borrow().trainer.unsure);
        until(&mut state, connected).await;
        sleep(secs(5.0)).await;
        assert_eq!(state.borrow().trainer.unsure, !is_soon, "away {away} s");
        assert_eq!(connections.close().await.is_ok(), is_soon, "away {away} s");
    }
}

/// The next ride begins in the moment in which it is asked for that.
#[tokio::test(start_paused = true)]
async fn a_ride_that_begins_while_the_trainer_lets_go_has_it_after_that() {
    let (connections, _, mut state, ride) = lost_under_load(&rider("me"), 5.0).await;
    assert_eq!(let_go(ride).await, NOT_RELEASED);
    until(&mut state, connected).await;
    let mut next = start(&connections, 600, 150.0);
    until(&mut next.snapshots, riding).await;
    // It was told what the trainer is.
    let session = end(next).await.recorded().session.clone().unwrap();
    assert_eq!(session.setup.power_source, Some(PowerSource::Trainer));
    connections.close().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_trainer_that_never_confirms_is_not_asked_for_ever() {
    let (connections, faults, mut state, ride) = lost_under_load(&rider("me"), 5.0).await;
    faults.put(0, Fault::IgnoreCommands { count: 1000 });
    assert_eq!(let_go(ride).await, NOT_RELEASED);
    // Every time it costs the link.
    let mut losses = 0;
    let begun = Instant::now();
    while begun.elapsed() < secs(120.0) {
        until(&mut state, connected).await;
        until(&mut state, |s| {
            !connected(s) || begun.elapsed() > secs(120.0)
        })
        .await;
        losses += 1;
    }
    assert!(losses > 1);
    sleep(secs(60.0)).await;
    let since = state.borrow().trainer.since;
    sleep(secs(600.0)).await;
    assert_eq!(state.borrow().trainer.since, since);
    assert!(connected(&state.borrow()) && state.borrow().trainer.unsure);
    assert_eq!(connections.close().await, NOT_RELEASED);
}

/// A ride takes control of its trainer with the first target. Until then nobody
/// else does, and a ride that never comes to it passes the doubt on.
#[tokio::test(start_paused = true)]
async fn a_ride_that_ends_before_its_first_command_knows_of_the_doubt() {
    for (away, is_soon) in [(5.0, true), (150.0, false)] {
        let (connections, _, mut state, ride) = lost_under_load(&rider("me"), away).await;
        let next = connections.ride(plan(600, 150.0), MemorySink::new());
        assert_eq!(let_go(ride).await, NOT_RELEASED);
        until(&mut state, connected).await;
        sleep(secs(10.0)).await;
        assert!(state.borrow().trainer.unsure, "it was asked under a ride");
        assert_eq!(let_go(next.unwrap()).await.is_ok(), is_soon);
        assert_eq!(state.borrow().trainer.unsure, !is_soon);
        assert_eq!(connections.close().await.is_ok(), is_soon);
    }
}

/// A target that it never answered says nothing of the one before.
#[tokio::test(start_paused = true)]
async fn a_trainer_that_stopped_answering_may_still_hold_the_target_before() {
    for in_a_ride in [true, false] {
        let me = rider("me");
        let (connections, faults) = Connections::simulator(vec![me.clone()], known(&me));
        let mut state = connections.state();
        until(&mut state, connected).await;
        let mut ride = start(&connections, 600, 200.0);
        until(&mut ride.snapshots, |s| s.erg.on).await;
        faults.put(0, Fault::IgnoreCommands { count: 100 });
        ride.commands.send(UserCommand::IntensityUp).unwrap();
        // Not told as held any more. That is a doubt from then on, and not only
        // once its link is gone.
        until(&mut ride.snapshots, |s| !s.erg.on).await;
        until(&mut state, |s| s.trainer.unsure).await;
        assert!(connected(&state.borrow()));
        let (device, duration) = (TRAINER, secs(600.0));
        faults.put(0, Fault::Disconnect { device, duration });
        until(&mut state, |s| s.trainer.link == LinkState::Lost).await;
        sleep(secs(5.0)).await;
        assert!(state.borrow().trainer.unsure, "in a ride: {in_a_ride}");
        if !in_a_ride {
            assert_eq!(let_go(ride).await, NOT_RELEASED);
        }
        let closed = connections.close().await;
        assert_eq!(closed, NOT_RELEASED);
    }
}

/// The same rider, whose pedals stand still.
fn still(rider: SimConfig) -> SimConfig {
    rider.with(Duration::ZERO, Fault::Cadence { rpm: 0.0 })
}

#[tokio::test(start_paused = true)]
async fn the_first_trainer_is_the_one_whose_pedals_turn() {
    let riders = vec![still(rider("neighbour")), still(rider("me"))];
    let (connections, faults) = Connections::simulator(riders, Known::default());
    let mut state = connections.state();
    assert_eq!(state.borrow().trainer.link, LinkState::Searching);
    let two = until(&mut state, |s| {
        let nearby = &s.trainer.nearby;
        nearby.len() == 2 && nearby.iter().all(|n| n.live.power_w.is_some())
    })
    .await;
    assert!(two.trainer.nearby.iter().all(|n| !n.pedalling));
    sleep(secs(60.0)).await;
    assert_eq!(state.borrow().trainer.device, None);
    // Not the strongest signal, and taken within moments.
    faults.put(1, Fault::Cadence { rpm: 80.0 });
    let begin = Instant::now();
    let taken = until(&mut state, |s| s.trainer.device.is_some()).await;
    assert!(begin.elapsed() < secs(3.0));
    assert_eq!(taken.trainer.device, Some(rider("me").trainer_identity));
    assert!(connected(&taken) && taken.trainer.live.power_w.is_some());
    assert!(taken.trainer.nearby.is_empty());

    // Forgotten, it is not taken again.
    connections.forget(Sensor::Trainer);
    until(&mut state, |s| s.trainer.device.is_none()).await;
    sleep(secs(60.0)).await;
    assert_eq!(state.borrow().trainer.link, LinkState::None);
    connections.close().await.unwrap();
}

/// Without a cadence it is told by its power, and the few watts of a trainer
/// that stands still are none.
#[tokio::test(start_paused = true)]
async fn a_trainer_without_a_cadence_is_taken_by_its_power() {
    let without = |name, sensor| {
        let sensor = Fault::CadenceSensor(sensor);
        still(rider(name)).with(Duration::ZERO, sensor)
    };
    let neighbour = SimConfig {
        idle_w: 5,
        ..without("neighbour", CadenceSensor::Missing)
    };
    let riders = vec![neighbour, without("me", CadenceSensor::Dead)];
    let (connections, faults) = Connections::simulator(riders, Known::default());
    let mut state = connections.state();
    until(&mut state, |s| s.trainer.nearby.len() == 2).await;
    sleep(secs(60.0)).await;
    assert_eq!(state.borrow().trainer.device, None);
    faults.put(1, Fault::Cadence { rpm: 80.0 });
    let taken = until(&mut state, |s| s.trainer.device.is_some()).await;
    assert_eq!(taken.trainer.device, Some(rider("me").trainer_identity));
    connections.close().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn once_the_pedals_of_two_trainers_have_turned_the_rider_chooses() {
    let mine = rider("me").trainer_identity;
    let riders = vec![rider("neighbour"), rider("me")];
    let (connections, faults) = Connections::simulator(riders, Known::default());
    let mut state = connections.state();
    let two = until(&mut state, |s| s.trainer.undecided).await;
    // The strongest signal first.
    assert_eq!(two.trainer.nearby[1].device, mine);
    // The rider steps off to choose, and the neighbour pedals on.
    faults.put(1, Fault::Cadence { rpm: 0.0 });
    sleep(secs(60.0)).await;
    let still = state.borrow().clone();
    assert!(still.trainer.undecided && still.trainer.device.is_none());
    let turning: Vec<_> = still.trainer.nearby.iter().map(|n| n.pedalling).collect();
    assert_eq!(turning, [true, false]);
    connections.choose(Sensor::Trainer, mine.clone());
    let chosen = until(&mut state, |s| s.trainer.device.is_some()).await;
    // It was linked to be seen already.
    assert!(connected(&chosen) && chosen.trainer.device == Some(mine));
    assert!(chosen.trainer.nearby.is_empty() && !chosen.trainer.undecided);
    connections.close().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn the_first_strap_is_the_only_one_that_answers() {
    let device = SimDevice::HeartRate;
    let riders = vec![rider("neighbour"), rider("me")];
    let (connections, faults) = Connections::simulator(riders, Known::default());
    let mut state = connections.state();
    until(&mut state, |s| s.heart_rate.nearby.len() == 2).await;
    for _ in 0..60 {
        sleep(secs(1.0)).await;
        // Left to their owners.
        let nearby = &state.borrow().heart_rate.nearby;
        assert!(nearby.iter().all(|n| n.live.heart_rate_bpm.is_none()));
    }
    assert_eq!(state.borrow().heart_rate.device, None);
    let why = Absence::NotSeen;
    faults.put(0, Fault::Absent { device, why });
    let taken = until(&mut state, |s| s.heart_rate.device.is_some()).await;
    let mine = Some(rider("me").heart_rate_identity);
    assert_eq!(taken.heart_rate.device, mine);
    assert!(taken.heart_rate.live.heart_rate_bpm.is_some());

    connections.forget(Sensor::HeartRate);
    until(&mut state, |s| s.heart_rate.device.is_none()).await;
    sleep(secs(60.0)).await;
    assert_eq!(state.borrow().heart_rate.link, LinkState::None);
    // The list still shows what it measures.
    let looking = connections.look(Sensor::HeartRate);
    until(&mut state, |s| {
        s.heart_rate
            .nearby
            .iter()
            .any(|n| n.live.heart_rate_bpm.is_some())
    })
    .await;
    assert_eq!(state.borrow().heart_rate.device, None);
    drop(looking);
    connections.close().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_strap_heard_before_the_ride_is_still_taken_in_it() {
    let (device, why) = (SimDevice::HeartRate, Absence::NotSeen);
    let (me, visitor) = (rider("me"), rider("visitor"));
    let known = Known {
        trainer: Some(me.trainer_identity.clone()),
        heart_rate: None,
    };
    let mine = me.heart_rate_identity.clone();
    let riders = vec![
        visitor.with(Duration::ZERO, Fault::Absent { device, why }),
        me,
    ];
    let (connections, faults) = Connections::simulator(riders, known);
    let mut state = connections.state();
    until(&mut state, connected).await;
    assert_eq!(state.borrow().heart_rate.device, None);
    let mut ride = start(&connections, 600, 150.0);
    // The stronger signal, but not here when the ride began.
    faults.put(0, Fault::Present { device });
    let taken = until(&mut state, |s| s.heart_rate.device.is_some()).await;
    assert_eq!(taken.heart_rate.device, Some(mine));
    until(&mut ride.snapshots, |s| s.hr_bpm.is_some()).await;
    // It has joined the ride, and never dropped out of it.
    let recorded = end(ride).await.recorded().clone();
    let events: Vec<EventType> = recorded.events.iter().map(|own| own.kind).collect();
    assert_eq!(events, [EventType::Stop]);
    connections.close().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_strap_that_turns_up_during_a_ride_is_left_alone() {
    let device = SimDevice::HeartRate;
    let why = Absence::NotSeen;
    let me = rider("me").with(Duration::ZERO, Fault::Absent { device, why });
    let trainer = Some(me.trainer_identity.clone());
    let (known, mine) = (
        Known {
            trainer,
            heart_rate: None,
        },
        me.heart_rate_identity.clone(),
    );
    let (connections, faults) = Connections::simulator(vec![me], known);
    let mut state = connections.state();
    let mut ride = start(&connections, 600, 150.0);
    until(&mut ride.snapshots, riding).await;
    faults.put(0, Fault::Present { device });
    sleep(secs(300.0)).await;
    assert_eq!(state.borrow().heart_rate.device, None);
    assert_eq!(state.borrow().heart_rate.link, LinkState::None);
    // After the ride one is searched again.
    end(ride).await;
    let taken = until(&mut state, |s| s.heart_rate.device.is_some()).await;
    assert_eq!(taken.heart_rate.device, Some(mine));
    connections.close().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_first_strap_is_searched_only_while_somebody_waits_for_it() {
    let (device, why) = (SimDevice::HeartRate, Absence::NotSeen);
    let me = rider("me").with(Duration::ZERO, Fault::Absent { device, why });
    let known = Known {
        trainer: Some(me.trainer_identity.clone()),
        heart_rate: None,
    };
    let (connections, faults) = Connections::simulator(vec![me.clone()], known);
    let mut state = connections.state();
    let begin = Instant::now();
    let rests = |s: &State| s.heart_rate.link == LinkState::None;
    let resting = until(&mut state, rests).await;
    assert_eq!(resting.heart_rate.since - begin, SEARCH_FOR);
    // The trainer is not touched by that.
    assert!(connected(&resting));

    // As long as the screen is there that waits for it.
    let begin = Instant::now();
    let waiting = connections.search();
    let searches = until(&mut state, |s| s.heart_rate.link == LinkState::Searching).await;
    assert_eq!(searches.heart_rate.since, begin);
    sleep(SEARCH_FOR * 5).await;
    assert_eq!(state.borrow().heart_rate.link, LinkState::Searching);
    drop(waiting);
    until(&mut state, rests).await;
    assert_eq!(begin.elapsed(), SEARCH_FOR * 5);

    // It is there now, and nobody hears it until the next word.
    faults.put(0, Fault::Present { device });
    sleep(secs(60.0)).await;
    assert!(rests(&state.borrow()));
    let begin = Instant::now();
    drop(connections.search());
    let taken = until(&mut state, |s| s.heart_rate.device.is_some()).await;
    assert!(begin.elapsed() < secs(8.0), "{:?}", begin.elapsed());
    assert_eq!(taken.heart_rate.device, Some(me.heart_rate_identity));
    connections.close().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn another_strap_from_the_list() {
    let me = rider("me");
    let riders = vec![me.clone(), rider("other")];
    let (connections, _) = Connections::simulator(riders, known(&me));
    let mut state = connections.state();
    until(&mut state, |s| s.heart_rate.link == LinkState::Connected).await;
    let looking = connections.look(Sensor::HeartRate);
    let list = until(&mut state, |s| {
        let nearby = &s.heart_rate.nearby;
        nearby.len() == 2 && nearby.iter().all(|n| n.live.heart_rate_bpm.is_some())
    })
    .await;
    // One's own is there, though it does not advertise while it is linked.
    let devices: Vec<_> = list.heart_rate.nearby.iter().map(|n| &n.device).collect();
    let other = rider("other").heart_rate_identity;
    assert_eq!(devices, [&me.heart_rate_identity, &other]);
    connections.choose(Sensor::HeartRate, other.clone());
    let chosen = until(&mut state, |s| s.heart_rate.device.as_ref() == Some(&other)).await;
    // Both rows keep their places.
    let devices: Vec<_> = chosen.heart_rate.nearby.iter().map(|n| &n.device).collect();
    assert_eq!(devices, [&me.heart_rate_identity, &other]);
    drop(looking);
    until(&mut state, |s| s.heart_rate.nearby.is_empty()).await;
    assert_eq!(state.borrow().heart_rate.link, LinkState::Connected);
    // The trainer was not touched.
    assert_eq!(state.borrow().trainer.device, Some(me.trainer_identity));
    connections.close().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_sleeping_trainer_is_waited_for_and_a_ride_begins_when_it_wakes() {
    for why in [Absence::NotSeen, Absence::NoAnswer] {
        let device = TRAINER;
        let me = rider("me").with(Duration::ZERO, Fault::Absent { device, why });
        let (connections, faults) = Connections::simulator(vec![me.clone()], known(&me));
        let mut state = connections.state();
        let asleep = until(&mut state, |s| s.trainer.absence.is_some()).await;
        assert_eq!(asleep.trainer.absence, Some(why));
        assert_eq!(asleep.trainer.link, LinkState::Searching);
        assert_eq!(asleep.trainer.device, Some(me.trainer_identity.clone()));
        let mut ride = start(&connections, 600, 150.0);
        sleep(secs(300.0)).await;
        assert_eq!(ride.snapshots.borrow().state, RideState::Starting);
        faults.put(0, Fault::Present { device });
        let awake = until(&mut state, connected).await;
        assert_eq!(awake.trainer.absence, None);
        until(&mut ride.snapshots, riding).await;
        end(ride).await;
        connections.close().await.unwrap();
    }
}

#[tokio::test(start_paused = true)]
async fn bluetooth_goes_off_and_on_in_a_ride() {
    let me = rider("me");
    let (connections, faults) = Connections::simulator(vec![me.clone()], known(&me));
    let mut state = connections.state();
    until(&mut state, connected).await;
    let mut ride = start(&connections, 600, 150.0);
    until(&mut ride.snapshots, riding).await;
    faults.put(0, Fault::Adapter(AdapterState::Off));
    let off = until(&mut state, |s| {
        s.bluetooth == AdapterState::Off && s.trainer.link == LinkState::Lost
    })
    .await;
    assert!(off.trainer.since.elapsed() < secs(1.0));
    until(&mut ride.snapshots, |s| {
        matches!(s.state, RideState::Paused(_)) && s.resume_by.is_none() && !s.erg.on
    })
    .await;
    sleep(secs(100.0)).await;
    faults.put(0, Fault::Adapter(AdapterState::On));
    until(&mut state, |s| {
        s.bluetooth == AdapterState::On && connected(s)
    })
    .await;
    until(&mut ride.snapshots, riding).await;
    end(ride).await;
    connections.close().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_trainer_that_refuses_control_is_ridden_all_the_same() {
    let me = rider("me").with(Duration::ZERO, Fault::RefuseControl { refuse: true });
    let (connections, _) = Connections::simulator(vec![me.clone()], known(&me));
    let mut ride = start(&connections, 20, 200.0);
    let snapshot = until(&mut ride.snapshots, |s| s.metrics.riding_s == 10).await;
    assert_eq!((snapshot.target_w, snapshot.erg.on), (Some(200), false));
    assert_eq!(snapshot.trainer.status, Some(Status::Connected));
    let recorded = end(ride).await.recorded().clone();
    assert!(recorded.samples.iter().all(|s| !s.erg_on));
    connections.close().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn another_trainer_in_the_middle_of_a_ride() {
    let me = rider("me");
    let riders = vec![me.clone(), rider("other")];
    let (connections, _) = Connections::simulator(riders, known(&me));
    let mut state = connections.state();
    until(&mut state, connected).await;
    let mut ride = start(&connections, 600, 180.0);
    until(&mut ride.snapshots, riding).await;
    let other = rider("other").trainer_identity;
    connections.choose(Sensor::Trainer, other.clone());
    until(&mut ride.snapshots, |s| {
        matches!(s.state, RideState::Paused(_)) && !s.erg.on
    })
    .await;
    // The new one gets the target by itself.
    until(&mut ride.snapshots, riding).await;
    assert_eq!(state.borrow().trainer.device, Some(other));
    // Forgotten on the way: the ride can still be ended.
    connections.forget(Sensor::Trainer);
    until(&mut ride.snapshots, |s| {
        matches!(s.state, RideState::Paused(_)) && s.resume_by.is_none() && !s.erg.on
    })
    .await;
    end(ride).await;
    connections.close().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_new_id_is_told_and_kept() {
    let me = rider("me");
    let (connections, faults) = Connections::simulator(vec![me.clone()], known(&me));
    let mut state = connections.state();
    until(&mut state, connected).await;
    faults.put(0, Fault::NewId { device: TRAINER });
    let back = until(&mut state, |s| {
        connected(s) && s.trainer.device != Some(me.trainer_identity.clone())
    })
    .await;
    assert_eq!(back.trainer.device.unwrap().name, me.trainer_identity.name);
    connections.close().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn closing_in_the_middle_of_a_ride_ends_it() {
    let me = rider("me");
    let (connections, _) = Connections::simulator(vec![me.clone()], known(&me));
    let mut ride = start(&connections, 600, 150.0);
    until(&mut ride.snapshots, riding).await;
    let looking = connections.look(Sensor::Trainer);
    connections.close().await.unwrap();
    // The ride has lost its devices, and is recorded all the same.
    until(&mut ride.snapshots, |s| !s.erg.on).await;
    let recorded = end(ride).await.recorded().clone();
    assert!(!recorded.samples.is_empty());
    drop(looking);
}
