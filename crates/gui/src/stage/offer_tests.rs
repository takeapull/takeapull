//! What a session says of how the rider came to its workout. The processor draws the window, so no graphics card is needed.
use super::{
    files_tests::{OWN, files, names_in, plain},
    ride_tests::{store, until},
    *,
};
use crate::{
    feed::{
        live::{Live, Simulator},
        script,
    },
    first::Ask::Pick,
    headless::Paper,
    scratch::Folder,
};
use std::{fs, path::PathBuf};
use takeapull_core::{
    session::{Background, Choice, FtpSource, Session},
    workout::Origin,
};
use takeapull_store::{Scheduled, Store, open_library_workouts, read_session};

const FTP: u32 = 200;
/// What the first launch shows, by its key in the library.
const FIRST: &str = "tp-pull-30-3x4";

/// The window as it opens. `asked`: whether the workout was named on the command line.
pub(super) fn stage(ui: &ui::App, store: &Store, workout: &str, asked: bool) -> Stage {
    let simulator = Simulator::new(FTP, &[]).unwrap();
    let known = simulator.known();
    let workout = script::workout(workout).unwrap();
    let live = Live::simulated(workout, FTP, simulator, known, false, None).unwrap();
    let world = World {
        devices: Devices::Live(Box::new(live.sensors(true))),
        feed: Feed::Live(Box::new(live)),
        own: Own::new(Ok(store.clone())),
        diary: Diary::new(Some(store.clone()), None),
        asked,
        last_on: None,
        beside: Beside::default(),
    };
    Stage::new(ui.clone_strong(), world, None)
}

/// Rides what is in front for a minute, and what is recorded of it.
fn ridden(mut stage: Stage, store: &Store) -> Session {
    if stage.shown == Shown::First {
        stage.grant(Wish::Start);
        until(&mut stage, FRAME, |own| {
            matches!(own.shown, Shown::Launch | Shown::Ride)
        });
    }
    if stage.shown == Shown::Launch {
        let is_ready = |own: &Stage| own.launch.as_ref().is_some_and(Launch::is_ready);
        until(&mut stage, FRAME, is_ready);
        stage.grant(Wish::Begin);
    }
    until(&mut stage, 0.25, |own| own.tick.ridden.len() > 70);
    stage.close();
    let dirs = store.session_dirs().unwrap();
    // neither a name nor a path of a file is in any file of a ride
    assert_eq!(names_in(dirs.last().unwrap()), Vec::<PathBuf>::new());
    read_session(dirs.last().unwrap()).unwrap().session
}

#[test]
fn the_first_ride_says_so_and_names_no_workout_that_nobody_saw() {
    let (_paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    for looks_around in [false, true] {
        let store = store("first-ride");
        store.update_settings(|own| own.ftp_w = None).unwrap();
        let mut stage = stage(&ui, &store, FIRST, false);
        assert!(stage.launch.as_ref().is_some_and(Launch::is_first));
        if looks_around {
            stage.grant(Wish::LookAround);
            assert!(stage.shown == Shown::First);
        }
        let session = ridden(stage, &store);
        let own = session.background;
        assert_eq!(own.front_reason, Some(FrontReason::FirstRide));
        assert_eq!(own.choice, Some(Choice::Front));
        assert_eq!((own.scheduled, own.chosen_rank), (Some(false), Some(1)));
        let offers = own.candidate_workout_ids.unwrap();
        assert_eq!(Some(offers[0]), session.workout_id);
        // the first screen shows another one beside it, the first launch does not
        assert_eq!(offers.len(), 1 + usize::from(looks_around));
    }
}

#[test]
fn a_workout_of_the_command_line_was_not_offered() {
    let (_paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    let folder = Folder::new("named");
    let file = folder.join("named.zwo");
    let steady = "<SteadyState Duration=\"300\" Power=\"0.6\"/>";
    let text = format!("<workout_file><workout>{steady}</workout></workout_file>");
    fs::write(&file, text).unwrap();
    let file = file.to_str().unwrap();
    // also for somebody who has never ridden
    for (workout, choice) in [("th-delta-60-3x9", Choice::Library), (file, Choice::File)] {
        for is_new in [false, true] {
            let store = store("named");
            if is_new {
                store.update_settings(|own| own.ftp_w = None).unwrap();
            }
            let own = ridden(stage(&ui, &store, workout, true), &store).background;
            let ftp_source = own.ftp_source;
            let expected = Background {
                ftp_source,
                choice: Some(choice),
                ..Background::default()
            };
            assert_eq!(own, expected, "{workout}, {is_new}");
            let guess = is_new.then_some(FtpSource::AppDefault);
            assert_eq!(ftp_source, guess.or(Some(FtpSource::Manual)));
        }
    }

    // whoever takes another one after all takes it from what the screen offers
    let store = store("not-named");
    let mut stage = stage(&ui, &store, "th-delta-60-3x9", true);
    stage.grant(Wish::First(Pick(0)));
    let own = ridden(stage, &store).background;
    assert_eq!(own.choice, Some(Choice::Alternative));
    assert_eq!((own.chosen_rank, own.front_reason), (Some(2), None));
    assert_eq!(own.candidate_workout_ids.map(|own| own.len()), Some(4));
}

/// Puts the workout with this key on today.
fn plan(stage: &mut Stage, key: &str) {
    let today = stage.diary.today();
    let all = open_library_workouts();
    let own = all.iter().find(|own| own.key == key).map(Scheduled::new);
    stage.diary.put(today, own);
}

#[test]
fn a_workout_of_ones_own_says_how_it_came_and_what_stood_beside_it() {
    type Way = fn(&mut Stage, &[PathBuf]);
    let (_paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    let ways: [(&str, Way, _, _); 5] = [
        // beside it there is the card "Today" and no other
        (
            "opened",
            |own, files| own.open_files(&files[..1]),
            Choice::File,
            1,
        ),
        (
            "several",
            |own, files| own.open_files(files),
            Choice::Library,
            4,
        ),
        (
            "found",
            |own, files| {
                own.open_files(&files[..1]);
                own.first.forget_opened();
                own.go_on(FRAME);
                own.open_files(files);
            },
            Choice::Library,
            4,
        ),
        // what has changed since then, nobody has seen
        (
            "several over the calendar",
            |own, files| {
                own.grant(Wish::Go(ui::Room::Calendar));
                plan(own, "th-delta-60-3x9");
                own.open_files(files);
            },
            Choice::Library,
            4,
        ),
        // on its day it is an offer like any other
        (
            "planned",
            |own, files| {
                own.open_files(&files[..1]);
                let today = own.diary.today();
                own.diary.put_offer(today, &own.first.front().clone());
                own.grant(Wish::Go(ui::Room::Calendar));
                own.grant(Wish::Go(ui::Room::Today));
            },
            Choice::Planned,
            1,
        ),
    ];
    let planned = script::workout("th-delta-90-4x12").unwrap().id();
    for (way, comes, choice, count) in ways {
        let store = store("own-ways");
        let (_folder, files) = files("ways", &[("loop.zwo", OWN), ("z.zwo", &plain("Z", 20))]);
        let mut stage = stage(&ui, &store, "th-delta-60-3x9", false);
        plan(&mut stage, "th-delta-90-4x12");
        stage.renew_first();
        stage.go_on(FRAME);
        comes(&mut stage, &files);
        stage.go_on(FRAME);
        let own = stage.first.front().workout.id();
        let session = ridden(stage, &store);
        assert_eq!(session.workout_id, Some(own), "{way}");
        let workout = session.workout.unwrap();
        assert_eq!((workout.origin, workout.name), (Origin::ImportedZwo, None));
        let offers = session.background.candidate_workout_ids.clone().unwrap();
        let is_planned = choice == Choice::Planned;
        let first = if is_planned { own } else { planned };
        assert_eq!((offers.len(), offers[0]), (count, first), "{way}");
        let expected = Background {
            ftp_source: Some(FtpSource::Manual),
            max_hr: None,
            scheduled: Some(is_planned),
            recommended_by: Some("takeapull/offers-1".into()),
            candidate_workout_ids: Some(offers),
            chosen_rank: is_planned.then_some(1),
            choice: Some(choice),
            front_reason: Some(FrontReason::PlannedToday),
        };
        assert_eq!(session.background, expected, "{way}");
    }
}
