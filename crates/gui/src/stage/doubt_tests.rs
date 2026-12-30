//! What a window does when a ride cannot be stored or cannot be ridden, and when nobody has said how strong he is.
use super::{
    picture::Picture,
    ride_tests::{asleep, stage, store, until},
    *,
};
use crate::{
    alert::{self, Answer},
    feed::Command,
    first::{Told, said::Said},
    headless::Paper,
    ink,
    settings::Ask,
    window::closing::say_last,
};
use std::{
    fs,
    time::{Duration, SystemTime},
};
use takeapull_core::device::{Doubt, Doubts};
use takeapull_core::session::FtpSource;
use takeapull_core::workout::{Origin, Scaling, Step, StepRole, TargetKind, Workout};
use takeapull_store::{SessionFiles, Store, read_session};

/// Nothing can be written there.
fn lock(store: &Store) {
    fs::remove_dir_all(store.sessions_dir()).unwrap();
    fs::write(store.sessions_dir(), "").unwrap();
}

fn unlock(store: &Store) {
    fs::remove_file(store.sessions_dir()).unwrap();
}

fn only_ride(store: &Store) -> SessionFiles {
    let dirs = store.session_dirs().unwrap();
    // of two parts of one ride the store shows only one
    let all = fs::read_dir(store.sessions_dir()).unwrap().count();
    assert_eq!((dirs.len(), all), (1, 1), "{dirs:?}");
    read_session(&dirs[0]).unwrap()
}

/// Through the screen that has something to say before the ride, and so far into the ride.
fn ride_all_the_same(stage: &mut Stage, seconds: usize) {
    stage.grant(Wish::Start);
    until(stage, FRAME, |own| own.shown == Shown::Launch);
    until(stage, FRAME, |own| {
        own.launch.as_ref().is_some_and(Launch::is_ready)
    });
    stage.grant(Wish::Begin);
    assert!(stage.shown == Shown::Ride);
    until(stage, 0.25, |own| own.tick.ridden.len() >= seconds);
}

/// It opens no window.
#[test]
#[ignore = "needs a graphics card"]
fn a_window_that_closes_after_a_ride_that_could_not_be_written_at_first_leaves_all_of_it() {
    let store = store("late");
    lock(&store);
    let (_paper, ui) = Paper::new([1600, 1000], 1.).unwrap();
    let mut stage = stage(&ui, &store, &[]);
    let launch = ui.global::<ui::Launch>();
    // it is said before the ride, and "Start" works all the same
    ride_all_the_same(&mut stage, 10);
    assert_eq!(launch.get_trouble(), "their folder cannot be used");
    let pause = ui.global::<ui::Pause>();
    assert!(stage.tick.unsaved && pause.get_unsaved());
    unlock(&store);
    until(&mut stage, 0.25, |own| own.tick.ridden.len() >= 1000);
    assert!(!stage.tick.unsaved && !pause.get_unsaved());
    assert!(stage.close() && stage.unsaved().is_none());
    let files = only_ride(&store);
    assert!(files.session.is_finished() && files.samples.len() >= 1000);
}

/// It opens no window.
#[test]
#[ignore = "needs a graphics card"]
fn a_window_that_closes_asks_before_a_ride_is_lost() {
    let store = store("closes");
    let (_paper, ui) = Paper::new([1600, 1000], 1.).unwrap();
    let mut stage = stage(&ui, &store, &[]);
    stage.grant(Wish::Start);
    until(&mut stage, 0.25, |own| own.tick.ridden.len() > 100);
    lock(&store);
    stage.close();
    let why = "This ride cannot be saved: its folder cannot be used.";
    assert_eq!(stage.unsaved().as_deref(), Some(why));
    // "Try again", in vain
    stage.close();
    assert_eq!(stage.unsaved().as_deref(), Some(why));
    unlock(&store);
    stage.close();
    assert!(stage.unsaved().is_none());
    assert!(only_ride(&store).samples.len() > 100);
    // the other key ends the questions
    let mut stage = super::ride_tests::stage(&ui, &store, &[]);
    stage.grant(Wish::Start);
    until(&mut stage, 0.25, |own| own.tick.ridden.len() > 100);
    lock(&store);
    stage.close();
    assert!(stage.unsaved().is_some());
    stage.give_up();
    assert!(stage.unsaved().is_none());
}

/// It opens no window.
#[cfg(unix)]
#[test]
#[ignore = "needs a graphics card"]
fn settings_that_hang_do_not_hold_up_the_trainer() {
    use std::{process, thread, time};
    let store = store("settings");
    let (_paper, ui) = Paper::new([1600, 1000], 1.).unwrap();
    let mut stage = stage(&ui, &store, &[]);
    stage.grant(Wish::Start);
    until(&mut stage, 0.25, |own| own.tick.ridden.len() > 70);
    // nobody can write them until somebody reads this
    let hangs = store.root().join("settings.json.tmp");
    let made = process::Command::new("mkfifo").arg(&hangs).status();
    assert!(made.unwrap().success());
    let Feed::Live(own) = &stage.feed else {
        panic!("it is no ride")
    };
    let state = own.state();
    thread::scope(|scope| {
        let reads = scope.spawn(|| {
            // closed once the devices have gone, and a test that fails does not hang
            let begins = time::Instant::now();
            while state.has_changed().is_ok() && begins.elapsed().as_secs() < 20 {
                thread::sleep(time::Duration::from_millis(5));
            }
            fs::read(&hangs).unwrap();
            state.has_changed().is_err()
        });
        stage.own.change(|own| own.max_hr_bpm = Some(180));
        (0..8).for_each(|_| stage.go_on(0.25));
        assert!(stage.close());
        assert!(reads.join().unwrap(), "the trainer has waited for them");
    });
    assert!(only_ride(&store).session.is_finished());
}

/// It opens no window.
#[test]
#[ignore = "needs a graphics card"]
fn a_trainer_that_may_still_brake_is_said_on_the_summary_or_first_of_all_at_the_end() {
    let (_paper, ui) = Paper::new([1600, 1000], 1.).unwrap();
    let summary = ui.global::<ui::Summary>();
    let why = "This ride cannot be saved: its folder cannot be used.";
    // what is said once the window has gone
    let last = |stage: Stage| {
        let said = RefCell::new(Vec::new());
        let stage = RefCell::new(stage);
        let has_let_go = stage.borrow_mut().lets_go();
        let say = |own: &str| said.borrow_mut().push(own.to_owned());
        let ask = |own: &str| {
            say(own);
            Some(Answer::GiveUp)
        };
        say_last(&stage, has_let_go, say, ask);
        (has_let_go, said.into_inner())
    };
    // One that hears nothing any more, one whose link has gone, and one that is there again in time.
    for (event, has_let_go) in [
        ("deaf:20-", false),
        ("power:80-900", false),
        ("power:80-85", true),
    ] {
        for on_summary in [false, true] {
            let store = store("holds");
            let mut stage = stage(&ui, &store, &[event]);
            stage.grant(Wish::Start);
            until(&mut stage, 0.25, |own| own.tick.ridden.len() > 78);
            (0..80).for_each(|_| stage.go_on(0.25));
            lock(&store);
            if on_summary {
                stage.grant(Wish::End);
                until(&mut stage, FRAME, |own| own.shown == Shown::Summary);
                (0..60).for_each(|_| stage.go_on(0.25));
                let said = if has_let_go {
                    ""
                } else {
                    alert::HOLDS_IN_SHORT
                };
                assert_eq!(summary.get_trainer(), said, "{event}");
            }
            let trainer = (!has_let_go && !on_summary).then_some(alert::HOLDS);
            let all: Vec<_> = trainer
                .into_iter()
                .chain([why])
                .map(str::to_owned)
                .collect();
            assert_eq!(last(stage), (has_let_go, all), "{event}, {on_summary}");
        }
    }
    // the next ride takes it away, and what comes after that is said anew
    let store = store("holds");
    let mut stage = stage(&ui, &store, &["power:80-900"]);
    stage.grant(Wish::Start);
    until(&mut stage, 0.25, |own| own.tick.ridden.len() > 78);
    (0..20).for_each(|_| stage.go_on(0.25));
    stage.grant(Wish::End);
    until(&mut stage, FRAME, |own| own.shown == Shown::Summary);
    stage.go_on(FRAME);
    assert!(stage.says_it_holds() && summary.get_trainer() == alert::HOLDS_IN_SHORT);
    // it has the place of the question, which would be there after a ride that was ended early
    assert_eq!(summary.get_question(), "");
    // it is no word about an old ride
    stage.grant(Wish::Done);
    stage.go_on(FRAME);
    assert!(stage.says_it_holds());
    let ride = stage
        .diary
        .rides(stage.diary.today()..=stage.diary.today(), 270);
    stage.open_ride(ride[0].clone());
    stage.go_on(FRAME);
    assert!(stage.shown == Shown::Summary && summary.get_trainer() == "");
    assert_eq!(summary.get_question(), "What ended it?");
    stage.close();
}

/// It opens no window.
#[test]
#[ignore = "needs a graphics card"]
fn an_app_that_is_opened_again_says_on_its_first_screen_that_the_trainer_may_brake() {
    let store = store("again");
    let (_paper, ui) = Paper::new([1600, 1000], 1.).unwrap();
    let first = ui.global::<ui::First>();
    // its link goes under load, and the app is closed
    let mut before = stage(&ui, &store, &["power:80-900"]);
    assert_eq!(first.get_said(), "");
    before.grant(Wish::Start);
    until(&mut before, 0.25, |own| own.tick.ridden.len() > 78);
    (0..20).for_each(|_| before.go_on(0.25));
    assert!(!before.close());
    assert!(store.doubt_path().exists());

    // his trainer hears the next one while that opens, and lets go
    let mut next = stage(&ui, &store, &[]);
    next.go_on(0.);
    assert!(!next.says_it_holds() && first.get_said() == "");
    assert!(next.close());
    assert!(!store.doubt_path().exists());

    // one that is not there cannot: it is said with the first picture, whole, and before what is said of a file
    let ago = |minutes: u64| SystemTime::now() - Duration::from_secs(minutes * 60);
    let doubt = Doubt {
        trainer: "another".into(),
        since: ago(80),
        ridden: ago(59),
        is_held: false,
    };
    store.doubts(true).keep(&doubt).unwrap();
    let mut stage = stage(&ui, &store, &[]);
    stage.go_on(0.);
    assert!(stage.shown == Shown::First && stage.says_it_holds());
    assert!(first.get_holds());
    assert_eq!(first.get_said(), alert::HOLDS_IN_SHORT);
    stage.first.tell(Told::Said(Said {
        what: "It is there already".into(),
        more: String::new(),
    }));
    stage.go_on(FRAME);
    assert_eq!(first.get_said(), alert::HOLDS_IN_SHORT);
    // it has room there
    let places = ui.global::<ui::FirstLayout>();
    let widest = ink::width(alert::HOLDS_IN_SHORT, false) * ui.global::<ui::Tokens>().get_note();
    assert!(widest < places.get_said_most());
    // an hour after that ride nobody has to know of it any more
    until(&mut stage, 0.25, |_| !first.get_holds());
    assert!(!stage.says_it_holds() && first.get_said() == "It is there already");
    stage.close();
    assert!(!store.doubt_path().exists());
}

/// Nobody has said a threshold power there, so the app opens with the screen on which the trainer wakes up.
#[test]
fn a_new_rider_is_told_with_the_first_picture_that_the_trainer_may_brake() {
    let (paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    let launch = ui.global::<ui::Launch>();
    let ago = |minutes: u64| SystemTime::now() - Duration::from_secs(minutes * 60);
    let doubt = || Doubt {
        trainer: "another".into(),
        since: ago(10),
        ridden: ago(5),
        is_held: false,
    };
    let hint = "Too hard or too easy? Scale it on pause";
    // simulated: the doubt is one of the simulator, and otherwise of a trainer that somebody has
    for (simulated, is_said) in [(false, false), (true, true)] {
        let store = store("new-rider");
        store.update_settings(|own| own.ftp_w = None).unwrap();
        store.doubts(simulated).keep(&doubt()).unwrap();
        let mut stage = stage(&ui, &store, &[]);
        stage.go_on(0.);
        assert!(stage.shown == Shown::Launch && stage.launch.as_ref().unwrap().is_first());
        assert_eq!(launch.get_doubt() == alert::HOLDS_IN_SHORT, is_said);
        assert_eq!(stage.says_it_holds(), is_said);
        assert!(launch.get_name().starts_with("First ride: "));
        // what is on the row: at the left the workout, and at the right that or the hint
        let row = |stage: &mut Stage| {
            let own = Picture::of(&paper, stage, [1600, 1000], 1.);
            let right = own.within([640., 562., 1600., 594.]).unwrap();
            let left = own.within([0., 562., right[0] - 4., 594.]).unwrap();
            (left, right)
        };
        let (left, right) = row(&mut stage);
        let words = if is_said { alert::HOLDS_IN_SHORT } else { hint };
        let note = ui.global::<ui::Tokens>().get_note();
        let wide = right[2] - right[0];
        assert!(
            (wide - ink::width(words, false) * note).abs() < 6.,
            "{right:?}"
        );
        assert!((right[2] - 1556.).abs() < 2., "{right:?}");
        assert!(left[2] + 26. < right[0], "{left:?} {right:?}");
        // before what is said of the folder, which is there again afterwards
        lock(&store);
        stage.wait_for_trainer();
        stage.go_on(FRAME);
        assert_ne!(launch.get_trouble(), "");
        assert_eq!(launch.get_doubt() == alert::HOLDS_IN_SHORT, is_said);
        let (_, right) = row(&mut stage);
        let is_as_before = ((right[2] - right[0]) - wide).abs() < 1.;
        assert_eq!(is_as_before, is_said, "{right:?}");
        unlock(&store);

        // a long name gives way
        let mut workout = stage.feed.workout().clone();
        workout.name = Some("Threshold with a long name that somebody has written himself".into());
        stage.feed.take(&workout);
        stage.wait_for_trainer();
        stage.go_on(FRAME);
        if is_said {
            let name = launch.get_name();
            assert!(name.ends_with('…'), "{name}");
            let (left, right) = row(&mut stage);
            assert!(left[2] + 26. < right[0], "{left:?} {right:?}");
        }
        // the first screen says it in its own place
        stage.grant(Wish::LookAround);
        stage.go_on(FRAME);
        let first = ui.global::<ui::First>();
        assert_eq!(first.get_said() == alert::HOLDS_IN_SHORT, is_said);
        stage.close();
    }
}

/// Whoever may find the pedals heavy is not told to turn them whatever they are like.
#[test]
fn pedals_that_may_be_heavy_are_to_be_tried_and_not_just_turned() {
    let (paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    let tokens = ui.global::<ui::Tokens>();
    let (large, note) = (tokens.get_large(), tokens.get_note());
    let ago = |minutes: u64| SystemTime::now() - Duration::from_secs(minutes * 60);
    for (is_said, over, under) in [
        (false, "Turn the", "The trainer wakes up and connects"),
        (true, "Try the", "If they turn freely, keep turning"),
    ] {
        let store = store("tried");
        store.update_settings(|own| own.ftp_w = None).unwrap();
        if is_said {
            let doubt = Doubt {
                trainer: "another".into(),
                since: ago(10),
                ridden: ago(5),
                is_held: false,
            };
            store.doubts(true).keep(&doubt).unwrap();
        }
        let mut stage = asleep(&ui, &store);
        stage.go_on(0.);
        let launch = ui.global::<ui::Launch>();
        assert!(stage.shown == Shown::Launch && !launch.get_awake());
        assert_eq!(stage.says_it_holds(), is_said);
        let own = Picture::of(&paper, &mut stage, [1600, 1000], 1.);
        // the first line of the headline, and what stands under both: right of the wire
        let wide = |top, bottom| {
            let own = own.within([1070., top, 1600., bottom]).unwrap();
            own[2] - own[0]
        };
        let lines = [
            (wide(30., 118.), ink::width(over, true) * large),
            (wide(240., 272.), ink::width(under, false) * note),
        ];
        for (drawn, meant) in lines {
            // some pairs of letters stand closer in it
            assert!((drawn - meant).abs() < 12., "{is_said}: {lines:?}");
        }
        stage.close();
    }
}

/// It opens no window.
#[test]
#[ignore = "needs a graphics card"]
fn nobody_leaves_the_summary_of_an_unsaved_ride_without_a_question() {
    let store = store("done");
    let (_paper, ui) = Paper::new([1600, 1000], 1.).unwrap();
    let mut stage = stage(&ui, &store, &[]);
    let to_summary = |stage: &mut Stage| {
        until(stage, 0.25, |own| own.tick.ridden.len() > 100);
        lock(&store);
        stage.grant(Wish::Ride(Command::TogglePause));
        stage.grant(Wish::End);
        until(stage, FRAME, |own| own.shown == Shown::Summary);
    };
    stage.grant(Wish::Start);
    to_summary(&mut stage);
    // "Done", Enter and Escape are the same wish
    for _ in 0..2 {
        stage.grant(Wish::Done);
        stage.go_on(FRAME);
        assert!(stage.asks() && !stage.asks());
        assert!(stage.shown == Shown::Summary && stage.unsaved().is_some());
    }
    stage.answer(Answer::TryAgain);
    assert!(stage.asks() && stage.shown == Shown::Summary);
    unlock(&store);
    stage.answer(Answer::TryAgain);
    assert!(!stage.asks() && stage.shown == Shown::First);
    assert!(only_ride(&store).session.is_finished());
    // and once somebody has said so it is gone
    stage.grant(Wish::Start);
    to_summary(&mut stage);
    stage.grant(Wish::Done);
    assert!(stage.asks());
    stage.answer(Answer::GiveUp);
    assert!(stage.shown == Shown::First && stage.unsaved().is_none());
    // an answer that comes late means nothing
    stage.answer(Answer::GiveUp);
    assert!(stage.shown == Shown::First);
}

/// It opens no window.
#[test]
#[ignore = "needs a graphics card"]
fn a_workout_that_cannot_be_ridden_says_why_and_there_is_a_way_back() {
    let store = store("refused");
    let (_paper, ui) = Paper::new([1600, 1000], 1.).unwrap();
    let mut stage = stage(&ui, &store, &[]);
    let launch = ui.global::<ui::Launch>();
    let mut workout = Workout::new(Origin::UserCreated);
    workout.push(Step::steady(StepRole::Work, 60, TargetKind::PctFtp, 300.));
    let today = stage.diary.today();
    let why = Why::new(today, None, false, None);
    let scaling = Scaling::new(stage.own.ftp());
    let offers = Offers::new(&workout, why.clone(), &[], false, scaling);
    stage.first.renew(offers);
    // the trainer is there, and still it leads to no ride
    assert!(stage.devices.connected(Sensor::Power));
    stage.grant(Wish::Start);
    until(&mut stage, FRAME, |own| {
        own.launch.as_ref().is_some_and(Launch::is_awake) && own.shown == Shown::Launch
    });
    stage.go_on(FRAME);
    let said = "It asks for 810 W, and 675 W is the most";
    assert_eq!(launch.get_refused(), said);
    stage.grant(Wish::Begin);
    stage.go_on(FRAME);
    assert!(stage.shown == Shown::Launch);
    // the way back
    stage.grant(Wish::LookAround);
    until(&mut stage, FRAME, |own| own.shown == Shown::First);
    // and the next one can be ridden
    let other = crate::feed::script::workout("th-delta-60-3x9").unwrap();
    let offers = Offers::new(&other, why, &[], false, scaling);
    stage.first.renew(offers);
    stage.grant(Wish::Start);
    until(&mut stage, FRAME, |own| own.shown == Shown::Ride);
    until(&mut stage, FRAME, |own| !own.tick.ridden.is_empty());
    stage.close();
}

/// It opens no window.
#[test]
#[ignore = "needs a graphics card"]
fn as_long_as_nobody_has_said_a_threshold_power_start_asks_for_it() {
    let (_paper, ui) = Paper::new([1600, 1000], 1.).unwrap();
    let unread = |store: &Store| {
        fs::write(store.root().join("settings.json"), "{").unwrap();
    };
    // the command line has ridden there
    let not_said = |store: &Store| {
        let mut before = super::ride_tests::stage(&ui, store, &[]);
        before.grant(Wish::Start);
        until(&mut before, 0.25, |own| own.tick.ridden.len() > 70);
        before.close();
        store.update_settings(|own| own.ftp_w = None).unwrap();
    };
    for name in ["unread", "not-said"] {
        let store = store(name);
        match name {
            "unread" => unread(&store),
            _ => not_said(&store),
        }
        let mut stage = stage(&ui, &store, &[]);
        // no matter that the trainer is there already, and that this is no first launch
        assert!(stage.launch.is_none() && stage.devices.connected(Sensor::Power));
        stage.grant(Wish::Start);
        until(&mut stage, FRAME, |own| own.shown == Shown::Launch);
        until(&mut stage, FRAME, |own| {
            own.launch.as_ref().is_some_and(Launch::is_ready)
        });
        stage.go_on(FRAME);
        let launch = ui.global::<ui::Launch>();
        assert!(launch.get_guesses(), "{name}");
        stage.grant(Wish::Begin);
        assert!(stage.shown == Shown::Ride && stage.own.knows_ftp());
        until(&mut stage, 0.25, |own| own.tick.ridden.len() > 70);
        stage.grant(Wish::End);
        until(&mut stage, FRAME, |own| own.shown == Shown::Summary);
        // and the ride says that it was a guess, which one before it does not
        let ridden = store.session_dirs().unwrap();
        let ridden = ridden.iter().map(|dir| read_session(dir).unwrap().session);
        let guess = (Some(200), Some(FtpSource::AppDefault));
        let guessed = ridden.filter(|own| (own.ftp_used_w, own.background.ftp_source) == guess);
        assert_eq!(guessed.count(), 1, "{name}");
        stage.grant(Wish::Done);
        until(&mut stage, FRAME, |own| own.shown == Shown::First);
        // it is said now
        stage.grant(Wish::Start);
        until(&mut stage, FRAME, |own| own.shown == Shown::Ride);
        stage.close();
    }
}

/// It opens no window.
#[test]
#[ignore = "needs a graphics card"]
fn whoever_only_looks_around_has_said_nothing_of_his_threshold_power() {
    let store = store("looks");
    store.update_settings(|own| own.ftp_w = None).unwrap();
    let said = || store.settings().unwrap().ftp_w;
    let (_paper, ui) = Paper::new([1600, 1000], 1.).unwrap();
    let mut stage = stage(&ui, &store, &[]);
    let is_first = |own: &Stage| own.shown == Shown::First && own.launch.is_none();
    let asks = |stage: &mut Stage| {
        stage.grant(Wish::Start);
        until(stage, FRAME, |own| own.shown == Shown::Launch);
        until(stage, FRAME, |own| {
            own.launch.as_ref().is_some_and(Launch::is_ready)
        });
        assert!(!stage.own.knows_ftp() && stage.own.ftp() == 200);
    };
    // from the first launch, and from the start screen that "Start" leads to
    assert!(stage.launch.as_ref().is_some_and(Launch::is_first));
    stage.grant(Wish::LookAround);
    assert!(is_first(&stage));
    asks(&mut stage);
    stage.grant(Wish::LookAround);
    assert!(is_first(&stage));
    // and through the list of the trainers
    asks(&mut stage);
    stage.grant(Wish::ChooseTrainer);
    stage.grant(Wish::Go(ui::Room::Today));
    assert!(is_first(&stage) && !stage.own.knows_ftp());
    stage.own.write();
    assert_eq!(said(), None);
    // so the next launch asks too
    assert!(Own::new(Ok(store.clone())).is_new());

    // a change says it, whatever comes after
    asks(&mut stage);
    stage.grant(Wish::Settings(Ask::By(ui::Number::Ftp, 1)));
    stage.grant(Wish::LookAround);
    stage.own.write();
    assert!(is_first(&stage) && said() == Some(205));
    stage.grant(Wish::Start);
    until(&mut stage, FRAME, |own| own.shown == Shown::Ride);
    stage.close();
    // the same number typed is an answer as well, and so is one in the settings
    for in_settings in [false, true] {
        store.update_settings(|own| own.ftp_w = None).unwrap();
        let mut stage = super::ride_tests::stage(&ui, &store, &[]);
        if in_settings {
            stage.grant(Wish::LookAround);
            stage.grant(Wish::Go(ui::Room::Settings));
        }
        stage.grant(Wish::Settings(Ask::Set(ui::Number::Ftp, 200)));
        stage.close();
        assert_eq!(said(), Some(200), "in the settings: {in_settings}");
    }
}
