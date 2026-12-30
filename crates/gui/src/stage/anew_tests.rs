//! The key to the simulator, and the one that leads back: where they are, what they ask for, and what is said if no other
//! window comes.
use super::{
    files_tests::{OWN, files},
    ride_tests::{self, store, until},
    *,
};
use crate::{
    anew::{Heard, Way},
    feed::{
        devices::scripted::Scripted,
        script::{self, Script},
    },
    first::Ask::{Go, Home, Look},
    headless::Paper,
    scratch::{self, Lent},
    settings::Ask,
};
use slint::SharedString;
use takeapull_core::{device::AdapterState, session::Sensor as Device};
use takeapull_store::KnownDevice;

/// A window on a trainer that is not simulated, as far as the screens know.
fn stage(ui: &ui::App, own: Own, given: &[&str], bluetooth: AdapterState) -> Stage {
    let workout = script::workout("tp-pull-30-3x4").unwrap();
    let script = Script::new(workout, Vec::new(), None, Vec::new());
    let given: Vec<_> = given.iter().map(|own| own.parse().unwrap()).collect();
    let world = World {
        feed: Feed::Script(Box::new(script)),
        devices: Devices::Script(Box::new(Scripted::new(bluetooth, &given))),
        diary: Diary::new(own.store().cloned(), None),
        own,
        asked: false,
        last_on: None,
        beside: Beside::default(),
    };
    Stage::new(ui.clone_strong(), world, None)
}

fn own(store: &Lent) -> Own {
    Own::new(Ok((*store).clone()))
}

const ASLEEP: &str = "trainer:new@900";

fn offers(stage: &mut Stage) -> bool {
    stage.go_on(FRAME);
    stage.ui.global::<ui::Anew>().get_offers()
}

#[test]
fn whoever_may_have_no_trainer_finds_the_key_and_nobody_else() {
    let (_paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    let nobody = scratch::store("nobody");
    use AdapterState::*;
    for (bluetooth, given, is_there) in [
        (On, ASLEEP, true),
        (Off, ASLEEP, true),
        (NotAllowed, ASLEEP, true),
        (Missing, ASLEEP, true),
        // there is one in the room
        (On, "trainer:new", false),
        (On, "trainer:held", false),
        (On, "trainer:two", false),
    ] {
        let mut stage = stage(&ui, own(&nobody), &[given], bluetooth);
        stage.ride_to(4.);
        assert_eq!(offers(&mut stage), is_there, "{bluetooth:?} {given}");
    }
    // it goes when the trainer wakes up
    let mut woken = stage(&ui, own(&nobody), &["trainer:new@5"], On);
    woken.ride_to(4.);
    assert!(offers(&mut woken));
    woken.ride_to(6.);
    until(&mut woken, FRAME, |own| {
        own.launch.as_ref().unwrap().is_awake()
    });
    assert!(!offers(&mut woken));
    // somebody who has only looked around, and not on another screen
    let mut around = stage(&ui, own(&nobody), &[ASLEEP], On);
    around.grant(Wish::LookAround);
    assert!(!offers(&mut around));
    around.grant(Wish::Start);
    until(&mut around, FRAME, |own| own.shown == Shown::Launch);
    assert!(offers(&mut around));
    // whoever has a trainer has only to turn its pedals
    let known = scratch::store("known");
    let trainer = KnownDevice::new("a".into(), None);
    let add = |file: &mut takeapull_store::Settings| {
        file.remember(Device::Trainer, trainer);
    };
    known.update_settings(add).unwrap();
    assert!(!offers(&mut stage(&ui, own(&known), &[ASLEEP], On)));
    // and a picture shows what somebody sees who rides
    let mut paper = stage(&ui, Own::on_paper(), &[ASLEEP], On);
    paper.grant(Wish::Start);
    until(&mut paper, FRAME, |own| own.shown == Shown::Launch);
    assert!(!offers(&mut paper));
}

#[test]
fn nobody_who_has_ridden_sees_the_key_and_the_simulator_has_none() {
    let (_paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    let store = store("ridden");
    let mut rides = ride_tests::stage(&ui, &store, &[]);
    rides.go_to_start();
    assert!(rides.shown == Shown::Launch && !offers(&mut rides));
    until(&mut rides, FRAME, |own| {
        own.launch.as_ref().unwrap().is_ready()
    });
    rides.grant(Wish::Begin);
    until(&mut rides, 0.25, |own| own.tick.ridden.len() > 70);
    rides.close();
    let mut after = stage(&ui, own(&store), &[ASLEEP], AdapterState::On);
    after.grant(Wish::Start);
    until(&mut after, FRAME, |own| own.shown == Shown::Launch);
    assert!(!offers(&mut after));
    after.grant(Wish::Anew);
    assert_eq!(after.wants_other_window(), None);
}

fn trouble(stage: &mut Stage) -> SharedString {
    stage.go_on(FRAME);
    stage.ui.global::<ui::Anew>().get_trouble()
}

#[test]
fn what_is_chosen_goes_along_and_nothing_begins_until_the_other_window_is_there() {
    let (_paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    let nobody = scratch::store("nobody");
    let mut stage = stage(&ui, own(&nobody), &[ASLEEP], AdapterState::On);
    stage.listen(|| {});
    let anew = ui.global::<ui::Anew>();
    anew.invoke_open();
    stage.go_on(FRAME);
    let way = |workout: Option<&str>, rider, ftp_w| Way::ToSimulator {
        workout: workout.map(Into::into),
        rider,
        ftp_w,
    };
    // nobody has said anything of the threshold power, and nobody has chosen the workout that is there
    let first = way(None, Figure::Her, None);
    assert_eq!(stage.wants_other_window(), Some(first));
    assert!(anew.get_opens() && !stage.rests());
    anew.invoke_open();
    stage.go_on(FRAME);
    assert_eq!(stage.wants_other_window(), None);
    // it cannot be opened, and the next one can be asked for
    for (heard, says) in [
        (Heard::Taken, "The simulator is already open"),
        (Heard::Not, "The simulator did not open"),
    ] {
        stage.stay_without_other_window(heard);
        assert_eq!(trouble(&mut stage), says);
        assert!(!anew.get_opens() && anew.get_offers());
        stage.grant(Wish::Anew);
        assert!(trouble(&mut stage).is_empty() && stage.wants_other_window().is_some());
    }
    stage.stay_without_other_window(Heard::Not);
    // one of the library that somebody has gone to goes along by its key
    stage.grant(Wish::LookAround);
    for ask in [Look, Go(1)] {
        stage.grant(Wish::First(ask));
    }
    let front = stage.first.front().workout.id();
    stage.grant(Wish::Start);
    until(&mut stage, FRAME, |own| own.shown == Shown::Launch);
    stage.grant(Wish::Anew);
    let library = takeapull_store::open_library_workouts();
    let key = library.iter().find(|own| own.workout.id() == front);
    let key = key.map(|own| &*own.key);
    assert!(key.is_some() && key != Some("tp-pull-30-3x4"));
    let chosen = way(key, Figure::Her, None);
    assert_eq!(stage.wants_other_window(), Some(chosen));
    stage.stay_without_other_window(Heard::Not);
    // a workout of the rider's own goes along as its file, and so does what is set here
    let (_dir, paths) = files("own", &[("a b.zwo", OWN)]);
    stage.own.change(|own| own.rider = Figure::Him);
    stage.grant(Wish::Settings(Ask::Set(ui::Number::Ftp, 245)));
    stage.grant(Wish::LookAround);
    stage.grant(Wish::First(Home));
    assert!(trouble(&mut stage).is_empty());
    stage.open_files(&paths);
    until(&mut stage, FRAME, |own| {
        own.first.front().workout.name.as_deref() == Some("Kjell's Quarry Loop")
    });
    stage.grant(Wish::Start);
    until(&mut stage, FRAME, |own| own.shown == Shown::Launch);
    stage.grant(Wish::Anew);
    let Some(Way::ToSimulator {
        workout: Some(file),
        rider: Figure::Him,
        ftp_w: Some(245),
    }) = stage.wants_other_window()
    else {
        panic!("something stays behind");
    };
    let again = script::workout(&file).unwrap();
    assert_eq!(again.id(), stage.feed.workout().id());
}

#[test]
fn the_way_back_is_everywhere_but_on_the_ride() {
    let (_paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    let store = store("back");
    let mut stage = ride_tests::stage(&ui, &store, &[]);
    let anew = ui.global::<ui::Anew>();
    let asks = |stage: &mut Stage| {
        assert!(anew.get_simulated() && !anew.get_offers());
        stage.grant(Wish::Anew);
        let asked = stage.wants_other_window() == Some(Way::ToOwnTrainer);
        if asked {
            // no ride begins in a window that goes
            stage.grant(Wish::Start);
            assert!(!matches!(stage.shown, Shown::Leaving(_) | Shown::Ride));
            stage.stay_without_other_window(Heard::Taken);
            assert_eq!(trouble(stage), "Already open");
        }
        asked
    };
    assert!(stage.shown == Shown::First && asks(&mut stage));
    for room in [ui::Room::Calendar, ui::Room::Progress, ui::Room::Settings] {
        stage.go(room);
        assert!(trouble(&mut stage).is_empty() && asks(&mut stage));
    }
    stage.go(ui::Room::Today);
    stage.grant(Wish::Start);
    until(&mut stage, FRAME, |own| own.shown == Shown::Ride);
    assert!(!asks(&mut stage));
    // the pedals turn by themselves, and nobody is asked for them
    assert!(!ui.global::<ui::Pause>().get_feels());
    until(&mut stage, 0.25, |own| own.tick.ridden.len() > 70);
    assert!(!asks(&mut stage));
    stage.grant(Wish::End);
    until(&mut stage, FRAME, |own| own.shown == Shown::Summary);
    assert!(asks(&mut stage));
}
