//! Whole rides on the simulator, through everything that a window does with them.
use super::*;
use crate::{
    feed::{
        Command,
        live::{Live, Simulator, beside::Beside},
        script,
    },
    headless::Paper,
    scratch::{self, Lent},
    summary::File,
};
use std::{fs, time::Instant};
use takeapull_core::device::AdapterState;
use takeapull_core::session::{Background, Choice, FrontReason, FtpSource, StopReason};
use takeapull_ride::Known;
use takeapull_store::{Copy, Schedule, Scheduled, Store, read_session, read_summary, read_survey};

const FTP: u32 = 270;

pub fn store(name: &str) -> Lent {
    let store = scratch::store(name);
    let own = |file: &mut takeapull_store::Settings| {
        (file.ftp_w, file.title_seen) = (Some(FTP), true);
    };
    store.update_settings(own).unwrap();
    store
}

pub fn stage(ui: &ui::App, store: &Store, events: &[&str]) -> Stage {
    let events: Vec<_> = events.iter().map(|own| own.parse().unwrap()).collect();
    let simulator = Simulator::new(FTP, &events).unwrap();
    let known = simulator.known();
    on(ui, store, simulator, known)
}

/// The rider's own trainer is known, and sleeps.
pub fn asleep(ui: &ui::App, store: &Store) -> Stage {
    let simulator = Simulator::new(FTP, &[]).unwrap();
    let known = simulator.known();
    let silent = ["trainer:silent".parse().unwrap()];
    let (simulator, known) = simulator.surround(&silent, known, AdapterState::On, 0.);
    on(ui, store, simulator, known)
}

fn on(ui: &ui::App, store: &Store, simulator: Simulator, known: Known) -> Stage {
    let simulator = simulator.keeping(Some(Box::new(store.doubts(true))));
    let workout = script::workout("th-delta-60-3x9").unwrap();
    let live = Live::simulated(workout, FTP, simulator, known, false, None).unwrap();
    let world = World {
        devices: Devices::Live(Box::new(live.sensors(true))),
        feed: Feed::Live(Box::new(live)),
        own: Own::new(Ok(store.clone())),
        diary: Diary::new(Some(store.clone()), None),
        asked: true,
        last_on: None,
        beside: Beside::default(),
    };
    Stage::new(ui.clone_strong(), world, None)
}

/// Goes on until this is so, and fails if it never is.
pub fn until(stage: &mut Stage, frame: f64, is: impl Fn(&Stage) -> bool) {
    for _ in 0..200_000 {
        if is(stage) {
            return;
        }
        stage.go_on(frame);
    }
    panic!("{:?} at {}", stage.shown, stage.now);
}

/// What the program holds, in megabytes.
fn holds() -> f64 {
    let own = std::process::id().to_string();
    let told = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &own])
        .output();
    let told = told.unwrap().stdout;
    let told = String::from_utf8(told).unwrap();
    told.trim().parse::<f64>().unwrap() / 1024.
}

/// It opens no window.
#[test]
#[ignore = "needs a graphics card"]
fn an_hour_with_drops_and_pauses_costs_the_same_all_the_way_and_is_known_everywhere() {
    const PART: usize = 600;
    let store = store("hour");
    let (paper, ui) = Paper::new([1600, 1000], 1.).unwrap();
    let events = [
        "heart:500-560",
        "power:1200-1215",
        "pause:1500-1530",
        "pause:2600-2700",
        "heart:3000-3010",
    ];
    let mut stage = stage(&ui, &store, &events);
    stage.read_rider(Who::Her, paper.card().clone());
    stage.await_rider().unwrap();
    stage.grant(Wish::Start);
    until(&mut stage, FRAME, |own| own.shown == Shown::Ride);
    assert!(stage.tick.waits);
    let mut parts = Vec::new();
    let mut most = 0.;
    // every sixth part of the hour, a second of it in frames and the rest of it faster
    for part in 0..6 {
        let mut costs = Vec::new();
        for second in 0..PART {
            for _ in 0..4 {
                let begins = Instant::now();
                stage.go_on(if second % 20 == 0 { FRAME } else { 0.25 });
                stage.draw_rider(paper.card()).unwrap();
                paper.draw().unwrap();
                costs.push(begins.elapsed().as_secs_f64() * 1e3);
            }
            most = f64::max(most, stage.tick.ridden.len() as f64);
        }
        paper.finish().unwrap();
        costs.sort_by(f64::total_cmp);
        parts.push((costs[costs.len() / 2], holds()));
        println!(
            "part {part}: {:.2} ms, {:.0} MB",
            parts[part].0, parts[part].1
        );
    }
    let (first, last) = (parts[1], parts[5]);
    assert!(
        last.0 < 1.5 * first.0 && last.1 < first.1 + 40.,
        "{parts:?}"
    );
    until(&mut stage, 0.25, |own| own.shown == Shown::Summary);
    stage.go_on(FRAME);

    let summary = stage.summary.as_ref().unwrap();
    // the rider of the simulator has no heart that anybody could set
    assert!(stage.own.settings().max_hr_bpm.is_none() && !summary.asks_max_heart());
    let ride = stage.told.clone().unwrap();
    let Copy::There(copy) = store.copy_of(ride.dir()) else {
        panic!("there is no file for the rider");
    };
    let name = copy.file_name().unwrap().to_string_lossy().into_owned();
    assert_eq!(*summary.file(), File::There(name));
    assert!(ride.past.ended_s.is_none() && ride.past.riding_s >= 3590);
    // without the trainer the ride waits too
    assert_eq!(ride.past.pauses.len(), 3, "{:?}", ride.past.pauses);
    assert_eq!(ui.global::<ui::Summary>().get_load().text, {
        slint::format!("{:.0}", ride.past.load.unwrap())
    });
    // how hard it was goes with it at once
    stage.grant(Wish::Effort(7));
    assert_eq!(read_survey(ride.dir()).rpe, Some(7));
    assert_eq!(read_summary(ride.dir()).unwrap().load, ride.past.load);

    // the first screen knows it, and so do the calendar and the progress
    stage.grant(Wish::Done);
    stage.go_on(FRAME);
    assert!(stage.shown == Shown::First && stage.last_on == Some(ride.day));
    let day = stage.diary.on(ride.day, FTP);
    assert!(matches!(&day[..], [crate::diary::Entry::Ridden(own)] if own.dir() == ride.dir()));
    for room in [ui::Room::Calendar, ui::Room::Progress, ui::Room::Today] {
        stage.grant(Wish::Go(room));
        stage.go_on(FRAME);
        paper.draw().unwrap();
    }
    // and the next ride begins on the same devices
    stage.grant(Wish::Start);
    until(&mut stage, FRAME, |own| {
        own.shown == Shown::Ride && !own.tick.waits
    });
    until(&mut stage, 0.25, |own| own.tick.ridden.len() > 70);
    // the window is closed in it
    stage.close();
    assert_eq!(store.session_dirs().unwrap().len(), 2);
    assert!(store.recover().unwrap().closed.is_empty());
}

/// It opens no window.
#[test]
#[ignore = "needs a graphics card"]
fn a_ride_that_is_not_kept_or_not_ridden_changes_nothing() {
    let store = store("short");
    let (_paper, ui) = Paper::new([1600, 1000], 1.).unwrap();
    let mut stage = stage(&ui, &store, &[]);
    // back before the first stroke
    stage.grant(Wish::Start);
    until(&mut stage, FRAME, |own| own.shown == Shown::Ride);
    stage.grant(Wish::End);
    until(&mut stage, FRAME, |own| own.shown == Shown::First);
    // and ended after half a minute
    stage.grant(Wish::Start);
    until(&mut stage, FRAME, |own| own.tick.ridden.len() > 30);
    stage.grant(Wish::End);
    until(&mut stage, FRAME, |own| own.shown == Shown::Summary);
    stage.go_on(FRAME);
    assert_eq!(*stage.summary.as_ref().unwrap().file(), File::Short);
    assert!(stage.told.is_none() && store.session_dirs().unwrap().is_empty());
    // nobody asks how hard it was
    stage.grant(Wish::Effort(3));
    stage.grant(Wish::ShowFile);
    stage.go_on(FRAME);
    assert!(stage.outside().is_empty() && !ui.global::<ui::Summary>().get_asks());
    assert_eq!(stage.summary.as_ref().unwrap().effort(), None);
    stage.grant(Wish::Done);
    stage.go_on(FRAME);
    assert!(stage.shown == Shown::First && stage.last_on.is_none());
}

/// It opens no window.
#[test]
#[ignore = "needs a graphics card"]
fn a_ride_that_could_not_be_stored_can_be_stored_from_the_summary() {
    let store = store("again");
    let (_paper, ui) = Paper::new([1600, 1000], 1.).unwrap();
    let mut stage = stage(&ui, &store, &[]);
    stage.grant(Wish::Start);
    until(&mut stage, 0.25, |own| own.tick.ridden.len() > 100);
    // all of a sudden nothing can be written there
    fs::remove_dir_all(store.sessions_dir()).unwrap();
    fs::write(store.sessions_dir(), "").unwrap();
    stage.grant(Wish::Ride(Command::TogglePause));
    stage.grant(Wish::End);
    until(&mut stage, FRAME, |own| own.shown == Shown::Summary);
    let file = |stage: &Stage| stage.summary.as_ref().unwrap().file().clone();
    assert_eq!(file(&stage), File::NotWritten);
    stage.grant(Wish::Effort(5));
    // it was ended early, for want of time
    stage.grant(Wish::Why(2));
    stage.grant(Wish::ShowFile);
    stage.go_on(FRAME);
    assert_eq!(file(&stage), File::NotWritten);
    fs::remove_file(store.sessions_dir()).unwrap();
    stage.grant(Wish::ShowFile);
    stage.go_on(FRAME);
    assert!(matches!(file(&stage), File::There(_)));
    let ride = stage.told.clone().unwrap();
    // both answers with their time
    let said = read_survey(ride.dir());
    assert_eq!(
        (said.rpe, said.stop_reason),
        (Some(5), Some(StopReason::Time))
    );
    assert!(said.rpe_answered_at.is_some() && said.stop_reason_answered_at.is_some());
    // now it can be shown
    stage.grant(Wish::ShowFile);
    assert_eq!(stage.outside().len(), 1);
    assert_eq!(stage.diary.rides(ride.day..=ride.day, FTP).len(), 1);
}

/// It opens no window.
#[test]
#[ignore = "needs a graphics card"]
fn a_session_says_what_was_offered_and_what_was_chosen() {
    use crate::first::Ask::{End, Look, Pick};
    use Choice::*;
    let (_paper, ui) = Paper::new([1600, 1000], 1.).unwrap();
    let library = takeapull_store::open_library_workouts();
    let planned = library.iter().find(|own| own.key == "th-delta-90-4x12");
    let planned = planned.unwrap();
    let today = chrono::Local::now().date_naive();
    // how many days ahead it is planned, what is done on the first screen, and what that makes of it
    let looks: [(_, &[_], _, _, _); 6] = [
        (Some(0), &[], Planned, Some(1), FrontReason::PlannedToday),
        (
            Some(0),
            &[Look],
            Planned,
            Some(1),
            FrontReason::PlannedToday,
        ),
        (
            Some(0),
            &[Pick(1)],
            Alternative,
            Some(3),
            FrontReason::PlannedToday,
        ),
        (
            Some(0),
            &[Look, End(true)],
            Library,
            None,
            FrontReason::PlannedToday,
        ),
        (Some(2), &[], Front, Some(1), FrontReason::PlannedLater),
        (None, &[], Front, Some(1), FrontReason::FirstRide),
    ];
    for (days, asks, choice, chosen_rank, front_reason) in looks {
        let store = store("offers");
        let mut schedule = Schedule::default();
        if let Some(days) = days {
            let day = today + chrono::Days::new(days);
            schedule.set(day, Some(Scheduled::new(planned)));
        }
        store.save_schedule(&schedule).unwrap();
        let mut stage = stage(&ui, &store, &[]);
        stage.asked = None;
        stage.renew_first();
        // what nobody has seen was not offered
        stage.go_on(FRAME);
        asks.iter().for_each(|ask| stage.grant(Wish::First(*ask)));
        let front = stage.first.front().workout.id();
        stage.grant(Wish::Start);
        until(&mut stage, 0.25, |own| own.tick.ridden.len() > 70);
        stage.close();
        let dirs = store.session_dirs().unwrap();
        let session = read_session(&dirs[0]).unwrap().session;
        let own = session.background;
        assert_eq!(session.workout.unwrap().workout_id, front);
        let offers = own.candidate_workout_ids.clone().unwrap();
        assert_eq!(offers.len(), 4);
        assert_eq!(offers[0] == planned.workout.id(), days.is_some());
        let place = offers.iter().position(|own| *own == front);
        assert_eq!(place.map(|own| own as u32 + 1), chosen_rank);
        let expected = Background {
            ftp_source: Some(FtpSource::Manual),
            max_hr: None,
            scheduled: Some(choice == Planned),
            recommended_by: Some("takeapull/offers-1".into()),
            candidate_workout_ids: Some(offers),
            chosen_rank,
            choice: Some(choice),
            front_reason: Some(front_reason),
        };
        assert_eq!(own, expected, "{days:?}, {asks:?}");
    }
}
